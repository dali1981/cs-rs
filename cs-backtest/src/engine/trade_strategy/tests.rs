use super::*;
use crate::config::{BacktestConfig, SpreadType};

#[test]
fn test_strategy_factory() {
    let config = BacktestConfig::default();

    let strategy = StrategyDispatch::from_config(SpreadType::Calendar, &config).unwrap();
    assert!(matches!(strategy, StrategyDispatch::CalendarSpread(_)));

    let strategy = StrategyDispatch::from_config(SpreadType::Straddle, &config).unwrap();
    assert!(matches!(strategy, StrategyDispatch::LongStraddle(_)));

    let strategy = StrategyDispatch::from_config(SpreadType::ShortStraddle, &config).unwrap();
    assert!(matches!(strategy, StrategyDispatch::ShortStraddle(_)));
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

/// Market data at `entry` with ATM calls and puts at strike 100, spot 100.
fn prepared_data(entry: DateTime<Utc>, expirations: &[NaiveDate]) -> PreparedData {
    let points = expirations
        .iter()
        .flat_map(|&expiration| {
            [true, false].map(|is_call| cs_analytics::IVPoint {
                strike: Decimal::new(100, 0),
                expiration,
                iv: 0.40,
                timestamp: entry,
                underlying_price: Decimal::new(100, 0),
                is_call,
                contract_ticker: format!("TEST{expiration}{is_call}"),
            })
        })
        .collect();
    PreparedData {
        spot: SpotPrice::new(Decimal::new(100, 0), entry),
        surface: cs_analytics::IVSurface::new(
            points,
            "TEST".to_string(),
            entry,
            Decimal::new(100, 0),
        ),
        entry_chain: Vec::new(),
    }
}

#[test]
fn calendar_strategy_uses_configured_option_type() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    // Short leg: first expiry at DTE >= 3; long leg: first at DTE >= 14
    let data = prepared_data(entry, &[ymd(2025, 1, 31), ymd(2025, 2, 14)]);
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let selector = cs_pricing::strike_selection::ATMStrategy::default();
    let ctx = SelectionContext {
        selector: &selector,
        data: &data,
        criteria: &criteria,
        event: &event,
        entry_time: entry,
    };

    for (configured, traded) in [
        (None, finq_core::OptionType::Call),
        (Some(finq_core::OptionType::Put), finq_core::OptionType::Put),
    ] {
        let config = BacktestConfig {
            option_type: configured,
            ..BacktestConfig::default()
        };
        let spread = CalendarSpreadStrategy::new(&config)
            .unwrap()
            .select_trade(&ctx)
            .expect("a calendar");

        assert_eq!(spread.short_leg.option_type, traded);
        assert_eq!(spread.long_leg.option_type, traded);
    }
}

fn lvs_event() -> EarningsEvent {
    EarningsEvent::new(
        "LVS".into(),
        ymd(2025, 1, 29),
        EarningsTime::AfterMarketClose,
    )
}

