//! Integration tests for SPEC-trustworthy-results R6 across `BacktestUseCase::execute`,
//! `BacktestUseCase::execute_vehicle_matrix`, `TradeSimulator::prepare`, and
//! `execute_priced_trade`.
//!
//! Uses only `cs_domain::testing` doubles (`StubOptionsRepo`, `StubEquityRepo`,
//! `FaultInjectingOptionsRepo`, `FaultInjectingEquityRepo`) so runner and matrix
//! share one fixture without custom repository boilerplate.

use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use cs_analytics::{bs_price, PricingModel};
use cs_backtest::{
    execute_priced_trade, BacktestDependencies, BacktestError, BacktestUseCase, PrepareError,
    TradeExecutionOutcome, TradeSimulator,
};
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::testing::{
    FaultInjectingEquityRepo, FaultInjectingOptionsRepo, StubEquityRepo, StubOptionsRepo,
};
use cs_domain::{
    CallPut, ConditionPricingConfig, DeltaComputation, DensityFill, EarningsEvent,
    EarningsRepository, EarningsTime, EquityDataRepository, ExpirySchedule, FillPolicy,
    FilterCriteria, HedgeCapitalBasis, HedgeConfig, HedgeStrategy, MarginConfig, MarginMode,
    MarketTime, MissingQuotePolicy, OptionBar, OptionChainRepository, OptionDataPorts,
    OptionsDataRepository, ReadFailure, RepositoryError, ReturnBasis, RulesConfig, TimingConfig,
    TradingPeriodSpec, TradingRange, WingWidthSpec, DEFAULT_HEDGE_MARGIN_RATE,
    DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
};
use cs_position::{settlement::MinEntryCost, ExecutionConfig};
use cs_pricing::CompositePricer;
use cs_strategy::selection::ATMStrategy;
use cs_strategy::{
    ComposedStrategy, RuleEvaluator, SignalSpec, StrategyContext, VehicleBuilder, VehicleSpec,
};
use rust_decimal::Decimal;

struct EventsRepo(Vec<EarningsEvent>);

#[async_trait]
impl EarningsRepository for EventsRepo {
    async fn load_earnings(
        &self,
        _: NaiveDate,
        _: NaiveDate,
        _: Option<&[String]>,
    ) -> Result<Vec<EarningsEvent>, RepositoryError> {
        Ok(self.0.clone())
    }
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn timing_spec() -> TradingPeriodSpec {
    let timing = TimingConfig::default();
    TradingPeriodSpec::CrossEarnings {
        entry_days_before: 1,
        exit_days_after: 1,
        entry_time: timing.entry_time(),
        exit_time: timing.exit_time(),
    }
}

fn test_event(symbol: &str) -> (EarningsEvent, DateTime<Utc>, DateTime<Utc>) {
    let event = EarningsEvent::new(
        symbol.into(),
        ymd(2025, 2, 11),
        EarningsTime::AfterMarketClose,
    );
    let tradable = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
        .discover_tradable_events(&[event.clone()], &timing_spec())
        .pop()
        .unwrap();
    (event, tradable.entry_datetime(), tradable.exit_datetime())
}

fn synthetic_chain(at_time: DateTime<Utc>, bar_ts: DateTime<Utc>) -> Vec<OptionBar> {
    let close = MarketTime::new(16, 0);
    let mut bars = Vec::new();
    for (exp, vol) in [(ymd(2025, 2, 25), 0.40), (ymd(2025, 3, 25), 0.30)] {
        let ttm = cs_pricing::iv_surface_builder::calculate_ttm(at_time, exp, &close).max(1e-4);
        for strike in [95.0, 100.0, 105.0] {
            for (is_call, option_type) in [(true, CallPut::Call), (false, CallPut::Put)] {
                bars.push(OptionBar {
                    strike,
                    expiration: exp,
                    option_type,
                    close: bs_price(100.0, strike, ttm, vol, is_call, 0.05),
                    timestamp: Some(bar_ts),
                });
            }
        }
    }
    bars
}

fn healthy_options() -> StubOptionsRepo {
    StubOptionsRepo::new()
        .with_at_time(|_, t| Ok(synthetic_chain(t, t - Duration::minutes(1))))
        .with_at_time_within(|_, t, _| Ok(synthetic_chain(t, t - Duration::minutes(1))))
        .with_at_or_after(|_, t, _| Ok((synthetic_chain(t, t - Duration::minutes(1)), t)))
}

fn healthy_equity() -> StubEquityRepo {
    StubEquityRepo::constant_spot(Decimal::from(100))
}

fn base_exec() -> ExecutionConfig {
    ExecutionConfig::new(None)
        .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
        .with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        })
}

