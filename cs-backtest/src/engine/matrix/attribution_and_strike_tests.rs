//! Delta-selector rejection, unhedged attribution, degradation and 4-strike tests.

use super::fixtures_tests::*;
use super::*;
use crate::config::BacktestDependencies;
use async_trait::async_trait;
use chrono::NaiveDate;
use chrono::{DateTime, Duration, Utc};
use cs_analytics::PricingModel;
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::OptionDataPorts;
use cs_domain::PerShare;
use cs_domain::{
    AttributionConfig, ConditionPricingConfig, EarningsEvent, EarningsTime, EquityBar,
    EquityDataRepository, FillPolicy, FilterCriteria, HedgeCapitalBasis, MarginConfig, MarginMode,
    OptionBar, OptionBarRepository, OptionChainRepository, RepositoryError, RulesConfig, SpotPrice,
    Strike, TimingConfig, TradingPeriodSpec, TradingRange, WingWidthSpec,
    DEFAULT_HEDGE_MARGIN_RATE,
};
use cs_position::{settlement::MinEntryCost, ExecutionConfig};
use cs_strategy::{selection::ATMStrategy, RuleEvaluator};
use rust_decimal::Decimal;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn vehicle_matrix_rejects_delta_selector_for_non_calendar_vehicles() {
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
    let entry_fetches = Arc::new(AtomicUsize::new(0));
    let market = SyntheticMarket {
        spot: Decimal::from(100),
        exit_spot: Decimal::from(100),
        front_exp: ymd(2025, 2, 25),
        back_exp: ymd(2025, 3, 25),
        front_vol: 0.40,
        back_vol: 0.30,
        extra_expiry: None,
        entry_time: tradable.entry_datetime(),
        entry_chain_fetches: Arc::clone(&entry_fetches),
        entry_within_fetches: Arc::new(AtomicUsize::new(0)),
        entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
    };
    let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
    let cal_call = VehicleSpec::parse("calendar-call", wing, None).unwrap();
    let cal_call_short = VehicleSpec::parse("calendar-call-short", wing, None).unwrap();
    let straddle = VehicleSpec::parse("straddle-long", wing, None).unwrap();
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let make_delta_uc = |m: SyntheticMarket| {
        let deps = BacktestDependencies {
            strategy: ComposedStrategy::new(
                SignalSpec::new("delta", RuleEvaluator::new(RulesConfig::default())),
                cal_call.clone(),
            ),
            selector: Arc::new(cs_strategy::selection::DeltaStrategy::fixed(
                0.35,
                cs_domain::TradeSelectionCriteria::default(),
            )),
            exec_config: ExecutionConfig::new(Some(2.0))
                .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
                .with_margin_config(MarginConfig {
                    mode: MarginMode::Off,
                    ..MarginConfig::default()
                }),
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
        BacktestUseCase::new(
            Box::new(SingleEventEarnings(vec![event.clone()])),
            OptionDataPorts::from_combined(Arc::new(m.clone())),
            Arc::new(m),
            deps,
        )
    };
    let signal = SignalSpec::new("delta", RuleEvaluator::new(RulesConfig::default()));
    let err = tokio_test::block_on(
        make_delta_uc(market.clone())
            .execute_vehicle_matrix(&signal, &[straddle, cal_call.clone()]),
    )
    .unwrap_err();
    assert!(
        matches!(err, BacktestError::Config(_)),
        "unexpected: {err:?}"
    );
    assert_eq!(entry_fetches.load(Ordering::SeqCst), 0);

    // Call and put calendars with positive target_delta both succeed (PRC-01).
    let cal_put = VehicleSpec::parse("calendar-put", wing, None).expect("valid test vehicle spec");
    let cal_put_short =
        VehicleSpec::parse("calendar-put-short", wing, None).expect("valid test vehicle spec");
    let ok = tokio_test::block_on(
        make_delta_uc(market)
            .execute_vehicle_matrix(&signal, &[cal_call, cal_call_short, cal_put, cal_put_short]),
    )
    .expect("calendar-only delta matrix should succeed");
    assert_eq!(ok.results.len(), 4, "drops: {:?}", ok.dropped_events);
}

#[test]
fn entry_iv_attribution_runs_for_unhedged_matrix_vehicle() {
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
    let market = SyntheticMarket {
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
    };
    let exec_config = ExecutionConfig::new(Some(2.0))
        .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
        .with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        })
        .with_attribution(AttributionConfig {
            enabled: true,
            vol_source: cs_domain::VolatilitySource::EntryIV,
            ..AttributionConfig::default()
        });
    let use_case = make_use_case(market, event, exec_config);
    let signal = SignalSpec::new("entry_iv_attr", RuleEvaluator::new(RulesConfig::default()));
    let vehicle = VehicleSpec::parse(
        "straddle-long",
        WingWidthSpec::pct_of_spot(0.05).unwrap(),
        None,
    )
    .unwrap();
    let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &[vehicle]))
        .expect("matrix run succeeds");
    assert_eq!(
        matrix.results.len(),
        1,
        "drops: {:?}",
        matrix.dropped_events
    );
    let attr = matrix.results[0]
        .position_attribution
        .as_ref()
        .expect("EntryIV attribution should populate for unhedged matrix vehicle");
    assert!(!attr.daily.is_empty());
    assert_eq!(attr.daily[0].vega_pnl, 0.0);
}

