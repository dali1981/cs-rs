//! Entry-metrics rejection, daily-marks conservation and custom expiry-slot tests.

use super::fixtures_tests::*;
use super::*;
use crate::config::BacktestDependencies;
use async_trait::async_trait;
use chrono::NaiveDate;
use chrono::{DateTime, Duration, Utc};
use cs_analytics::PricingModel;
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::OptionDataPorts;
use cs_domain::{
    ConditionPricingConfig, EarningsEvent, EarningsTime, EquityBar, EquityDataRepository,
    FillPolicy, FilterCriteria, HedgeCapitalBasis, MarginConfig, MarginMode, OptionBar,
    OptionBarRepository, OptionChainRepository, RepositoryError, RulesConfig, SpotPrice,
    TimingConfig, TradingRange, WingWidthSpec, DEFAULT_HEDGE_MARGIN_RATE,
};
use cs_position::{settlement::MinEntryCost, ExecutionConfig};
use cs_strategy::{selection::ATMStrategy, RuleEvaluator};
use rust_decimal::Decimal;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn entry_metrics_rejects_before_exit_simulation_and_matches_result_iv_ratio() {
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 2, 11),
        EarningsTime::AfterMarketClose,
    );
    let timing = TimingConfig::default();
    let timing_spec = test_timing_spec(timing);
    let tradable = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
        .discover_tradable_events(&[event.clone()], &timing_spec)
        .pop()
        .unwrap();
    let entry_time = tradable.entry_datetime();
    let exit_time = tradable.exit_datetime();

    struct ExitCountingMarket {
        inner: SyntheticMarket,
        exit_time: DateTime<Utc>,
        exit_fetches: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl OptionChainRepository for ExitCountingMarket {
        async fn get_option_bars_at_time(
            &self,
            s: &str,
            time: DateTime<Utc>,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            if time == self.exit_time {
                self.exit_fetches.fetch_add(1, Ordering::SeqCst);
            }
            self.inner.get_option_bars_at_time(s, time).await
        }
        async fn get_option_bars_at_time_within(
            &self,
            s: &str,
            time: DateTime<Utc>,
            w: Duration,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            if time == self.exit_time {
                self.exit_fetches.fetch_add(1, Ordering::SeqCst);
            }
            self.inner.get_option_bars_at_time_within(s, time, w).await
        }
        async fn get_option_bars_at_or_after_time(
            &self,
            s: &str,
            time: DateTime<Utc>,
            m: u32,
        ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
            if time == self.exit_time {
                self.exit_fetches.fetch_add(1, Ordering::SeqCst);
            }
            self.inner
                .get_option_bars_at_or_after_time(s, time, m)
                .await
        }
    }

    #[async_trait]
    impl OptionBarRepository for ExitCountingMarket {
        async fn get_option_bars(
            &self,
            s: &str,
            d: NaiveDate,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            self.inner.get_option_bars(s, d).await
        }
        async fn get_option_minute_bars(
            &self,
            s: &str,
            d: NaiveDate,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            self.inner.get_option_minute_bars(s, d).await
        }
    }

    #[async_trait]
    impl EquityDataRepository for ExitCountingMarket {
        async fn get_spot_price(
            &self,
            s: &str,
            time: DateTime<Utc>,
        ) -> Result<SpotPrice, RepositoryError> {
            if time == self.exit_time {
                self.exit_fetches.fetch_add(1, Ordering::SeqCst);
            }
            self.inner.get_spot_price(s, time).await
        }
        async fn get_bars(&self, s: &str, d: NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> {
            self.inner.get_bars(s, d).await
        }
    }

    let make_counted_uc = |exit_fetches: Arc<AtomicUsize>, min_ratio: f64| {
        let market = ExitCountingMarket {
            inner: SyntheticMarket {
                spot: Decimal::from(100),
                exit_spot: Decimal::from(100),
                front_exp: ymd(2025, 2, 25),
                back_exp: ymd(2025, 3, 25),
                front_vol: 0.40,
                back_vol: 0.30,
                extra_expiry: None,
                entry_time,
                entry_chain_fetches: Arc::new(AtomicUsize::new(0)),
                entry_within_fetches: Arc::new(AtomicUsize::new(0)),
                entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
            },
            exit_time,
            exit_fetches,
        };
        let exec_config = ExecutionConfig::new(Some(2.0))
            .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
            .with_margin_config(MarginConfig {
                mode: MarginMode::Off,
                ..MarginConfig::default()
            });
        let cal_spec =
            VehicleSpec::parse("calendar-call", WingWidthSpec::Absolute(Decimal::ONE), None)
                .unwrap();
        let strategy = ComposedStrategy::new(
            SignalSpec::new("cal_iv_filter", RuleEvaluator::new(RulesConfig::default())),
            cal_spec.clone(),
        )
        .with_min_iv_ratio(Some(min_ratio));
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        let deps = BacktestDependencies {
            strategy: strategy.clone(),
            selector: Arc::new(ATMStrategy::default()),
            exec_config,
            pricing_model: PricingModel::default(),
            fill_policy: FillPolicy::FixedWindow,
            condition_pricing: ConditionPricingConfig::default(),
            max_option_bar_age_minutes: cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
            trading_range: TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28)),
            timing_spec: timing_spec.clone(),
            filter_criteria: FilterCriteria::default(),
            criteria,
            expiries: cs_domain::ExpirySchedule::from_legacy_criteria(&criteria),
            parallel: false,
            return_basis: ReturnBasis::Premium,
            hedge_capital_basis: HedgeCapitalBasis::default(),
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
            earnings_source_label: "synthetic".to_string(),
        };
        let market = Arc::new(market);
        struct SharedMarket(Arc<ExitCountingMarket>);
        #[async_trait]
        impl OptionChainRepository for SharedMarket {
            async fn get_option_bars_at_time(
                &self,
                s: &str,
                t: DateTime<Utc>,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                self.0.get_option_bars_at_time(s, t).await
            }
            async fn get_option_bars_at_time_within(
                &self,
                s: &str,
                t: DateTime<Utc>,
                w: Duration,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                self.0.get_option_bars_at_time_within(s, t, w).await
            }
            async fn get_option_bars_at_or_after_time(
                &self,
                s: &str,
                t: DateTime<Utc>,
                m: u32,
            ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
                self.0.get_option_bars_at_or_after_time(s, t, m).await
            }
        }

        #[async_trait]
        impl OptionBarRepository for SharedMarket {
            async fn get_option_bars(
                &self,
                s: &str,
                d: NaiveDate,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                self.0.get_option_bars(s, d).await
            }
            async fn get_option_minute_bars(
                &self,
                s: &str,
                d: NaiveDate,
            ) -> Result<Vec<OptionBar>, RepositoryError> {
                self.0.get_option_minute_bars(s, d).await
            }
        }
        #[async_trait]
        impl EquityDataRepository for SharedMarket {
            async fn get_spot_price(
                &self,
                s: &str,
                t: DateTime<Utc>,
            ) -> Result<SpotPrice, RepositoryError> {
                self.0.get_spot_price(s, t).await
            }
            async fn get_bars(
                &self,
                s: &str,
                d: NaiveDate,
            ) -> Result<Vec<EquityBar>, RepositoryError> {
                self.0.get_bars(s, d).await
            }
        }
        let uc = BacktestUseCase::new(
            Box::new(SingleEventEarnings(vec![event.clone()])),
            OptionDataPorts::from_combined(Arc::new(SharedMarket(Arc::clone(&market)))),
            Arc::new(SharedMarket(market)),
            deps,
        );
        (uc, strategy, cal_spec)
    };

    let reject_exit_fetches = Arc::new(AtomicUsize::new(0));
    let (uc_rej, strat_rej, cal_spec) = make_counted_uc(Arc::clone(&reject_exit_fetches), 2.0);
    let rejected = tokio_test::block_on(uc_rej.execute_structured_vehicles(
        strat_rej.signal(),
        &[cal_spec.clone()],
        Some(&strat_rej),
    ))
    .expect("run succeeds");
    assert!(rejected.results.is_empty());
    assert_eq!(rejected.dropped_events.len(), 1);
    assert_eq!(rejected.dropped_events[0].1.reason, "IV_RATIO_BELOW_MIN");
    assert_eq!(rejected.dropped_events[0].1.phase, "filter");
    assert_eq!(
        reject_exit_fetches.load(Ordering::SeqCst),
        0,
        "entry IV ratio rejection must skip exit simulation fetches"
    );

    let pass_exit_fetches = Arc::new(AtomicUsize::new(0));
    let (uc_pass, strat_pass, cal_spec) = make_counted_uc(Arc::clone(&pass_exit_fetches), 1.1);
    let passed = tokio_test::block_on(uc_pass.execute_structured_vehicles(
        strat_pass.signal(),
        &[cal_spec],
        Some(&strat_pass),
    ))
    .expect("run succeeds");
    assert_eq!(passed.results.len(), 1);
    assert!(passed.results[0].entry_iv_ratio().unwrap() >= 1.1);
    assert!(pass_exit_fetches.load(Ordering::SeqCst) > 0);
}

