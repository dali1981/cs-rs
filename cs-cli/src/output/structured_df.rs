//! Tidy flat DataFrame (Parquet) and JSON persistence for `cs matrix` results.

use std::path::Path;

use anyhow::{bail, Result};
use cs_backtest::{MatrixBacktestResult, TradeGenerationError};
use cs_domain::{
    EarningsTime, EnrichmentDegradation, HasAccounting, HedgeCapitalBasis, PricingConditionTag,
    ReturnBasis, StructuredTradeResult, TradeDirection, CONTRACT_MULTIPLIER,
};
use cs_position::sizing::{
    compute_entry_min_capital_floor, compute_expected_move_100x, compute_min_capital_floor,
    unit_snapshot_from_structured_result,
};

/// Default risk-free rate used when projecting `StructuredTradeResult` ex-ante stress fields.
pub const DEFAULT_RISK_FREE_RATE: f64 = 0.05;
use polars::prelude::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Flat, one-row-per-`(event, vehicle)` schema exported to Parquet and JSON.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StructuredMatrixRow {
    // Identity & structure
    pub trade_id: String,
    pub signal_name: String,
    pub vehicle_id: String,
    pub structure_kind: String,
    pub direction: String,
    pub option_type: String,
    pub symbol: String,
    pub earnings_date: Option<String>,
    pub earnings_time: Option<String>,
    pub entry_time: String,
    pub exit_time: String,
    pub n_legs: u32,
    pub center_strike: Option<f64>,
    pub lower_strike: Option<f64>,
    pub upper_strike: Option<f64>,
    pub front_expiry: Option<String>,
    pub back_expiry: Option<String>,
    pub wing_width_abs: Option<f64>,
    /// Percentage points of entry spot (e.g. `5.0` = `5%`).
    pub wing_width_pct_spot: Option<f64>,
    pub is_asymmetric_wings: bool,

    // Organic surface features
    pub spot_entry: f64,
    pub spot_exit: f64,
    pub spot_ret_pct: Option<f64>,
    pub dte_front: Option<i32>,
    pub dte_back: Option<i32>,
    pub days_to_earnings: Option<i32>,
    pub atm_iv_front: Option<f64>,
    pub atm_iv_back: Option<f64>,
    pub iv_term_ratio: Option<f64>,
    pub iv_term_diff: Option<f64>,
    pub skew_25d_front: Option<f64>,
    pub butterfly_25d_front: Option<f64>,
    pub surface_point_count: u32,
    pub iv_entry: Option<f64>,
    pub iv_exit: Option<f64>,
    pub iv_change: Option<f64>,

    // Normalized Greeks
    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,
    pub front_vega: Option<f64>,
    pub back_vega: Option<f64>,
    pub weighted_vega: Option<f64>,
    pub gamma_1pct_delta_drift: Option<f64>,
    pub vega_pct_spot: Option<f64>,
    pub theta_pct_spot: Option<f64>,

    // Execution & provenance
    pub entry_net_cost: f64,
    pub exit_net_cost: f64,
    pub capital_required: Option<f64>,
    pub bpr_peak_option: Option<f64>,
    pub hedge_capital: Option<f64>,
    pub min_capital_floor: Option<f64>,
    pub entry_initial_margin: Option<f64>,
    pub notional_100x: f64,
    pub expected_move_100x: Option<f64>,
    pub hold_trading_days: u32,
    pub ex_ante_stress_loss: Option<f64>,
    pub gross_leg_premium_entry: Option<f64>,
    pub gross_leg_premium_exit: Option<f64>,
    pub theoretical_max_loss: Option<f64>,
    pub has_static_arb_violation: bool,
    pub entry_static_arb_violation: bool,
    pub is_0dte_exit: bool,
    pub entry_print_legs: u32,
    pub entry_parity_legs: u32,
    pub entry_surface_legs: u32,
    pub entry_stale_legs: u32,
    pub exit_print_legs: u32,
    pub exit_parity_legs: u32,
    pub exit_surface_legs: u32,
    pub exit_stale_legs: u32,
    pub all_entry_print: bool,
    pub all_exit_print: bool,
    pub all_print: bool,
    pub any_surface: bool,
    pub entry_pricing_conditions: Option<String>,
    pub exit_pricing_conditions: Option<String>,

    // P&L, costs, hedging & attribution
    pub gross_pnl: f64,
    pub trading_costs: f64,
    pub option_pnl: f64,
    pub hedge_pnl: Option<f64>,
    pub total_pnl: f64,
    /// Option-only P&L divided by option-only capital required (`pnl / capital_required_val * 100`).
    pub option_ret_on_capital_pct: Option<f64>,
    /// Total P&L (including hedge when present) divided by total capital required via
    /// `HasAccounting::return_basis_value_with(ReturnBasis::CapitalRequired, hedge_basis, margin_rate)`.
    pub ret_on_capital_pct: Option<f64>,
    /// Option-only return on theoretical max loss (excludes hedge P&L and hedge capital).
    pub ret_on_max_loss_pct: Option<f64>,
    pub rehedge_count: u32,
    pub realized_vol: Option<f64>,
    pub delta_pnl: Option<f64>,
    pub gamma_pnl: Option<f64>,
    pub theta_pnl: Option<f64>,
    pub vega_pnl: Option<f64>,
    pub unexplained_pnl: Option<f64>,
    pub has_daily_attr: bool,
    pub degraded_enrichments: Option<String>,
    pub success: bool,
}

/// Flat record describing a dropped `(event, vehicle)` opportunity.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MatrixDropRow {
    pub vehicle_id: String,
    pub symbol: String,
    pub earnings_date: String,
    pub earnings_time: String,
    pub reason: String,
    pub details: Option<String>,
    pub phase: String,
}

fn dec_f64(value: Decimal, field: &str) -> Result<f64> {
    value
        .to_f64()
        .ok_or_else(|| anyhow::anyhow!("non-representable Decimal for {field}: {value}"))
}

fn direction_str(direction: TradeDirection) -> &'static str {
    match direction {
        TradeDirection::Long => "long",
        TradeDirection::Short => "short",
    }
}

fn earnings_time_str(earnings_time: EarningsTime) -> &'static str {
    match earnings_time {
        EarningsTime::BeforeMarketOpen => "bmo",
        EarningsTime::AfterMarketClose => "amc",
        EarningsTime::Unknown => "unknown",
    }
}

fn pricing_condition_tag_str(tag: PricingConditionTag) -> &'static str {
    match tag {
        PricingConditionTag::OppositeTypeIvFallback => "opposite_type_iv_fallback",
        PricingConditionTag::SameDaySameTypeFallback => "same_day_same_type_fallback",
        PricingConditionTag::DeepItmIntrinsic => "deep_itm_intrinsic",
        PricingConditionTag::CalendarStaticArbDetected => "calendar_static_arb_detected",
        PricingConditionTag::CalendarStaticArbClamped => "calendar_static_arb_clamped",
        PricingConditionTag::PutCallParityPrice => "put_call_parity_price",
    }
}

