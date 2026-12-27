//! Test infrastructure for the cs-domain crate.
//!
//! Provides fluent builders for constructing domain objects in tests,
//! preventing direct struct initialization and insulating tests from
//! field-name / variant changes. See ADR-0005.
//!
//! # Placement rationale
//! Builders live here (not in production module paths) to avoid polluting the
//! production API. They are `pub` so integration tests in other crates can
//! import them as `cs_domain::testing::EarningsEventBuilder`.
//!
//! # Builder coverage audit (DAL-65)
//!
//! The following types from the DAL-65 deliverable list were evaluated:
//!
//! | Type | Decision | Rationale |
//! |------|----------|-----------|
//! | `EarningsEvent` | **Builder added** | High churn; many test init sites; struct grows fields frequently |
//! | `TradingCampaign` | **Builder added** | 9 fields; all test sites previously used direct init; field names drift |
//! | `execution::types::ExecutionConfig` | **No builder** | Already has 4 factory methods (`for_straddle`, `for_calendar_spread`, `for_iron_butterfly`, `for_calendar_straddle`) plus `with_*` setters. Test code already uses factory methods exclusively. One production direct-init site (`campaign_use_case.rs`) was fixed to use the factory method. |
//! | `config::execution::ExecutionConfig` | **No builder** | Single-field struct (`parallel: bool`); `Default` impl is sufficient |
//! | `TradeIntent` | **No builder** | Type does not exist in the codebase (appears only in docs) |
//! | `Greeks` | **No builder** | Pure value object, 5 fields all named and typed `f64`; `Greeks::ZERO` serves as zero-default; direct struct init is idiomatic and clear |

use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use rust_decimal::Decimal;

use crate::campaign::{PeriodPolicy, TradingCampaign};
use crate::datetime::{eastern_to_utc, EASTERN};
use crate::entities::EarningsEvent;
use crate::expiration::ExpirationPolicy;
use crate::repositories::{EquityDataRepository, OptionsDataRepository, RepositoryError};
use crate::strike_selection::OptionStrategy;
use crate::value_objects::{
    EarningsTime, EquityBar, IronButterflyConfig, MultiLegStrategyConfig, OptionBar, SpotPrice,
    Strike, TradeDirection,
};

// ── EarningsEventBuilder ──────────────────────────────────────────────────────

/// Builder for [`EarningsEvent`] — use in tests instead of direct struct init.
///
/// Default values:
/// - `symbol`: "TEST"
/// - `earnings_date`: 2024-01-15
/// - `earnings_time`: `EarningsTime::AfterMarketClose`
/// - All optional fields: `None`
///
/// # Invariants enforced by `build()`
/// - `symbol` must not be empty
pub struct EarningsEventBuilder {
    symbol: String,
    earnings_date: NaiveDate,
    earnings_time: EarningsTime,
    market_cap: Option<u64>,
    company_name: Option<String>,
}

impl Default for EarningsEventBuilder {
    fn default() -> Self {
        Self::new("TEST")
    }
}

impl EarningsEventBuilder {
    pub fn new(symbol: &str) -> Self {
        Self {
            symbol: symbol.to_string(),
            earnings_date: NaiveDate::from_ymd_opt(2024, 1, 15).unwrap(),
            earnings_time: EarningsTime::AfterMarketClose,
            market_cap: None,
            company_name: None,
        }
    }

    pub fn symbol(mut self, symbol: &str) -> Self {
        self.symbol = symbol.to_string();
        self
    }

    pub fn earnings_date(mut self, date: NaiveDate) -> Self {
        self.earnings_date = date;
        self
    }

    pub fn earnings_time(mut self, time: EarningsTime) -> Self {
        self.earnings_time = time;
        self
    }

    pub fn market_cap(mut self, cap: u64) -> Self {
        self.market_cap = Some(cap);
        self
    }

    pub fn market_cap_opt(mut self, cap: Option<u64>) -> Self {
        self.market_cap = cap;
        self
    }

    pub fn company_name(mut self, name: &str) -> Self {
        self.company_name = Some(name.to_string());
        self
    }