/// LVS 2025-01: short Jan-31 at IV 73.87%, long Feb-14 at 79.07%.
fn lvs_calendar(iv_ratio_entry: Option<f64>, success: bool) -> CalendarSpreadResult {
    let entry_time = ymd(2025, 1, 29).and_hms_opt(15, 0, 0).unwrap().and_utc();
    let exit_time = ymd(2025, 1, 30).and_hms_opt(15, 0, 0).unwrap().and_utc();
    CalendarSpreadResult {
        symbol: "LVS".into(),
        earnings_date: Some(ymd(2025, 1, 29)),
        earnings_time: Some(EarningsTime::AfterMarketClose),
        strike: Strike::new(Decimal::new(45, 0)).unwrap(),
        long_strike: None,
        option_type: finq_core::OptionType::Call,
        short_expiry: ymd(2025, 1, 31),
        long_expiry: ymd(2025, 2, 14),
        entry_time,
        short_entry_price: Decimal::new(150, 2),
        long_entry_price: Decimal::new(250, 2),
        entry_cost: Decimal::new(100, 2),
        exit_time,
        short_exit_price: Decimal::new(50, 2),
        long_exit_price: Decimal::new(150, 2),
        exit_value: Decimal::new(100, 2),
        entry_surface_time: None,
        entry_leg_sources: cs_domain::LegSources::default(),
        exit_leg_sources: cs_domain::LegSources::default(),
        exit_surface_time: None,
        pnl: Decimal::ZERO,
        pnl_per_contract: Decimal::ZERO,
        pnl_pct: Decimal::ZERO,
        short_delta: None,
        short_gamma: None,
        short_theta: None,
        short_vega: None,
        long_delta: None,
        long_gamma: None,
        long_theta: None,
        long_vega: None,
        iv_short_entry: iv_ratio_entry.map(|_| 0.7387),
        iv_long_entry: iv_ratio_entry.map(|_| 0.7907),
        iv_short_exit: None,
        iv_long_exit: None,
        iv_ratio_entry,
        delta_pnl: None,
        gamma_pnl: None,
        theta_pnl: None,
        vega_pnl: None,
        unexplained_pnl: None,
        spot_at_entry: 45.0,
        spot_at_exit: 45.0,
        success,
        failure_reason: None,
        hedge_position: None,
        hedge_pnl: None,
        total_pnl_with_hedge: None,
        position_attribution: None,
        cost_summary: None,
        bpr_timeline: None,
    }
}

fn calendar_strategy() -> CalendarSpreadStrategy {
    CalendarSpreadStrategy::new(&BacktestConfig::default()).unwrap()
}

#[test]
fn calendar_filter_rejects_low_leg_ratio() {
    let result = lvs_calendar(Some(0.934), true);
    let strategy = calendar_strategy();

    assert!(!strategy.apply_filter(&result, Some(1.2)));

    let error = strategy
        .create_filter_error(&result, &lvs_event())
        .expect("a filtered calendar reports why");
    assert_eq!(error.reason, "IV_RATIO_BELOW_MIN");
    assert_eq!(error.details.as_deref(), Some("iv_ratio_entry: 0.934"));
}

#[test]
fn calendar_filter_accepts_leg_ratio_at_or_above_min() {
    let strategy = calendar_strategy();

    assert!(strategy.apply_filter(&lvs_calendar(Some(1.2), true), Some(1.2)));
    assert!(strategy.apply_filter(&lvs_calendar(Some(1.35), true), Some(1.2)));
    // The ATM 7/30 basis passes no threshold here: the filter is off
    assert!(strategy.apply_filter(&lvs_calendar(Some(0.934), true), None));
}

#[test]
fn calendar_filter_drops_trade_without_leg_ratio() {
    let strategy = calendar_strategy();
    let result = lvs_calendar(None, true);

    assert!(!strategy.apply_filter(&result, Some(1.2)));
    let error = strategy.create_filter_error(&result, &lvs_event()).unwrap();
    assert_eq!(error.reason, "IV_RATIO_UNAVAILABLE");
}

#[test]
fn calendar_filter_keeps_failed_trade_for_its_own_reason() {
    assert!(calendar_strategy().apply_filter(&lvs_calendar(None, false), Some(1.2)));
}

/// One option chain and one spot price, served at every time. An empty
/// chain or no spot reads as missing data; the exit chain is served only
/// with `serves_exit`. There are no equity minute bars.
struct FixedMarket {
    chain: Vec<OptionBar>,
    spot: Option<Decimal>,
    serves_exit: bool,
    /// The age-bounded chain (density pricing) is missing although the entry chain is served
    within_missing: bool,
}

fn not_found<T>() -> Result<T, RepositoryError> {
    Err(RepositoryError::NotFound("fixed market".into()))
}

