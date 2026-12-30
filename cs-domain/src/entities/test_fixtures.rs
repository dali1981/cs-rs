//! Trade result fixtures for unit tests.

use std::collections::BTreeSet;

use crate::entities::StructuredTradeResult;
use crate::value_objects::{
    CallPut, EarningsTime, LegSources, PerContract, Strike, StructureKind, SurfaceFeatureSnapshot,
    TradeDirection,
};
use chrono::{NaiveDate, TimeZone, Utc};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;

/// Build a gross unhedged `StructuredTradeResult` for unit tests.
pub(crate) fn structured_result(
    kind: StructureKind,
    direction: TradeDirection,
    entry_net_cost: Decimal,
    exit_net_cost: Decimal,
    capital_required_val: Option<Decimal>,
    theoretical_max_loss: Option<Decimal>,
) -> StructuredTradeResult {
    let gross_pnl = exit_net_cost - entry_net_cost;
    let pnl_pct = if entry_net_cost.is_zero() {
        Decimal::ZERO
    } else {
        gross_pnl / entry_net_cost.abs() * dec!(100)
    };
    StructuredTradeResult {
        signal_name: "test".to_string(),
        vehicle_id: "test-vehicle".to_string(),
        structure_kind: kind,
        direction,
        option_type: CallPut::Call,
        symbol: "AMZN".to_string(),
        earnings_date: Some(NaiveDate::from_ymd_opt(2025, 2, 6).unwrap()),
        earnings_time: Some(EarningsTime::AfterMarketClose),
        entry_time: Utc.with_ymd_and_hms(2025, 1, 28, 14, 35, 0).unwrap(),
        exit_time: Utc.with_ymd_and_hms(2025, 2, 4, 20, 55, 0).unwrap(),
        n_legs: 2,
        center_strike: Some(Strike::new(dec!(235)).unwrap()),
        lower_strike: None,
        upper_strike: None,
        front_expiry: Some(NaiveDate::from_ymd_opt(2025, 2, 7).unwrap()),
        back_expiry: None,
        wing_width_abs: None,
        wing_width_pct_spot: None,
        is_asymmetric_wings: false,
        surface_features: SurfaceFeatureSnapshot::default(),
        iv_entry: None,
        iv_exit: None,
        iv_change: None,
        spot_at_entry: 235.0,
        spot_at_exit: 238.0,
        spot_ret_pct: Some(1.2766),
        is_0dte_exit: false,
        entry_net_cost: PerContract::new(entry_net_cost),
        exit_net_cost: PerContract::new(exit_net_cost),
        capital_required_val: capital_required_val.map(PerContract::new),
        theoretical_max_loss: theoretical_max_loss.map(PerContract::new),
        has_static_arb_violation: false,
        entry_leg_sources: LegSources::default(),
        exit_leg_sources: LegSources::default(),
        entry_pricing_conditions: Vec::new(),
        exit_pricing_conditions: Vec::new(),
        entry_surface_time: None,
        exit_surface_time: None,
        legs: Vec::new(),
        net_delta: None,
        net_gamma: None,
        net_theta: None,
        net_vega: None,
        front_vega: None,
        back_vega: None,
        weighted_vega: None,
        gamma_1pct_delta_drift: None,
        vega_pct_spot: None,
        theta_pct_spot: None,
        gross_pnl: PerContract::new(gross_pnl),
        trading_costs: PerContract::ZERO,
        pnl: PerContract::new(gross_pnl),
        pnl_pct,
        ret_on_max_loss_pct: None,
        hedge_position: None,
        hedge_pnl: None,
        total_pnl_with_hedge: None,
        cost_summary: None,
        position_attribution: None,
        bpr_timeline: None,
        daily_marks: None,
        delta_pnl: None,
        gamma_pnl: None,
        theta_pnl: None,
        vega_pnl: None,
        unexplained_pnl: None,
        degraded_enrichments: BTreeSet::new(),
        success: true,
    }
}

/// An unhedged, gross AMZN call calendar: `entry_cost` and `pnl` per contract.
pub(crate) fn calendar_result(entry_cost: Decimal, pnl: Decimal) -> StructuredTradeResult {
    let mut res = structured_result(
        StructureKind::Calendar,
        TradeDirection::Long,
        entry_cost,
        entry_cost + pnl,
        Some(entry_cost.abs()),
        None,
    );
    res.vehicle_id = "calendar-call".to_string();
    res.back_expiry = Some(NaiveDate::from_ymd_opt(2025, 2, 21).unwrap());
    res
}