#[test]
fn app13_unhedged_matrix_attribution_degradation_is_recorded() {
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
    let market = SyntheticMarket {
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
    };
    let options_repo = cs_domain::testing::FaultInjectingOptionsRepo::new(market.clone())
        .fail_at_time(move |_, t| {
            (t != entry_time).then(|| RepositoryError::Storage("corrupt attr options".into()))
        });
    let exec_config = ExecutionConfig::new(Some(2.0))
        .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
        .with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        })
        .with_attribution(AttributionConfig {
            enabled: true,
            vol_source: cs_domain::VolatilitySource::CurrentMarketIV,
            ..AttributionConfig::default()
        });
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let deps = BacktestDependencies {
        strategy: ComposedStrategy::new(
            SignalSpec::new("attr_deg", RuleEvaluator::new(RulesConfig::default())),
            VehicleSpec::parse(
                "straddle-long",
                WingWidthSpec::pct_of_spot(0.05).unwrap(),
                None,
            )
            .unwrap(),
        ),
        selector: Arc::new(ATMStrategy::default()),
        exec_config,
        pricing_model: PricingModel::default(),
        fill_policy: FillPolicy::FixedWindow,
        condition_pricing: ConditionPricingConfig::default(),
        max_option_bar_age_minutes: cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
        trading_range: TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28)),
        timing_spec,
        filter_criteria: FilterCriteria::default(),
        criteria,
        expiries: cs_domain::ExpirySchedule::from_legacy_criteria(&criteria),
        parallel: false,
        return_basis: ReturnBasis::Premium,
        hedge_capital_basis: HedgeCapitalBasis::default(),
        hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        earnings_source_label: "synthetic".to_string(),
    };
    let use_case = BacktestUseCase::new(
        Box::new(SingleEventEarnings(vec![event])),
        OptionDataPorts::from_combined(Arc::new(options_repo)),
        Arc::new(market),
        deps,
    );
    let signal = SignalSpec::new("attr_deg", RuleEvaluator::new(RulesConfig::default()));
    let vehicle = VehicleSpec::parse(
        "straddle-long",
        WingWidthSpec::pct_of_spot(0.05).unwrap(),
        None,
    )
    .unwrap();
    let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &[vehicle]))
        .expect("matrix run succeeds");
    assert_eq!(matrix.results.len(), 1);
    assert_eq!(
        matrix.results[0].degraded_enrichments,
        std::collections::BTreeSet::from([EnrichmentDegradation::AttributionFailed])
    );
    assert_eq!(matrix.degraded_trade_count(), 1);
    assert_eq!(
        matrix
            .degraded_enrichment_counts()
            .get(&EnrichmentDegradation::AttributionFailed)
            .copied(),
        Some(1)
    );
    let json = serde_json::to_value(&matrix.results[0]).unwrap();
    let tags: Vec<String> = json["degraded_enrichments"]
        .as_array()
        .expect("degraded_enrichments must be serialized when unhedged attribution fails")
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert!(
        tags.contains(&"attribution_failed".to_string()),
        "expected attribution_failed in {tags:?}"
    );
}