fn test_signal() -> SignalSpec {
    SignalSpec::new("r6_signal", RuleEvaluator::new(RulesConfig::default()))
}

fn test_strategy() -> ComposedStrategy {
    let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
    ComposedStrategy::new(
        test_signal(),
        VehicleSpec::parse("calendar-call", wing, None).unwrap(),
    )
}

fn test_vehicles() -> Vec<VehicleSpec> {
    let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
    vec![
        VehicleSpec::parse("straddle-long", wing, None).unwrap(),
        VehicleSpec::parse("calendar-call", wing, None).unwrap(),
    ]
}

fn make_use_case(
    events: Vec<EarningsEvent>,
    options: Arc<dyn OptionsDataRepository>,
    equity: Arc<dyn EquityDataRepository>,
    exec_config: ExecutionConfig,
    fill_policy: FillPolicy,
    condition_pricing: ConditionPricingConfig,
    parallel: bool,
) -> BacktestUseCase {
    make_use_case_with_ports(
        events,
        OptionDataPorts::from_combined(options),
        equity,
        exec_config,
        fill_policy,
        condition_pricing,
        parallel,
    )
}

fn make_use_case_with_ports(
    events: Vec<EarningsEvent>,
    options: OptionDataPorts,
    equity: Arc<dyn EquityDataRepository>,
    exec_config: ExecutionConfig,
    fill_policy: FillPolicy,
    condition_pricing: ConditionPricingConfig,
    parallel: bool,
) -> BacktestUseCase {
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let deps = BacktestDependencies {
        strategy: test_strategy(),
        selector: Arc::new(ATMStrategy::default()),
        exec_config,
        pricing_model: PricingModel::default(),
        fill_policy,
        condition_pricing,
        max_option_bar_age_minutes: DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
        trading_range: TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28)),
        timing_spec: timing_spec(),
        filter_criteria: FilterCriteria::default(),
        criteria,
        expiries: ExpirySchedule::from_legacy_criteria(&criteria),
        parallel,
        return_basis: ReturnBasis::Premium,
        hedge_capital_basis: HedgeCapitalBasis::default(),
        hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        earnings_source_label: "fault".to_string(),
    };
    BacktestUseCase::new(Box::new(EventsRepo(events)), options, equity, deps)
}

#[derive(Clone, Copy, Debug)]
enum ExpectedTime {
    Exact(DateTime<Utc>),
    Between(DateTime<Utc>, DateTime<Utc>),
    Before(DateTime<Utc>),
}

impl ExpectedTime {
    fn matches(self, t: DateTime<Utc>) -> bool {
        match self {
            Self::Exact(exp) => t == exp,
            Self::Between(lo, hi) => t > lo && t < hi,
            Self::Before(hi) => t < hi,
        }
    }
}

fn assert_data_read_storage(
    err: BacktestError,
    symbol: &str,
    expected_time: ExpectedTime,
    cause: &str,
) {
    assert!(
        matches!(
            &err,
            BacktestError::DataRead(ReadFailure {
                symbol: s,
                time: t,
                source: RepositoryError::Storage(_),
            }) if s == symbol && expected_time.matches(*t)
        ),
        "expected BacktestError::DataRead(Storage) for {symbol} at {expected_time:?}, got {err:?}"
    );
    let msg = err.to_string();
    assert!(msg.contains(symbol), "missing symbol '{symbol}' in: {msg}");
    if let ExpectedTime::Exact(time) = expected_time {
        assert!(
            msg.contains(&time.to_string()),
            "missing time '{time}' in: {msg}"
        );
    }
    assert!(msg.contains(cause), "missing cause '{cause}' in: {msg}");
}