#[async_trait::async_trait]
impl OptionsDataRepository for FixedMarket {
    async fn get_option_bars_at_time_within(
        &self,
        _: &str,
        _: chrono::DateTime<chrono::Utc>,
        _: chrono::Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        if self.within_missing || self.chain.is_empty() {
            not_found()
        } else {
            Ok(self.chain.clone())
        }
    }

    async fn get_option_bars(
        &self,
        _: &str,
        _: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        not_found()
    }
    async fn get_option_minute_bars(
        &self,
        _: &str,
        _: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        not_found()
    }
    async fn get_option_bars_at_time(
        &self,
        _: &str,
        _: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        if self.chain.is_empty() {
            not_found()
        } else {
            Ok(self.chain.clone())
        }
    }
    async fn get_option_bars_at_or_after_time(
        &self,
        _: &str,
        time: DateTime<Utc>,
        _: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
        if self.serves_exit && !self.chain.is_empty() {
            Ok((self.chain.clone(), time))
        } else {
            not_found()
        }
    }
    async fn get_available_expirations(
        &self,
        _: &str,
        _: NaiveDate,
    ) -> Result<Vec<NaiveDate>, RepositoryError> {
        not_found()
    }
    async fn get_available_strikes(
        &self,
        _: &str,
        _: NaiveDate,
        _: NaiveDate,
    ) -> Result<Vec<Strike>, RepositoryError> {
        not_found()
    }
}

#[async_trait::async_trait]
impl EquityDataRepository for FixedMarket {
    async fn get_spot_price(
        &self,
        _: &str,
        time: DateTime<Utc>,
    ) -> Result<SpotPrice, RepositoryError> {
        match self.spot {
            Some(value) => Ok(SpotPrice::new(value, time)),
            None => not_found(),
        }
    }
    async fn get_bars(&self, _: &str, _: NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> {
        not_found()
    }
}

/// Execute one calendar on `market`; entry Monday 2025-01-27 15:55 ET
fn execute_calendar(market: FixedMarket) -> TradeExecutionOutcome<CalendarSpreadResult> {
    let market = Arc::new(market);
    let strategy = calendar_strategy();
    let selector = cs_pricing::strike_selection::ATMStrategy::default();
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let exec_config = ExecutionConfig::for_calendar_spread(None);
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();

    tokio_test::block_on(strategy.execute_trade(
        market.clone(),
        market,
        &selector,
        &criteria,
        &exec_config,
        &event,
        entry,
        exit,
    ))
}

fn dropped_reason(outcome: TradeExecutionOutcome<CalendarSpreadResult>) -> (String, String) {
    match outcome {
        TradeExecutionOutcome::Dropped(error) => (error.reason, error.details.unwrap_or_default()),
        TradeExecutionOutcome::Executed(_) => panic!("expected a drop, the trade executed"),
    }
}

#[test]
fn missing_market_data_is_reported_as_dropped() {
    let (reason, details) = dropped_reason(execute_calendar(FixedMarket {
        chain: Vec::new(),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: false,
        within_missing: false,
    }));

    assert_eq!(reason, "NO_MARKET_DATA");
    assert!(details.contains("no option chain"), "{details}");
}

#[test]
fn unselectable_event_is_reported_as_dropped() {
    // A chain with one expiry, Jan-31 (DTE 4): no long leg at 14-90 DTE
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let chain = [CallPut::Call, CallPut::Put]
        .map(|option_type| OptionBar {
            strike: 100.0,
            expiration: ymd(2025, 1, 31),
            option_type,
            close: Some(2.50),
            timestamp: Some(entry),
        })
        .to_vec();

    let (reason, details) = dropped_reason(execute_calendar(FixedMarket {
        chain,
        spot: Some(Decimal::new(100, 0)),
        serves_exit: false,
        within_missing: false,
    }));

    assert_eq!(reason, "SELECTION_FAILED");
    assert!(!details.is_empty());
}

/// Call and put bars at strike 100 for (expiration, close) pairs
fn chain(entry: DateTime<Utc>, closes: &[(NaiveDate, f64)]) -> Vec<OptionBar> {
    closes
        .iter()
        .flat_map(|&(expiration, close)| {
            [CallPut::Call, CallPut::Put].map(|option_type| OptionBar {
                strike: 100.0,
                expiration,
                option_type,
                close: Some(close),
                timestamp: Some(entry),
            })
        })
        .collect()
}

fn execute_calendar_with(
    market: FixedMarket,
    exec_config: ExecutionConfig,
) -> TradeExecutionOutcome<CalendarSpreadResult> {
    let market = Arc::new(market);
    let strategy = calendar_strategy();
    let selector = cs_pricing::strike_selection::ATMStrategy::default();
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();

    tokio_test::block_on(strategy.execute_trade(
        market.clone(),
        market,
        &selector,
        &criteria,
        &exec_config,
        &event,
        entry,
        exit,
    ))
}

/// Execute a debit calendar under the given fill policy; returns the drop's (reason, phase),
/// or None when the trade executed
fn execute_under(
    fill_policy: cs_domain::FillPolicy,
    within_missing: bool,
) -> Option<(String, String)> {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();
    let market = Arc::new(FixedMarket {
        chain: chain(entry, &[(ymd(2025, 1, 31), 1.00), (ymd(2025, 2, 14), 2.00)]),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: true,
        within_missing,
    });
    let config = BacktestConfig {
        fill_policy,
        ..BacktestConfig::default()
    };
    let strategy = CalendarSpreadStrategy::new(&config).unwrap();
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );
    match tokio_test::block_on(strategy.execute_trade(
        market.clone(),
        market,
        &cs_pricing::strike_selection::ATMStrategy::default(),
        &ExpirationCriteria::new(3, 45, 14, 90),
        &ExecutionConfig::for_calendar_spread(None),
        &event,
        entry,
        exit,
    )) {
        TradeExecutionOutcome::Dropped(e) => Some((e.reason, e.phase)),
        TradeExecutionOutcome::Executed(_) => None,
    }
}

