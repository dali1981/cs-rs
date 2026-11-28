//! Option pricing, implied-volatility surface construction, strike selection, and entry rule evaluation.
//!
//! Bridges pure domain types/ports (`cs-domain`) and pure mathematical models (`cs-analytics`)
//! without depending on backtest simulation or Polars.

pub mod composite_pricer;
pub mod historical_volatility;
pub mod iv_surface_builder;
pub mod iv_validation;
pub mod market_snapshot;
pub mod multi_leg_pricer;
pub mod rules;
pub mod spread_pricer;
pub mod strike_selection;
pub mod trade_factory_impl;

pub use composite_pricer::{
    CalendarSpreadPricer, CalendarStraddleCompositePricer, CompositePricer, CompositePricing,
    IronButterflyCompositePricer, LongIronButterflyCompositePricer, ShortStraddlePricer,
};
pub use historical_volatility::historical_volatility;
pub use iv_surface_builder::{
    build_iv_surface, build_iv_surface_minute_aligned, build_iv_surface_with_spots, calculate_ttm,
};
pub use iv_validation::{
    validate_entry_iv, validate_iv_for_surface, IVValidationError, IVValidator,
};
pub use market_snapshot::PreparedData;
pub use multi_leg_pricer::{
    ButterflyPricer, ButterflyPricing, CondorPricer, CondorPricing, IronCondorPricer,
    IronCondorPricing, StranglePricer, StranglePricing,
};
pub use rules::RuleEvaluator;
pub use spread_pricer::{
    LegPricing, PricingError, SpreadPricer, SpreadPricing, ToTradingContext, TradePricer,
};
pub use strike_selection::{
    ATMStrategy, DeltaScanMode, DeltaStrategy, StrikeSelector, SymmetricMultiLegSelector,
};
pub use trade_factory_impl::DefaultTradeFactory;

#[cfg(test)]
mod year_days_tests {
    /// The two foundation crates cannot depend on each other, so each holds the day count and this pins them equal.
    #[test]
    fn analytics_and_domain_use_the_same_year() {
        assert_eq!(cs_analytics::YEAR_DAYS, cs_domain::YEAR_DAYS);
    }
}
