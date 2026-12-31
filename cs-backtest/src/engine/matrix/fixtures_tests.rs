//! Shared synthetic market and use-case builders for the matrix tests.

use super::*;
use crate::config::BacktestDependencies;
use async_trait::async_trait;
use chrono::NaiveDate;
use chrono::{DateTime, Duration, Timelike, Utc};
use cs_analytics::{bs_price, PricingModel};
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::OptionDataPorts;
use cs_domain::{
    CallPut, ConditionPricingConfig, EarningsEvent, EarningsRepository, EquityBar,
    EquityDataRepository, FillPolicy, FilterCriteria, HedgeCapitalBasis, MarketTime, OptionBar,
    OptionBarRepository, OptionChainRepository, RepositoryError, RulesConfig, SpotPrice,
    TimingConfig, TradingPeriodSpec, TradingRange, WingWidthSpec, DEFAULT_HEDGE_MARGIN_RATE,
};
use cs_position::ExecutionConfig;
use cs_strategy::{selection::ATMStrategy, RuleEvaluator};
use rust_decimal::Decimal;
use std::sync::atomic::{AtomicUsize, Ordering};

pub(crate) fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

pub(crate) struct SingleEventEarnings(pub(crate) Vec<EarningsEvent>);

#[async_trait]
impl EarningsRepository for SingleEventEarnings {
    async fn load_earnings(
        &self,
        _start: NaiveDate,
        _end: NaiveDate,
        _symbols: Option<&[String]>,
    ) -> Result<Vec<EarningsEvent>, RepositoryError> {
        Ok(self.0.clone())
    }
}

#[derive(Clone)]
pub(crate) struct SyntheticMarket {
    pub(crate) spot: Decimal,
    pub(crate) exit_spot: Decimal,
    pub(crate) front_exp: NaiveDate,
    pub(crate) back_exp: NaiveDate,
    pub(crate) front_vol: f64,
    pub(crate) back_vol: f64,
    pub(crate) extra_expiry: Option<(NaiveDate, f64)>,
    pub(crate) entry_time: DateTime<Utc>,
    pub(crate) entry_chain_fetches: Arc<AtomicUsize>,
    pub(crate) entry_within_fetches: Arc<AtomicUsize>,
    pub(crate) entry_spot_fetches: Arc<AtomicUsize>,
}

impl SyntheticMarket {
    pub(crate) fn spot_at(&self, at_time: DateTime<Utc>) -> Decimal {
        if self.spot == self.exit_spot || at_time <= self.entry_time {
            return self.spot;
        }
        // Move halfway on intermediate days and full move by exit date so daily open->close moves.
        if at_time.hour() >= 15
            || at_time.date_naive() > self.entry_time.date_naive() + Duration::days(1)
        {
            self.exit_spot
        } else {
            (self.spot + self.exit_spot) / Decimal::from(2)
        }
    }

    pub(crate) fn build_chain(&self, at_time: DateTime<Utc>) -> Vec<OptionBar> {
        self.build_chain_for_strikes(at_time, &[85.0, 90.0, 95.0, 100.0, 105.0, 110.0, 115.0])
    }

    pub(crate) fn build_chain_for_strikes(
        &self,
        at_time: DateTime<Utc>,
        strikes: &[f64],
    ) -> Vec<OptionBar> {
        let spot_f64 =
            rust_decimal::prelude::ToPrimitive::to_f64(&self.spot_at(at_time)).unwrap_or(100.0);
        let bar_ts = at_time - Duration::minutes(1);
        let close = MarketTime::MARKET_CLOSE;
        let mut bars = Vec::new();
        let mut exps = vec![
            (self.front_exp, self.front_vol),
            (self.back_exp, self.back_vol),
        ];
        if let Some(extra) = self.extra_expiry {
            exps.push(extra);
        }
        for (exp, base_vol) in exps {
            let ttm = cs_pricing::iv_surface_builder::calculate_ttm(at_time, exp, &close);
            for &strike in strikes {
                let lm = (strike / spot_f64).ln();
                let iv = (base_vol - 0.10 * lm + 0.50 * lm * lm).max(0.05);
                for (is_call, cp) in [(true, CallPut::Call), (false, CallPut::Put)] {
                    let px = bs_price(spot_f64, strike, ttm.max(1e-4), iv, is_call, 0.05)
                        .expect("valid bs_price inputs");
                    bars.push(OptionBar {
                        strike,
                        expiration: exp,
                        option_type: cp,
                        close: Some(px),
                        timestamp: Some(bar_ts),
                    });
                }
            }
        }
        bars
    }
}