/// Density pricing reads the long-window chain at entry: when it is missing the trade is
/// dropped at entry as PRICING_FAILED; legacy never asks for it (task A4)
#[test]
fn density_entry_needs_the_long_window_chain_and_legacy_does_not() {
    let density = cs_domain::FillPolicy::Density(cs_domain::DensityFill::default());
    assert_eq!(
        execute_under(density, true),
        Some(("PRICING_FAILED".to_string(), "entry".to_string()))
    );
    let with_chain = execute_under(density, false);
    assert!(
        !matches!(&with_chain, Some((_, phase)) if phase == "entry"),
        "{with_chain:?}"
    );
    let fixed_window = execute_under(cs_domain::FillPolicy::FixedWindow, true);
    assert!(
        !matches!(&fixed_window, Some((_, phase)) if phase == "entry"),
        "{fixed_window:?}"
    );
}

#[test]
fn execute_common_drops_credit_calendar() {
    // CL 2025-01-27: short Feb-07 at 5.37, long Feb-21 at 2.54, a $2.83 credit.
    // Here the short Jan-31 (DTE 4) and the long Feb-14 (DTE 18).
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let market = FixedMarket {
        chain: chain(entry, &[(ymd(2025, 1, 31), 5.37), (ymd(2025, 2, 14), 2.54)]),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: false,
        within_missing: false,
    };

    let (reason, details) = dropped_reason(execute_calendar_with(
        market,
        ExecutionConfig::for_calendar_spread(None),
    ));

    assert_eq!(reason, "ENTRY_VALIDATION_FAILED");
    assert!(details.contains("Negative entry cost"), "{details}");
}

