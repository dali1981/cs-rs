//! Option pricing, implied-volatility surface construction, and historical volatility.
//!
//! Bridges pure domain types/ports (`cs-domain`) and pure mathematical models (`cs-analytics`)
//! without depending on backtest simulation, strategy selection, or Polars.

pub mod composite_pricer;
pub mod condition_pricer;
pub mod historical_volatility;
pub mod iv_surface_builder;
pub mod iv_validation;
pub mod spread_pricer;

pub use composite_pricer::{CompositePricer, CompositePricing};
pub use condition_pricer::{
    price_trade_with_same_day_fallback, SameDayPricingInput, DEEP_ITM_DELTA_THRESHOLD,
};
pub use historical_volatility::{historical_volatility, HistoricalVolatilityError};
pub use iv_surface_builder::{
    build_iv_surface, build_iv_surface_minute_aligned, build_iv_surface_with_spots, calculate_ttm,
};
pub use iv_validation::{
    validate_entry_iv, validate_iv_for_surface, IVValidationError, IVValidator,
};
pub use spread_pricer::{LegPriceRequest, LegPricing, PricingError, SpreadPricer};

#[cfg(test)]
mod year_days_tests {
    /// The two foundation crates cannot depend on each other, so each holds the day count and this pins them equal.
    #[test]
    fn analytics_and_domain_use_the_same_year() {
        assert_eq!(cs_analytics::YEAR_DAYS, cs_domain::YEAR_DAYS);
    }

    #[test]
    fn analytics_and_domain_count_the_same_time_to_close() {
        // EST, EDT, both DST changes, expiry day before and after the close, past expiry
        for (at, expiry) in [
            ("2025-01-10T15:00:00Z", "2025-02-21"),
            ("2025-07-01T13:35:00Z", "2025-08-15"),
            ("2025-03-07T15:00:00Z", "2025-03-10"),
            ("2025-10-31T19:55:00Z", "2025-11-03"),
            ("2025-07-18T14:00:00Z", "2025-07-18"),
            ("2025-07-18T20:00:00Z", "2025-07-18"),
            ("2025-07-19T14:00:00Z", "2025-07-18"),
        ] {
            let at = at.parse::<chrono::DateTime<chrono::Utc>>().unwrap();
            let expiry = expiry.parse::<chrono::NaiveDate>().unwrap();
            let domain = cs_domain::TradingTimestamp::years_to_market_close_expiry(at, expiry);
            match cs_analytics::years_to_market_close(at, expiry) {
                Some(years) => assert!((years - domain).abs() < 1e-15, "{at} {expiry}"),
                None => assert!(domain <= 0.0, "{at} {expiry}: {domain}"),
            }
        }
    }
}
