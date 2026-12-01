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
    use cs_domain::{EarningsEvent, IronButterflyTrade, RulesConfig, SpotPrice, TimingConfig};
    use finq_core::OptionType;
    use rust_decimal::Decimal;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn surface_with_expirations(entry: DateTime<Utc>, expirations: &[NaiveDate]) -> IVSurface {
        let points = expirations
            .iter()
            .flat_map(|&expiration| {
                [90, 100, 110].into_iter().flat_map(move |k| {
                    [true, false].map(move |is_call| IVPoint {
                        strike: Decimal::new(k, 0),
                        expiration,
                        iv: 0.40,
                        timestamp: entry,
                        underlying_price: Decimal::new(100, 0),
                        is_call,
                        contract_ticker: String::new(),
                    })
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
        let exit = DateTime::from_naive_utc_and_offset(
            ymd(2025, 1, 17).and_hms_opt(19, 55, 0).unwrap(),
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
        let ctx = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria);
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

    fn assert_all_four_strategies_select_short_expiry(
        ctx: &StrategyContext<'_>,
        expected_short: NaiveDate,
        expected_long: NaiveDate,
    ) {
        let selector = ATMStrategy::default();

        // 1. CalendarSpread
        let cal = CalendarSpreadStrategy::new(
            TimingStrategy::for_earnings(TimingConfig::default()),
            RuleEvaluator::new(RulesConfig::default()),
            OptionType::Call,
            None,
        );
        let spread = cal.select_trade(ctx, &selector).unwrap();
        assert_eq!(spread.short_leg.expiration, expected_short);
        assert_eq!(spread.long_leg.expiration, expected_long);

        // 2. CalendarStraddle
        let cal_straddle = CalendarStraddleStrategy::new(
            TimingStrategy::for_earnings(TimingConfig::default()),
            RuleEvaluator::new(RulesConfig::default()),
        );
        let cs = cal_straddle.select_trade(ctx, &selector).unwrap();
        assert_eq!(cs.short_call.expiration, expected_short);
        assert_eq!(cs.long_call.expiration, expected_long);

        // 3. Straddle (Long, Short, PostEarnings) with low min_straddle_dte=3
        let long_straddle = LongStraddleStrategy::new(
            TimingStrategy::for_straddle(TimingConfig::default(), 7, 2),
            RuleEvaluator::new(RulesConfig::default()),
            3,
        );
        assert_eq!(
            long_straddle
                .select_trade(ctx, &selector)
                .unwrap()
                .expiration(),
            expected_short
        );
        let short_straddle = ShortStraddleStrategy::new(
            TimingStrategy::for_straddle(TimingConfig::default(), 7, 2),
            RuleEvaluator::new(RulesConfig::default()),
            3,
        );
        assert_eq!(
            short_straddle
                .select_trade(ctx, &selector)
                .unwrap()
                .expiration(),
            expected_short
        );
        let post_straddle = PostEarningsStraddleStrategy::new(
            TimingStrategy::for_post_earnings(TimingConfig::default(), 5),
            RuleEvaluator::new(RulesConfig::default()),
            3,
        );
        assert_eq!(
            post_straddle
                .select_trade(ctx, &selector)
                .unwrap()
                .expiration(),
            expected_short
        );

        // 4. IronButterfly (Short & Long)
        let short_ib = ShortIronButterflyStrategy::new(
            TimingStrategy::for_earnings(TimingConfig::default()),
            RuleEvaluator::new(RulesConfig::default()),
            Decimal::new(10, 0),
        );
        assert_eq!(
            short_ib.select_trade(ctx, &selector).unwrap().expiration(),
            expected_short
        );
        let long_ib = LongIronButterflyStrategy::new(
            TimingStrategy::for_earnings(TimingConfig::default()),
            RuleEvaluator::new(RulesConfig::default()),
            Decimal::new(10, 0),
        );
        assert_eq!(
            long_ib.select_trade(ctx, &selector).unwrap().expiration(),
            expected_short
        );
    }

    #[test]
    fn min_exit_dte_zero_skips_before_exit_and_permits_exit_date() {
        // Enter Mon Jul 7, exit Mon Jul 14 at 19:55 UTC (15:55 EDT, 5 min before close).
        // Fri Jul 11 expires 3 days BEFORE exit; Mon Jul 14 expires ON exit date (0-DTE, still alive at 15:55 EDT).
        let entry = ymd(2025, 7, 7).and_hms_opt(19, 45, 0).unwrap().and_utc();
        let exit = ymd(2025, 7, 14).and_hms_opt(19, 55, 0).unwrap().and_utc();
        let event = EarningsEvent::new(
            "ASML".into(),
            ymd(2025, 7, 16),
            cs_domain::EarningsTime::BeforeMarketOpen,
        );
        let spot = SpotPrice::new(Decimal::new(100, 0), entry);

        // With Jul 11 (< exit) and Jul 18 (> exit): skips Jul 11, picks Jul 18
        let surface_no_same_day = surface_with_expirations(
            entry,
            &[ymd(2025, 7, 11), ymd(2025, 7, 18), ymd(2025, 8, 15)],
        );
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        let ctx = StrategyContext::new(&event, entry, exit, &spot, &surface_no_same_day, &criteria);
        assert_all_four_strategies_select_short_expiry(&ctx, ymd(2025, 7, 18), ymd(2025, 8, 15));

        // With Jul 11 (< exit) and Jul 14 (== exit): min_exit_dte=0 permits Jul 14
        let surface_with_same_day = surface_with_expirations(
            entry,
            &[
                ymd(2025, 7, 11),
                ymd(2025, 7, 14),
                ymd(2025, 7, 18),
                ymd(2025, 8, 15),
            ],
        );
        let ctx_same_day = StrategyContext::new(
            &event,
            entry,
            exit,
            &spot,
            &surface_with_same_day,
            &criteria,
        );
        assert_all_four_strategies_select_short_expiry(
            &ctx_same_day,
            ymd(2025, 7, 14),
            ymd(2025, 8, 15),
        );
    }

    #[test]
    fn min_exit_dte_positive_skips_zero_dte_and_enforces_remaining_maturity() {
        // Enter Mon Jul 7, exit Mon Jul 14 at 19:55 UTC (15:55 EDT).
        // Expiries: Jul 11 (-3 DTE at exit), Jul 14 (0-DTE), Jul 15 (1-DTE), Jul 16 (2-DTE), Aug 15 (long).
        let entry = ymd(2025, 7, 7).and_hms_opt(19, 45, 0).unwrap().and_utc();
        let exit = ymd(2025, 7, 14).and_hms_opt(19, 55, 0).unwrap().and_utc();
        let event = EarningsEvent::new(
            "ASML".into(),
            ymd(2025, 7, 16),
            cs_domain::EarningsTime::BeforeMarketOpen,
        );
        let spot = SpotPrice::new(Decimal::new(100, 0), entry);
        let surface = surface_with_expirations(
            entry,
            &[
                ymd(2025, 7, 11),
                ymd(2025, 7, 14),
                ymd(2025, 7, 15),
                ymd(2025, 7, 16),
                ymd(2025, 8, 15),
            ],
        );

        // min_exit_dte = 1 -> skips Jul 11 and 0-DTE Jul 14, picks Jul 15 across all 4 strategies
        let criteria_1 = ExpirationCriteria::new(3, 45, 14, 90).with_min_exit_dte(1);
        let ctx_1 = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria_1);
        assert_all_four_strategies_select_short_expiry(&ctx_1, ymd(2025, 7, 15), ymd(2025, 8, 15));

        // min_exit_dte = 2 -> skips Jul 11, Jul 14, and Jul 15, picks Jul 16 across all 4 strategies
        let criteria_2 = ExpirationCriteria::new(3, 45, 14, 90).with_min_exit_dte(2);
        let ctx_2 = StrategyContext::new(&event, entry, exit, &spot, &surface, &criteria_2);
        assert_all_four_strategies_select_short_expiry(&ctx_2, ymd(2025, 7, 16), ymd(2025, 8, 15));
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