#[async_trait]
impl OptionChainRepository for SyntheticMarket {
    async fn get_option_bars_at_time(
        &self,
        _: &str,
        time: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        if time == self.entry_time {
            self.entry_chain_fetches.fetch_add(1, Ordering::SeqCst);
        }
        Ok(self.build_chain(time))
    }
    async fn get_option_bars_at_time_within(
        &self,
        _: &str,
        time: DateTime<Utc>,
        _: Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        if time == self.entry_time {
            self.entry_within_fetches.fetch_add(1, Ordering::SeqCst);
        }
        Ok(self.build_chain(time))
    }
    async fn get_option_bars_at_or_after_time(
        &self,
        _: &str,
        time: DateTime<Utc>,
        _: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
        Ok((self.build_chain(time), time))
    }
}

#[async_trait]
impl OptionBarRepository for SyntheticMarket {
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
impl EquityDataRepository for SyntheticMarket {
    async fn get_spot_price(
        &self,
        _: &str,
        time: DateTime<Utc>,
    ) -> Result<SpotPrice, RepositoryError> {
        if time == self.entry_time {
            self.entry_spot_fetches.fetch_add(1, Ordering::SeqCst);
        }
        Ok(SpotPrice::new(self.spot_at(time), time))
    }
    async fn get_bars(&self, _: &str, _: NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> {
        Err(RepositoryError::NotFound("unused".into()))
    }
}

pub(crate) fn test_timing_spec(timing: TimingConfig) -> TradingPeriodSpec {
    TradingPeriodSpec::CrossEarnings {
        entry_days_before: 1,
        exit_days_after: 1,
        entry_time: timing.entry_time(),
        exit_time: timing.exit_time(),
    }
}

pub(crate) fn make_use_case_with_fill(
    market: SyntheticMarket,
    event: EarningsEvent,
    exec_config: ExecutionConfig,
    fill_policy: FillPolicy,
) -> BacktestUseCase {
    make_use_case_over(
        vec![event],
        Arc::new(market),
        exec_config,
        fill_policy,
        test_timing_spec(TimingConfig::default()),
    )
}

/// A use case over any market that serves both option chains and spots.
pub(crate) fn make_use_case_over<M>(
    events: Vec<EarningsEvent>,
    market: Arc<M>,
    exec_config: ExecutionConfig,
    fill_policy: FillPolicy,
    timing_spec: TradingPeriodSpec,
) -> BacktestUseCase
where
    M: OptionChainRepository + OptionBarRepository + EquityDataRepository + 'static,
{
    let dummy_strat = ComposedStrategy::new(
        SignalSpec::new("long_straddle", RuleEvaluator::new(RulesConfig::default())),
        VehicleSpec::parse("straddle-long", WingWidthSpec::Absolute(Decimal::ONE), None).unwrap(),
    );
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let deps = BacktestDependencies {
        strategy: dummy_strat,
        selector: Arc::new(ATMStrategy::default()),
        exec_config,
        pricing_model: PricingModel::default(),
        fill_policy,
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
    BacktestUseCase::new(
        Box::new(SingleEventEarnings(events)),
        OptionDataPorts::from_combined(market.clone()),
        market,
        deps,
    )
}

pub(crate) fn make_use_case(
    market: SyntheticMarket,
    event: EarningsEvent,
    exec_config: ExecutionConfig,
) -> BacktestUseCase {
    make_use_case_with_fill(market, event, exec_config, FillPolicy::FixedWindow)
}