fn assert_runner_and_matrix_abort(
    label: &str,
    event: EarningsEvent,
    options: Arc<dyn OptionsDataRepository>,
    equity: Arc<dyn EquityDataRepository>,
    exec_config: ExecutionConfig,
    fill_policy: FillPolicy,
    condition_pricing: ConditionPricingConfig,
    expected_time: ExpectedTime,
    cause: &str,
) {
    let uc = make_use_case(
        vec![event],
        options,
        equity,
        exec_config,
        fill_policy,
        condition_pricing,
        false,
    );
    let runner_err = tokio_test::block_on(uc.execute())
        .expect_err(&format!("{label}: runner must abort on Storage error"));
    assert_data_read_storage(runner_err, "TEST", expected_time, cause);

    let matrix_err =
        tokio_test::block_on(uc.execute_vehicle_matrix(&test_signal(), &test_vehicles()))
            .expect_err(&format!("{label}: matrix must abort on Storage error"));
    assert_data_read_storage(matrix_err, "TEST", expected_time, cause);
}

fn prepare_healthy_trade(
    event: &EarningsEvent,
    entry: DateTime<Utc>,
    exit: DateTime<Utc>,
) -> (
    cs_strategy::market_snapshot::PreparedData,
    cs_domain::StructuredTrade,
) {
    let options = healthy_options();
    let equity = healthy_equity();
    let exec = base_exec();
    let data = tokio_test::block_on(
        TradeSimulator::new(&options, &equity, &event.symbol, entry, exit, &exec).prepare(),
    )
    .expect("healthy prepare must succeed");
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let ctx = StrategyContext::new(event, entry, exit, &data.spot, &data.surface, &criteria);
    let trade =
        VehicleBuilder::build_trade(test_strategy().vehicle(), &ctx, &ATMStrategy::default())
            .expect("healthy trade selection must succeed");
    (data, trade)
}

#[test]
fn storage_error_on_entry_chain_aborts_runner_and_matrix() {
    let (event, entry, exit) = test_event("TEST");
    let options: Arc<dyn OptionsDataRepository> = Arc::new(
        FaultInjectingOptionsRepo::new(healthy_options()).fail_at_time(move |_, t| {
            (t == entry).then(|| RepositoryError::Storage("corrupt entry chain".into()))
        }),
    );
    let equity: Arc<dyn EquityDataRepository> = Arc::new(healthy_equity());

    assert_runner_and_matrix_abort(
        "entry chain",
        event.clone(),
        Arc::clone(&options),
        Arc::clone(&equity),
        base_exec(),
        FillPolicy::FixedWindow,
        ConditionPricingConfig::default(),
        ExpectedTime::Exact(entry),
        "corrupt entry chain",
    );

    let err = match tokio_test::block_on(
        TradeSimulator::new(
            options.as_ref(),
            equity.as_ref(),
            "TEST",
            entry,
            exit,
            &base_exec(),
        )
        .prepare(),
    ) {
        Ok(_) => panic!("TradeSimulator::prepare must abort on entry chain Storage error"),
        Err(PrepareError::Repository(rf)) => rf,
        Err(other) => panic!("expected PrepareError::Repository, got {other:?}"),
    };
    assert_eq!((err.symbol.as_str(), err.time), ("TEST", entry));
    assert!(matches!(err.source, RepositoryError::Storage(_)));
}