    /// Build the `EarningsEvent`.
    ///
    /// # Panics
    /// Panics if `symbol` is empty.
    pub fn build(self) -> EarningsEvent {
        assert!(
            !self.symbol.is_empty(),
            "EarningsEventBuilder: symbol must not be empty"
        );
        EarningsEvent {
            symbol: self.symbol,
            earnings_date: self.earnings_date,
            earnings_time: self.earnings_time,
            company_name: self.company_name,
            eps_forecast: None,
            market_cap: self.market_cap,
        }
    }
}

// ── TradingCampaignBuilder ────────────────────────────────────────────────────

/// Builder for [`TradingCampaign`] — use in tests instead of direct struct init.
///
/// Default values:
/// - `symbol`: "TEST"
/// - `strategy`: `OptionStrategy::CalendarSpread`
/// - `start_date`: 2025-01-01
/// - `end_date`: 2025-12-31
/// - `period_policy`: `PeriodPolicy::cross_earnings()`
/// - `expiration_policy`: `ExpirationPolicy::FirstAfter { min_date: 2025-01-01 }`
/// - `iron_butterfly_config`: `None`
/// - `multi_leg_strategy_config`: `None`
/// - `trade_direction`: `TradeDirection::Short`
///
/// # Invariants enforced by `build()`
/// - `symbol` must not be empty
/// - `end_date` must be >= `start_date`
pub struct TradingCampaignBuilder {
    symbol: String,
    strategy: OptionStrategy,
    start_date: NaiveDate,
    end_date: NaiveDate,
    period_policy: PeriodPolicy,
    expiration_policy: ExpirationPolicy,
    iron_butterfly_config: Option<IronButterflyConfig>,
    multi_leg_strategy_config: Option<MultiLegStrategyConfig>,
    trade_direction: TradeDirection,
    timing: crate::value_objects::TimingConfig,
}

impl Default for TradingCampaignBuilder {
    fn default() -> Self {
        Self::new("TEST")
    }
}

impl TradingCampaignBuilder {
    pub fn new(symbol: &str) -> Self {
        let start = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        Self {
            symbol: symbol.to_string(),
            strategy: OptionStrategy::CalendarSpread,
            start_date: start,
            end_date: NaiveDate::from_ymd_opt(2025, 12, 31).unwrap(),
            period_policy: PeriodPolicy::cross_earnings(),
            expiration_policy: ExpirationPolicy::FirstAfter { min_date: start },
            iron_butterfly_config: None,
            multi_leg_strategy_config: None,
            trade_direction: TradeDirection::Short,
            timing: crate::value_objects::TimingConfig::default(),
        }
    }

    pub fn symbol(mut self, symbol: &str) -> Self {
        self.symbol = symbol.to_string();
        self
    }

    pub fn strategy(mut self, strategy: OptionStrategy) -> Self {
        self.strategy = strategy;
        self
    }

    pub fn start_date(mut self, date: NaiveDate) -> Self {
        self.start_date = date;
        self
    }

    pub fn end_date(mut self, date: NaiveDate) -> Self {
        self.end_date = date;
        self
    }

    pub fn timing(mut self, timing: crate::value_objects::TimingConfig) -> Self {
        self.timing = timing;
        self
    }

    pub fn period_policy(mut self, policy: PeriodPolicy) -> Self {
        self.period_policy = policy;
        self
    }

    pub fn expiration_policy(mut self, policy: ExpirationPolicy) -> Self {
        self.expiration_policy = policy;
        self
    }

    pub fn iron_butterfly_config(mut self, config: IronButterflyConfig) -> Self {
        self.iron_butterfly_config = Some(config);
        self
    }

    pub fn multi_leg_strategy_config(mut self, config: MultiLegStrategyConfig) -> Self {
        self.multi_leg_strategy_config = Some(config);
        self
    }

    pub fn trade_direction(mut self, direction: TradeDirection) -> Self {
        self.trade_direction = direction;
        self
    }