fn join_pricing_conditions(tags: &[PricingConditionTag]) -> Option<String> {
    if tags.is_empty() {
        None
    } else {
        Some(
            tags.iter()
                .map(|tag| pricing_condition_tag_str(*tag))
                .collect::<Vec<_>>()
                .join(","),
        )
    }
}

fn join_degraded_enrichments(
    tags: &std::collections::BTreeSet<EnrichmentDegradation>,
) -> Option<String> {
    if tags.is_empty() {
        None
    } else {
        Some(
            tags.iter()
                .map(EnrichmentDegradation::as_str)
                .collect::<Vec<_>>()
                .join(","),
        )
    }
}

fn usize_to_u32(value: usize, field: &str) -> Result<u32> {
    u32::try_from(value).map_err(|_| anyhow::anyhow!("{field} value {value} overflows u32"))
}

impl StructuredMatrixRow {
    /// Build a flat row from a [`StructuredTradeResult`] using the run's explicit
    /// hedge capital basis and margin rate so hedged `ret_on_capital_pct` includes
    /// stock-hedge capital in its denominator.
    pub fn try_from_result(
        r: &StructuredTradeResult,
        hedge_capital_basis: HedgeCapitalBasis,
        hedge_margin_rate: f64,
    ) -> Result<Self> {
        let sf = &r.surface_features;
        let total_pnl_dec = r.total_pnl_with_hedge.unwrap_or(r.pnl);
        let option_ret_on_capital_pct = match r
            .try_capital_required()
            .map(|c| c.initial_requirement)
            .filter(|c| *c > Decimal::ZERO)
        {
            Some(cap) => Some(dec_f64(
                r.pnl / cap * Decimal::from(100),
                "option_ret_on_capital_pct",
            )?),
            None => None,
        };
        let total_capital_basis = r.return_basis_value_with(
            ReturnBasis::CapitalRequired,
            hedge_capital_basis,
            hedge_margin_rate,
        );
        let ret_on_capital_pct = match total_capital_basis.filter(|denom| *denom > Decimal::ZERO) {
            Some(denom) => Some(dec_f64(
                total_pnl_dec / denom * Decimal::from(100),
                "ret_on_capital_pct",
            )?),
            None => None,
        };
        let all_entry_print = r.n_legs > 0 && usize::from(r.entry_leg_sources.print) == r.n_legs;
        let all_exit_print = r.n_legs > 0 && usize::from(r.exit_leg_sources.print) == r.n_legs;
        let any_surface = r.entry_leg_sources.surface > 0 || r.exit_leg_sources.surface > 0;
        let rehedge_count = match r.hedge_position.as_ref() {
            Some(h) => usize_to_u32(h.hedges.len(), "rehedge_count")?,
            None => 0,
        };
        let realized_vol = r
            .hedge_position
            .as_ref()
            .and_then(|h| h.realized_vol_metrics.as_ref())
            .map(|m| m.realized_vol);

        let daily_attr = r
            .position_attribution
            .as_ref()
            .filter(|a| !a.daily.is_empty());
        let has_daily_attr = daily_attr.is_some();
        let (delta_pnl, gamma_pnl, theta_pnl, vega_pnl, unexplained_pnl) =
            if let Some(attr) = daily_attr {
                (
                    attr.total_net_delta_pnl.to_f64(),
                    attr.total_gamma_pnl.to_f64(),
                    attr.total_theta_pnl.to_f64(),
                    attr.total_vega_pnl.to_f64(),
                    attr.total_unexplained.to_f64(),
                )
            } else {
                (
                    r.delta_pnl.map(|d| dec_f64(d, "delta_pnl")).transpose()?,
                    r.gamma_pnl.map(|d| dec_f64(d, "gamma_pnl")).transpose()?,
                    r.theta_pnl.map(|d| dec_f64(d, "theta_pnl")).transpose()?,
                    r.vega_pnl.map(|d| dec_f64(d, "vega_pnl")).transpose()?,
                    r.unexplained_pnl
                        .map(|d| dec_f64(d, "unexplained_pnl"))
                        .transpose()?,
                )
            };

        let snap = unit_snapshot_from_structured_result(
            r,
            hedge_capital_basis,
            hedge_margin_rate,
            DEFAULT_RISK_FREE_RATE,
        )
        .map_err(anyhow::Error::msg)?;
        let bpr_peak_option = r
            .bpr_timeline
            .as_ref()
            .and_then(|tl| tl.snapshots.iter().map(|s| s.option_initial).max())
            .filter(|v| *v > Decimal::ZERO)
            .map(|d| dec_f64(d, "bpr_peak_option"))
            .transpose()?;
        let hedge_capital = snap
            .hedge_capital
            .map(|d| dec_f64(d, "hedge_capital"))
            .transpose()?;
        let min_capital_floor = compute_min_capital_floor(&snap, true)
            .map(|d| dec_f64(d, "min_capital_floor"))
            .transpose()?;
        let entry_initial_margin = compute_entry_min_capital_floor(&snap)
            .map(|d| dec_f64(d, "entry_initial_margin"))
            .transpose()?;
        let notional_100x = snap.spot_at_entry * f64::from(CONTRACT_MULTIPLIER);
        let expected_move_100x = compute_expected_move_100x(
            snap.spot_at_entry,
            snap.atm_iv_front,
            snap.hold_trading_days,
        );
        let gross_leg_premium_entry = snap
            .gross_leg_premium_entry
            .map(|d| dec_f64(d, "gross_leg_premium_entry"))
            .transpose()?;
        let gross_leg_premium_exit = snap
            .gross_leg_premium_exit
            .map(|d| dec_f64(d, "gross_leg_premium_exit"))
            .transpose()?;

        Ok(Self {
            trade_id: snap.trade_id,
            signal_name: r.signal_name.clone(),
            vehicle_id: r.vehicle_id.clone(),
            structure_kind: r.structure_kind.as_str().to_string(),
            direction: direction_str(r.direction).to_string(),
            option_type: r.option_type.as_str().to_string(),
            symbol: r.symbol.clone(),
            earnings_date: r.earnings_date.map(|d| d.format("%Y-%m-%d").to_string()),
            earnings_time: r.earnings_time.map(|t| earnings_time_str(t).to_string()),
            entry_time: r.entry_time.to_rfc3339(),
            exit_time: r.exit_time.to_rfc3339(),
            n_legs: usize_to_u32(r.n_legs, "n_legs")?,
            center_strike: r
                .center_strike
                .map(|s| dec_f64(s.value(), "center_strike"))
                .transpose()?,
            lower_strike: r
                .lower_strike
                .map(|s| dec_f64(s.value(), "lower_strike"))
                .transpose()?,
            upper_strike: r
                .upper_strike
                .map(|s| dec_f64(s.value(), "upper_strike"))
                .transpose()?,
            front_expiry: r.front_expiry.map(|d| d.format("%Y-%m-%d").to_string()),
            back_expiry: r.back_expiry.map(|d| d.format("%Y-%m-%d").to_string()),
            wing_width_abs: r
                .wing_width_abs
                .map(|d| dec_f64(d, "wing_width_abs"))
                .transpose()?,
            wing_width_pct_spot: r.wing_width_pct_spot,
            is_asymmetric_wings: r.is_asymmetric_wings,
            spot_entry: r.spot_at_entry,
            spot_exit: r.spot_at_exit,
            spot_ret_pct: r.spot_ret_pct,
            dte_front: sf.dte_front,
            dte_back: sf.dte_back,
            days_to_earnings: sf.days_to_earnings,
            atm_iv_front: sf.atm_iv_front,
            atm_iv_back: sf.atm_iv_back,
            iv_term_ratio: sf.iv_term_ratio,
            iv_term_diff: sf.iv_term_diff,
            skew_25d_front: sf.skew_25d_front,
            butterfly_25d_front: sf.butterfly_25d_front,
            surface_point_count: usize_to_u32(sf.surface_point_count, "surface_point_count")?,
            iv_entry: r.iv_entry,
            iv_exit: r.iv_exit,
            iv_change: r.iv_change,
            net_delta: r.net_delta,
            net_gamma: r.net_gamma,
            net_theta: r.net_theta,
            net_vega: r.net_vega,
            front_vega: r.front_vega,
            back_vega: r.back_vega,
            weighted_vega: r.weighted_vega,
            gamma_1pct_delta_drift: r.gamma_1pct_delta_drift,
            vega_pct_spot: r.vega_pct_spot,
            theta_pct_spot: r.theta_pct_spot,
            entry_net_cost: dec_f64(r.entry_net_cost, "entry_net_cost")?,
            exit_net_cost: dec_f64(r.exit_net_cost, "exit_net_cost")?,
            capital_required: r
                .capital_required_val
                .map(|cap| dec_f64(cap, "capital_required"))
                .transpose()?,
            bpr_peak_option,
            hedge_capital,
            min_capital_floor,
            entry_initial_margin,
            notional_100x,
            expected_move_100x,
            hold_trading_days: snap.hold_trading_days,
            ex_ante_stress_loss: snap.ex_ante_stress_loss,
            gross_leg_premium_entry,
            gross_leg_premium_exit,
            theoretical_max_loss: r
                .theoretical_max_loss
                .map(|d| dec_f64(d, "theoretical_max_loss"))
                .transpose()?,
            has_static_arb_violation: r.has_static_arb_violation,
            entry_static_arb_violation: snap.entry_static_arb_violation,
            is_0dte_exit: r.is_0dte_exit,
            entry_print_legs: u32::from(r.entry_leg_sources.print),
            entry_parity_legs: u32::from(r.entry_leg_sources.parity),
            entry_surface_legs: u32::from(r.entry_leg_sources.surface),
            entry_stale_legs: u32::from(r.entry_leg_sources.stale),
            exit_print_legs: u32::from(r.exit_leg_sources.print),
            exit_parity_legs: u32::from(r.exit_leg_sources.parity),
            exit_surface_legs: u32::from(r.exit_leg_sources.surface),
            exit_stale_legs: u32::from(r.exit_leg_sources.stale),
            all_entry_print,
            all_exit_print,
            all_print: all_entry_print && all_exit_print,
            any_surface,
            entry_pricing_conditions: join_pricing_conditions(&r.entry_pricing_conditions),
            exit_pricing_conditions: join_pricing_conditions(&r.exit_pricing_conditions),
            gross_pnl: dec_f64(r.gross_pnl, "gross_pnl")?,
            trading_costs: dec_f64(r.trading_costs, "trading_costs")?,
            option_pnl: dec_f64(r.pnl, "option_pnl")?,
            hedge_pnl: r.hedge_pnl.map(|d| dec_f64(d, "hedge_pnl")).transpose()?,
            total_pnl: dec_f64(total_pnl_dec, "total_pnl")?,
            option_ret_on_capital_pct,
            ret_on_capital_pct,
            ret_on_max_loss_pct: r
                .ret_on_max_loss_pct
                .map(|d| dec_f64(d, "ret_on_max_loss_pct"))
                .transpose()?,
            rehedge_count,
            realized_vol,
            delta_pnl,
            gamma_pnl,
            theta_pnl,
            vega_pnl,
            unexplained_pnl,
            has_daily_attr,
            degraded_enrichments: join_degraded_enrichments(&r.degraded_enrichments),
            success: r.success,
        })
    }
}