#[test]
fn storage_error_on_entry_pricing_aborts_runner_and_matrix() {
    let (event, entry, exit) = test_event("TEST");
    let equity: Arc<dyn EquityDataRepository> = Arc::new(healthy_equity());

    // FillPolicy::Density entry long-window read fails
    let density_opts: Arc<dyn OptionsDataRepository> = Arc::new(
        FaultInjectingOptionsRepo::new(healthy_options()).fail_at_time_within(move |_, t, _| {
            (t == entry).then(|| RepositoryError::Storage("corrupt density entry".into()))
        }),
    );
    assert_runner_and_matrix_abort(
        "density entry",
        event.clone(),
        Arc::clone(&density_opts),
        Arc::clone(&equity),
        base_exec(),
        FillPolicy::Density(DensityFill::default()),
        ConditionPricingConfig::default(),
        ExpectedTime::Exact(entry),
        "corrupt density entry",
    );

    let (data, trade) = prepare_healthy_trade(&event, entry, exit);
    let density_pricer =
        CompositePricer::default().with_fill_policy(FillPolicy::Density(DensityFill::default()));
    let err = match tokio_test::block_on(execute_priced_trade(
        trade,
        &density_pricer,
        &data,
        &RuleEvaluator::new(RulesConfig::default()),
        OptionDataPorts::from_combined(density_opts),
        Arc::clone(&equity),
        &base_exec(),
        &event,
        entry,
        exit,
    )) {
        Ok(_) => panic!("execute_priced_trade must abort on density entry Storage error"),
        Err(rf) => rf,
    };
    assert_eq!((err.symbol.as_str(), err.time), ("TEST", entry));
    assert!(matches!(err.source, RepositoryError::Storage(_)));

    // SameDaySameTypePrint fallback read fails after primary InvalidIV
    // (put-only bars stamped at entry_time keep puts on the surface while
    // preventing still-open bars from filling the ATM call via parity).
    let put_only_opts: Arc<dyn OptionsDataRepository> = Arc::new(
        FaultInjectingOptionsRepo::new(StubOptionsRepo::new().with_at_time(move |_, t| {
            Ok(synthetic_chain(t, t)
                .into_iter()
                .filter(|b| b.option_type == CallPut::Put)
                .collect())
        }))
        .fail_at_time_within(move |_, t, _| {
            (t == entry).then(|| RepositoryError::Storage("corrupt same-day entry".into()))
        }),
    );
    assert_runner_and_matrix_abort(
        "same-day entry fallback",
        event,
        put_only_opts,
        equity,
        base_exec(),
        FillPolicy::FixedWindow,
        ConditionPricingConfig {
            missing_quote_policy: MissingQuotePolicy::SameDaySameTypePrint,
            ..ConditionPricingConfig::default()
        },
        ExpectedTime::Exact(entry),
        "corrupt same-day entry",
    );
}

#[test]
fn storage_error_on_exit_pricing_aborts_runner_and_matrix() {
    let (event, entry, exit) = test_event("TEST");
    let equity: Arc<dyn EquityDataRepository> = Arc::new(healthy_equity());
    let options: Arc<dyn OptionsDataRepository> = Arc::new(healthy_options());

    // FixedWindow exit at_or_after
    let fw_opts: Arc<dyn OptionsDataRepository> = Arc::new(
        FaultInjectingOptionsRepo::new(healthy_options()).fail_at_or_after(move |_, t, _| {
            (t == exit).then(|| RepositoryError::Storage("corrupt exit chain".into()))
        }),
    );
    assert_runner_and_matrix_abort(
        "fixed-window exit",
        event.clone(),
        Arc::clone(&fw_opts),
        Arc::clone(&equity),
        base_exec(),
        FillPolicy::FixedWindow,
        ConditionPricingConfig::default(),
        ExpectedTime::Exact(exit),
        "corrupt exit chain",
    );

    let (data, trade) = prepare_healthy_trade(&event, entry, exit);
    let pricer = CompositePricer::default();
    let err = match tokio_test::block_on(execute_priced_trade(
        trade,
        &pricer,
        &data,
        &RuleEvaluator::new(RulesConfig::default()),
        OptionDataPorts::from_combined(fw_opts),
        Arc::clone(&equity),
        &base_exec(),
        &event,
        entry,
        exit,
    )) {
        Ok(_) => panic!("execute_priced_trade must abort on exit chain Storage error"),
        Err(rf) => rf,
    };
    assert_eq!((err.symbol.as_str(), err.time), ("TEST", exit));
    assert!(matches!(err.source, RepositoryError::Storage(_)));

    // Density exit within
    let d_opts: Arc<dyn OptionsDataRepository> = Arc::new(
        FaultInjectingOptionsRepo::new(healthy_options()).fail_at_time_within(move |_, t, _| {
            (t == exit).then(|| RepositoryError::Storage("corrupt density exit".into()))
        }),
    );
    assert_runner_and_matrix_abort(
        "density exit",
        event.clone(),
        d_opts,
        Arc::clone(&equity),
        base_exec(),
        FillPolicy::Density(DensityFill::default()),
        ConditionPricingConfig::default(),
        ExpectedTime::Exact(exit),
        "corrupt density exit",
    );

    // Exit spot
    let bad_exit_eq: Arc<dyn EquityDataRepository> = Arc::new(
        FaultInjectingEquityRepo::new(healthy_equity()).fail_spot(move |_, t| {
            (t == exit).then(|| RepositoryError::Storage("corrupt exit spot".into()))
        }),
    );
    assert_runner_and_matrix_abort(
        "exit spot",
        event,
        options,
        bad_exit_eq,
        base_exec(),
        FillPolicy::FixedWindow,
        ConditionPricingConfig::default(),
        ExpectedTime::Exact(exit),
        "corrupt exit spot",
    );
}