    /// Build the `TradingCampaign`.
    ///
    /// # Panics
    /// Panics if `symbol` is empty or `end_date` < `start_date`.
    pub fn build(self) -> TradingCampaign {
        assert!(
            !self.symbol.is_empty(),
            "TradingCampaignBuilder: symbol must not be empty"
        );
        assert!(
            self.end_date >= self.start_date,
            "TradingCampaignBuilder: end_date ({}) must be >= start_date ({})",
            self.end_date,
            self.start_date,
        );
        TradingCampaign {
            symbol: self.symbol,
            strategy: self.strategy,
            start_date: self.start_date,
            end_date: self.end_date,
            period_policy: self.period_policy,
            expiration_policy: self.expiration_policy,
            iron_butterfly_config: self.iron_butterfly_config,
            multi_leg_strategy_config: self.multi_leg_strategy_config,
            trade_direction: self.trade_direction,
            timing: self.timing,
        }
    }
}

// ── Repository Test Doubles ───────────────────────────────────────────────────

type OptionsBarsFn =
    Arc<dyn Fn(&str, NaiveDate) -> Result<Vec<OptionBar>, RepositoryError> + Send + Sync>;
type OptionsAtTimeFn =
    Arc<dyn Fn(&str, DateTime<Utc>) -> Result<Vec<OptionBar>, RepositoryError> + Send + Sync>;
type OptionsWithinFn = Arc<
    dyn Fn(&str, DateTime<Utc>, Duration) -> Result<Vec<OptionBar>, RepositoryError> + Send + Sync,
>;
type OptionsAtOrAfterFn = Arc<
    dyn Fn(&str, DateTime<Utc>, u32) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError>
        + Send
        + Sync,
>;
type ExpirationsFn =
    Arc<dyn Fn(&str, NaiveDate) -> Result<Vec<NaiveDate>, RepositoryError> + Send + Sync>;
type StrikesFn =
    Arc<dyn Fn(&str, NaiveDate, NaiveDate) -> Result<Vec<Strike>, RepositoryError> + Send + Sync>;
type EquitySpotFn =
    Arc<dyn Fn(&str, DateTime<Utc>) -> Result<SpotPrice, RepositoryError> + Send + Sync>;
