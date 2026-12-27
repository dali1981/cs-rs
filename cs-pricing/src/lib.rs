//! Option pricing, implied-volatility surface construction, and historical volatility.
//!
//! Bridges pure domain types/ports (`cs-domain`) and pure mathematical models (`cs-analytics`)
//! without depending on backtest simulation, strategy selection, or Polars.

pub mod composite_pricer;
pub mod condition_pricer;
pub mod historical_volatility;
pub mod iv_surface_builder;
pub mod iv_validation;
pub mod multi_leg_pricer;
pub mod spread_pricer;

pub use composite_pricer::{
    CalendarSpreadPricer, CalendarStraddleCompositePricer, CompositePricer, CompositePricing,
    IronButterflyCompositePricer, LongIronButterflyCompositePricer, ShortStraddlePricer,
    StructuredTradePricer,
};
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
pub use multi_leg_pricer::{
    ButterflyPricer, ButterflyPricing, CondorPricer, CondorPricing, IronCondorPricer,
    IronCondorPricing, StranglePricer, StranglePricing,
};
pub use spread_pricer::{
    LegPricing, PricingError, SpreadPricer, SpreadPricing, ToTradingContext, TradePricer,
};

#[cfg(test)]
mod year_days_tests {
    /// The two foundation crates cannot depend on each other, so each holds the day count and this pins them equal.
    #[test]
    fn analytics_and_domain_use_the_same_year() {
        assert_eq!(cs_analytics::YEAR_DAYS, cs_domain::YEAR_DAYS);
    }
}