#[test]
fn min_entry_cost_comes_from_the_config() {
    // NOK 2025-01-27: 0.18 / 0.19, a $0.01 debit (here at strike 100)
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let market = || FixedMarket {
        chain: chain(entry, &[(ymd(2025, 1, 31), 0.18), (ymd(2025, 2, 14), 0.19)]),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: false,
        within_missing: false,
    };
    let with_min =
        |min: Decimal| ExecutionConfig::for_calendar_spread(None).with_min_entry_cost(min);

    let (reason, details) = dropped_reason(execute_calendar_with(
        market(),
        with_min(Decimal::new(5, 2)),
    ));
    assert_eq!(reason, "ENTRY_VALIDATION_FAILED");
    assert!(details.contains("Entry cost too small"), "{details}");

    // At a zero minimum the entry passes; the trade then fails on the
    // missing exit data, a drop at exit rather than a $0 trade (RS-4.3)
    match execute_calendar_with(market(), with_min(Decimal::ZERO)) {
        TradeExecutionOutcome::Dropped(error) => {
            assert_eq!(error.reason, "PRICING_FAILED");
            assert_eq!(error.phase, "exit");
        }
        TradeExecutionOutcome::Executed(result) => {
            panic!("executed at a zero minimum: success {}", result.success)
        }
    }
}

/// KKR 2025-01-27: no IV for one leg. The trade cannot be priced at
/// entry, so it is dropped, not entered with $0 P&L (RS-4.3)
#[test]
fn pricing_failure_is_dropped() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();
    // Neither the chain nor the surface has an IV for either leg
    let data = prepared_data(entry, &[]);
    let leg = |expiration| {
        OptionLeg::new(
            "TEST".into(),
            Strike::new(Decimal::new(100, 0)).unwrap(),
            expiration,
            finq_core::OptionType::Call,
        )
    };
    let trade = CalendarSpread::new(leg(ymd(2025, 1, 31)), leg(ymd(2025, 2, 14))).unwrap();
    let strategy = calendar_strategy();
    let market = Arc::new(FixedMarket {
        chain: Vec::new(),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: false,
        within_missing: false,
    });
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );

    let outcome = tokio_test::block_on(execute_common(
        trade,
        strategy.create_pricer(),
        &data,
        strategy.rule_evaluator(),
        strategy.timing(),
        market.clone(),
        market,
        &ExecutionConfig::for_calendar_spread(None),
        &event,
        entry,
        exit,
    ));

    match outcome {
        TradeExecutionOutcome::Dropped(error) => {
            assert_eq!(error.reason, "PRICING_FAILED");
            assert_eq!(error.phase, "entry");
        }
        TradeExecutionOutcome::Executed(result) => {
            panic!("an unpriceable trade executed: success {}", result.success)
        }
    }
}

fn hedge_with(delta_computation: DeltaComputation) -> HedgeConfig {
    HedgeConfig {
        strategy: HedgeStrategy::DeltaThreshold { threshold: 0.10 },
        delta_computation,
        ..HedgeConfig::default()
    }
}

#[test]
fn entry_iv_mode_without_iv_is_flagged() {
    use cs_pricing::spread_pricer::LegPricing;
    use finq_core::OptionType;

    let leg = |expiration| {
        OptionLeg::new(
            "TEST".into(),
            Strike::new(Decimal::new(100, 0)).unwrap(),
            expiration,
            OptionType::Call,
        )
    };
    let trade = CalendarSpread::new(leg(ymd(2025, 1, 31)), leg(ymd(2025, 2, 14))).unwrap();
    let no_iv = |cents, expiration| LegPricing {
        price: Decimal::new(cents, 2),
        iv: None,
        greeks: None,
        expiration,
        source: cs_domain::PriceSource::Print,
    };
    let pricing = CompositePricing::from_legs(vec![
        (no_iv(200, ymd(2025, 1, 31)), LegPosition::Short),
        (no_iv(300, ymd(2025, 2, 14)), LegPosition::Long),
    ]);
    let hedge = hedge_with(DeltaComputation::EntryIV { _marker: () });
    // Exit at entry: the simulator touches no repository after the hedge
    let market = Arc::new(FixedMarket {
        chain: Vec::new(),
        spot: None,
        serves_exit: false,
        within_missing: false,
    });
    let at = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();

    let sim = tokio_test::block_on(simulate_with_hedging_prepriced(
        &trade,
        &CalendarSpreadPricer::new(),
        market.clone(),
        market,
        at,
        at,
        Some(&hedge),
        &TimingStrategy::for_earnings(TimingConfig::default()),
        EntryPricingContext {
            pricing,
            spot: 100.0,
            surface_time: None,
        },
    ))
    .unwrap();

    assert!(sim.hedge_position.is_none());
    assert_eq!(sim.hedge_error.as_deref(), Some("entry IV unavailable"));
}