#[derive(Clone)]
struct CustomStrikeMarket {
    inner: SyntheticMarket,
    strikes: Vec<f64>,
}

#[async_trait]
impl OptionChainRepository for CustomStrikeMarket {
    async fn get_option_bars_at_time(
        &self,
        _: &str,
        time: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        Ok(self.inner.build_chain_for_strikes(time, &self.strikes))
    }
    async fn get_option_bars_at_time_within(
        &self,
        _: &str,
        time: DateTime<Utc>,
        _: Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        Ok(self.inner.build_chain_for_strikes(time, &self.strikes))
    }
    async fn get_option_bars_at_or_after_time(
        &self,
        _: &str,
        time: DateTime<Utc>,
        _: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
        Ok((
            self.inner.build_chain_for_strikes(time, &self.strikes),
            time,
        ))
    }
}

#[async_trait]
impl OptionBarRepository for CustomStrikeMarket {
    async fn get_option_bars(
        &self,
        _: &str,
        _: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        Err(RepositoryError::NotFound("unused".into()))
    }
    async fn get_option_minute_bars(
        &self,
        _: &str,
        _: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        Err(RepositoryError::NotFound("unused".into()))
    }
}

#[async_trait]
impl EquityDataRepository for CustomStrikeMarket {
    async fn get_spot_price(
        &self,
        symbol: &str,
        time: DateTime<Utc>,
    ) -> Result<SpotPrice, RepositoryError> {
        self.inner.get_spot_price(symbol, time).await
    }
    async fn get_bars(
        &self,
        symbol: &str,
        date: NaiveDate,
    ) -> Result<Vec<EquityBar>, RepositoryError> {
        self.inner.get_bars(symbol, date).await
    }
}

fn make_custom_strike_use_case(
    strikes: Vec<f64>,
    event: EarningsEvent,
    entry_time: DateTime<Utc>,
    timing_spec: TradingPeriodSpec,
) -> BacktestUseCase {
    let market = CustomStrikeMarket {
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
        strikes,
    };
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let exec_config = ExecutionConfig::new(Some(2.0))
        .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
        .with_margin_config(MarginConfig {
            mode: MarginMode::RegT,
            ..MarginConfig::default()
        });
    let deps = BacktestDependencies {
        strategy: ComposedStrategy::new(
            SignalSpec::new("four_strike", RuleEvaluator::new(RulesConfig::default())),
            VehicleSpec::parse("straddle-long", WingWidthSpec::Absolute(Decimal::ONE), None)
                .unwrap(),
        ),
        selector: Arc::new(ATMStrategy::default()),
        exec_config,
        pricing_model: PricingModel::default(),
        fill_policy: FillPolicy::FixedWindow,
        condition_pricing: ConditionPricingConfig::default(),
        max_option_bar_age_minutes: cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
        trading_range: TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28)),
        timing_spec,
        filter_criteria: FilterCriteria::default(),
        criteria,
        expiries: cs_domain::ExpirySchedule::from_legacy_criteria(&criteria),
        parallel: false,
        return_basis: ReturnBasis::CapitalRequired,
        hedge_capital_basis: HedgeCapitalBasis::default(),
        hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        earnings_source_label: "synthetic".to_string(),
    };
    BacktestUseCase::new(
        Box::new(SingleEventEarnings(vec![event])),
        OptionDataPorts::from_combined(Arc::new(market.clone())),
        Arc::new(market),
        deps,
    )
}

