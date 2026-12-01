//! Trade result fixtures for unit tests.

use crate::entities::CalendarSpreadResult;
use crate::value_objects::{EarningsTime, Strike};
use chrono::{NaiveDate, TimeZone, Utc};
use finq_core::OptionType;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;

/// An unhedged, gross AMZN call calendar: `entry_cost` and `pnl` per contract.
pub(crate) fn calendar_result(entry_cost: Decimal, pnl: Decimal) -> CalendarSpreadResult {
    CalendarSpreadResult {
        symbol: "AMZN".to_string(),
        earnings_date: Some(NaiveDate::from_ymd_opt(2025, 2, 6).unwrap()),
        earnings_time: Some(EarningsTime::AfterMarketClose),
        strike: Strike::new(dec!(235)).unwrap(),
        long_strike: None,
        option_type: OptionType::Call,
        short_expiry: NaiveDate::from_ymd_opt(2025, 2, 7).unwrap(),
        long_expiry: NaiveDate::from_ymd_opt(2025, 2, 21).unwrap(),
        entry_time: Utc.with_ymd_and_hms(2025, 1, 28, 14, 35, 0).unwrap(),
        short_entry_price: dec!(500),
        long_entry_price: entry_cost + dec!(500),
        entry_cost,
        exit_time: Utc.with_ymd_and_hms(2025, 2, 4, 20, 55, 0).unwrap(),
        short_exit_price: dec!(400),
        long_exit_price: entry_cost + pnl + dec!(400),
        exit_value: entry_cost + pnl,
        entry_surface_time: None,
        entry_leg_sources: crate::value_objects::LegSources::default(),
        exit_leg_sources: crate::value_objects::LegSources::default(),
        entry_pricing_conditions: Vec::new(),
        exit_pricing_conditions: Vec::new(),
        exit_surface_time: None,
        pnl,
        pnl_per_contract: pnl,
        pnl_pct: pnl / entry_cost * dec!(100),
        short_delta: None,
        short_gamma: None,
        short_theta: None,
        short_vega: None,
        long_delta: None,
        long_gamma: None,
        long_theta: None,
        long_vega: None,
        iv_short_entry: None,
        iv_long_entry: None,
        iv_short_exit: None,
        iv_long_exit: None,
        iv_ratio_entry: None,
        delta_pnl: None,
        gamma_pnl: None,
        theta_pnl: None,
        vega_pnl: None,
        unexplained_pnl: None,
        spot_at_entry: 235.0,
        spot_at_exit: 238.0,
        success: true,
        failure_reason: None,
        hedge_position: None,
        hedge_pnl: None,
        total_pnl_with_hedge: None,
        position_attribution: None,
        cost_summary: None,
        bpr_timeline: None,
    }
}
