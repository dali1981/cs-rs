pub mod calendar_spread;
pub mod calendar_straddle;
pub mod catalog;
pub mod iron_butterfly;
pub mod straddle;

pub use calendar_spread::CalendarSpreadStrategy;
pub use calendar_straddle::CalendarStraddleStrategy;
pub use catalog::StrategyCatalog;
pub use iron_butterfly::{LongIronButterflyStrategy, ShortIronButterflyStrategy};
pub use straddle::{LongStraddleStrategy, PostEarningsStraddleStrategy, ShortStraddleStrategy};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::RuleEvaluator;
    use crate::selection::ATMStrategy;
    use crate::strategy::{EntryMetrics, OptionsStrategy, StrategyContext};
    use crate::timing::TimingStrategy;
    use chrono::{DateTime, NaiveDate, Utc};
    use cs_analytics::{IVPoint, IVSurface};
    use cs_domain::strike_selection::ExpirationCriteria;
    use cs_domain::{EarningsEvent, RulesConfig, SpotPrice, TimingConfig};
    use finq_core::OptionType;
    use rust_decimal::Decimal;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn surface_with_expirations(entry: DateTime<Utc>, expirations: &[NaiveDate]) -> IVSurface {
        let points = expirations
            .iter()
            .flat_map(|&expiration| {
                [true, false].map(|is_call| IVPoint {
                    strike: Decimal::new(100, 0),
                    expiration,
                    iv: 0.40,
                    timestamp: entry,
                    underlying_price: Decimal::new(100, 0),
                    is_call,
                    contract_ticker: String::new(),
                })
            })
            .collect();
        IVSurface::new(points, "TEST".into(), entry, Decimal::new(100, 0))
    }

    #[test]
    fn long_straddle_honors_min_and_max_dte_bounds() {
        let entry = DateTime::from_naive_utc_and_offset(
            ymd(2025, 1, 10).and_hms_opt(15, 45, 0).unwrap(),
            Utc,
        );
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 20),
            cs_domain::EarningsTime::AfterMarketClose,
        );
        let spot = SpotPrice::new(Decimal::new(100, 0), entry);
        let surface = surface_with_expirations(entry, &[ymd(2025, 1, 24), ymd(2025, 3, 21)]);
        let criteria = ExpirationCriteria::new(1, 30, 14, 90);
        let ctx = StrategyContext {
            event: &event,
            entry_time: entry,
            spot: &spot,
            surface: &surface,
            criteria: &criteria,
        };
        let selector = ATMStrategy::default();

        // min_straddle_dte=7 -> 2025-01-24 (14 DTE) is selected and passes max_short_dte=30
        let strat_ok = LongStraddleStrategy::new(
            TimingStrategy::for_straddle(TimingConfig::default(), 5, 1),
            RuleEvaluator::new(RulesConfig::default()),
            7,
        );
        let trade = strat_ok.select_trade(&ctx, &selector).unwrap();
        assert_eq!(trade.expiration(), ymd(2025, 1, 24));
        assert!(strat_ok.validate_structure(&trade, &ctx).is_ok());

        // min_straddle_dte=20 -> skips 2025-01-24, picks 2025-03-21 (70 DTE), rejected by max_short_dte=30
        let strat_too_far = LongStraddleStrategy::new(
            TimingStrategy::for_straddle(TimingConfig::default(), 5, 1),
            RuleEvaluator::new(RulesConfig::default()),
            20,
        );
        let trade = strat_too_far.select_trade(&ctx, &selector).unwrap();
        assert_eq!(trade.expiration(), ymd(2025, 3, 21));
        let rej = strat_too_far.validate_structure(&trade, &ctx).unwrap_err();
        assert_eq!(rej.reason, "EXPIRATION_OUT_OF_RANGE");
    }

    #[test]
    fn calendar_spread_checks_traded_leg_iv_ratio() {
        let strat = CalendarSpreadStrategy::new(
            TimingStrategy::for_earnings(TimingConfig::default()),
            RuleEvaluator::new(RulesConfig::default()),
            OptionType::Call,
            Some(1.10),
        );

        assert!(strat
            .check_entry_metrics(&EntryMetrics {
                success: true,
                iv_ratio_entry: Some(1.15),
            })
            .is_ok());
        assert_eq!(
            strat
                .check_entry_metrics(&EntryMetrics {
                    success: true,
                    iv_ratio_entry: Some(1.05),
                })
                .unwrap_err()
                .reason,
            "IV_RATIO_BELOW_MIN"
        );
        assert_eq!(
            strat
                .check_entry_metrics(&EntryMetrics {
                    success: true,
                    iv_ratio_entry: None,
                })
                .unwrap_err()
                .reason,
            "IV_RATIO_UNAVAILABLE"
        );
    }
}