#[test]
fn storage_error_on_surface_spot_read_aborts_runner_and_matrix() {
    let (event, entry, exit) = test_event("TEST");
    let bad_bar_ts = entry - Duration::minutes(2);
    let options: Arc<dyn OptionsDataRepository> = Arc::new(
        StubOptionsRepo::new()
            .with_at_time(move |_, t| {
                let mut bars = synthetic_chain(t, t - Duration::minutes(1));
                if t == entry {
                    if let Some(bar) = bars.iter_mut().find(|b| b.strike == 105.0) {
                        bar.timestamp = Some(bad_bar_ts);
                    }
                }
                Ok(bars)
            })
            .with_at_or_after(|_, t, _| Ok((synthetic_chain(t, t - Duration::minutes(1)), t))),
    );
    let equity: Arc<dyn EquityDataRepository> = Arc::new(
        FaultInjectingEquityRepo::new(healthy_equity()).fail_spot(move |_, t| {
            (t == bad_bar_ts).then(|| RepositoryError::Storage("corrupt surface spot".into()))
        }),
    );

    assert_runner_and_matrix_abort(
        "surface spot",
        event.clone(),
        Arc::clone(&options),
        Arc::clone(&equity),
        base_exec(),
        FillPolicy::FixedWindow,
        ConditionPricingConfig::default(),
        ExpectedTime::Exact(bad_bar_ts),
        "corrupt surface spot",
    );

    let err = match tokio_test::block_on(
        TradeSimulator::new(
            options.as_ref(),
            equity.as_ref(),
            "TEST",
            entry,
            exit,
            &base_exec(),
        )
        .prepare(),
    ) {
        Ok(_) => panic!("TradeSimulator::prepare must abort on surface spot Storage error"),
        Err(PrepareError::Repository(rf)) => rf,
        Err(other) => panic!("expected PrepareError::Repository, got {other:?}"),
    };
    assert_eq!((err.symbol.as_str(), err.time), ("TEST", bad_bar_ts));
    assert!(matches!(err.source, RepositoryError::Storage(_)));
}

