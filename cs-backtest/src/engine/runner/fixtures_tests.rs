//! Shared market and earnings test doubles for the runner tests.

use super::*;
use crate::backtest_use_case::BacktestUseCase;
use crate::config::BacktestDependencies;
use chrono::NaiveDate;
use cs_analytics::PricingModel;
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::OptionDataPorts;
use cs_strategy::{ComposedStrategy, RuleEvaluator, SignalSpec, VehicleSpec};

pub(super) fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

pub(super) fn prepared_data(entry: DateTime<Utc>, expirations: &[NaiveDate]) -> PreparedData {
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

pub(super) fn calendar_strategy(min_iv_ratio: Option<f64>) -> ComposedStrategy {
    ComposedStrategy::new(
        SignalSpec::new(
            "calendar_spread",
            RuleEvaluator::new(RulesConfig::default()),
        ),
        VehicleSpec::parse("calendar-call", WingWidthSpec::Absolute(Decimal::ONE), None).unwrap(),
    )
    .with_min_iv_ratio(min_iv_ratio)
}

#[derive(Clone)]
pub(super) struct FixedMarket {
    pub(super) chain: Vec<OptionBar>,
    pub(super) spot: Option<Decimal>,
    pub(super) serves_exit: bool,
    pub(super) within_missing: bool,
}

pub(super) struct SingleEvent(pub(super) EarningsEvent);

#[async_trait::async_trait]
impl EarningsRepository for SingleEvent {
    async fn load_earnings(
        &self,
        _: NaiveDate,
        _: NaiveDate,
        _: Option<&[String]>,
    ) -> Result<Vec<EarningsEvent>, RepositoryError> {
        Ok(vec![self.0.clone()])
    }
}

pub(super) fn not_found<T>() -> Result<T, RepositoryError> {
    Err(RepositoryError::NotFound("fixed market".into()))
}

#[async_trait::async_trait]
impl OptionChainRepository for FixedMarket {
    async fn get_option_bars_at_time_within(
        &self,
        _: &str,
        _: DateTime<Utc>,
        _: chrono::Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        if self.within_missing || self.chain.is_empty() {
            not_found()
        } else {
            Ok(self.chain.clone())
        }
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
}

#[async_trait::async_trait]
impl OptionBarRepository for FixedMarket {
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

pub(super) fn execute_calendar(
    market: FixedMarket,
) -> TradeExecutionOutcome<StructuredTradeResult> {
    execute_calendar_with(market, ExecutionConfig::new(None))
}

pub(super) fn execute_calendar_with(
    market: FixedMarket,
    exec_config: ExecutionConfig,
) -> TradeExecutionOutcome<StructuredTradeResult> {
    execute_calendar_with_fill(market, exec_config, FillPolicy::FixedWindow)
}

pub(super) fn execute_calendar_with_fill(
    market: FixedMarket,
    exec_config: ExecutionConfig,
    fill_policy: FillPolicy,
) -> TradeExecutionOutcome<StructuredTradeResult> {
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );
    let timing_spec = TradingPeriodSpec::CrossEarnings {
        entry_days_before: 1,
        exit_days_after: 0,
        entry_time: chrono::NaiveTime::from_hms_opt(15, 55, 0).unwrap(),
        exit_time: chrono::NaiveTime::from_hms_opt(15, 45, 0).unwrap(),
    };
    let deps = BacktestDependencies {
        strategy: calendar_strategy(None),
        selector: Arc::new(cs_strategy::selection::ATMStrategy::default()),
        exec_config,
        pricing_model: PricingModel::default(),
        fill_policy,
        condition_pricing: ConditionPricingConfig::default(),
        max_option_bar_age_minutes: cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
        trading_range: TradingRange::new(ymd(2025, 1, 1), ymd(2025, 2, 28)),
        timing_spec,
        filter_criteria: FilterCriteria::default(),
        criteria: ExpirationCriteria::new(3, 45, 14, 90),
        expiries: cs_domain::ExpirySchedule::from_legacy_criteria(&ExpirationCriteria::new(
            3, 45, 14, 90,
        )),
        parallel: false,
        return_basis: ReturnBasis::Premium,
        hedge_capital_basis: HedgeCapitalBasis::default(),
        hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        earnings_source_label: "fixed".to_string(),
    };
    let uc = BacktestUseCase::new(
        Box::new(SingleEvent(event)),
        OptionDataPorts::from_combined(Arc::new(market.clone())),
        Arc::new(market),
        deps,
    );
    let res = tokio_test::block_on(uc.execute()).expect("execute succeeds");
    if let Some(trade) = res.results.into_iter().next() {
        TradeExecutionOutcome::Executed(trade)
    } else {
        TradeExecutionOutcome::Dropped(res.dropped_events.into_iter().next().unwrap())
    }
}

pub(super) fn dropped_reason(
    outcome: TradeExecutionOutcome<StructuredTradeResult>,
) -> (String, String) {
    match outcome {
        TradeExecutionOutcome::Dropped(error) => (error.reason, error.details.unwrap_or_default()),
        TradeExecutionOutcome::Executed(_) => panic!("expected a drop, the trade executed"),
    }
}

pub(super) fn chain(entry: DateTime<Utc>, closes: &[(NaiveDate, f64)]) -> Vec<OptionBar> {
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

pub(super) fn execute_under(
    fill_policy: FillPolicy,
    within_missing: bool,
) -> Option<(String, String)> {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let market = FixedMarket {
        chain: chain(entry, &[(ymd(2025, 1, 31), 1.00), (ymd(2025, 2, 14), 2.00)]),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: true,
        within_missing,
    };
    match execute_calendar_with_fill(market, ExecutionConfig::new(None), fill_policy) {
        TradeExecutionOutcome::Dropped(e) => Some((e.reason, e.phase)),
        TradeExecutionOutcome::Executed(_) => None,
    }
}
