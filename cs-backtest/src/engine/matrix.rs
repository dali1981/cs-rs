//! Shared-snapshot multi-vehicle matrix backtest runner.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use chrono::NaiveDate;
use cs_domain::{
    count_degraded_enrichments, count_degraded_trades, EnrichmentDegradation, HedgeCapitalBasis,
    MarginConfig, ReadFailure, ReturnBasis, StructuredTrade, StructuredTradeResult,
    SurfaceFeatureSnapshot, TradableEvent,
};
use cs_position::validate_structured_entry;
use cs_pricing::composite_pricer::CompositePricing;
use cs_strategy::{
    extract_surface_features, ComposedStrategy, EntryMetrics, OptionsStrategy, SignalSpec,
    StrategyContext, VehicleBuilder, VehicleSpec,
};
use tracing::info;

use crate::backtest_use_case::{BacktestError, BacktestUseCase, TradeGenerationError};
use crate::runner::{
    drop_error, entry_price_per_contract, passes_market_rules, passes_trade_rules,
    prepare_density_entry_window, price_entry_with_fill_policy, simulate_and_finalize_trade,
    StepError, TradeExecutionOutcome,
};
use crate::trade_simulator::{PrepareError, TradeSimulator};

/// Aggregated results across a shared-snapshot `(signal × vehicles)` matrix run.
#[derive(Debug)]
pub struct MatrixBacktestResult {
    pub signal_name: String,
    pub vehicles: Vec<String>,
    pub results: Vec<StructuredTradeResult>,
    pub dropped_events: Vec<(String, TradeGenerationError)>,
    pub total_opportunities: usize,
    pub return_basis: ReturnBasis,
    pub margin_config: MarginConfig,
    pub hedge_capital_basis: HedgeCapitalBasis,
    pub hedge_margin_rate: f64,
}

impl MatrixBacktestResult {
    /// Count how many executed trades recorded each enrichment degradation tag.
    pub fn degraded_enrichment_counts(&self) -> BTreeMap<EnrichmentDegradation, usize> {
        count_degraded_enrichments(self.results.iter().map(|r| &r.degraded_enrichments))
    }

    /// Number of executed trades with at least one degraded optional enrichment.
    pub fn degraded_trade_count(&self) -> usize {
        count_degraded_trades(self.results.iter().map(|r| &r.degraded_enrichments))
    }
}

fn entry_iv_ratio_from_pricing(trade: &StructuredTrade, pricing: &CompositePricing) -> Option<f64> {
    if !trade.structure_kind.is_multi_expiry() {
        return None;
    }
    let front_expiry = trade.front_expiry()?;
    let back_expiry = trade.back_expiry()?;
    let mean_iv = |expiry: NaiveDate| -> Option<f64> {
        let mut sum = 0.0;
        let mut count = 0usize;
        for (leg, _) in &pricing.legs {
            if leg.expiration == expiry {
                if let Some(iv) = leg.iv.filter(|v| v.is_finite() && *v > 0.0) {
                    sum += iv;
                    count += 1;
                }
            }
        }
        if count == 0 {
            None
        } else {
            let mean = sum / count as f64;
            (mean.is_finite() && mean > 0.0).then_some(mean)
        }
    };
    let front = mean_iv(front_expiry)?;
    let back = mean_iv(back_expiry)?;
    let ratio = front / back;
    ratio.is_finite().then_some(ratio)
}

impl BacktestUseCase {
    /// Execute a structure-blind `SignalSpec` across multiple `VehicleSpec`s sharing
    /// the exact same loaded events, `PreparedData` snapshot, and market-rule check.
    pub async fn execute_vehicle_matrix(
        &self,
        signal: &SignalSpec,
        vehicles: &[VehicleSpec],
    ) -> Result<MatrixBacktestResult, BacktestError> {
        self.execute_structured_vehicles(signal, vehicles, None)
            .await
    }