#[test]
fn vehicle_matrix_capture_daily_marks_conserves_pnl() {
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 2, 11),
        EarningsTime::AfterMarketClose,
    );
    let timing = TimingConfig::default();
    let timing_spec = test_timing_spec(timing);
    let tradable = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
        .discover_tradable_events(&[event.clone()], &timing_spec)
        .pop()
        .unwrap();
    let market = SyntheticMarket {
        spot: Decimal::from(100),
        exit_spot: Decimal::from(106),
        front_exp: ymd(2025, 2, 25),
        back_exp: ymd(2025, 3, 25),
        front_vol: 0.45,
        back_vol: 0.30,
        extra_expiry: None,
        entry_time: tradable.entry_datetime(),
        entry_chain_fetches: Arc::new(AtomicUsize::new(0)),
        entry_within_fetches: Arc::new(AtomicUsize::new(0)),
        entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
    };
    let exec_config = ExecutionConfig::new(Some(2.0))
        .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
        .with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        })
        .with_capture_daily_marks(true);
    let use_case = make_use_case(market, event, exec_config);

    let signal = SignalSpec::new(
        "pre_earnings_mtm",
        RuleEvaluator::new(RulesConfig::default()),
    );
    let vehicles =
        vec![
            VehicleSpec::parse("straddle-long", WingWidthSpec::Absolute(Decimal::ONE), None)
                .unwrap(),
        ];

    let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
        .expect("matrix run succeeds");
    assert_eq!(matrix.results.len(), 1);
    let res = &matrix.results[0];
    let marks = res
        .daily_marks
        .as_ref()
        .expect("daily_marks must be captured");
    assert!(marks.len() >= 2);
    let expected_total = res.total_pnl_with_hedge.unwrap_or(res.pnl).value();
    let sum_mtm: Decimal = marks.iter().map(|m| m.daily_mtm_pnl).sum();
    let sum_opt: Decimal = marks
        .iter()
        .map(|m| {
            m.option_daily_mtm_pnl
                .expect("option_daily_mtm_pnl present")
        })
        .sum();
    assert!(
        (sum_mtm - expected_total).abs() < Decimal::new(1, 5),
        "daily_mtm_pnl sum ({sum_mtm}) != total pnl ({expected_total})"
    );
    assert!(
        (sum_opt - res.pnl.value()).abs() < Decimal::new(1, 5),
        "option_daily_mtm_pnl sum ({sum_opt}) != option pnl ({})",
        res.pnl
    );
}