type EquityBarsFn =
    Arc<dyn Fn(&str, NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> + Send + Sync>;
type FailAtTimeFn = Arc<dyn Fn(&str, DateTime<Utc>) -> Option<RepositoryError> + Send + Sync>;
type FailAtTimeWithinFn =
    Arc<dyn Fn(&str, DateTime<Utc>, Duration) -> Option<RepositoryError> + Send + Sync>;
type FailAtOrAfterFn =
    Arc<dyn Fn(&str, DateTime<Utc>, u32) -> Option<RepositoryError> + Send + Sync>;
type FailByDateFn = Arc<dyn Fn(&str, NaiveDate) -> Option<RepositoryError> + Send + Sync>;

fn stub_not_found() -> RepositoryError {
    RepositoryError::NotFound("stub".into())
}

/// Configurable [`OptionsDataRepository`] test double (ADR-0005).
///
/// Unconfigured methods return `Err(RepositoryError::NotFound("stub"))`.
/// If `with_at_time` is configured and `with_at_time_within` is not,
/// `get_option_bars_at_time_within` forwards to the `at_time` handler.
#[derive(Clone, Default)]
pub struct StubOptionsRepo {
    bars: Option<OptionsBarsFn>,
    minute_bars: Option<OptionsBarsFn>,
    at_time: Option<OptionsAtTimeFn>,
    at_time_within: Option<OptionsWithinFn>,
    at_or_after: Option<OptionsAtOrAfterFn>,
    expirations: Option<ExpirationsFn>,
    strikes: Option<StrikesFn>,
}

impl StubOptionsRepo {
    pub fn new() -> Self {
        Self::default()
    }

    /// Return empty `Ok(Vec::new())` for list/snapshot reads; leave `at_or_after` unconfigured.
    pub fn empty() -> Self {
        Self::new()
            .with_bars(|_, _| Ok(Vec::new()))
            .with_minute_bars(|_, _| Ok(Vec::new()))
            .with_at_time(|_, _| Ok(Vec::new()))
            .with_expirations(|_, _| Ok(Vec::new()))
            .with_strikes(|_, _, _| Ok(Vec::new()))
    }

    /// Return `Err(make_err())` from every repository method.
    pub fn failing(make_err: impl Fn() -> RepositoryError + Send + Sync + 'static) -> Self {
        let make_err = Arc::new(make_err);
        let err_bars = Arc::clone(&make_err);
        let err_minute = Arc::clone(&make_err);
        let err_at_time = Arc::clone(&make_err);
        let err_within = Arc::clone(&make_err);
        let err_after = Arc::clone(&make_err);
        let err_exp = Arc::clone(&make_err);
        let err_strikes = make_err;
        Self::new()
            .with_bars(move |_, _| Err(err_bars()))
            .with_minute_bars(move |_, _| Err(err_minute()))
            .with_at_time(move |_, _| Err(err_at_time()))
            .with_at_time_within(move |_, _, _| Err(err_within()))
            .with_at_or_after(move |_, _, _| Err(err_after()))
            .with_expirations(move |_, _| Err(err_exp()))
            .with_strikes(move |_, _, _| Err(err_strikes()))
    }

    pub fn with_bars(
        mut self,
        f: impl Fn(&str, NaiveDate) -> Result<Vec<OptionBar>, RepositoryError> + Send + Sync + 'static,
    ) -> Self {
        self.bars = Some(Arc::new(f));
        self
    }

    pub fn with_minute_bars(
        mut self,
        f: impl Fn(&str, NaiveDate) -> Result<Vec<OptionBar>, RepositoryError> + Send + Sync + 'static,
    ) -> Self {
        self.minute_bars = Some(Arc::new(f));
        self
    }

    /// Serve a cloned static bar list from `get_option_bars` and `get_option_minute_bars`.
    pub fn with_static_bars(self, bars: Vec<OptionBar>) -> Self {
        let bars = Arc::new(bars);
        let for_daily = Arc::clone(&bars);
        let for_minute = bars;
        self.with_bars(move |_, _| Ok(for_daily.as_ref().clone()))
            .with_minute_bars(move |_, _| Ok(for_minute.as_ref().clone()))
    }

    pub fn with_at_time(
        mut self,
        f: impl Fn(&str, DateTime<Utc>) -> Result<Vec<OptionBar>, RepositoryError>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        self.at_time = Some(Arc::new(f));
        self
    }

    pub fn with_at_time_within(
        mut self,
        f: impl Fn(&str, DateTime<Utc>, Duration) -> Result<Vec<OptionBar>, RepositoryError>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        self.at_time_within = Some(Arc::new(f));
        self
    }

    pub fn with_at_or_after(
        mut self,
        f: impl Fn(&str, DateTime<Utc>, u32) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        self.at_or_after = Some(Arc::new(f));
        self
    }

    pub fn with_expirations(
        mut self,
        f: impl Fn(&str, NaiveDate) -> Result<Vec<NaiveDate>, RepositoryError> + Send + Sync + 'static,
    ) -> Self {
        self.expirations = Some(Arc::new(f));
        self
    }

    pub fn with_strikes(
        mut self,
        f: impl Fn(&str, NaiveDate, NaiveDate) -> Result<Vec<Strike>, RepositoryError>
            + Send
            + Sync
            + 'static,
    ) -> Self {
        self.strikes = Some(Arc::new(f));
        self
    }
}

#[async_trait]
impl OptionsDataRepository for StubOptionsRepo {
    async fn get_option_bars(
        &self,
        underlying: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        match &self.bars {
            Some(f) => f(underlying, date),
            None => Err(stub_not_found()),
        }
    }

    async fn get_option_minute_bars(
        &self,
        underlying: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        match &self.minute_bars {
            Some(f) => f(underlying, date),
            None => Err(stub_not_found()),
        }
    }

    async fn get_option_bars_at_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        match &self.at_time {
            Some(f) => f(underlying, target_time),
            None => Err(stub_not_found()),
        }
    }

    async fn get_option_bars_at_time_within(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_age: Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        if let Some(f) = &self.at_time_within {
            f(underlying, target_time, max_age)
        } else if let Some(f) = &self.at_time {
            f(underlying, target_time)
        } else {
            Err(stub_not_found())
        }
    }

    async fn get_option_bars_at_or_after_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_forward_minutes: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
        match &self.at_or_after {
            Some(f) => f(underlying, target_time, max_forward_minutes),
            None => Err(stub_not_found()),
        }
    }

    async fn get_available_expirations(
        &self,
        underlying: &str,
        as_of_date: NaiveDate,
    ) -> Result<Vec<NaiveDate>, RepositoryError> {
        match &self.expirations {
            Some(f) => f(underlying, as_of_date),
            None => Err(stub_not_found()),
        }
    }

    async fn get_available_strikes(
        &self,
        underlying: &str,
        expiration: NaiveDate,
        as_of_date: NaiveDate,
    ) -> Result<Vec<Strike>, RepositoryError> {
        match &self.strikes {
            Some(f) => f(underlying, expiration, as_of_date),
            None => Err(stub_not_found()),
        }
    }
}