#[test]
fn storage_error_during_hedging_aborts_runner_and_matrix() {
    let (event, entry, exit) = test_event("TEST");
    let hedge_exec = |delta_computation| {
        base_exec().with_hedging(HedgeConfig {
            strategy: HedgeStrategy::TimeBased {
                interval: Duration::hours(1),
            },
            delta_computation,
            ..HedgeConfig::default()
        })
    };
    let ok_opts: Arc<dyn OptionsDataRepository> = Arc::new(healthy_options());
    let ok_eq: Arc<dyn EquityDataRepository> = Arc::new(healthy_equity());

    // EntryHV daily bars
    let eq_hv: Arc<dyn EquityDataRepository> = Arc::new(
        FaultInjectingEquityRepo::new(healthy_equity())
            .fail_bars(|_, _| Some(RepositoryError::Storage("corrupt hv bars".into()))),
    );
    assert_runner_and_matrix_abort(
        "EntryHV",
        event.clone(),
        Arc::clone(&ok_opts),
        eq_hv,
        hedge_exec(DeltaComputation::EntryHV { window: 20 }),
        FillPolicy::FixedWindow,
        ConditionPricingConfig::default(),
        ExpectedTime::Exact(entry),
        "corrupt hv bars",
    );

    // GammaApproximation rehedge spot
    let eq_rehedge: Arc<dyn EquityDataRepository> = Arc::new(
        FaultInjectingEquityRepo::new(healthy_equity()).fail_spot(move |_, t| {
            (t > entry && t < exit).then(|| RepositoryError::Storage("corrupt rehedge spot".into()))
        }),
    );
    assert_runner_and_matrix_abort(
        "GammaApproximation rehedge spot",
        event.clone(),
        ok_opts,
        eq_rehedge,
        hedge_exec(DeltaComputation::GammaApproximation),
        FillPolicy::FixedWindow,
        ConditionPricingConfig::default(),
        ExpectedTime::Between(entry, exit),
        "corrupt rehedge spot",
    );

    // CurrentMarketIV rehedge chain
    let opts_cmiv: Arc<dyn OptionsDataRepository> = Arc::new(
        FaultInjectingOptionsRepo::new(healthy_options()).fail_at_time(move |_, t| {
            (t > entry && t < exit).then(|| RepositoryError::Storage("corrupt hedge chain".into()))
        }),
    );
    assert_runner_and_matrix_abort(
        "CurrentMarketIV",
        event.clone(),
        opts_cmiv,
        Arc::clone(&ok_eq),
        hedge_exec(DeltaComputation::CurrentMarketIV),
        FillPolicy::FixedWindow,
        ConditionPricingConfig::default(),
        ExpectedTime::Between(entry, exit),
        "corrupt hedge chain",
    );

    // HistoricalAverageIV daily chain
    let opts_haiv: Arc<dyn OptionsDataRepository> = Arc::new(
        FaultInjectingOptionsRepo::new(healthy_options())
            .fail_bars(|_, _| Some(RepositoryError::Storage("corrupt daily hedge chain".into()))),
    );
    assert_runner_and_matrix_abort(
        "HistoricalAverageIV",
        event,
        opts_haiv,
        ok_eq,
        hedge_exec(DeltaComputation::HistoricalAverageIV { lookback_days: 14 }),
        FillPolicy::FixedWindow,
        ConditionPricingConfig::default(),
        ExpectedTime::Before(entry),
        "corrupt daily hedge chain",
    );
}