#[test]
fn entry_hv_unavailable_drops_the_trade() {
    // A $1.00 debit calendar, Jan-31 / Feb-14, priced at entry and exit
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let market = || FixedMarket {
        chain: chain(entry, &[(ymd(2025, 1, 31), 2.00), (ymd(2025, 2, 14), 3.00)]),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: true,
        within_missing: false,
    };
    let hedged = |mode| ExecutionConfig::for_calendar_spread(None).with_hedging(hedge_with(mode));

    // The gamma hedge needs no history, so this market carries the trade
    match execute_calendar_with(market(), hedged(DeltaComputation::GammaApproximation)) {
        TradeExecutionOutcome::Executed(result) => assert!(result.success),
        TradeExecutionOutcome::Dropped(error) => {
            panic!("gamma hedge dropped: {} {:?}", error.reason, error.details)
        }
    }

    // No equity bars, so no daily closes: entry-hv cannot run
    let (reason, details) = dropped_reason(execute_calendar_with(
        market(),
        hedged(DeltaComputation::EntryHV { window: 20 }),
    ));
    assert_eq!(reason, "HEDGE_FAILED");
    assert!(details.contains("entry HV unavailable"), "{details}");
    assert!(details.contains("0 of 21"), "{details}");
}

#[test]
fn pricer_uses_configured_model() {
    let config = BacktestConfig {
        pricing_model: PricingModel::StickyDelta,
        ..BacktestConfig::default()
    };

    let calendar = CalendarSpreadStrategy::new(&config)
        .unwrap()
        .create_pricer();
    assert_eq!(
        calendar.0.inner().pricing_model(),
        PricingModel::StickyDelta
    );
    let straddle = LongStraddleStrategy::new(&config).unwrap().create_pricer();
    assert_eq!(straddle.inner().pricing_model(), PricingModel::StickyDelta);
    let short = ShortStraddleStrategy::new(&config).unwrap().create_pricer();
    assert_eq!(short.0.inner().pricing_model(), PricingModel::StickyDelta);
    let butterfly = IronButterflyStrategy::new(&config).unwrap().create_pricer();
    assert_eq!(
        butterfly.0.inner().pricing_model(),
        PricingModel::StickyDelta
    );
}

#[test]
fn straddle_respects_min_straddle_dte() {
    let config = BacktestConfig {
        min_straddle_dte: 7,
        ..BacktestConfig::default()
    };
    assert_eq!(config.selection.min_short_dte, 3);
    let strategy = LongStraddleStrategy::new(&config).unwrap();

    // Entry Monday 2025-01-27: Jan-31 is DTE 4, Feb-07 is DTE 11.
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let data = prepared_data(entry, &[ymd(2025, 1, 31), ymd(2025, 2, 7)]);
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let selector = cs_pricing::strike_selection::ATMStrategy::default();
    let ctx = SelectionContext {
        selector: &selector,
        data: &data,
        criteria: &criteria,
        event: &event,
        entry_time: entry,
    };

    let straddle = strategy.select_trade(&ctx).expect("a straddle");

    assert_eq!(straddle.expiration(), ymd(2025, 2, 7));
}