/// Configurable [`EquityDataRepository`] test double (ADR-0005).
///
/// Unconfigured methods return `Err(RepositoryError::NotFound("stub"))`.
#[derive(Clone, Default)]
pub struct StubEquityRepo {
    spot: Option<EquitySpotFn>,
    bars: Option<EquityBarsFn>,
}

impl StubEquityRepo {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn constant_spot(spot: Decimal) -> Self {
        Self::new().with_spot(move |_, time| Ok(SpotPrice::new(spot, time)))
    }

    /// Return `Err(make_err())` from every repository method.
    pub fn failing(make_err: impl Fn() -> RepositoryError + Send + Sync + 'static) -> Self {
        let make_err = Arc::new(make_err);
        let err_spot = Arc::clone(&make_err);
        let err_bars = make_err;
        Self::new()
            .with_spot(move |_, _| Err(err_spot()))
            .with_bars(move |_, _| Err(err_bars()))
    }

    pub fn with_spot(
        mut self,
        f: impl Fn(&str, DateTime<Utc>) -> Result<SpotPrice, RepositoryError> + Send + Sync + 'static,
    ) -> Self {
        self.spot = Some(Arc::new(f));
        self
    }

    pub fn with_bars(
        mut self,
        f: impl Fn(&str, NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> + Send + Sync + 'static,
    ) -> Self {
        self.bars = Some(Arc::new(f));
        self
    }

    /// Serve daily closes keyed by Eastern date for both `get_spot_price` and `get_bars` (at 15:59 ET).
    pub fn with_daily_closes(self, closes_by_day: HashMap<NaiveDate, f64>) -> Self {
        let closes = Arc::new(closes_by_day);
        let for_spot = Arc::clone(&closes);
        let for_bars = closes;
        self.with_spot(move |_, time| {
            let date = time.with_timezone(&EASTERN).date_naive();
            let close = for_spot
                .get(&date)
                .copied()
                .ok_or_else(|| RepositoryError::NotFound(format!("no spot for {date}")))?;
            let value =
                Decimal::try_from(close).map_err(|e| RepositoryError::Parse(e.to_string()))?;
            Ok(SpotPrice::new(value, time))
        })
        .with_bars(move |_, date| {
            let close = for_bars
                .get(&date)
                .copied()
                .ok_or_else(|| RepositoryError::NotFound(format!("no bars for {date}")))?;
            let timestamp = eastern_to_utc(date, NaiveTime::from_hms_opt(15, 59, 0).unwrap());
            Ok(vec![EquityBar { close, timestamp }])
        })
    }
}

#[async_trait]
impl EquityDataRepository for StubEquityRepo {
    async fn get_spot_price(
        &self,
        symbol: &str,
        target_time: DateTime<Utc>,
    ) -> Result<SpotPrice, RepositoryError> {
        match &self.spot {
            Some(f) => f(symbol, target_time),
            None => Err(stub_not_found()),
        }
    }