#[test]
fn vehicle_matrix_resolves_custom_expiry_slots_uniformly_and_isolates_missing_far_slot() {
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 2, 11),
        EarningsTime::AfterMarketClose,
    );
    let timing = TimingConfig::default();
    let timing_spec = test_timing_spec(timing);
    let tradable = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
        .discover_tradable_events(&[event.clone()], &timing_spec)
        .pop()
        .unwrap();
    let entry_time = tradable.entry_datetime();
    assert_eq!(entry_time.date_naive(), ymd(2025, 2, 10));

    let exp_4d = ymd(2025, 2, 14);
    let exp_11d = ymd(2025, 2, 21);
    let exp_32d = ymd(2025, 3, 14);
    let mut slots = std::collections::BTreeMap::new();
    slots.insert("main".to_string(), cs_domain::ExpiryRule::new(7, 45, 1));
    slots.insert(
        "far".to_string(),
        cs_domain::ExpiryRule::new(14, 90, 1).with_after("main"),
    );
    let schedule = cs_domain::ExpirySchedule::new(slots);
    let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
    let vehicle_ids = [
        "straddle-short",
        "iron-butterfly-short",
        "strangle-short",
        "vertical-call-long",
        "butterfly-call-long",
        "calendar-call",
    ];
    let vehicles: Vec<VehicleSpec> = vehicle_ids
        .iter()
        .map(|id| VehicleSpec::parse_for_schedule(id, wing, None, &schedule).unwrap())
        .collect();

    let make_uc = |extra_expiry| {
        let market = SyntheticMarket {
            spot: Decimal::from(100),
            exit_spot: Decimal::from(100),
            front_exp: exp_4d,
            back_exp: exp_11d,
            front_vol: 0.45,
            back_vol: 0.40,
            extra_expiry,
            entry_time,
            entry_chain_fetches: Arc::new(AtomicUsize::new(0)),
            entry_within_fetches: Arc::new(AtomicUsize::new(0)),
            entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
        };
        let exec_config = ExecutionConfig::new(Some(2.0))
            .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
            .with_margin_config(MarginConfig {
                mode: MarginMode::Off,
                ..MarginConfig::default()
            });
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        let deps = BacktestDependencies {
            strategy: ComposedStrategy::new(
                SignalSpec::new("cmp", RuleEvaluator::new(RulesConfig::default())),
                vehicles[0].clone(),
            ),
            selector: Arc::new(ATMStrategy::default()),
            exec_config,
            pricing_model: PricingModel::default(),
            fill_policy: FillPolicy::FixedWindow,
            condition_pricing: ConditionPricingConfig::default(),
            max_option_bar_age_minutes: cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
            trading_range: TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28)),
            timing_spec: timing_spec.clone(),
            filter_criteria: FilterCriteria::default(),
            criteria,
            expiries: schedule.clone(),
            parallel: false,
            return_basis: ReturnBasis::Premium,
            hedge_capital_basis: HedgeCapitalBasis::default(),
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
            earnings_source_label: "synthetic".to_string(),
        };
        BacktestUseCase::new(
            Box::new(SingleEventEarnings(vec![event.clone()])),
            OptionDataPorts::from_combined(Arc::new(market.clone())),
            Arc::new(market),
            deps,
        )
    };

    let signal = SignalSpec::new("cmp", RuleEvaluator::new(RulesConfig::default()));
    let matrix = tokio_test::block_on(
        make_uc(Some((exp_32d, 0.30))).execute_vehicle_matrix(&signal, &vehicles),
    )
    .expect("matrix succeeds");
    assert_eq!(
        matrix.results.len(),
        6,
        "drops: {:?}",
        matrix.dropped_events
    );
    for res in &matrix.results {
        assert_eq!(res.front_expiry, Some(exp_11d), "{}", res.vehicle_id);
    }

    // Without the far expiry, single-expiry vehicles still execute while calendar drops.
    let missing_far =
        tokio_test::block_on(make_uc(None).execute_vehicle_matrix(&signal, &vehicles))
            .expect("matrix succeeds");
    assert_eq!(missing_far.results.len(), 5);
    assert_eq!(missing_far.dropped_events.len(), 1);
    assert_eq!(missing_far.dropped_events[0].0, "calendar-call");
}