#[test]
fn vehicle_matrix_runs_four_strike_symmetric_asymmetric_and_rejects_collapsed() {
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
    let signal = SignalSpec::new(
        "four_strike_matrix",
        RuleEvaluator::new(RulesConfig::default()),
    );
    let abs5 = WingWidthSpec::absolute(Decimal::from(5)).unwrap();
    let abs10 = WingWidthSpec::absolute(Decimal::from(10)).unwrap();
    let ids = [
        "condor-call-long",
        "condor-call-short",
        "condor-put-long",
        "condor-put-short",
        "iron-condor-short",
        "iron-condor-long",
    ];

    // 1. Symmetric wings: 90/95/105/110
    let sym_vehicles: Vec<VehicleSpec> = ids
        .into_iter()
        .map(|id| VehicleSpec::parse(id, abs5, Some(abs5)).unwrap())
        .collect();
    let sym_uc = make_custom_strike_use_case(
        vec![85.0, 90.0, 95.0, 100.0, 105.0, 110.0, 115.0],
        event.clone(),
        entry_time,
        timing_spec.clone(),
    );
    let sym_mx = tokio_test::block_on(sym_uc.execute_vehicle_matrix(&signal, &sym_vehicles))
        .expect("symmetric 4-strike matrix succeeds");
    assert_eq!(
        sym_mx.results.len(),
        6,
        "unexpected drops: {:?}",
        sym_mx.dropped_events
    );
    for res in &sym_mx.results {
        assert_eq!(res.n_legs, 4, "{}", res.vehicle_id);
        assert_eq!(res.center_strike, None, "{}", res.vehicle_id);
        assert_eq!(
            res.lower_strike,
            Some(Strike::new(Decimal::from(90)).unwrap())
        );
        assert_eq!(
            res.upper_strike,
            Some(Strike::new(Decimal::from(110)).unwrap())
        );
        assert_eq!(
            res.wing_width_abs,
            Some(Decimal::from(5)).map(PerShare::new)
        );
        assert!(!res.is_asymmetric_wings);
        assert!(!res.has_static_arb_violation, "{}", res.vehicle_id);
        assert!(res.theoretical_max_loss.is_some(), "{}", res.vehicle_id);
        let cap = res.capital_required_val.expect("capital required");
        let entry_bpr = res
            .bpr_timeline
            .as_ref()
            .expect("bpr timeline")
            .snapshots
            .first()
            .expect("entry snapshot")
            .option_initial;
        assert_eq!(
            entry_bpr,
            cap.value(),
            "Reg-T BPR parity for {}",
            res.vehicle_id
        );
    }

    // 2. Asymmetric wings: [80, 95, 100, 105, 110] with body=5, wing=10 => 80/95/105/110
    let asym_vehicles: Vec<VehicleSpec> = ids
        .into_iter()
        .map(|id| VehicleSpec::parse(id, abs10, Some(abs5)).unwrap())
        .collect();
    let asym_uc = make_custom_strike_use_case(
        vec![80.0, 95.0, 100.0, 105.0, 110.0],
        event.clone(),
        entry_time,
        timing_spec.clone(),
    );
    let asym_mx = tokio_test::block_on(asym_uc.execute_vehicle_matrix(&signal, &asym_vehicles))
        .expect("asymmetric 4-strike matrix succeeds");
    assert_eq!(
        asym_mx.results.len(),
        6,
        "unexpected asymmetric drops: {:?}",
        asym_mx.dropped_events
    );
    for res in &asym_mx.results {
        assert_eq!(
            res.wing_width_abs,
            Some(Decimal::from(15)).map(PerShare::new)
        );
        assert!(res.is_asymmetric_wings);
        let cap = res.capital_required_val.expect("capital required");
        let entry_bpr = res
            .bpr_timeline
            .as_ref()
            .expect("bpr timeline")
            .snapshots
            .first()
            .expect("entry snapshot")
            .option_initial;
        assert_eq!(
            entry_bpr,
            cap.value(),
            "Asymmetric Reg-T BPR parity for {}",
            res.vehicle_id
        );
    }

    // 3. Collapsed strikes: [90, 100, 110] with body=5, wing=5 => all 6 dropped
    let collapsed_uc =
        make_custom_strike_use_case(vec![90.0, 100.0, 110.0], event, entry_time, timing_spec);
    let collapsed_mx =
        tokio_test::block_on(collapsed_uc.execute_vehicle_matrix(&signal, &sym_vehicles))
            .expect("collapsed matrix returns drops rather than panic");
    assert!(collapsed_mx.results.is_empty());
    assert_eq!(collapsed_mx.dropped_events.len(), 6);
    for (vid, err) in &collapsed_mx.dropped_events {
        assert_eq!(err.reason, "SELECTION_FAILED", "{vid}");
        assert!(
            err.details
                .as_deref()
                .is_some_and(|d| d.contains("Invalid strike order") || d.contains("collapsed")),
            "{vid} unexpected details: {:?}",
            err.details
        );
    }
}