    async fn get_bars(
        &self,
        symbol: &str,
        date: NaiveDate,
    ) -> Result<Vec<EquityBar>, RepositoryError> {
        match &self.bars {
            Some(f) => f(symbol, date),
            None => Err(stub_not_found()),
        }
    }
}

/// Wrapper around any [`OptionsDataRepository`] that injects faults on matching
/// requests while forwarding all other methods.
#[derive(Clone)]
pub struct FaultInjectingOptionsRepo<R> {
    inner: R,
    fail_bars: Option<FailByDateFn>,
    fail_at_time: Option<FailAtTimeFn>,
    fail_at_time_within: Option<FailAtTimeWithinFn>,
    fail_at_or_after: Option<FailAtOrAfterFn>,
}

impl<R> FaultInjectingOptionsRepo<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            fail_bars: None,
            fail_at_time: None,
            fail_at_time_within: None,
            fail_at_or_after: None,
        }
    }

    pub fn fail_bars(
        mut self,
        f: impl Fn(&str, NaiveDate) -> Option<RepositoryError> + Send + Sync + 'static,
    ) -> Self {
        self.fail_bars = Some(Arc::new(f));
        self
    }

    pub fn fail_at_time(
        mut self,
        f: impl Fn(&str, DateTime<Utc>) -> Option<RepositoryError> + Send + Sync + 'static,
    ) -> Self {
        self.fail_at_time = Some(Arc::new(f));
        self
    }

    pub fn fail_at_time_within(
        mut self,
        f: impl Fn(&str, DateTime<Utc>, Duration) -> Option<RepositoryError> + Send + Sync + 'static,
    ) -> Self {
        self.fail_at_time_within = Some(Arc::new(f));
        self
    }

    pub fn fail_at_or_after(
        mut self,
        f: impl Fn(&str, DateTime<Utc>, u32) -> Option<RepositoryError> + Send + Sync + 'static,
    ) -> Self {
        self.fail_at_or_after = Some(Arc::new(f));
        self
    }
}

#[async_trait]
impl<R: OptionsDataRepository> OptionsDataRepository for FaultInjectingOptionsRepo<R> {
    async fn get_option_bars(
        &self,
        underlying: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        if let Some(err) = self.fail_bars.as_ref().and_then(|f| f(underlying, date)) {
            return Err(err);
        }
        self.inner.get_option_bars(underlying, date).await
    }

    async fn get_option_minute_bars(
        &self,
        underlying: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        self.inner.get_option_minute_bars(underlying, date).await
    }

    async fn get_option_bars_at_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        if let Some(err) = self
            .fail_at_time
            .as_ref()
            .and_then(|f| f(underlying, target_time))
        {
            return Err(err);
        }
        self.inner
            .get_option_bars_at_time(underlying, target_time)
            .await
    }

    async fn get_option_bars_at_time_within(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_age: Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        if let Some(err) = self
            .fail_at_time_within
            .as_ref()
            .and_then(|f| f(underlying, target_time, max_age))
        {
            return Err(err);
        }
        self.inner
            .get_option_bars_at_time_within(underlying, target_time, max_age)
            .await
    }

    async fn get_option_bars_at_or_after_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_forward_minutes: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
        if let Some(err) = self
            .fail_at_or_after
            .as_ref()
            .and_then(|f| f(underlying, target_time, max_forward_minutes))
        {
            return Err(err);
        }
        self.inner
            .get_option_bars_at_or_after_time(underlying, target_time, max_forward_minutes)
            .await
    }

    async fn get_available_expirations(
        &self,
        underlying: &str,
        as_of_date: NaiveDate,
    ) -> Result<Vec<NaiveDate>, RepositoryError> {
        self.inner
            .get_available_expirations(underlying, as_of_date)
            .await
    }

    async fn get_available_strikes(
        &self,
        underlying: &str,
        expiration: NaiveDate,
        as_of_date: NaiveDate,
    ) -> Result<Vec<Strike>, RepositoryError> {
        self.inner
            .get_available_strikes(underlying, expiration, as_of_date)
            .await
    }
}

/// Wrapper around any [`EquityDataRepository`] that injects faults on matching
/// requests while forwarding all other methods.
#[derive(Clone)]
pub struct FaultInjectingEquityRepo<R> {
    inner: R,
    fail_spot: Option<FailAtTimeFn>,
    fail_bars: Option<FailByDateFn>,
}