#[test]
fn not_found_drops_event_and_continues_runner_and_matrix() {
    let (bad, entry, exit) = test_event("BAD");
    let (good, _, _) = test_event("GOOD");
    let options: Arc<dyn OptionsDataRepository> = Arc::new(
        FaultInjectingOptionsRepo::new(healthy_options())
            .fail_at_time(|sym, _| (sym == "BAD").then(|| RepositoryError::NotFound("gap".into()))),
    );
    let equity: Arc<dyn EquityDataRepository> = Arc::new(healthy_equity());

    // Runner: execute
    let uc = make_use_case(
        vec![bad.clone(), good.clone()],
        Arc::clone(&options),
        Arc::clone(&equity),
        base_exec(),
        FillPolicy::FixedWindow,
        ConditionPricingConfig::default(),
        false,
    );
    let run_res = tokio_test::block_on(uc.execute()).expect("NotFound must not stop runner");
    assert_eq!(run_res.results.len(), 1);
    assert_eq!(run_res.results[0].symbol, "GOOD");
    assert_eq!(run_res.dropped_events.len(), 1);
    assert_eq!(run_res.dropped_events[0].symbol, "BAD");
    assert_eq!(run_res.dropped_events[0].reason, "NO_MARKET_DATA");

    // Direct TradeSimulator::prepare on entry NotFound
    let prep_err = match tokio_test::block_on(
        TradeSimulator::new(
            options.as_ref(),
            equity.as_ref(),
            "BAD",
            entry,
            exit,
            &base_exec(),
        )
        .prepare(),
    ) {
        Ok(_) => panic!("TradeSimulator::prepare must return NoOptionChain on NotFound"),
        Err(err) => err,
    };
    assert!(
        matches!(prep_err, PrepareError::NoOptionChain { time, .. } if time == entry),
        "expected PrepareError::NoOptionChain at {entry}, got {prep_err:?}"
    );

    // Matrix: sequential and parallel
    for parallel in [false, true] {
        let uc_mx = make_use_case(
            vec![bad.clone(), good.clone()],
            Arc::clone(&options),
            Arc::clone(&equity),
            base_exec(),
            FillPolicy::FixedWindow,
            ConditionPricingConfig::default(),
            parallel,
        );
        let mx_res =
            tokio_test::block_on(uc_mx.execute_vehicle_matrix(&test_signal(), &test_vehicles()))
                .expect("NotFound must not stop matrix");
        assert_eq!(mx_res.results.len(), 2, "parallel={parallel}");
        assert!(mx_res.results.iter().all(|r| r.symbol == "GOOD"));
        assert_eq!(mx_res.dropped_events.len(), 2, "parallel={parallel}");
        assert!(mx_res
            .dropped_events
            .iter()
            .all(|(_, e)| e.symbol == "BAD" && e.reason == "NO_MARKET_DATA"));
    }

    // Normal missing exit chain drops with NoOptionsData / PRICING_FAILED without "read failed"
    let exit_nf_opts: Arc<dyn OptionsDataRepository> = Arc::new(
        FaultInjectingOptionsRepo::new(healthy_options()).fail_at_or_after(|sym, _, _| {
            (sym == "BAD").then(|| RepositoryError::NotFound("exit gap".into()))
        }),
    );
    let exit_nf_uc = make_use_case(
        vec![bad.clone(), good.clone()],
        Arc::clone(&exit_nf_opts),
        Arc::clone(&equity),
        base_exec(),
        FillPolicy::FixedWindow,
        ConditionPricingConfig::default(),
        false,
    );
    let exit_nf_res =
        tokio_test::block_on(exit_nf_uc.execute()).expect("exit NotFound must not stop runner");
    assert_eq!(exit_nf_res.results.len(), 1);
    assert_eq!(exit_nf_res.results[0].symbol, "GOOD");
    assert_eq!(exit_nf_res.dropped_events.len(), 1);
    assert_eq!(exit_nf_res.dropped_events[0].symbol, "BAD");
    assert_eq!(exit_nf_res.dropped_events[0].reason, "PRICING_FAILED");
    let details = exit_nf_res.dropped_events[0]
        .details
        .as_deref()
        .expect("exit NotFound drop must include details");
    assert!(
        details.contains("No options data") && !details.contains("read failed"),
        "normal exit NotFound must report 'No options data', not 'read failed': {details}"
    );

    // Direct execute_priced_trade on exit NotFound returns Ok(Dropped)
    let pricer = CompositePricer::default();
    let (bad_data, bad_trade) = prepare_healthy_trade(&bad, entry, exit);
    let bad_outcome = tokio_test::block_on(execute_priced_trade(
        bad_trade,
        &pricer,
        &bad_data,
        &RuleEvaluator::new(RulesConfig::default()),
        OptionDataPorts::from_combined(exit_nf_opts),
        Arc::clone(&equity),
        &base_exec(),
        &bad,
        entry,
        exit,
    ))
    .expect("exit NotFound must return Ok(Dropped) from execute_priced_trade");
    match bad_outcome {
        TradeExecutionOutcome::Dropped(e) => {
            assert_eq!(e.reason, "PRICING_FAILED");
            let msg = e
                .details
                .as_deref()
                .expect("exit NotFound drop must include details");
            assert!(
                msg.contains("No options data") && !msg.contains("read failed"),
                "direct exit NotFound must report 'No options data', not 'read failed': {msg}"
            );
        }
        TradeExecutionOutcome::Executed(_) => {
            panic!("expected Dropped on exit NotFound from execute_priced_trade")
        }
    }

    // Direct execute_priced_trade happy path executes cleanly
    let (good_data, good_trade) = prepare_healthy_trade(&good, entry, exit);
    let good_outcome = tokio_test::block_on(execute_priced_trade(
        good_trade,
        &pricer,
        &good_data,
        &RuleEvaluator::new(RulesConfig::default()),
        OptionDataPorts::from_combined(Arc::new(healthy_options())),
        equity,
        &base_exec(),
        &good,
        entry,
        exit,
    ))
    .expect("healthy execute_priced_trade must succeed");
    match good_outcome {
        TradeExecutionOutcome::Executed(res) => {
            assert_eq!(res.symbol, "GOOD");
            assert!(res.success);
        }
        TradeExecutionOutcome::Dropped(e) => {
            panic!("expected Executed on healthy repos, got Dropped: {e:?}")
        }
    }
}