    pub(crate) async fn execute_structured_vehicles(
        &self,
        signal: &SignalSpec,
        vehicles: &[VehicleSpec],
        entry_metrics_strategy: Option<&ComposedStrategy>,
    ) -> Result<MatrixBacktestResult, BacktestError> {
        let filtered_events = self
            .load_and_filter_events(&signal.rules, &signal.name)
            .await?;

        self.deps
            .expiries
            .validate()
            .map_err(BacktestError::Config)?;
        if self.deps.selector.is_delta_selector() {
            let unsupported: Vec<&str> = vehicles
                .iter()
                .filter(|v| v.kind != cs_domain::StructureKind::Calendar)
                .map(|v| v.id.as_str())
                .collect();
            if !unsupported.is_empty() {
                return Err(BacktestError::Config(format!(
                    "delta strike selection is only supported for calendar vehicles; unsupported: {}",
                    unsupported.join(", ")
                )));
            }
        }
        for vehicle in vehicles {
            for leg in &vehicle.legs {
                if self.deps.expiries.get(&leg.expiry).is_none() {
                    return Err(BacktestError::Config(format!(
                        "vehicle '{}' references unknown expiry slot '{}'",
                        vehicle.id, leg.expiry
                    )));
                }
            }
        }

        let pricer = self.base_pricer();
        let exec_config = &self.deps.exec_config;
        let selector = self.deps.selector.as_ref();
        let criteria = &self.deps.criteria;
        let expiries = &self.deps.expiries;
        let options_repo = Arc::clone(&self.options_repo);
        let equity_repo = Arc::clone(&self.equity_repo);

        let total_opportunities = filtered_events.len() * vehicles.len();
        let event_refs: Vec<&TradableEvent> = filtered_events.iter().collect();

        let per_event_outcomes =
            crate::batch::BatchRunner::try_run(&event_refs, self.deps.parallel, |tradable| {
                let tradable = *tradable;
                let options_repo = Arc::clone(&options_repo);
                let equity_repo = Arc::clone(&equity_repo);
                let pricer = &pricer;
                async move {
                    let event = &tradable.event;
                    let entry_time = tradable.entry_datetime();
                    let exit_time = tradable.exit_datetime();

                    let simulator = TradeSimulator::new(
                        options_repo.as_ref(),
                        equity_repo.as_ref(),
                        &event.symbol,
                        entry_time,
                        exit_time,
                        exec_config,
                    );

                    // 1. Prepare market snapshot ONCE per event.
                    let data = match simulator.prepare().await {
                        Ok(data) => data,
                        Err(PrepareError::Repository(rf)) => return Err(rf),
                        Err(err) => {
                            let details = err.to_string();
                            return Ok(vehicles
                                .iter()
                                .map(|v| {
                                    (
                                        v.id.clone(),
                                        TradeExecutionOutcome::Dropped(drop_error(
                                            event,
                                            "NO_MARKET_DATA",
                                            details.clone(),
                                            "data",
                                        )),
                                    )
                                })
                                .collect::<Vec<_>>());
                        }
                    };

                    // 2. Evaluate signal market rules ONCE per event.
                    if let Err(error) = passes_market_rules(&signal.rules, event, &data) {
                        return Ok(vehicles
                            .iter()
                            .map(|v| (v.id.clone(), TradeExecutionOutcome::Dropped(error.clone())))
                            .collect::<Vec<_>>());
                    }

                    // 3. Precompute optional FillPolicy::Density long-window snapshot ONCE per event.
                    let density_window = match prepare_density_entry_window(
                        &event.symbol,
                        pricer.inner().fill_policy(),
                        options_repo.as_ref(),
                        equity_repo.as_ref(),
                        event,
                        entry_time,
                    )
                    .await
                    {
                        Ok(window) => window,
                        Err(StepError::Fatal(rf)) => return Err(rf),
                        Err(StepError::Drop(error)) => {
                            return Ok(vehicles
                                .iter()
                                .map(|v| {
                                    (v.id.clone(), TradeExecutionOutcome::Dropped(error.clone()))
                                })
                                .collect::<Vec<_>>());
                        }
                    };
                    let active_surface = match &density_window {
                        None => Some(&data.surface),
                        Some((_, surface)) => surface.as_ref(),
                    };

                    // 4. Construct shared StrategyContext and resolve expiry slots ONCE per event.
                    let strat_ctx = StrategyContext::with_expiries(
                        event,
                        entry_time,
                        exit_time,
                        &data.spot,
                        &data.surface,
                        criteria,
                        expiries.clone(),
                    );
                    let resolved_expiries =
                        match VehicleBuilder::resolve_expiries(&strat_ctx, expiries) {
                            Ok(resolved) => resolved,
                            Err(err) => {
                                let details = err.to_string();
                                return Ok(vehicles
                                    .iter()
                                    .map(|v| {
                                        (
                                            v.id.clone(),
                                            TradeExecutionOutcome::Dropped(drop_error(
                                                event,
                                                "SELECTION_FAILED",
                                                details.clone(),
                                                "selection",
                                            )),
                                        )
                                    })
                                    .collect::<Vec<_>>());
                            }
                        };

                    let mut surface_cache: HashMap<
                        (Option<NaiveDate>, Option<NaiveDate>),
                        SurfaceFeatureSnapshot,
                    > = HashMap::new();
                    let mut outcomes = Vec::with_capacity(vehicles.len());

                    for vehicle in vehicles {
                        let trade = match VehicleBuilder::build_trade_with_expiries(
                            vehicle,
                            &strat_ctx,
                            selector,
                            &resolved_expiries,
                        ) {
                            Ok(trade) => trade,
                            Err(err) => {
                                outcomes.push((
                                    vehicle.id.clone(),
                                    TradeExecutionOutcome::Dropped(drop_error(
                                        event,
                                        "SELECTION_FAILED",
                                        err.to_string(),
                                        "selection",
                                    )),
                                ));
                                continue;
                            }
                        };

                        let expiry_key = (trade.front_expiry(), trade.back_expiry());
                        let surface_features = *surface_cache.entry(expiry_key).or_insert_with(
                            || match active_surface {
                                Some(surface) => extract_surface_features(
                                    &data.spot,
                                    surface,
                                    entry_time,
                                    Some(event.earnings_date),
                                    expiry_key.0,
                                    expiry_key.1,
                                ),
                                None => {
                                    let entry_date = entry_time.date_naive();
                                    SurfaceFeatureSnapshot {
                                        dte_front: expiry_key
                                            .0
                                            .map(|exp| (exp - entry_date).num_days() as i32),
                                        dte_back: expiry_key
                                            .1
                                            .map(|exp| (exp - entry_date).num_days() as i32),
                                        days_to_earnings: Some(
                                            (event.earnings_date - entry_date).num_days() as i32,
                                        ),
                                        ..SurfaceFeatureSnapshot::default()
                                    }
                                }
                            },
                        );

                        let (entry_pricing, entry_surface_time) =
                            match price_entry_with_fill_policy(
                                &trade,
                                pricer,
                                &data,
                                density_window.as_ref(),
                                options_repo.as_ref(),
                                equity_repo.as_ref(),
                                event,
                                entry_time,
                            )
                            .await
                            {
                                Ok(priced) => priced,
                                Err(StepError::Fatal(rf)) => return Err(rf),
                                Err(StepError::Drop(error)) => {
                                    outcomes.push((
                                        vehicle.id.clone(),
                                        TradeExecutionOutcome::Dropped(error),
                                    ));
                                    continue;
                                }
                            };

                        if let Err(err) =
                            validate_structured_entry(&trade, &entry_pricing, exec_config)
                        {
                            outcomes.push((
                                vehicle.id.clone(),
                                TradeExecutionOutcome::Dropped(drop_error(
                                    event,
                                    "ENTRY_VALIDATION_FAILED",
                                    err.to_string(),
                                    "entry",
                                )),
                            ));
                            continue;
                        }

                        let entry_price = entry_price_per_contract(&entry_pricing);
                        if let Err(error) = passes_trade_rules(&signal.rules, event, entry_price) {
                            outcomes
                                .push((vehicle.id.clone(), TradeExecutionOutcome::Dropped(error)));
                            continue;
                        }

                        if let Some(strategy) = entry_metrics_strategy {
                            let metrics = EntryMetrics {
                                success: true,
                                iv_ratio_entry: entry_iv_ratio_from_pricing(&trade, &entry_pricing),
                            };
                            if let Err(rej) = strategy.check_entry_metrics(&metrics) {
                                outcomes.push((
                                    vehicle.id.clone(),
                                    TradeExecutionOutcome::Dropped(drop_error(
                                        event,
                                        rej.reason,
                                        rej.details,
                                        rej.phase,
                                    )),
                                ));
                                continue;
                            }
                        }

                        let structure_kind = trade.structure_kind;
                        let outcome = simulate_and_finalize_trade(
                            trade.clone(),
                            pricer,
                            entry_pricing,
                            entry_surface_time,
                            &data,
                            Arc::clone(&options_repo),
                            Arc::clone(&equity_repo),
                            exec_config,
                            event,
                            entry_time,
                            exit_time,
                            structure_kind,
                        )
                        .await?;

                        let outcome = match outcome {
                            TradeExecutionOutcome::Executed(mut result) => {
                                result.signal_name = signal.name.clone();
                                result.surface_features = surface_features;
                                TradeExecutionOutcome::Executed(result)
                            }
                            other => other,
                        };

                        outcomes.push((vehicle.id.clone(), outcome));
                    }

                    Ok::<_, ReadFailure>(outcomes)
                }
            })
            .await?;

        let mut results = Vec::new();
        let mut dropped_events = Vec::new();
        for event_outcomes in per_event_outcomes {
            for (vehicle_id, outcome) in event_outcomes {
                match outcome {
                    TradeExecutionOutcome::Executed(result) => results.push(result),
                    TradeExecutionOutcome::Dropped(err) => dropped_events.push((vehicle_id, err)),
                }
            }
        }

        info!(
            signal = %signal.name,
            vehicles = vehicles.len(),
            total_opportunities,
            results_count = results.len(),
            dropped_count = dropped_events.len(),
            "Vehicle matrix backtest completed"
        );

        Ok(MatrixBacktestResult {
            signal_name: signal.name.clone(),
            vehicles: vehicles.iter().map(|v| v.id.clone()).collect(),
            results,
            dropped_events,
            total_opportunities,
            return_basis: self.deps.return_basis,
            margin_config: exec_config.margin_config.clone(),
            hedge_capital_basis: self.deps.hedge_capital_basis,
            hedge_margin_rate: self.deps.hedge_margin_rate,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use async_trait::async_trait;
    use chrono::{DateTime, Duration, Timelike, Utc};
    use cs_analytics::{bs_price, PricingModel};
    use cs_domain::strike_selection::ExpirationCriteria;
    use cs_domain::{
        AttributionConfig, CallPut, ConditionPricingConfig, DensityFill, EarningsEvent,
        EarningsRepository, EarningsTime, EquityBar, EquityDataRepository, FillPolicy,
        FilterCriteria, HedgeCapitalBasis, HedgeConfig, HedgeStrategy, MarginConfig, MarginMode,
        MarketRule, MarketTime, OptionBar, OptionsDataRepository, RepositoryError, RulesConfig,
        SpotPrice, Strike, TimingConfig, TradeResult, TradingCostConfig, TradingPeriodSpec,
        TradingRange, WingWidthSpec, DEFAULT_HEDGE_MARGIN_RATE,
    };
    use cs_position::{settlement::MinEntryCost, ExecutionConfig};
    use cs_strategy::{selection::ATMStrategy, RuleEvaluator};
    use rust_decimal::Decimal;

    use super::*;
    use crate::config::BacktestDependencies;
    use crate::engine::backtest_use_case::BacktestResult;
    use crate::engine::backtest_use_case::TradeResultMethods;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    struct SingleEventEarnings(Vec<EarningsEvent>);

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
    struct SyntheticMarket {
        spot: Decimal,
        exit_spot: Decimal,
        front_exp: NaiveDate,
        back_exp: NaiveDate,
        front_vol: f64,
        back_vol: f64,
        extra_expiry: Option<(NaiveDate, f64)>,
        entry_time: DateTime<Utc>,
        entry_chain_fetches: Arc<AtomicUsize>,
        entry_within_fetches: Arc<AtomicUsize>,
        entry_spot_fetches: Arc<AtomicUsize>,
    }

    impl SyntheticMarket {
        fn spot_at(&self, at_time: DateTime<Utc>) -> Decimal {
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

        fn build_chain(&self, at_time: DateTime<Utc>) -> Vec<OptionBar> {
            self.build_chain_for_strikes(at_time, &[85.0, 90.0, 95.0, 100.0, 105.0, 110.0, 115.0])
        }

        fn build_chain_for_strikes(
            &self,
            at_time: DateTime<Utc>,
            strikes: &[f64],
        ) -> Vec<OptionBar> {
            let spot_f64 =
                rust_decimal::prelude::ToPrimitive::to_f64(&self.spot_at(at_time)).unwrap_or(100.0);
            let bar_ts = at_time - Duration::minutes(1);
            let close = MarketTime::new(16, 0);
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
    impl OptionsDataRepository for SyntheticMarket {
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
        async fn get_available_expirations(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<NaiveDate>, RepositoryError> {
            let mut exps = vec![self.front_exp, self.back_exp];
            if let Some((extra, _)) = self.extra_expiry {
                exps.push(extra);
            }
            Ok(exps)
        }
        async fn get_available_strikes(
            &self,
            _: &str,
            _: NaiveDate,
            _: NaiveDate,
        ) -> Result<Vec<Strike>, RepositoryError> {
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

    fn test_timing_spec(timing: TimingConfig) -> TradingPeriodSpec {
        TradingPeriodSpec::CrossEarnings {
            entry_days_before: 1,
            exit_days_after: 1,
            entry_time: timing.entry_time(),
            exit_time: timing.exit_time(),
        }
    }

    fn make_use_case_with_fill(
        market: SyntheticMarket,
        event: EarningsEvent,
        exec_config: ExecutionConfig,
        fill_policy: FillPolicy,
    ) -> BacktestUseCase {
        let timing = TimingConfig::default();
        let timing_spec = test_timing_spec(timing);
        let dummy_strat = ComposedStrategy::new(
            SignalSpec::new("long_straddle", RuleEvaluator::new(RulesConfig::default())),
            VehicleSpec::parse("straddle-long", WingWidthSpec::Absolute(Decimal::ONE), None)
                .unwrap(),
        );
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        let deps = BacktestDependencies {
            strategy: dummy_strat,
            selector: Box::new(ATMStrategy::default()),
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
            Box::new(SingleEventEarnings(vec![event])),
            market.clone(),
            market,
            deps,
        )
    }

    fn make_use_case(
        market: SyntheticMarket,
        event: EarningsEvent,
        exec_config: ExecutionConfig,
    ) -> BacktestUseCase {
        make_use_case_with_fill(market, event, exec_config, FillPolicy::FixedWindow)
    }

    #[test]
    fn vehicle_matrix_shares_snapshot_and_populates_unhedged_attribution() {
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

        let entry_chain_fetches = Arc::new(AtomicUsize::new(0));
        let entry_spot_fetches = Arc::new(AtomicUsize::new(0));
        let market = SyntheticMarket {
            spot: Decimal::from(100),
            exit_spot: Decimal::from(100),
            front_exp: ymd(2025, 2, 25),
            back_exp: ymd(2025, 3, 25),
            front_vol: 0.40,
            back_vol: 0.30,
            extra_expiry: None,
            entry_time,
            entry_chain_fetches: Arc::clone(&entry_chain_fetches),
            entry_within_fetches: Arc::new(AtomicUsize::new(0)),
            entry_spot_fetches: Arc::clone(&entry_spot_fetches),
        };
        let exec_config = ExecutionConfig::new(Some(2.0))
            .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
            .with_margin_config(MarginConfig {
                mode: MarginMode::Off,
                ..MarginConfig::default()
            })
            .with_attribution(AttributionConfig {
                enabled: true,
                ..AttributionConfig::default()
            });
        let use_case = make_use_case(market, event, exec_config);

        let signal = SignalSpec::new(
            "organic_pre_earnings",
            RuleEvaluator::new(RulesConfig::default()),
        );
        let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
        let vehicles: Vec<VehicleSpec> = [
            "straddle-long",
            "butterfly-call-long",
            "iron-butterfly-short",
            "vertical-call-long",
            "calendar-call",
        ]
        .into_iter()
        .map(|id| VehicleSpec::parse(id, wing, None).unwrap())
        .collect();

        let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
            .expect("matrix run succeeds");

        assert_eq!(matrix.signal_name, "organic_pre_earnings");
        assert_eq!(matrix.total_opportunities, 5);
        assert_eq!(
            matrix.results.len(),
            5,
            "drops: {:?}",
            matrix.dropped_events
        );
        assert!(matrix.dropped_events.is_empty());

        // TradeSimulator::prepare runs ONCE across all 5 vehicles.
        assert_eq!(entry_chain_fetches.load(Ordering::SeqCst), 1);
        assert_eq!(entry_spot_fetches.load(Ordering::SeqCst), 1);

        let first_entry = matrix.results[0].entry_time;
        let first_spot = matrix.results[0].spot_at_entry;
        for res in &matrix.results {
            assert_eq!(res.entry_time, first_entry);
            assert_eq!(res.spot_at_entry, first_spot);
            assert_eq!(res.signal_name, "organic_pre_earnings");
            assert!(res.surface_features.atm_iv_front.is_some());
            assert!(res.surface_features.skew_25d_front.is_some());
            assert!(res.surface_features.butterfly_25d_front.is_some());
            assert!(res.hedge_position.is_none());
            assert!(res.hedge_pnl.is_none());
            assert!(res.total_pnl_with_hedge.is_none());
            assert!(
                res.position_attribution.is_some(),
                "unhedged daily attribution missing for {}",
                res.vehicle_id
            );
            assert_eq!(TradeResult::pnl(res), TradeResultMethods::pnl(res));
            assert!(!res.has_static_arb_violation, "{}", res.vehicle_id);
        }

        let cal = matrix
            .results
            .iter()
            .find(|r| r.vehicle_id == "calendar-call")
            .unwrap();
        assert!(cal.surface_features.atm_iv_back.is_some());
        assert!(cal.surface_features.iv_term_ratio.is_some());
        assert!(cal.weighted_vega.is_some());

        // accounting_statistics retains trades with missing capital_required_val so
        // Premium and overall trade counts stay accurate while CapitalRequired reports (1, 2).
        let mut missing_cap = matrix.results[0].clone();
        missing_cap.capital_required_val = None;
        missing_cap.pnl = Decimal::from(99999);
        let with_missing_bt = BacktestResult {
            results: vec![matrix.results[0].clone(), missing_cap],
            total_opportunities: 2,
            dropped_events: Vec::new(),
            return_basis: matrix.return_basis,
            margin_config: matrix.margin_config.clone(),
            hedge_capital_basis: matrix.hedge_capital_basis,
            hedge_margin_rate: matrix.hedge_margin_rate,
        };
        let cap_stats =
            with_missing_bt.accounting_statistics_for_basis(ReturnBasis::CapitalRequired);
        assert_eq!(cap_stats.total_trades, 2);
        assert_eq!(cap_stats.basis_coverage, (1, 2));
        let prem_stats = with_missing_bt.accounting_statistics_for_basis(ReturnBasis::Premium);
        assert_eq!(prem_stats.total_trades, 2);
        assert_eq!(prem_stats.basis_coverage, (2, 2));
    }

    #[test]
    fn vehicle_matrix_applies_each_structures_own_entry_floor() {
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 2, 11),
            EarningsTime::AfterMarketClose,
        );
        let timing = TimingConfig::default();
        let entry_time = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
            .discover_tradable_events(&[event.clone()], &test_timing_spec(timing))
            .pop()
            .unwrap()
            .entry_datetime();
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
            .with_min_entry_cost(MinEntryCost {
                calendar: Decimal::from(100),
                straddle: Decimal::ZERO,
                ..MinEntryCost::default()
            })
            .with_margin_config(MarginConfig {
                mode: MarginMode::Off,
                ..MarginConfig::default()
            });
        let use_case = make_use_case(market, event, exec_config);
        let signal = SignalSpec::new("floors", RuleEvaluator::new(RulesConfig::default()));
        let vehicles: Vec<VehicleSpec> = ["straddle-long", "calendar-call", "calendar-put"]
            .iter()
            .map(|id| VehicleSpec::parse(id, WingWidthSpec::Absolute(Decimal::ONE), None).unwrap())
            .collect();

        let result = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
            .expect("run succeeds");

        let traded: Vec<_> = result
            .results
            .iter()
            .map(|r| r.vehicle_id.as_str())
            .collect();
        assert_eq!(traded, ["straddle-long"]);
        let dropped: Vec<_> = result
            .dropped_events
            .iter()
            .map(|(vehicle, drop)| (vehicle.as_str(), drop.reason.as_str()))
            .collect();
        assert_eq!(
            dropped,
            [
                ("calendar-call", "ENTRY_VALIDATION_FAILED"),
                ("calendar-put", "ENTRY_VALIDATION_FAILED"),
            ]
        );
    }

    #[test]
    fn sign_inverted_vehicle_drops_without_affecting_siblings() {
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

        // Extreme inverted term structure makes long calendar net_cost < 0 (credit),
        // while straddle-long and vertical-call-long remain valid debits (> 0).
        let market = SyntheticMarket {
            spot: Decimal::from(100),
            exit_spot: Decimal::from(100),
            front_exp: ymd(2025, 2, 25),
            back_exp: ymd(2025, 3, 25),
            front_vol: 0.90,
            back_vol: 0.15,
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
            });
        let use_case = make_use_case(market, event, exec_config);

        let signal = SignalSpec::new("inverted_term", RuleEvaluator::new(RulesConfig::default()));
        let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
        let vehicles: Vec<VehicleSpec> = ["straddle-long", "calendar-call", "vertical-call-long"]
            .into_iter()
            .map(|id| VehicleSpec::parse(id, wing, None).unwrap())
            .collect();

        let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
            .expect("matrix run succeeds");

        assert_eq!(matrix.total_opportunities, 3);
        assert_eq!(matrix.results.len(), 2);
        assert_eq!(matrix.dropped_events.len(), 1);
        assert_eq!(matrix.dropped_events[0].0, "calendar-call");
        assert_eq!(matrix.dropped_events[0].1.reason, "ENTRY_VALIDATION_FAILED");
        assert_eq!(matrix.dropped_events[0].1.phase, "entry");
    }

    #[test]
    fn vehicle_matrix_density_fill_fetches_long_window_once() {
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

        let entry_within_fetches = Arc::new(AtomicUsize::new(0));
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
            entry_within_fetches: Arc::clone(&entry_within_fetches),
            entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
        };
        let exec_config = ExecutionConfig::new(Some(2.0))
            .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
            .with_margin_config(MarginConfig {
                mode: MarginMode::Off,
                ..MarginConfig::default()
            });
        let use_case = make_use_case_with_fill(
            market,
            event,
            exec_config,
            FillPolicy::Density(DensityFill::default()),
        );
        let signal = SignalSpec::new(
            "density_pre_earnings",
            RuleEvaluator::new(RulesConfig::default()),
        );
        let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
        let vehicles: Vec<VehicleSpec> = ["straddle-long", "vertical-call-long", "calendar-call"]
            .into_iter()
            .map(|id| VehicleSpec::parse(id, wing, None).unwrap())
            .collect();

        let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
            .expect("density matrix run succeeds");
        assert_eq!(
            matrix.results.len(),
            3,
            "drops: {:?}",
            matrix.dropped_events
        );
        assert_eq!(entry_within_fetches.load(Ordering::SeqCst), 1);
        for res in &matrix.results {
            assert!(res.surface_features.atm_iv_front.is_some());
        }
    }

    #[test]
    fn vehicle_matrix_hedged_run_keeps_hedged_attribution_and_applies_costs_and_market_rules() {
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
            exit_spot: Decimal::from(108),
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
        let hedge_cfg = HedgeConfig {
            strategy: HedgeStrategy::DeltaThreshold { threshold: 0.05 },
            transaction_cost_per_share: Decimal::new(1, 2),
            ..HedgeConfig::default()
        };
        let exec_config = ExecutionConfig::new(Some(2.0))
            .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
            .with_trading_costs(TradingCostConfig::fixed_per_leg(Decimal::new(1, 2)))
            .with_hedging(hedge_cfg)
            .with_attribution(AttributionConfig {
                enabled: true,
                ..AttributionConfig::default()
            })
            .with_margin_config(MarginConfig {
                mode: MarginMode::Off,
                ..MarginConfig::default()
            });
        let use_case = make_use_case(market, event.clone(), exec_config);

        let signal = SignalSpec::new("hedged_costs", RuleEvaluator::new(RulesConfig::default()));
        let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
        let vehicles: Vec<VehicleSpec> = ["vertical-call-long", "iron-butterfly-short"]
            .into_iter()
            .map(|id| VehicleSpec::parse(id, wing, None).unwrap())
            .collect();

        let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
            .expect("hedged matrix run succeeds");
        assert_eq!(
            matrix.results.len(),
            2,
            "drops: {:?}",
            matrix.dropped_events
        );

        let vert = matrix
            .results
            .iter()
            .find(|r| r.vehicle_id == "vertical-call-long")
            .unwrap();
        assert_eq!(vert.trading_costs, Decimal::from(4));
        assert_eq!(vert.pnl, vert.gross_pnl - Decimal::from(4));
        let pos = vert.hedge_position.as_ref().expect("hedge position kept");
        assert!(pos.rehedge_count() > 0);
        let hedge_pnl = vert.hedge_pnl.expect("hedge pnl present");
        assert_eq!(
            vert.total_pnl_with_hedge,
            Some(vert.pnl + hedge_pnl - pos.total_cost)
        );
        let attr = vert
            .position_attribution
            .as_ref()
            .expect("hedged attribution present");
        assert_ne!(
            attr.total_hedge_delta_pnl,
            Decimal::ZERO,
            "unhedged fallback must not overwrite hedged attribution"
        );

        let ib = matrix
            .results
            .iter()
            .find(|r| r.vehicle_id == "iron-butterfly-short")
            .unwrap();
        assert_eq!(ib.trading_costs, Decimal::from(8));
        assert_eq!(ib.pnl, ib.gross_pnl - Decimal::from(8));
        assert!(ib.cost_summary.is_some());

        // Shared market-rule rejection drops all vehicles after one snapshot fetch.
        let rule_chain_fetches = Arc::new(AtomicUsize::new(0));
        let rule_market = SyntheticMarket {
            spot: Decimal::from(100),
            exit_spot: Decimal::from(100),
            front_exp: ymd(2025, 2, 25),
            back_exp: ymd(2025, 3, 25),
            front_vol: 0.40,
            back_vol: 0.30,
            extra_expiry: None,
            entry_time,
            entry_chain_fetches: Arc::clone(&rule_chain_fetches),
            entry_within_fetches: Arc::new(AtomicUsize::new(0)),
            entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
        };
        let rule_use_case = make_use_case(
            rule_market,
            event,
            ExecutionConfig::new(Some(2.0)).with_margin_config(MarginConfig {
                mode: MarginMode::Off,
                ..MarginConfig::default()
            }),
        );
        let strict_signal = SignalSpec::new(
            "reject_high_iv",
            RuleEvaluator::new(
                RulesConfig::default().with_market_rule(MarketRule::MaxEntryIv { threshold: 0.10 }),
            ),
        );
        let rejected =
            tokio_test::block_on(rule_use_case.execute_vehicle_matrix(&strict_signal, &vehicles))
                .expect("market rule rejection run succeeds");
        assert!(rejected.results.is_empty());
        assert_eq!(rejected.dropped_events.len(), 2);
        assert_eq!(rule_chain_fetches.load(Ordering::SeqCst), 1);
        assert_eq!(
            rejected.dropped_events[0].1.reason,
            rejected.dropped_events[1].1.reason
        );
        assert_eq!(
            rejected.dropped_events[0].1.phase,
            rejected.dropped_events[1].1.phase
        );
    }

    #[test]
    fn vehicle_matrix_straddle_long_plus_short_equals_negative_commissions() {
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
            exit_spot: Decimal::from(108),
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
            .with_trading_costs(TradingCostConfig::Commission {
                per_contract: Decimal::new(65, 2),
                max_per_leg: None,
            })
            .with_margin_config(MarginConfig {
                mode: MarginMode::Off,
                ..MarginConfig::default()
            });
        let use_case = make_use_case(market, event, exec_config);

        let signal = SignalSpec::new(
            "commission_conservation",
            RuleEvaluator::new(RulesConfig::default()),
        );
        let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
        let vehicles: Vec<VehicleSpec> = ["straddle-long", "straddle-short"]
            .into_iter()
            .map(|id| VehicleSpec::parse(id, wing, None).unwrap())
            .collect();

        let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
            .expect("matrix run succeeds");
        assert_eq!(
            matrix.results.len(),
            2,
            "drops: {:?}",
            matrix.dropped_events
        );

        let long = matrix
            .results
            .iter()
            .find(|r| r.vehicle_id == "straddle-long")
            .unwrap();
        let short = matrix
            .results
            .iter()
            .find(|r| r.vehicle_id == "straddle-short")
            .unwrap();
        // 2 legs x 2 sides x 2 trades x $0.65 = $5.20
        assert_eq!(
            long.pnl + short.pnl,
            -(long.trading_costs + short.trading_costs)
        );
        assert_eq!(long.pnl + short.pnl, Decimal::new(-520, 2));
    }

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
        impl OptionsDataRepository for ExitCountingMarket {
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
            async fn get_available_expirations(
                &self,
                s: &str,
                d: NaiveDate,
            ) -> Result<Vec<NaiveDate>, RepositoryError> {
                self.inner.get_available_expirations(s, d).await
            }
            async fn get_available_strikes(
                &self,
                s: &str,
                e: NaiveDate,
                d: NaiveDate,
            ) -> Result<Vec<Strike>, RepositoryError> {
                self.inner.get_available_strikes(s, e, d).await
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
            async fn get_bars(
                &self,
                s: &str,
                d: NaiveDate,
            ) -> Result<Vec<EquityBar>, RepositoryError> {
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
                selector: Box::new(ATMStrategy::default()),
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
            impl OptionsDataRepository for SharedMarket {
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
                async fn get_available_expirations(
                    &self,
                    s: &str,
                    d: NaiveDate,
                ) -> Result<Vec<NaiveDate>, RepositoryError> {
                    self.0.get_available_expirations(s, d).await
                }
                async fn get_available_strikes(
                    &self,
                    s: &str,
                    e: NaiveDate,
                    d: NaiveDate,
                ) -> Result<Vec<Strike>, RepositoryError> {
                    self.0.get_available_strikes(s, e, d).await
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
                SharedMarket(Arc::clone(&market)),
                SharedMarket(market),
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
        let expected_total = res.total_pnl_with_hedge.unwrap_or(res.pnl);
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
            (sum_opt - res.pnl).abs() < Decimal::new(1, 5),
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
                selector: Box::new(ATMStrategy::default()),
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
                market.clone(),
                market,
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
                selector: Box::new(cs_strategy::selection::DeltaStrategy::fixed(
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
                m.clone(),
                m,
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
        let cal_put =
            VehicleSpec::parse("calendar-put", wing, None).expect("valid test vehicle spec");
        let cal_put_short =
            VehicleSpec::parse("calendar-put-short", wing, None).expect("valid test vehicle spec");
        let ok =
            tokio_test::block_on(make_delta_uc(market).execute_vehicle_matrix(
                &signal,
                &[cal_call, cal_call_short, cal_put, cal_put_short],
            ))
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
            selector: Box::new(ATMStrategy::default()),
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
            options_repo,
            market,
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
    impl OptionsDataRepository for CustomStrikeMarket {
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
        async fn get_available_expirations(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<NaiveDate>, RepositoryError> {
            self.inner
                .get_available_expirations("", ymd(2025, 2, 1))
                .await
        }
        async fn get_available_strikes(
            &self,
            _: &str,
            _: NaiveDate,
            _: NaiveDate,
        ) -> Result<Vec<Strike>, RepositoryError> {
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
            selector: Box::new(ATMStrategy::default()),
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
            market.clone(),
            market,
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
            assert_eq!(res.wing_width_abs, Some(Decimal::from(5)));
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
            assert_eq!(entry_bpr, cap, "Reg-T BPR parity for {}", res.vehicle_id);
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
            assert_eq!(res.wing_width_abs, Some(Decimal::from(15)));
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
                entry_bpr, cap,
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
}