impl<R> FaultInjectingEquityRepo<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            fail_spot: None,
            fail_bars: None,
        }
    }

    pub fn fail_spot(
        mut self,
        f: impl Fn(&str, DateTime<Utc>) -> Option<RepositoryError> + Send + Sync + 'static,
    ) -> Self {
        self.fail_spot = Some(Arc::new(f));
        self
    }

    pub fn fail_bars(
        mut self,
        f: impl Fn(&str, NaiveDate) -> Option<RepositoryError> + Send + Sync + 'static,
    ) -> Self {
        self.fail_bars = Some(Arc::new(f));
        self
    }
}

#[async_trait]
impl<R: EquityDataRepository> EquityDataRepository for FaultInjectingEquityRepo<R> {
    async fn get_spot_price(
        &self,
        symbol: &str,
        target_time: DateTime<Utc>,
    ) -> Result<SpotPrice, RepositoryError> {
        if let Some(err) = self.fail_spot.as_ref().and_then(|f| f(symbol, target_time)) {
            return Err(err);
        }
        self.inner.get_spot_price(symbol, target_time).await
    }

    async fn get_bars(
        &self,
        symbol: &str,
        date: NaiveDate,
    ) -> Result<Vec<EquityBar>, RepositoryError> {
        if let Some(err) = self.fail_bars.as_ref().and_then(|f| f(symbol, date)) {
            return Err(err);
        }
        self.inner.get_bars(symbol, date).await
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn earnings_event_builder_default_symbol() {
        let event = EarningsEventBuilder::default().build();
        assert_eq!(event.symbol, "TEST");
        assert_eq!(event.earnings_time, EarningsTime::AfterMarketClose);
        assert!(event.market_cap.is_none());
    }

    #[test]
    fn earnings_event_builder_fluent_setters() {
        let date = NaiveDate::from_ymd_opt(2025, 3, 15).unwrap();
        let event = EarningsEventBuilder::new("AAPL")
            .earnings_date(date)
            .earnings_time(EarningsTime::BeforeMarketOpen)
            .market_cap(500_000_000_000)
            .company_name("Apple Inc.")
            .build();

        assert_eq!(event.symbol, "AAPL");
        assert_eq!(event.earnings_date, date);
        assert_eq!(event.earnings_time, EarningsTime::BeforeMarketOpen);
        assert_eq!(event.market_cap, Some(500_000_000_000));
        assert_eq!(event.company_name, Some("Apple Inc.".to_string()));
    }

    #[test]
    fn trading_campaign_builder_default_symbol() {
        let campaign = TradingCampaignBuilder::default().build();
        assert_eq!(campaign.symbol, "TEST");
        assert_eq!(campaign.strategy, OptionStrategy::CalendarSpread);
        assert!(campaign.iron_butterfly_config.is_none());
        assert!(campaign.multi_leg_strategy_config.is_none());
        assert_eq!(campaign.trade_direction, TradeDirection::Short);
    }

    #[test]
    fn trading_campaign_builder_overrides() {
        let campaign = TradingCampaignBuilder::new("MSFT")
            .strategy(OptionStrategy::Straddle)
            .build();

        assert_eq!(campaign.symbol, "MSFT");
        assert_eq!(campaign.strategy, OptionStrategy::Straddle);
    }

    #[test]
    #[should_panic(expected = "symbol must not be empty")]
    fn earnings_event_builder_rejects_empty_symbol() {
        EarningsEventBuilder::new("").build();
    }

    #[test]
    #[should_panic(expected = "symbol must not be empty")]
    fn trading_campaign_builder_rejects_empty_symbol() {
        TradingCampaignBuilder::new("").build();
    }

    #[test]
    #[should_panic(expected = "end_date")]
    fn trading_campaign_builder_rejects_inverted_dates() {
        TradingCampaignBuilder::new("TEST")
            .start_date(NaiveDate::from_ymd_opt(2025, 12, 31).unwrap())
            .end_date(NaiveDate::from_ymd_opt(2025, 1, 1).unwrap())
            .build();
    }
}