/// Flatten a [`MatrixBacktestResult`] into tidy row records.
pub fn matrix_to_rows(result: &MatrixBacktestResult) -> Result<Vec<StructuredMatrixRow>> {
    result
        .results
        .iter()
        .map(|r| {
            StructuredMatrixRow::try_from_result(
                r,
                result.hedge_capital_basis,
                result.hedge_margin_rate,
            )
        })
        .collect()
}

/// Build a typed Polars [`DataFrame`] from flat matrix rows.
pub fn rows_to_dataframe(rows: &[StructuredMatrixRow]) -> Result<DataFrame> {
    let df = DataFrame::new(vec![
        Series::new(
            "trade_id",
            rows.iter().map(|r| r.trade_id.as_str()).collect::<Vec<_>>(),
        ),
        Series::new(
            "signal_name",
            rows.iter()
                .map(|r| r.signal_name.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "vehicle_id",
            rows.iter()
                .map(|r| r.vehicle_id.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "structure_kind",
            rows.iter()
                .map(|r| r.structure_kind.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "direction",
            rows.iter()
                .map(|r| r.direction.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "option_type",
            rows.iter()
                .map(|r| r.option_type.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "symbol",
            rows.iter().map(|r| r.symbol.as_str()).collect::<Vec<_>>(),
        ),
        Series::new(
            "earnings_date",
            rows.iter()
                .map(|r| r.earnings_date.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "earnings_time",
            rows.iter()
                .map(|r| r.earnings_time.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_time",
            rows.iter()
                .map(|r| r.entry_time.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_time",
            rows.iter()
                .map(|r| r.exit_time.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new("n_legs", rows.iter().map(|r| r.n_legs).collect::<Vec<_>>()),
        Series::new(
            "center_strike",
            rows.iter().map(|r| r.center_strike).collect::<Vec<_>>(),
        ),
        Series::new(
            "lower_strike",
            rows.iter().map(|r| r.lower_strike).collect::<Vec<_>>(),
        ),
        Series::new(
            "upper_strike",
            rows.iter().map(|r| r.upper_strike).collect::<Vec<_>>(),
        ),
        Series::new(
            "front_expiry",
            rows.iter()
                .map(|r| r.front_expiry.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "back_expiry",
            rows.iter()
                .map(|r| r.back_expiry.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "wing_width_abs",
            rows.iter().map(|r| r.wing_width_abs).collect::<Vec<_>>(),
        ),
        Series::new(
            "wing_width_pct_spot",
            rows.iter()
                .map(|r| r.wing_width_pct_spot)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "is_asymmetric_wings",
            rows.iter()
                .map(|r| r.is_asymmetric_wings)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "spot_entry",
            rows.iter().map(|r| r.spot_entry).collect::<Vec<_>>(),
        ),
        Series::new(
            "spot_exit",
            rows.iter().map(|r| r.spot_exit).collect::<Vec<_>>(),
        ),
        Series::new(
            "spot_ret_pct",
            rows.iter().map(|r| r.spot_ret_pct).collect::<Vec<_>>(),
        ),
        Series::new(
            "dte_front",
            rows.iter().map(|r| r.dte_front).collect::<Vec<_>>(),
        ),
        Series::new(
            "dte_back",
            rows.iter().map(|r| r.dte_back).collect::<Vec<_>>(),
        ),
        Series::new(
            "days_to_earnings",
            rows.iter().map(|r| r.days_to_earnings).collect::<Vec<_>>(),
        ),
        Series::new(
            "atm_iv_front",
            rows.iter().map(|r| r.atm_iv_front).collect::<Vec<_>>(),
        ),
        Series::new(
            "atm_iv_back",
            rows.iter().map(|r| r.atm_iv_back).collect::<Vec<_>>(),
        ),
        Series::new(
            "iv_term_ratio",
            rows.iter().map(|r| r.iv_term_ratio).collect::<Vec<_>>(),
        ),
        Series::new(
            "iv_term_diff",
            rows.iter().map(|r| r.iv_term_diff).collect::<Vec<_>>(),
        ),
        Series::new(
            "skew_25d_front",
            rows.iter().map(|r| r.skew_25d_front).collect::<Vec<_>>(),
        ),
        Series::new(
            "butterfly_25d_front",
            rows.iter()
                .map(|r| r.butterfly_25d_front)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "surface_point_count",
            rows.iter()
                .map(|r| r.surface_point_count)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "iv_entry",
            rows.iter().map(|r| r.iv_entry).collect::<Vec<_>>(),
        ),
        Series::new(
            "iv_exit",
            rows.iter().map(|r| r.iv_exit).collect::<Vec<_>>(),
        ),
        Series::new(
            "iv_change",
            rows.iter().map(|r| r.iv_change).collect::<Vec<_>>(),
        ),
        Series::new(
            "net_delta",
            rows.iter().map(|r| r.net_delta).collect::<Vec<_>>(),
        ),
        Series::new(
            "net_gamma",
            rows.iter().map(|r| r.net_gamma).collect::<Vec<_>>(),
        ),
        Series::new(
            "net_theta",
            rows.iter().map(|r| r.net_theta).collect::<Vec<_>>(),
        ),
        Series::new(
            "net_vega",
            rows.iter().map(|r| r.net_vega).collect::<Vec<_>>(),
        ),
        Series::new(
            "front_vega",
            rows.iter().map(|r| r.front_vega).collect::<Vec<_>>(),
        ),
        Series::new(
            "back_vega",
            rows.iter().map(|r| r.back_vega).collect::<Vec<_>>(),
        ),
        Series::new(
            "weighted_vega",
            rows.iter().map(|r| r.weighted_vega).collect::<Vec<_>>(),
        ),
        Series::new(
            "gamma_1pct_delta_drift",
            rows.iter()
                .map(|r| r.gamma_1pct_delta_drift)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "vega_pct_spot",
            rows.iter().map(|r| r.vega_pct_spot).collect::<Vec<_>>(),
        ),
        Series::new(
            "theta_pct_spot",
            rows.iter().map(|r| r.theta_pct_spot).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_net_cost",
            rows.iter().map(|r| r.entry_net_cost).collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_net_cost",
            rows.iter().map(|r| r.exit_net_cost).collect::<Vec<_>>(),
        ),
        Series::new(
            "capital_required",
            rows.iter().map(|r| r.capital_required).collect::<Vec<_>>(),
        ),
        Series::new(
            "bpr_peak_option",
            rows.iter().map(|r| r.bpr_peak_option).collect::<Vec<_>>(),
        ),
        Series::new(
            "hedge_capital",
            rows.iter().map(|r| r.hedge_capital).collect::<Vec<_>>(),
        ),
        Series::new(
            "min_capital_floor",
            rows.iter().map(|r| r.min_capital_floor).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_initial_margin",
            rows.iter()
                .map(|r| r.entry_initial_margin)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "notional_100x",
            rows.iter().map(|r| r.notional_100x).collect::<Vec<_>>(),
        ),
        Series::new(
            "expected_move_100x",
            rows.iter()
                .map(|r| r.expected_move_100x)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "hold_trading_days",
            rows.iter().map(|r| r.hold_trading_days).collect::<Vec<_>>(),
        ),
        Series::new(
            "ex_ante_stress_loss",
            rows.iter()
                .map(|r| r.ex_ante_stress_loss)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "gross_leg_premium_entry",
            rows.iter()
                .map(|r| r.gross_leg_premium_entry)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "gross_leg_premium_exit",
            rows.iter()
                .map(|r| r.gross_leg_premium_exit)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "theoretical_max_loss",
            rows.iter()
                .map(|r| r.theoretical_max_loss)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "has_static_arb_violation",
            rows.iter()
                .map(|r| r.has_static_arb_violation)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_static_arb_violation",
            rows.iter()
                .map(|r| r.entry_static_arb_violation)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "is_0dte_exit",
            rows.iter().map(|r| r.is_0dte_exit).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_print_legs",
            rows.iter().map(|r| r.entry_print_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_parity_legs",
            rows.iter().map(|r| r.entry_parity_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_surface_legs",
            rows.iter()
                .map(|r| r.entry_surface_legs)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_stale_legs",
            rows.iter().map(|r| r.entry_stale_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_print_legs",
            rows.iter().map(|r| r.exit_print_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_parity_legs",
            rows.iter().map(|r| r.exit_parity_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_surface_legs",
            rows.iter().map(|r| r.exit_surface_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_stale_legs",
            rows.iter().map(|r| r.exit_stale_legs).collect::<Vec<_>>(),
        ),
        Series::new(
            "all_entry_print",
            rows.iter().map(|r| r.all_entry_print).collect::<Vec<_>>(),
        ),
        Series::new(
            "all_exit_print",
            rows.iter().map(|r| r.all_exit_print).collect::<Vec<_>>(),
        ),
        Series::new(
            "all_print",
            rows.iter().map(|r| r.all_print).collect::<Vec<_>>(),
        ),
        Series::new(
            "any_surface",
            rows.iter().map(|r| r.any_surface).collect::<Vec<_>>(),
        ),
        Series::new(
            "entry_pricing_conditions",
            rows.iter()
                .map(|r| r.entry_pricing_conditions.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "exit_pricing_conditions",
            rows.iter()
                .map(|r| r.exit_pricing_conditions.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "gross_pnl",
            rows.iter().map(|r| r.gross_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "trading_costs",
            rows.iter().map(|r| r.trading_costs).collect::<Vec<_>>(),
        ),
        Series::new(
            "option_pnl",
            rows.iter().map(|r| r.option_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "hedge_pnl",
            rows.iter().map(|r| r.hedge_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "total_pnl",
            rows.iter().map(|r| r.total_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "option_ret_on_capital_pct",
            rows.iter()
                .map(|r| r.option_ret_on_capital_pct)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "ret_on_capital_pct",
            rows.iter()
                .map(|r| r.ret_on_capital_pct)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "ret_on_max_loss_pct",
            rows.iter()
                .map(|r| r.ret_on_max_loss_pct)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "rehedge_count",
            rows.iter().map(|r| r.rehedge_count).collect::<Vec<_>>(),
        ),
        Series::new(
            "realized_vol",
            rows.iter().map(|r| r.realized_vol).collect::<Vec<_>>(),
        ),
        Series::new(
            "delta_pnl",
            rows.iter().map(|r| r.delta_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "gamma_pnl",
            rows.iter().map(|r| r.gamma_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "theta_pnl",
            rows.iter().map(|r| r.theta_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "vega_pnl",
            rows.iter().map(|r| r.vega_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "unexplained_pnl",
            rows.iter().map(|r| r.unexplained_pnl).collect::<Vec<_>>(),
        ),
        Series::new(
            "has_daily_attr",
            rows.iter().map(|r| r.has_daily_attr).collect::<Vec<_>>(),
        ),
        Series::new(
            "degraded_enrichments",
            rows.iter()
                .map(|r| r.degraded_enrichments.as_deref())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "success",
            rows.iter().map(|r| r.success).collect::<Vec<_>>(),
        ),
    ])?;
    Ok(df)
}

pub(crate) fn write_parquet_atomic(df: &mut DataFrame, output_path: &Path) -> Result<()> {
    let name = output_path
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("{} has no file name", output_path.display()))?;
    let tmp = output_path.with_file_name(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let write_res = (|| -> Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        ParquetWriter::new(&mut file).finish(df)?;
        std::fs::rename(&tmp, output_path)?;
        Ok(())
    })();
    if write_res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    write_res
}

/// Validate that a matrix output path has a supported `.parquet` or `.json` extension.
pub fn validate_output_extension(path: &Path, flag: &str) -> Result<bool> {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("parquet") => Ok(true),
        Some("json") => Ok(false),
        other => bail!(
            "unsupported extension {:?} for {flag} {}: use .parquet or .json",
            other,
            path.display()
        ),
    }
}

/// Flat tidy daily mark-to-market row joined to matrix rows by `trade_id`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DailyMarkRow {
    pub trade_id: String,
    pub vehicle_id: String,
    pub symbol: String,
    pub date: String,
    pub spot: f64,
    pub option_mark_value: f64,
    pub hedge_cum_pnl: f64,
    pub daily_mtm_pnl: f64,
    pub option_daily_mtm_pnl: Option<f64>,
    pub bpr_required: Option<f64>,
}

/// Write tidy daily MTM sidecar Parquet (or JSON) for all results containing `daily_marks`.
pub fn write_daily_marks_parquet(result: &MatrixBacktestResult, output_path: &Path) -> Result<()> {
    let is_parquet = validate_output_extension(output_path, "--daily-marks-output")?;
    let mut rows: Vec<DailyMarkRow> = Vec::new();
    for r in &result.results {
        let Some(marks) = r.daily_marks.as_ref().filter(|m| !m.is_empty()) else {
            continue;
        };
        let snap = unit_snapshot_from_structured_result(
            r,
            result.hedge_capital_basis,
            result.hedge_margin_rate,
            DEFAULT_RISK_FREE_RATE,
        )
        .map_err(anyhow::Error::msg)?;
        for mark in marks {
            rows.push(DailyMarkRow {
                trade_id: snap.trade_id.clone(),
                vehicle_id: r.vehicle_id.clone(),
                symbol: r.symbol.clone(),
                date: mark.date.format("%Y-%m-%d").to_string(),
                spot: mark.spot,
                option_mark_value: dec_f64(mark.option_mark_value, "option_mark_value")?,
                hedge_cum_pnl: dec_f64(mark.hedge_cum_pnl, "hedge_cum_pnl")?,
                daily_mtm_pnl: dec_f64(mark.daily_mtm_pnl, "daily_mtm_pnl")?,
                option_daily_mtm_pnl: mark
                    .option_daily_mtm_pnl
                    .map(|d| dec_f64(d, "option_daily_mtm_pnl"))
                    .transpose()?,
                bpr_required: mark
                    .bpr_required
                    .map(|d| dec_f64(d, "bpr_required"))
                    .transpose()?,
            });
        }
    }

    if is_parquet {
        let mut df = DataFrame::new(vec![
            Series::new(
                "trade_id",
                rows.iter().map(|r| r.trade_id.as_str()).collect::<Vec<_>>(),
            ),
            Series::new(
                "vehicle_id",
                rows.iter()
                    .map(|r| r.vehicle_id.as_str())
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "symbol",
                rows.iter().map(|r| r.symbol.as_str()).collect::<Vec<_>>(),
            ),
            Series::new(
                "date",
                rows.iter().map(|r| r.date.as_str()).collect::<Vec<_>>(),
            ),
            Series::new("spot", rows.iter().map(|r| r.spot).collect::<Vec<_>>()),
            Series::new(
                "option_mark_value",
                rows.iter().map(|r| r.option_mark_value).collect::<Vec<_>>(),
            ),
            Series::new(
                "hedge_cum_pnl",
                rows.iter().map(|r| r.hedge_cum_pnl).collect::<Vec<_>>(),
            ),
            Series::new(
                "daily_mtm_pnl",
                rows.iter().map(|r| r.daily_mtm_pnl).collect::<Vec<_>>(),
            ),
            Series::new(
                "option_daily_mtm_pnl",
                rows.iter()
                    .map(|r| r.option_daily_mtm_pnl)
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "bpr_required",
                rows.iter().map(|r| r.bpr_required).collect::<Vec<_>>(),
            ),
        ])?;
        write_parquet_atomic(&mut df, output_path)
    } else {
        let json = serde_json::to_vec_pretty(&rows)?;
        super::write_atomic(output_path, json)?;
        Ok(())
    }
}

/// Write tidy matrix results to `.parquet` (Polars) or `.json`.
pub fn save_matrix_result(result: &MatrixBacktestResult, output_path: &Path) -> Result<()> {
    let is_parquet = validate_output_extension(output_path, "--output")?;
    let rows = matrix_to_rows(result)?;
    if is_parquet {
        let mut df = rows_to_dataframe(&rows)?;
        write_parquet_atomic(&mut df, output_path)
    } else {
        let json = serde_json::to_vec_pretty(&rows)?;
        super::write_atomic(output_path, json)?;
        Ok(())
    }
}

/// Write dropped `(vehicle_id, TradeGenerationError)` entries to `.json` or `.parquet`.
pub fn save_matrix_drops(
    drops: &[(String, TradeGenerationError)],
    output_path: &Path,
) -> Result<()> {
    let is_parquet = validate_output_extension(output_path, "--drops-output")?;
    let rows: Vec<MatrixDropRow> = drops
        .iter()
        .map(|(vehicle_id, err)| MatrixDropRow {
            vehicle_id: vehicle_id.clone(),
            symbol: err.symbol.clone(),
            earnings_date: err.earnings_date.format("%Y-%m-%d").to_string(),
            earnings_time: earnings_time_str(err.earnings_time).to_string(),
            reason: err.reason.clone(),
            details: err.details.clone(),
            phase: err.phase.clone(),
        })
        .collect();

    if is_parquet {
        let mut df = DataFrame::new(vec![
            Series::new(
                "vehicle_id",
                rows.iter()
                    .map(|r| r.vehicle_id.as_str())
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "symbol",
                rows.iter().map(|r| r.symbol.as_str()).collect::<Vec<_>>(),
            ),
            Series::new(
                "earnings_date",
                rows.iter()
                    .map(|r| r.earnings_date.as_str())
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "earnings_time",
                rows.iter()
                    .map(|r| r.earnings_time.as_str())
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "reason",
                rows.iter().map(|r| r.reason.as_str()).collect::<Vec<_>>(),
            ),
            Series::new(
                "details",
                rows.iter()
                    .map(|r| r.details.as_deref())
                    .collect::<Vec<_>>(),
            ),
            Series::new(
                "phase",
                rows.iter().map(|r| r.phase.as_str()).collect::<Vec<_>>(),
            ),
        ])?;
        write_parquet_atomic(&mut df, output_path)
    } else {
        let json = serde_json::to_vec_pretty(&rows)?;
        super::write_atomic(output_path, json)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone, Utc};
    use cs_domain::{
        CallPut, DailyAttribution, EarningsTime, HedgeAction, HedgeCapitalBasis, HedgePosition,
        LegSources, MarginConfig, PositionAttribution, ReturnBasis, Strike, StructureKind,
        SurfaceFeatureSnapshot, DEFAULT_HEDGE_MARGIN_RATE,
    };

    const EXPECTED_COLUMNS: &[&str] = &[
        "trade_id",
        "signal_name",
        "vehicle_id",
        "structure_kind",
        "direction",
        "option_type",
        "symbol",
        "earnings_date",
        "earnings_time",
        "entry_time",
        "exit_time",
        "n_legs",
        "center_strike",
        "lower_strike",
        "upper_strike",
        "front_expiry",
        "back_expiry",
        "wing_width_abs",
        "wing_width_pct_spot",
        "is_asymmetric_wings",
        "spot_entry",
        "spot_exit",
        "spot_ret_pct",
        "dte_front",
        "dte_back",
        "days_to_earnings",
        "atm_iv_front",
        "atm_iv_back",
        "iv_term_ratio",
        "iv_term_diff",
        "skew_25d_front",
        "butterfly_25d_front",
        "surface_point_count",
        "iv_entry",
        "iv_exit",
        "iv_change",
        "net_delta",
        "net_gamma",
        "net_theta",
        "net_vega",
        "front_vega",
        "back_vega",
        "weighted_vega",
        "gamma_1pct_delta_drift",
        "vega_pct_spot",
        "theta_pct_spot",
        "entry_net_cost",
        "exit_net_cost",
        "capital_required",
        "bpr_peak_option",
        "hedge_capital",
        "min_capital_floor",
        "entry_initial_margin",
        "notional_100x",
        "expected_move_100x",
        "hold_trading_days",
        "ex_ante_stress_loss",
        "gross_leg_premium_entry",
        "gross_leg_premium_exit",
        "theoretical_max_loss",
        "has_static_arb_violation",
        "entry_static_arb_violation",
        "is_0dte_exit",
        "entry_print_legs",
        "entry_parity_legs",
        "entry_surface_legs",
        "entry_stale_legs",
        "exit_print_legs",
        "exit_parity_legs",
        "exit_surface_legs",
        "exit_stale_legs",
        "all_entry_print",
        "all_exit_print",
        "all_print",
        "any_surface",
        "entry_pricing_conditions",
        "exit_pricing_conditions",
        "gross_pnl",
        "trading_costs",
        "option_pnl",
        "hedge_pnl",
        "total_pnl",
        "option_ret_on_capital_pct",
        "ret_on_capital_pct",
        "ret_on_max_loss_pct",
        "rehedge_count",
        "realized_vol",
        "delta_pnl",
        "gamma_pnl",
        "theta_pnl",
        "vega_pnl",
        "unexplained_pnl",
        "has_daily_attr",
        "degraded_enrichments",
        "success",
    ];

    fn sample_structured_result(with_daily_attr: bool) -> StructuredTradeResult {
        let front = NaiveDate::from_ymd_opt(2025, 8, 15).unwrap();
        let mut hedge = HedgePosition::new();
        hedge.add_hedge(HedgeAction {
            timestamp: Utc.with_ymd_and_hms(2025, 8, 5, 16, 0, 0).unwrap(),
            shares: -10,
            spot_price: 200.0,
            delta_before: 0.1,
            delta_after: 0.0,
            cost: Decimal::new(10, 2),
        });
        let position_attribution = if with_daily_attr {
            Some(PositionAttribution {
                daily: vec![DailyAttribution {
                    date: NaiveDate::from_ymd_opt(2025, 8, 5).unwrap(),
                    spot_open: 200.0,
                    spot_close: 202.0,
                    spot_change: 2.0,
                    iv_open: 0.40,
                    iv_close: 0.35,
                    iv_change: -0.05,
                    option_delta: 10.1,
                    option_gamma: -1.0,
                    hedge_shares: -10,
                    net_delta: 0.1,
                    gross_delta_pnl: 20.0,
                    hedge_delta_pnl: -20.0,
                    net_delta_pnl: 0.0,
                    gamma_pnl: 12.0,
                    theta_pnl: -5.0,
                    vega_pnl: -8.0,
                }],
                total_gross_delta_pnl: Decimal::from(20),
                total_hedge_delta_pnl: Decimal::from(-20),
                total_net_delta_pnl: Decimal::from(1),
                total_gamma_pnl: Decimal::from(12),
                total_theta_pnl: Decimal::from(-5),
                total_vega_pnl: Decimal::from(-8),
                total_unexplained: Decimal::from(3),
                hedge_efficiency: 100.0,
                missing_days: 0,
            })
        } else {
            None
        };

        StructuredTradeResult {
            signal_name: "pre-earnings-7-2".to_string(),
            vehicle_id: if with_daily_attr {
                "iron-butterfly-short".to_string()
            } else {
                "calendar-call".to_string()
            },
            structure_kind: if with_daily_attr {
                StructureKind::IronButterfly
            } else {
                StructureKind::Calendar
            },
            direction: if with_daily_attr {
                TradeDirection::Short
            } else {
                TradeDirection::Long
            },
            option_type: CallPut::Call,
            symbol: "AAPL".to_string(),
            earnings_date: Some(NaiveDate::from_ymd_opt(2025, 8, 7).unwrap()),
            earnings_time: Some(EarningsTime::AfterMarketClose),
            entry_time: Utc.with_ymd_and_hms(2025, 7, 30, 14, 30, 0).unwrap(),
            exit_time: Utc.with_ymd_and_hms(2025, 8, 5, 19, 55, 0).unwrap(),
            n_legs: if with_daily_attr { 4 } else { 2 },
            center_strike: Some(Strike::new(Decimal::from(200)).unwrap()),
            lower_strike: with_daily_attr.then(|| Strike::new(Decimal::from(190)).unwrap()),
            upper_strike: with_daily_attr.then(|| Strike::new(Decimal::from(210)).unwrap()),
            front_expiry: Some(front),
            back_expiry: (!with_daily_attr).then(|| NaiveDate::from_ymd_opt(2025, 9, 19).unwrap()),
            wing_width_abs: with_daily_attr.then(|| Decimal::from(10)),
            wing_width_pct_spot: with_daily_attr.then_some(5.0),
            is_asymmetric_wings: false,
            surface_features: SurfaceFeatureSnapshot {
                atm_iv_front: Some(0.42),
                atm_iv_back: (!with_daily_attr).then_some(0.30),
                iv_term_ratio: (!with_daily_attr).then_some(1.4),
                iv_term_diff: (!with_daily_attr).then_some(0.12),
                skew_25d_front: Some(0.06),
                butterfly_25d_front: Some(0.02),
                surface_point_count: 42,
                dte_front: Some(16),
                dte_back: (!with_daily_attr).then_some(51),
                days_to_earnings: Some(8),
            },
            iv_entry: Some(0.42),
            iv_exit: Some(0.36),
            iv_change: Some(-0.06),
            spot_at_entry: 200.0,
            spot_at_exit: 204.0,
            spot_ret_pct: Some(2.0),
            is_0dte_exit: false,
            entry_net_cost: if with_daily_attr {
                Decimal::from(-600)
            } else {
                Decimal::from(300)
            },
            exit_net_cost: if with_daily_attr {
                Decimal::from(-450)
            } else {
                Decimal::from(360)
            },
            capital_required_val: Some(Decimal::from(400)),
            theoretical_max_loss: with_daily_attr.then(|| Decimal::from(400)),
            has_static_arb_violation: false,
            entry_leg_sources: if with_daily_attr {
                LegSources {
                    print: 4,
                    parity: 0,
                    surface: 0,
                    stale: 0,
                }
            } else {
                LegSources {
                    print: 1,
                    parity: 0,
                    surface: 1,
                    stale: 0,
                }
            },
            exit_leg_sources: if with_daily_attr {
                LegSources {
                    print: 4,
                    parity: 0,
                    surface: 0,
                    stale: 0,
                }
            } else {
                LegSources {
                    print: 0,
                    parity: 1,
                    surface: 0,
                    stale: 1,
                }
            },
            entry_pricing_conditions: if with_daily_attr {
                Vec::new()
            } else {
                vec![
                    PricingConditionTag::OppositeTypeIvFallback,
                    PricingConditionTag::CalendarStaticArbDetected,
                ]
            },
            exit_pricing_conditions: if with_daily_attr {
                Vec::new()
            } else {
                vec![
                    PricingConditionTag::DeepItmIntrinsic,
                    PricingConditionTag::PutCallParityPrice,
                ]
            },
            entry_surface_time: None,
            exit_surface_time: None,
            legs: Vec::new(),
            net_delta: Some(0.02),
            net_gamma: Some(-0.01),
            net_theta: Some(0.05),
            net_vega: Some(-0.12),
            front_vega: Some(-0.12),
            back_vega: (!with_daily_attr).then_some(0.20),
            weighted_vega: (!with_daily_attr).then_some(0.04),
            gamma_1pct_delta_drift: Some(0.02),
            vega_pct_spot: Some(-0.06),
            theta_pct_spot: Some(0.025),
            gross_pnl: Decimal::from(150),
            trading_costs: Decimal::from(10),
            pnl: Decimal::from(140),
            pnl_pct: Decimal::from(35),
            ret_on_max_loss_pct: with_daily_attr.then(|| Decimal::from(35)),
            hedge_position: with_daily_attr.then_some(hedge),
            hedge_pnl: with_daily_attr.then(|| Decimal::from(20)),
            total_pnl_with_hedge: with_daily_attr.then(|| Decimal::from(160)),
            cost_summary: None,
            position_attribution,
            bpr_timeline: None,
            daily_marks: None,
            delta_pnl: Some(Decimal::from(99)),
            gamma_pnl: Some(Decimal::from(88)),
            theta_pnl: Some(Decimal::from(77)),
            vega_pnl: Some(Decimal::from(66)),
            unexplained_pnl: Some(Decimal::from(55)),
            degraded_enrichments: std::collections::BTreeSet::new(),
            success: true,
            failure_reason: None,
        }
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("cs_matrix_{}_{name}", std::process::id()))
    }

    #[test]
    fn parquet_and_json_round_trip_preserve_schema_nulls_and_units() {
        let matrix = MatrixBacktestResult {
            signal_name: "pre-earnings-7-2".to_string(),
            vehicles: vec!["iron-butterfly-short".into(), "calendar-call".into()],
            results: vec![
                sample_structured_result(true),
                sample_structured_result(false),
            ],
            dropped_events: vec![(
                "vertical-put-long".into(),
                TradeGenerationError {
                    symbol: "MSFT".into(),
                    earnings_date: NaiveDate::from_ymd_opt(2025, 7, 30).unwrap(),
                    earnings_time: EarningsTime::AfterMarketClose,
                    reason: "SELECTION_FAILED".into(),
                    details: Some("collapsed strikes".into()),
                    phase: "selection".into(),
                },
            )],
            total_opportunities: 4,
            sessions_processed: 1,
            return_basis: ReturnBasis::CapitalRequired,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        };

        let pq_path = temp_path("roundtrip.parquet");
        save_matrix_result(&matrix, &pq_path).expect("write parquet");
        let file = std::fs::File::open(&pq_path).unwrap();
        let df = ParquetReader::new(file).finish().expect("read parquet");

        assert_eq!(df.height(), 2);
        let cols: Vec<&str> = df.get_column_names();
        assert_eq!(cols, EXPECTED_COLUMNS);

        // Percentage points preserved (5.0 = 5%), null preserved on calendar row.
        let wing_pct = df.column("wing_width_pct_spot").unwrap().f64().unwrap();
        assert_eq!(wing_pct.get(0), Some(5.0));
        assert_eq!(wing_pct.get(1), None);

        // Daily attribution preferred when has_daily_attr == true; single-step otherwise.
        let has_daily = df.column("has_daily_attr").unwrap().bool().unwrap();
        assert_eq!(has_daily.get(0), Some(true));
        assert_eq!(has_daily.get(1), Some(false));
        let delta_pnl = df.column("delta_pnl").unwrap().f64().unwrap();
        assert_eq!(delta_pnl.get(0), Some(1.0));
        assert_eq!(delta_pnl.get(1), Some(99.0));

        // Hedged total_pnl, option-only return on capital, and hedge-capital-aware return on capital.
        // Row 0 has hedge action: -10 shares @ $200 => notional $2,000, PeakMargin @ 50% = $1,000.
        // Option capital = $400 => total capital = $1,400.
        let option_pnl = df.column("option_pnl").unwrap().f64().unwrap();
        let total_pnl = df.column("total_pnl").unwrap().f64().unwrap();
        let opt_roc = df
            .column("option_ret_on_capital_pct")
            .unwrap()
            .f64()
            .unwrap();
        let roc = df.column("ret_on_capital_pct").unwrap().f64().unwrap();
        assert_eq!(option_pnl.get(0), Some(140.0));
        assert_eq!(total_pnl.get(0), Some(160.0));
        assert_eq!(opt_roc.get(0), Some(35.0)); // 140 / 400 * 100
        let expected_hedged_roc = 160.0 / 1400.0 * 100.0;
        assert!((roc.get(0).unwrap() - expected_hedged_roc).abs() < 1e-9);
        assert_eq!(total_pnl.get(1), Some(140.0));
        assert_eq!(opt_roc.get(1), Some(35.0)); // 140 / 400 * 100
        assert_eq!(roc.get(1), Some(35.0)); // 140 / 400 * 100

        // Print/parity/surface/stale leg provenance, pricing conditions, and earnings_time.
        assert_eq!(
            df.column("earnings_time").unwrap().str().unwrap().get(0),
            Some("amc")
        );
        assert_eq!(
            df.column("exit_parity_legs").unwrap().u32().unwrap().get(1),
            Some(1)
        );
        assert_eq!(
            df.column("exit_stale_legs").unwrap().u32().unwrap().get(1),
            Some(1)
        );
        assert_eq!(
            df.column("entry_pricing_conditions")
                .unwrap()
                .str()
                .unwrap()
                .get(0),
            None
        );
        assert_eq!(
            df.column("entry_pricing_conditions")
                .unwrap()
                .str()
                .unwrap()
                .get(1),
            Some("opposite_type_iv_fallback,calendar_static_arb_detected")
        );
        assert_eq!(
            df.column("exit_pricing_conditions")
                .unwrap()
                .str()
                .unwrap()
                .get(1),
            Some("deep_itm_intrinsic,put_call_parity_price")
        );
        assert_eq!(
            df.column("all_print").unwrap().bool().unwrap().get(0),
            Some(true)
        );
        assert_eq!(
            df.column("any_surface").unwrap().bool().unwrap().get(0),
            Some(false)
        );
        assert_eq!(
            df.column("all_print").unwrap().bool().unwrap().get(1),
            Some(false)
        );
        assert_eq!(
            df.column("any_surface").unwrap().bool().unwrap().get(1),
            Some(true)
        );
        assert_eq!(
            df.column("degraded_enrichments")
                .unwrap()
                .str()
                .unwrap()
                .get(0),
            None
        );
        assert_eq!(
            df.column("rehedge_count").unwrap().u32().unwrap().get(0),
            Some(1)
        );
        assert!(validate_output_extension(Path::new("bad.csv"), "--output").is_err());

        let json_path = temp_path("roundtrip.json");
        save_matrix_result(&matrix, &json_path).expect("write json");
        let parsed: Vec<StructuredMatrixRow> =
            serde_json::from_slice(&std::fs::read(&json_path).unwrap()).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].wing_width_pct_spot, Some(5.0));
        assert_eq!(parsed[1].wing_width_pct_spot, None);
        assert_eq!(parsed[0].delta_pnl, Some(1.0));
        assert_eq!(parsed[1].delta_pnl, Some(99.0));
        assert_eq!(parsed[0].option_ret_on_capital_pct, Some(35.0));
        assert!((parsed[0].ret_on_capital_pct.unwrap() - expected_hedged_roc).abs() < 1e-9);
        assert_eq!(parsed[1].exit_parity_legs, 1);
        assert_eq!(parsed[1].exit_stale_legs, 1);
        assert_eq!(parsed[0].earnings_time.as_deref(), Some("amc"));

        let drops_json = temp_path("drops.json");
        save_matrix_drops(&matrix.dropped_events, &drops_json).expect("write drops json");
        let drops_parsed: Vec<MatrixDropRow> =
            serde_json::from_slice(&std::fs::read(&drops_json).unwrap()).unwrap();
        assert_eq!(drops_parsed.len(), 1);
        assert_eq!(drops_parsed[0].vehicle_id, "vertical-put-long");
        assert_eq!(drops_parsed[0].earnings_time, "amc");

        let drops_pq = temp_path("drops.parquet");
        save_matrix_drops(&matrix.dropped_events, &drops_pq).expect("write drops parquet");
        let drops_df = ParquetReader::new(std::fs::File::open(&drops_pq).unwrap())
            .finish()
            .unwrap();
        assert_eq!(drops_df.height(), 1);

        let _ = std::fs::remove_file(pq_path);
        let _ = std::fs::remove_file(json_path);
        let _ = std::fs::remove_file(drops_json);
        let _ = std::fs::remove_file(drops_pq);
    }
}
