//! Builds flat artifact rows from backtest results (no file I/O).

use cs_analytics::DEFAULT_RISK_FREE_RATE;
use cs_domain::artifacts::{
    DailyMarkRow, MatrixDropRow, StructuredMatrixRow, MATRIX_SCHEMA_VERSION,
};
use cs_domain::{
    EarningsTime, EnrichmentDegradation, HasAccounting, HedgeCapitalBasis, PricingConditionTag,
    ReturnBasis, StructuredTradeResult, TradeDirection, CONTRACT_MULTIPLIER,
};
use cs_position::sizing::{
    compute_entry_min_capital_floor, compute_expected_move_100x, compute_min_capital_floor,
    unit_snapshot_from_structured_result,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use crate::{MatrixBacktestResult, TradeGenerationError};

/// A backtest result that cannot be represented as a flat row.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct MatrixRowError(String);

fn dec_f64(value: Decimal, field: &str) -> Result<f64, MatrixRowError> {
    value
        .to_f64()
        .ok_or_else(|| MatrixRowError(format!("non-representable Decimal for {field}: {value}")))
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

fn usize_to_u32(value: usize, field: &str) -> Result<u32, MatrixRowError> {
    u32::try_from(value).map_err(|_| MatrixRowError(format!("{field} value {value} overflows u32")))
}

/// Build a flat row from a [`StructuredTradeResult`] using the run's explicit
/// hedge capital basis and margin rate so hedged `ret_on_capital_pct` includes
/// stock-hedge capital in its denominator.
pub fn structured_matrix_row_from_result(
    r: &StructuredTradeResult,
    hedge_capital_basis: HedgeCapitalBasis,
    hedge_margin_rate: f64,
) -> Result<StructuredMatrixRow, MatrixRowError> {
    let sf = &r.surface_features;
    let total_pnl_dec = r.total_pnl_with_hedge.unwrap_or(r.pnl).value();
    let option_ret_on_capital_pct = match r
        .try_capital_required()
        .map(|c| c.initial_requirement)
        .filter(|c| *c > Decimal::ZERO)
    {
        Some(cap) => Some(dec_f64(
            r.pnl.value() / cap * Decimal::from(100),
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
                r.delta_pnl
                    .map(|d| dec_f64(d.value(), "delta_pnl"))
                    .transpose()?,
                r.gamma_pnl
                    .map(|d| dec_f64(d.value(), "gamma_pnl"))
                    .transpose()?,
                r.theta_pnl
                    .map(|d| dec_f64(d.value(), "theta_pnl"))
                    .transpose()?,
                r.vega_pnl
                    .map(|d| dec_f64(d.value(), "vega_pnl"))
                    .transpose()?,
                r.unexplained_pnl
                    .map(|d| dec_f64(d.value(), "unexplained_pnl"))
                    .transpose()?,
            )
        };

    let snap = unit_snapshot_from_structured_result(
        r,
        hedge_capital_basis,
        hedge_margin_rate,
        DEFAULT_RISK_FREE_RATE,
    )
    .map_err(|e| MatrixRowError(e.to_string()))?;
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
    let entry_initial_margin = compute_entry_min_capital_floor(&snap.to_entry_snapshot())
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

    Ok(StructuredMatrixRow {
        schema_version: MATRIX_SCHEMA_VERSION,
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
            .map(|d| dec_f64(d.value(), "wing_width_abs"))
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
        entry_net_cost: dec_f64(r.entry_net_cost.value(), "entry_net_cost")?,
        exit_net_cost: dec_f64(r.exit_net_cost.value(), "exit_net_cost")?,
        capital_required: r
            .capital_required_val
            .map(|cap| dec_f64(cap.value(), "capital_required"))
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
            .map(|d| dec_f64(d.value(), "theoretical_max_loss"))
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
        gross_pnl: dec_f64(r.gross_pnl.value(), "gross_pnl")?,
        trading_costs: dec_f64(r.trading_costs.value(), "trading_costs")?,
        option_pnl: dec_f64(r.pnl.value(), "option_pnl")?,
        hedge_pnl: r
            .hedge_pnl
            .map(|d| dec_f64(d.value(), "hedge_pnl"))
            .transpose()?,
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

/// Flatten a [`MatrixBacktestResult`] into tidy row records.
pub fn matrix_to_rows(
    result: &MatrixBacktestResult,
) -> Result<Vec<StructuredMatrixRow>, MatrixRowError> {
    result
        .results
        .iter()
        .map(|r| {
            structured_matrix_row_from_result(
                r,
                result.hedge_capital_basis,
                result.hedge_margin_rate,
            )
        })
        .collect()
}

/// Daily mark rows for every result that carries `daily_marks`.
pub fn matrix_daily_marks_to_rows(
    result: &MatrixBacktestResult,
) -> Result<Vec<DailyMarkRow>, MatrixRowError> {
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
        .map_err(|e| MatrixRowError(e.to_string()))?;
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
    Ok(rows)
}

/// One row per dropped `(vehicle_id, TradeGenerationError)`.
pub fn matrix_drops_to_rows(drops: &[(String, TradeGenerationError)]) -> Vec<MatrixDropRow> {
    drops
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
        .collect()
}