#[test]
fn parallel_storage_error_aborts_runner_and_matrix() {
    let (good, _, _) = test_event("GOOD");
    let (bad, entry, _) = test_event("BAD");
    let options: Arc<dyn OptionsDataRepository> = Arc::new(
        FaultInjectingOptionsRepo::new(healthy_options()).fail_at_time(move |sym, t| {
            (sym == "BAD" && t == entry)
                .then(|| RepositoryError::Storage("corrupt parallel chain".into()))
        }),
    );
    let equity: Arc<dyn EquityDataRepository> = Arc::new(healthy_equity());
    let uc = make_use_case(
        vec![good, bad],
        options,
        equity,
        base_exec(),
        FillPolicy::FixedWindow,
        ConditionPricingConfig::default(),
        true,
    );
    let runner_err = tokio_test::block_on(uc.execute())
        .expect_err("parallel runner must abort on Storage error");
    assert_data_read_storage(
        runner_err,
        "BAD",
        ExpectedTime::Exact(entry),
        "corrupt parallel chain",
    );

    let matrix_err =
        tokio_test::block_on(uc.execute_vehicle_matrix(&test_signal(), &test_vehicles()))
            .expect_err("parallel matrix must abort on Storage error");
    assert_data_read_storage(
        matrix_err,
        "BAD",
        ExpectedTime::Exact(entry),
        "corrupt parallel chain",
    );
}

#[test]
fn results_are_ordered_by_entry_then_symbol_in_both_modes() {
    for parallel in [false, true] {
        let events = ["CCC", "BBB", "AAA"].map(|s| test_event(s).0).to_vec();
        let uc = make_use_case(
            events,
            Arc::new(healthy_options()),
            Arc::new(healthy_equity()),
            base_exec(),
            FillPolicy::FixedWindow,
            ConditionPricingConfig::default(),
            parallel,
        );
        let out = tokio_test::block_on(uc.execute()).expect("healthy run");
        let symbols: Vec<&str> = out.results.iter().map(|r| r.symbol.as_str()).collect();
        assert_eq!(symbols, ["AAA", "BBB", "CCC"], "parallel: {parallel}");
    }
}

/// A chain source with no day bars: it does not implement `OptionBarRepository`.
struct SnapshotOnly(StubOptionsRepo);

#[async_trait]
impl OptionChainRepository for SnapshotOnly {
    async fn get_option_bars_at_time(
        &self,
        underlying: &str,
        time: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        self.0.get_option_bars_at_time(underlying, time).await
    }

    async fn get_option_bars_at_time_within(
        &self,
        underlying: &str,
        time: DateTime<Utc>,
        max_age: Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        self.0
            .get_option_bars_at_time_within(underlying, time, max_age)
            .await
    }

    async fn get_option_bars_at_or_after_time(
        &self,
        underlying: &str,
        time: DateTime<Utc>,
        max_forward_minutes: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
        self.0
            .get_option_bars_at_or_after_time(underlying, time, max_forward_minutes)
            .await
    }
}

#[test]
fn snapshot_only_source_runs_all_but_historical_average_iv() {
    let run = |delta_computation: Option<DeltaComputation>| {
        let exec = match delta_computation {
            None => base_exec(),
            Some(delta_computation) => base_exec().with_hedging(HedgeConfig {
                strategy: HedgeStrategy::TimeBased {
                    interval: Duration::hours(1),
                },
                delta_computation,
                ..HedgeConfig::default()
            }),
        };
        let uc = make_use_case_with_ports(
            vec![test_event("TEST").0],
            OptionDataPorts::chain_only(Arc::new(SnapshotOnly(healthy_options()))),
            Arc::new(healthy_equity()),
            exec,
            FillPolicy::FixedWindow,
            ConditionPricingConfig::default(),
            false,
        );
        tokio_test::block_on(uc.execute())
    };

    for mode in [None, Some(DeltaComputation::CurrentMarketIV)] {
        let out = run(mode.clone()).expect("chain snapshots are enough");
        assert_eq!(out.results.len(), 1, "{mode:?}: {:?}", out.dropped_events);
    }
    let err = run(Some(DeltaComputation::HistoricalAverageIV {
        lookback_days: 5,
    }))
    .expect_err("historical average IV needs day bars");
    assert!(
        matches!(&err, BacktestError::Config(m) if m.contains("day bars")),
        "{err}"
    );
}
