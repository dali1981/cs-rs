//! Shared synthetic market for the engine tests.

mod parity;
mod semantics;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use cs_domain::portfolio::{
    CostStressSpec, RebalanceWeightRecord, RiskTargetPolicy, StrategyWeight, TradeUnitSnapshot,
};
use cs_domain::{
    EarningsEvent, EarningsTime, EquityBar, EquityDataRepository, FillPolicy, OptionBar,
    OptionBarRepository, OptionChainRepository, RepositoryError, RulesConfig, SpotPrice,
    TimingConfig, TradingPeriodSpec, TradingRange, WingWidthSpec,
};
use cs_position::sizing::unit_snapshot_from_structured_result;
use cs_position::{settlement::MinEntryCost, ExecutionConfig};
use cs_strategy::RuleEvaluator;
use rust_decimal::Decimal;

use super::*;
use crate::engine::matrix::fixtures_tests::{
    make_use_case_over, test_timing_spec, ymd, SyntheticMarket,
};
use crate::portfolio::schedule::SnapshotSchedule;
use crate::portfolio::state::PortfolioRunOutput;
use crate::portfolio::weights::{active_rebalance_index, stamp_rebalance_equity};
use crate::portfolio::RiskTargetSimulator;

#[derive(Clone, Copy)]
enum Fault {
    Missing,
    Storage,
}

/// The synthetic market, failing one symbol's chains from an instant on, and counting the
/// chain reads made at the watched instants.
struct TestMarket {
    inner: SyntheticMarket,
    faults: Vec<(&'static str, DateTime<Utc>, Fault)>,
    watched: Vec<DateTime<Utc>>,
    watched_reads: AtomicUsize,
    reads: AtomicUsize,
}

impl TestMarket {
    fn check(&self, symbol: &str, time: DateTime<Utc>) -> Result<(), RepositoryError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if self.watched.contains(&time) {
            self.watched_reads.fetch_add(1, Ordering::SeqCst);
        }
        match self
            .faults
            .iter()
            .find(|(s, from, _)| *s == symbol && time >= *from)
        {
            Some((_, _, Fault::Missing)) => Err(RepositoryError::NotFound("no chain".into())),
            Some((_, _, Fault::Storage)) => Err(RepositoryError::Storage("disk".into())),
            None => Ok(()),
        }
    }
}

#[async_trait]
impl OptionChainRepository for TestMarket {
    async fn get_option_bars_at_time(
        &self,
        symbol: &str,
        time: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        self.check(symbol, time)?;
        self.inner.get_option_bars_at_time(symbol, time).await
    }
    async fn get_option_bars_at_time_within(
        &self,
        symbol: &str,
        time: DateTime<Utc>,
        max_age: Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        self.check(symbol, time)?;
        self.inner
            .get_option_bars_at_time_within(symbol, time, max_age)
            .await
    }
    async fn get_option_bars_at_or_after_time(
        &self,
        symbol: &str,
        time: DateTime<Utc>,
        minutes: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
        self.check(symbol, time)?;
        self.inner
            .get_option_bars_at_or_after_time(symbol, time, minutes)
            .await
    }
}

#[async_trait]
impl OptionBarRepository for TestMarket {
    async fn get_option_bars(
        &self,
        symbol: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        self.inner.get_option_bars(symbol, date).await
    }
    async fn get_option_minute_bars(
        &self,
        symbol: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        self.inner.get_option_minute_bars(symbol, date).await
    }
}

#[async_trait]
impl EquityDataRepository for TestMarket {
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

fn event(symbol: &str, day: u32) -> EarningsEvent {
    EarningsEvent::new(
        symbol.into(),
        ymd(2025, 2, day),
        EarningsTime::AfterMarketClose,
    )
}

fn spec() -> TradingPeriodSpec {
    test_timing_spec(TimingConfig::default())
}

fn times(event: &EarningsEvent, spec: &TradingPeriodSpec) -> (DateTime<Utc>, DateTime<Utc>) {
    let t = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
        .discover_tradable_events(std::slice::from_ref(event), spec)
        .pop()
        .unwrap();
    (t.entry_datetime(), t.exit_datetime())
}

fn market(
    faults: Vec<(&'static str, DateTime<Utc>, Fault)>,
    watched: Vec<DateTime<Utc>>,
) -> Arc<TestMarket> {
    Arc::new(TestMarket {
        inner: SyntheticMarket {
            spot: Decimal::from(100),
            exit_spot: Decimal::from(100),
            front_exp: ymd(2025, 2, 25),
            back_exp: ymd(2025, 3, 25),
            front_vol: 0.40,
            back_vol: 0.30,
            extra_expiry: None,
            entry_time: DateTime::<Utc>::MIN_UTC,
            entry_chain_fetches: Arc::default(),
            entry_within_fetches: Arc::default(),
            entry_spot_fetches: Arc::default(),
        },
        faults,
        watched,
        watched_reads: AtomicUsize::new(0),
        reads: AtomicUsize::new(0),
    })
}

fn use_case(
    events: Vec<EarningsEvent>,
    market: Arc<TestMarket>,
    marks: bool,
    spec: TradingPeriodSpec,
) -> BacktestUseCase {
    let exec = ExecutionConfig::new(Some(2.0))
        .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
        .with_capture_daily_marks(marks);
    make_use_case_over(events, market, exec, FillPolicy::FixedWindow, spec)
}

fn signal(name: &str) -> SignalSpec {
    SignalSpec::new(name, RuleEvaluator::new(RulesConfig::default()))
}

fn vehicles(ids: &[&str]) -> Vec<VehicleSpec> {
    let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
    ids.iter()
        .map(|id| VehicleSpec::parse(id, wing, None).unwrap())
        .collect()
}

fn bpr_one_lot() -> RiskTargetConfig {
    RiskTargetConfig {
        policy: RiskTargetPolicy::BprCapped {
            max_bpr_utilization: 0.8,
            max_single_trade_bpr_pct: 0.8,
            max_contracts_per_trade: Some(1),
        },
        ..RiskTargetConfig::default()
    }
}

/// Two simultaneous entries, one overlapping the next day, one later.
fn book() -> Vec<EarningsEvent> {
    vec![
        event("AAA", 11),
        event("BBB", 11),
        event("CCC", 12),
        event("DDD", 18),
    ]
}

async fn snapshots(
    use_case: &BacktestUseCase,
    signal: &SignalSpec,
    vehicles: &[VehicleSpec],
    config: &RiskTargetConfig,
) -> Vec<TradeUnitSnapshot> {
    let matrix = use_case
        .execute_vehicle_matrix(signal, vehicles)
        .await
        .unwrap();
    assert!(
        matrix.dropped_events.is_empty(),
        "{:?}",
        matrix.dropped_events
    );
    matrix
        .results
        .iter()
        .map(|r| {
            unit_snapshot_from_structured_result(
                r,
                config.hedge_capital_basis,
                config.hedge_margin_rate,
                config.risk_free_rate,
            )
            .unwrap()
        })
        .collect()
}

fn three_pm() -> NaiveTime {
    NaiveTime::from_hms_opt(15, 0, 0).unwrap()
}
