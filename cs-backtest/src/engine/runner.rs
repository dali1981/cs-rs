//! Trade lifecycle runner for `ComposedStrategy`.

use crate::backtest_use_case::TradeGenerationError;
use crate::engine::enrichment;
use chrono::{DateTime, Utc};
use cs_domain::*;
use cs_position::{
    simulate_with_hedging_prepriced, BprPricingContext, EntryPricingContext, ExecutableTrade,
    ExecutionConfig, HedgedSimulationOutput,
};
use cs_pricing::composite_pricer::{CompositePricer, CompositePricing};
use cs_strategy::market_snapshot::PreparedData;
use cs_strategy::rules::RuleEvaluator;
use rust_decimal::Decimal;
use std::sync::Arc;

/// What happened to one event. Every event that reaches execution is either
/// executed or dropped with a reason; nothing disappears (RS-1.2).
pub enum TradeExecutionOutcome<R> {
    Executed(R),
    Dropped(TradeGenerationError),
}

pub(crate) enum StepError {
    Drop(TradeGenerationError),
    Fatal(ReadFailure),
}

pub(crate) fn drop_error(
    event: &EarningsEvent,
    reason: &str,
    details: String,
    phase: &str,
) -> TradeGenerationError {
    TradeGenerationError {
        symbol: event.symbol.clone(),
        earnings_date: event.earnings_date,
        earnings_time: event.earnings_time,
        reason: reason.into(),
        details: Some(details),
        phase: phase.into(),
    }
}

pub(crate) fn passes_market_rules(
    rule_evaluator: &RuleEvaluator,
    event: &EarningsEvent,
    data: &PreparedData,
) -> Result<(), TradeGenerationError> {
    if !rule_evaluator.has_market_rules() {
        return Ok(());
    }

    match rule_evaluator.eval_market_rules_with_reason(event, data) {
        Ok(None) => Ok(()),
        Ok(Some(rule_name)) => Err(TradeGenerationError {
            symbol: event.symbol.clone(),
            earnings_date: event.earnings_date,
            earnings_time: event.earnings_time,
            reason: "MARKET_RULE_FAILED".into(),
            details: Some(format!("Rule: {}", rule_name)),
            phase: "filter".into(),
        }),
        Err(e) => Err(TradeGenerationError {
            symbol: event.symbol.clone(),
            earnings_date: event.earnings_date,
            earnings_time: event.earnings_time,
            reason: "MARKET_RULE_ERROR".into(),
            details: Some(e.to_string()),
            phase: "filter".into(),
        }),
    }
}

pub(crate) fn passes_trade_rules(
    rule_evaluator: &RuleEvaluator,
    event: &EarningsEvent,
    entry_price: Option<f64>,
) -> Result<(), TradeGenerationError> {
    if !rule_evaluator.has_trade_rules() {
        return Ok(());
    }
    let Some(entry_price) = entry_price else {
        return Err(TradeGenerationError {
            symbol: event.symbol.clone(),
            earnings_date: event.earnings_date,
            earnings_time: event.earnings_time,
            reason: "TRADE_RULE_FAILED".into(),
            details: Some("entry price is not representable".into()),
            phase: "filter".into(),
        });
    };

    match rule_evaluator.eval_trade_rules_with_reason(event, entry_price) {
        None => Ok(()),
        Some(rule_name) => Err(TradeGenerationError {
            symbol: event.symbol.clone(),
            earnings_date: event.earnings_date,
            earnings_time: event.earnings_time,
            reason: "TRADE_RULE_FAILED".into(),
            details: Some(format!(
                "Rule: {}, entry_price: {:.4}",
                rule_name, entry_price
            )),
            phase: "filter".into(),
        }),
    }
}

pub(crate) fn entry_price_per_contract(pricing: &CompositePricing) -> Option<f64> {
    pricing.net_cost.abs().to_per_contract().checked_to_f64()
}

fn build_bpr_contexts(
    entry_context: BprPricingContext,
    sim: &HedgedSimulationOutput<CompositePricing>,
) -> Vec<BprPricingContext> {
    let mut contexts = Vec::with_capacity(2);
    let entry_ts = entry_context.ts;
    contexts.push(entry_context);

    if sim.exit_time != entry_ts {
        let fallback_spot = contexts[0].spot;
        let exit_spot = Decimal::try_from(sim.exit_spot).unwrap_or(fallback_spot);
        contexts.push(BprPricingContext {
            ts: sim.exit_time,
            spot: exit_spot,
            pricing: sim.exit_pricing.clone(),
        });
    }

    contexts
}

pub(crate) async fn prepare_density_entry_window(
    symbol: &str,
    fill_policy: FillPolicy,
    options_repo: &dyn OptionChainRepository,
    equity_repo: &dyn EquityDataRepository,
    event: &EarningsEvent,
    entry_time: DateTime<Utc>,
) -> Result<Option<(Vec<OptionBar>, Option<cs_analytics::IVSurface>)>, StepError> {
    match fill_policy {
        FillPolicy::FixedWindow => Ok(None),
        FillPolicy::Density(fill) => {
            let chain = match options_repo
                .get_option_bars_at_time_within(
                    symbol,
                    entry_time,
                    chrono::Duration::minutes(fill.surface_window_minutes.into()),
                )
                .await
            {
                Ok(chain) => chain,
                Err(RepositoryError::NotFound(err)) => {
                    return Err(StepError::Drop(drop_error(
                        event,
                        "PRICING_FAILED",
                        err,
                        "entry",
                    )));
                }
                Err(err) => {
                    return Err(StepError::Fatal(ReadFailure::new(symbol, entry_time, err)))
                }
            };
            let surface = cs_pricing::iv_surface_builder::build_iv_surface_minute_aligned(
                &chain,
                equity_repo,
                symbol,
            )
            .await
            .map_err(StepError::Fatal)?;
            Ok(Some((chain, surface)))
        }
    }
}

pub(crate) async fn price_entry_with_fill_policy<T>(
    trade: &T,
    pricer: &CompositePricer,
    data: &PreparedData,
    long_window: Option<&(Vec<OptionBar>, Option<cs_analytics::IVSurface>)>,
    options_repo: &dyn OptionChainRepository,
    equity_repo: &dyn EquityDataRepository,
    event: &EarningsEvent,
    entry_time: DateTime<Utc>,
) -> Result<(CompositePricing, Option<DateTime<Utc>>), StepError>
where
    T: ExecutableTrade<Pricing = CompositePricing> + CompositeTrade,
{
    let (pricing_chain, pricing_surface) = match long_window {
        Some((chain, surface)) => (chain.as_slice(), surface.as_ref()),
        None => (data.entry_chain.as_slice(), Some(&data.surface)),
    };
    let Some(spot_f64) = data.spot.try_to_f64() else {
        return Err(StepError::Drop(drop_error(
            event,
            "PRICING_FAILED",
            "entry spot is not representable".to_string(),
            "entry",
        )));
    };
    let entry_pricing = match cs_pricing::price_trade_with_same_day_fallback(
        pricer,
        trade,
        cs_pricing::SameDayPricingInput {
            symbol: ExecutableTrade::symbol(trade).unwrap_or(&event.symbol),
            chain: pricing_chain,
            spot: spot_f64,
            timestamp: entry_time,
            iv_surface: pricing_surface,
        },
        options_repo,
        equity_repo,
    )
    .await
    {
        Ok(pricing) => pricing,
        Err(cs_pricing::PricingError::Repository(rf)) => {
            return Err(StepError::Fatal(rf));
        }
        Err(err) => {
            return Err(StepError::Drop(drop_error(
                event,
                "PRICING_FAILED",
                err.to_string(),
                "entry",
            )));
        }
    };

    Ok((entry_pricing, pricing_surface.map(|s| s.as_of_time())))
}

pub(crate) async fn simulate_and_finalize_trade<T>(
    trade: T,
    pricer: &CompositePricer,
    entry_pricing: CompositePricing,
    entry_surface_time: Option<DateTime<Utc>>,
    data: &PreparedData,
    options_repo: Arc<dyn OptionsDataRepository>,
    equity_repo: Arc<dyn EquityDataRepository>,
    exec_config: &ExecutionConfig,
    event: &EarningsEvent,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
    structure_kind: StructureKind,
) -> Result<TradeExecutionOutcome<StructuredTradeResult>, ReadFailure>
where
    T: ExecutableTrade<Pricing = CompositePricing, Result = StructuredTradeResult>
        + CompositeTrade
        + Clone
        + Send
        + Sync,
{
    let Some(spot_f64) = data.spot.try_to_f64() else {
        return Ok(TradeExecutionOutcome::Dropped(drop_error(
            event,
            "PRICING_FAILED",
            "entry spot is not representable".to_string(),
            "entry",
        )));
    };
    let bpr_entry_context = BprPricingContext {
        ts: entry_time,
        spot: data.spot.value,
        pricing: entry_pricing.clone(),
    };
    let entry_context = EntryPricingContext {
        pricing: entry_pricing,
        spot: spot_f64,
        surface_time: entry_surface_time,
    };
    let sim = match simulate_with_hedging_prepriced(
        &trade,
        pricer,
        options_repo.clone(),
        Arc::clone(&equity_repo),
        entry_time,
        exit_time,
        exec_config.hedge_config.as_ref(),
        entry_context,
    )
    .await
    {
        Ok(s) => s,
        Err(err) => match err.into_fatal_read_failure() {
            Ok(rf) => return Err(rf),
            Err(non_fatal) => {
                return Ok(TradeExecutionOutcome::Dropped(drop_error(
                    event,
                    "PRICING_FAILED",
                    non_fatal.to_string(),
                    "exit",
                )));
            }
        },
    };

    if let Some(reason) = sim.hedge_error {
        return Ok(TradeExecutionOutcome::Dropped(drop_error(
            event,
            "HEDGE_FAILED",
            reason,
            "hedge",
        )));
    }

    let bpr_contexts = build_bpr_contexts(bpr_entry_context, &sim);
    let mut result = trade.to_result(
        sim.entry_pricing.clone(),
        sim.exit_pricing.clone(),
        &cs_position::SimulationOutput::new(
            sim.entry_time,
            sim.exit_time,
            sim.entry_spot,
            sim.exit_spot,
            sim.entry_surface_time,
            sim.exit_surface_time,
        ),
        Some(event),
    );

    if exec_config.has_trading_costs() {
        exec_config.apply_trading_costs(
            &mut result,
            &sim.entry_pricing,
            &sim.exit_pricing,
            &event.symbol,
            sim.entry_spot,
            sim.exit_spot,
            sim.entry_time,
            sim.exit_time,
            structure_kind,
        );
    }

    if let Some(pos) = sim.hedge_position {
        let hedge_pnl = match pos.try_calculate_pnl(sim.exit_spot) {
            Ok(pnl) => pnl,
            Err(reason) => {
                return Ok(TradeExecutionOutcome::Dropped(drop_error(
                    event,
                    "HEDGE_FAILED",
                    reason,
                    "hedge",
                )));
            }
        };
        let total_pnl = TradeResult::pnl(&result) + hedge_pnl - pos.total_cost;
        result.apply_hedge_results(
            pos,
            PerContract::new(hedge_pnl),
            PerContract::new(total_pnl),
            None,
        );
    }

    enrichment::attach_post_trade_enrichments(
        &mut result,
        &trade,
        pricer,
        options_repo,
        equity_repo,
        enrichment::PostTradeEnrichmentContext {
            bpr_contexts: &bpr_contexts,
            scheduled_entry_time: entry_time,
            scheduled_exit_time: exit_time,
            sim_entry_time: sim.entry_time,
            sim_exit_time: sim.exit_time,
            sim_entry_spot: sim.entry_spot,
            sim_exit_spot: sim.exit_spot,
        },
        exec_config,
    )
    .await;

    Ok(TradeExecutionOutcome::Executed(result))
}

/// Price entry, validate entry, simulate with hedging, apply costs/BPR/attribution.
pub async fn execute_priced_trade<T>(
    trade: T,
    pricer: &CompositePricer,
    data: &PreparedData,
    rule_evaluator: &RuleEvaluator,
    options_repo: Arc<dyn OptionsDataRepository>,
    equity_repo: Arc<dyn EquityDataRepository>,
    exec_config: &ExecutionConfig,
    event: &EarningsEvent,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
) -> Result<TradeExecutionOutcome<StructuredTradeResult>, ReadFailure>
where
    T: ExecutableTrade<Pricing = CompositePricing, Result = StructuredTradeResult>
        + CompositeTrade
        + Clone
        + Send
        + Sync,
{
    let density_window = match prepare_density_entry_window(
        ExecutableTrade::symbol(&trade).unwrap_or(&event.symbol),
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
        Err(StepError::Drop(error)) => return Ok(TradeExecutionOutcome::Dropped(error)),
    };

    let (entry_pricing, entry_surface_time) = match price_entry_with_fill_policy(
        &trade,
        pricer,
        data,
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
        Err(StepError::Drop(error)) => return Ok(TradeExecutionOutcome::Dropped(error)),
    };

    if let Err(err) = trade.validate_entry(&entry_pricing, exec_config) {
        return Ok(TradeExecutionOutcome::Dropped(drop_error(
            event,
            "ENTRY_VALIDATION_FAILED",
            err.to_string(),
            "entry",
        )));
    }

    let entry_price = entry_price_per_contract(&entry_pricing);
    if let Err(error) = passes_trade_rules(rule_evaluator, event, entry_price) {
        return Ok(TradeExecutionOutcome::Dropped(error));
    }

    let structure_kind = trade.structure_kind();
    simulate_and_finalize_trade(
        trade,
        pricer,
        entry_pricing,
        entry_surface_time,
        data,
        options_repo,
        equity_repo,
        exec_config,
        event,
        entry_time,
        exit_time,
        structure_kind,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backtest_use_case::BacktestUseCase;
    use crate::config::{
        build_composed_strategy, compose_backtest_dependencies, BacktestConfig,
        BacktestDependencies, SpreadType,
    };
    use chrono::NaiveDate;
    use cs_analytics::PricingModel;
    use cs_domain::strike_selection::ExpirationCriteria;
    use cs_position::settlement::MinEntryCost;
    use cs_pricing::composite_pricer::CompositePricer;
    use cs_strategy::{
        ComposedStrategy, EntryMetrics, RuleEvaluator, SignalSpec, StrategyContext, VehicleBuilder,
        VehicleSpec,
    };

    #[test]
    fn test_composed_strategy_composition() {
        let config = BacktestConfig::default();
        let cal = build_composed_strategy(&config).unwrap();
        assert_eq!(cal.vehicle().id, "calendar-call");
        assert_eq!(cal.signal().name, "calendar_spread");

        let straddle_cfg = BacktestConfig {
            spread: SpreadType::Straddle,
            ..BacktestConfig::default()
        };
        let long_s = build_composed_strategy(&straddle_cfg).unwrap();
        assert_eq!(long_s.vehicle().id, "straddle-long");
        assert_eq!(long_s.signal().name, "long_straddle");

        let short_cfg = BacktestConfig {
            spread: SpreadType::ShortStraddle,
            ..BacktestConfig::default()
        };
        let short_s = build_composed_strategy(&short_cfg).unwrap();
        assert_eq!(short_s.vehicle().id, "straddle-short");
        assert_eq!(short_s.signal().name, "short_straddle");
    }

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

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
        let data = prepared_data(entry, &[ymd(2025, 1, 31), ymd(2025, 2, 14)]);
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 28),
            EarningsTime::BeforeMarketOpen,
        );
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        let selector = cs_strategy::selection::ATMStrategy::default();
        let ctx = StrategyContext::new(
            &event,
            entry,
            entry + chrono::Duration::days(2),
            &data.spot,
            &data.surface,
            &criteria,
        );

        for (configured, traded) in [
            (None, cs_domain::CallPut::Call),
            (Some(cs_domain::CallPut::Put), cs_domain::CallPut::Put),
        ] {
            let config = BacktestConfig {
                option_type: configured,
                ..BacktestConfig::default()
            };
            let strat = build_composed_strategy(&config).unwrap();
            let spread =
                VehicleBuilder::build_trade(strat.vehicle(), &ctx, &selector).expect("a calendar");
            assert_eq!(spread.legs_slice().len(), 2);
            assert!(spread
                .legs_slice()
                .iter()
                .all(|(l, _)| l.option_type == traded));
        }
    }

    fn calendar_strategy(min_iv_ratio: Option<f64>) -> ComposedStrategy {
        ComposedStrategy::new(
            SignalSpec::new(
                "calendar_spread",
                RuleEvaluator::new(RulesConfig::default()),
            ),
            VehicleSpec::parse("calendar-call", WingWidthSpec::Absolute(Decimal::ONE), None)
                .unwrap(),
        )
        .with_min_iv_ratio(min_iv_ratio)
    }

    #[test]
    fn calendar_filter_rejects_low_leg_ratio() {
        let strat = calendar_strategy(Some(1.2));
        let err = strat
            .check_entry_metrics(&EntryMetrics {
                success: true,
                iv_ratio_entry: Some(0.934),
            })
            .unwrap_err();
        assert_eq!(err.reason, "IV_RATIO_BELOW_MIN");
        assert_eq!(err.details, "iv_ratio_entry: 0.934");
    }

    #[test]
    fn calendar_filter_accepts_leg_ratio_at_or_above_min() {
        let strat = calendar_strategy(Some(1.2));
        assert!(strat
            .check_entry_metrics(&EntryMetrics {
                success: true,
                iv_ratio_entry: Some(1.2),
            })
            .is_ok());
        assert!(strat
            .check_entry_metrics(&EntryMetrics {
                success: true,
                iv_ratio_entry: Some(1.35),
            })
            .is_ok());
        let no_filter = calendar_strategy(None);
        assert!(no_filter
            .check_entry_metrics(&EntryMetrics {
                success: true,
                iv_ratio_entry: Some(0.934),
            })
            .is_ok());
    }

    #[test]
    fn calendar_filter_drops_trade_without_leg_ratio() {
        let strat = calendar_strategy(Some(1.2));
        let err = strat
            .check_entry_metrics(&EntryMetrics {
                success: true,
                iv_ratio_entry: None,
            })
            .unwrap_err();
        assert_eq!(err.reason, "IV_RATIO_UNAVAILABLE");
    }

    #[test]
    fn calendar_filter_keeps_failed_trade_for_its_own_reason() {
        let strat = calendar_strategy(Some(1.2));
        assert!(strat
            .check_entry_metrics(&EntryMetrics {
                success: false,
                iv_ratio_entry: None,
            })
            .is_ok());
    }

    #[derive(Clone)]
    struct FixedMarket {
        chain: Vec<OptionBar>,
        spot: Option<Decimal>,
        serves_exit: bool,
        within_missing: bool,
    }

    struct SingleEvent(EarningsEvent);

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

    fn not_found<T>() -> Result<T, RepositoryError> {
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

    fn execute_calendar(market: FixedMarket) -> TradeExecutionOutcome<StructuredTradeResult> {
        execute_calendar_with(market, ExecutionConfig::new(None))
    }

    fn execute_calendar_with(
        market: FixedMarket,
        exec_config: ExecutionConfig,
    ) -> TradeExecutionOutcome<StructuredTradeResult> {
        execute_calendar_with_fill(market, exec_config, FillPolicy::FixedWindow)
    }

    fn execute_calendar_with_fill(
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
            selector: Box::new(cs_strategy::selection::ATMStrategy::default()),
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
        let uc = BacktestUseCase::new(Box::new(SingleEvent(event)), market.clone(), market, deps);
        let res = tokio_test::block_on(uc.execute()).expect("execute succeeds");
        if let Some(trade) = res.results.into_iter().next() {
            TradeExecutionOutcome::Executed(trade)
        } else {
            TradeExecutionOutcome::Dropped(res.dropped_events.into_iter().next().unwrap())
        }
    }

    fn dropped_reason(outcome: TradeExecutionOutcome<StructuredTradeResult>) -> (String, String) {
        match outcome {
            TradeExecutionOutcome::Dropped(error) => {
                (error.reason, error.details.unwrap_or_default())
            }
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

    fn execute_under(fill_policy: FillPolicy, within_missing: bool) -> Option<(String, String)> {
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

    #[test]
    fn density_entry_needs_the_long_window_chain_and_legacy_does_not() {
        let density = FillPolicy::Density(DensityFill::default());
        assert_eq!(
            execute_under(density, true),
            Some(("PRICING_FAILED".to_string(), "entry".to_string()))
        );
        let with_chain = execute_under(density, false);
        assert!(
            !matches!(&with_chain, Some((_, phase)) if phase == "entry"),
            "{with_chain:?}"
        );
        let fixed_window = execute_under(FillPolicy::FixedWindow, true);
        assert!(
            !matches!(&fixed_window, Some((_, phase)) if phase == "entry"),
            "{fixed_window:?}"
        );
    }

    #[test]
    fn execute_common_drops_credit_calendar() {
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let market = FixedMarket {
            chain: chain(entry, &[(ymd(2025, 1, 31), 5.37), (ymd(2025, 2, 14), 2.54)]),
            spot: Some(Decimal::new(100, 0)),
            serves_exit: false,
            within_missing: false,
        };

        let (reason, details) =
            dropped_reason(execute_calendar_with(market, ExecutionConfig::new(None)));

        assert_eq!(reason, "ENTRY_VALIDATION_FAILED");
        assert!(details.contains("expected positive debit"), "{details}");
    }

    #[test]
    fn min_entry_cost_comes_from_the_config() {
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let market = || FixedMarket {
            chain: chain(entry, &[(ymd(2025, 1, 31), 0.18), (ymd(2025, 2, 14), 0.19)]),
            spot: Some(Decimal::new(100, 0)),
            serves_exit: false,
            within_missing: false,
        };
        let with_min = |min: Decimal| {
            ExecutionConfig::new(None).with_min_entry_cost(MinEntryCost::uniform(min))
        };

        let (reason, details) = dropped_reason(execute_calendar_with(
            market(),
            with_min(Decimal::new(5, 2)),
        ));
        assert_eq!(reason, "ENTRY_VALIDATION_FAILED");
        assert!(details.contains("too small"), "{details}");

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

    #[test]
    fn pricing_failure_is_dropped() {
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();
        let data = prepared_data(entry, &[]);
        let leg = |expiration| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::new(100, 0)).unwrap(),
                expiration,
                cs_domain::CallPut::Call,
            )
        };
        let trade = StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            cs_domain::CallPut::Call,
            vec![
                (leg(ymd(2025, 1, 31)), LegPosition::Short),
                (leg(ymd(2025, 2, 14)), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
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

        let outcome: TradeExecutionOutcome<StructuredTradeResult> =
            tokio_test::block_on(execute_priced_trade(
                trade,
                &CompositePricer::default(),
                &data,
                &RuleEvaluator::new(RulesConfig::default()),
                market.clone(),
                market,
                &ExecutionConfig::new(None),
                &event,
                entry,
                exit,
            ))
            .unwrap();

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
        use cs_domain::CallPut;
        use cs_pricing::spread_pricer::LegPricing;

        let leg = |expiration| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::new(100, 0)).unwrap(),
                expiration,
                CallPut::Call,
            )
        };
        let trade = StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(ymd(2025, 1, 31)), LegPosition::Short),
                (leg(ymd(2025, 2, 14)), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let no_iv = |cents, expiration| LegPricing {
            price: PerShare::new(Decimal::new(cents, 2)),
            iv: None,
            greeks: None,
            expiration,
            source: PriceSource::Print,
            conditions: Vec::new(),
        };
        let pricing = CompositePricing::from_legs(vec![
            (no_iv(200, ymd(2025, 1, 31)), LegPosition::Short),
            (no_iv(300, ymd(2025, 2, 14)), LegPosition::Long),
        ]);
        let hedge = hedge_with(DeltaComputation::EntryIV);
        let market = Arc::new(FixedMarket {
            chain: Vec::new(),
            spot: None,
            serves_exit: false,
            within_missing: false,
        });
        let at = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();

        let sim = tokio_test::block_on(simulate_with_hedging_prepriced(
            &trade,
            &CompositePricer::default(),
            market.clone(),
            market,
            at,
            at,
            Some(&hedge),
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
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let market = || FixedMarket {
            chain: chain(entry, &[(ymd(2025, 1, 31), 2.00), (ymd(2025, 2, 14), 3.00)]),
            spot: Some(Decimal::new(100, 0)),
            serves_exit: true,
            within_missing: false,
        };
        let hedged = |mode| ExecutionConfig::new(None).with_hedging(hedge_with(mode));

        match execute_calendar_with(market(), hedged(DeltaComputation::GammaApproximation)) {
            TradeExecutionOutcome::Executed(result) => assert!(result.success),
            TradeExecutionOutcome::Dropped(error) => {
                panic!("gamma hedge dropped: {} {:?}", error.reason, error.details)
            }
        }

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
        let deps = compose_backtest_dependencies(&config, "test").unwrap();
        let composite = CompositePricer::with_pricing_model(deps.pricing_model)
            .with_fill_policy(deps.fill_policy)
            .with_max_bar_age_minutes(deps.max_option_bar_age_minutes);
        assert_eq!(composite.inner().pricing_model(), PricingModel::StickyDelta);
    }

    #[test]
    fn straddle_respects_expiry_rule_min_entry_dte() {
        let sched = cs_domain::ExpirySchedule::single("main", cs_domain::ExpiryRule::new(7, 30, 0));
        let strat = ComposedStrategy::new(
            SignalSpec::new("long_straddle", RuleEvaluator::new(RulesConfig::default())),
            VehicleSpec::parse_for_schedule(
                "straddle-long",
                WingWidthSpec::Absolute(Decimal::ONE),
                None,
                &sched,
            )
            .unwrap(),
        );
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let data = prepared_data(entry, &[ymd(2025, 1, 31), ymd(2025, 2, 7)]);
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 28),
            EarningsTime::BeforeMarketOpen,
        );
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        let selector = cs_strategy::selection::ATMStrategy::default();
        let ctx = StrategyContext::with_expiries(
            &event,
            entry,
            entry + chrono::Duration::days(2),
            &data.spot,
            &data.surface,
            &criteria,
            sched,
        );

        let straddle =
            VehicleBuilder::build_trade(strat.vehicle(), &ctx, &selector).expect("a straddle");
        assert_eq!(straddle.front_expiry(), Some(ymd(2025, 2, 7)));
    }

    #[test]
    fn attribution_runs_mechanically_when_zero_rehedges_trigger() {
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let market = FixedMarket {
            chain: chain(entry, &[(ymd(2025, 1, 31), 2.00), (ymd(2025, 2, 14), 3.00)]),
            spot: Some(Decimal::new(100, 0)),
            serves_exit: true,
            within_missing: false,
        };
        // High delta threshold ensures hedging is enabled in config but 0 rehedges trigger
        let hedge_cfg = HedgeConfig {
            strategy: HedgeStrategy::DeltaThreshold { threshold: 100.0 },
            delta_computation: DeltaComputation::GammaApproximation,
            ..HedgeConfig::default()
        };
        let attr_cfg = AttributionConfig {
            enabled: true,
            vol_source: cs_domain::VolatilitySource::CurrentMarketIV,
            snapshot_times: cs_domain::SnapshotTimes::OpenClose,
        };
        let exec_config = ExecutionConfig::new(None)
            .with_hedging(hedge_cfg)
            .with_attribution(attr_cfg);

        match execute_calendar_with(market, exec_config) {
            TradeExecutionOutcome::Executed(result) => {
                assert!(result.success);
                let hedge = result
                    .hedge_position
                    .as_ref()
                    .expect("hedge position should be attached");
                assert_eq!(
                    hedge.rehedge_count(),
                    0,
                    "expected 0 rehedges for unhedged attribution test"
                );
                let attr = result
                    .position_attribution
                    .as_ref()
                    .expect("attribution must run mechanically even when rehedge_count == 0");
                assert!(!attr.daily.is_empty());
                assert_eq!(attr.total_hedge_delta_pnl, Decimal::ZERO);
                assert_eq!(attr.hedge_efficiency, 0.0);
                assert_eq!(attr.missing_days, 0);
            }
            TradeExecutionOutcome::Dropped(error) => {
                panic!(
                    "expected executed trade with attribution, got dropped: {} {:?}",
                    error.reason, error.details
                );
            }
        }
    }

    #[test]
    fn partial_entry_greeks_drop_gamma_hedged_trade_with_reason() {
        use cs_analytics::Greeks;
        use cs_domain::CallPut;
        use cs_pricing::spread_pricer::LegPricing;

        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 1, 28).and_hms_opt(15, 0, 0).unwrap().and_utc();
        let short_exp = ymd(2025, 1, 31);
        let long_exp = ymd(2025, 2, 14);
        let leg = |expiration| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::new(100, 0)).unwrap(),
                expiration,
                CallPut::Call,
            )
        };
        let trade = StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(short_exp), LegPosition::Short),
                (leg(long_exp), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let entry_pricing = CompositePricing::from_legs(vec![
            (
                LegPricing {
                    price: PerShare::new(Decimal::new(200, 2)),
                    iv: Some(0.30),
                    greeks: Some(Greeks {
                        delta: 0.5,
                        gamma: 0.02,
                        theta: -0.05,
                        vega: 0.1,
                        rho: 0.0,
                    }),
                    expiration: short_exp,
                    source: PriceSource::Print,
                    conditions: Vec::new(),
                },
                LegPosition::Short,
            ),
            (
                LegPricing {
                    price: PerShare::new(Decimal::new(300, 2)),
                    iv: None,
                    greeks: None,
                    expiration: long_exp,
                    source: PriceSource::Print,
                    conditions: Vec::new(),
                },
                LegPosition::Long,
            ),
        ]);
        let market = Arc::new(FixedMarket {
            chain: chain(entry, &[(short_exp, 2.00), (long_exp, 3.00)]),
            spot: Some(Decimal::new(100, 0)),
            serves_exit: true,
            within_missing: false,
        });
        let data = PreparedData {
            spot: SpotPrice::new(Decimal::new(100, 0), entry),
            surface: cs_analytics::IVSurface::new(
                Vec::new(),
                "TEST".into(),
                entry,
                Decimal::new(100, 0),
            ),
            entry_chain: chain(entry, &[(short_exp, 2.00), (long_exp, 3.00)]),
        };
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 28),
            EarningsTime::BeforeMarketOpen,
        );
        let exec_config = ExecutionConfig::new(None)
            .with_hedging(hedge_with(DeltaComputation::GammaApproximation));

        let outcome = tokio_test::block_on(simulate_and_finalize_trade(
            trade,
            &CompositePricer::default(),
            entry_pricing,
            Some(entry),
            &data,
            market.clone(),
            market,
            &exec_config,
            &event,
            entry,
            exit,
            StructureKind::Calendar,
        ))
        .unwrap();
        let (reason, details) = dropped_reason(outcome);
        assert_eq!(reason, "HEDGE_FAILED");
        assert!(
            details.contains("Greeks") || details.contains("delta"),
            "{details}"
        );
    }

    #[test]
    fn entry_iv_attribution_runs_for_hedged_trade() {
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let market = FixedMarket {
            chain: chain(entry, &[(ymd(2025, 1, 31), 2.00), (ymd(2025, 2, 14), 3.00)]),
            spot: Some(Decimal::new(100, 0)),
            serves_exit: true,
            within_missing: false,
        };
        let hedge_cfg = HedgeConfig {
            strategy: HedgeStrategy::DeltaThreshold { threshold: 100.0 },
            delta_computation: DeltaComputation::GammaApproximation,
            ..HedgeConfig::default()
        };
        let attr_cfg = AttributionConfig {
            enabled: true,
            vol_source: cs_domain::VolatilitySource::EntryIV,
            snapshot_times: cs_domain::SnapshotTimes::OpenClose,
        };
        let exec_config = ExecutionConfig::new(None)
            .with_hedging(hedge_cfg)
            .with_attribution(attr_cfg);

        match execute_calendar_with(market, exec_config) {
            TradeExecutionOutcome::Executed(result) => {
                assert!(result.success);
                let attr = result
                    .position_attribution
                    .as_ref()
                    .expect("EntryIV attribution should run for hedged trade");
                assert!(!attr.daily.is_empty());
                assert_eq!(attr.daily[0].vega_pnl, 0.0);
            }
            TradeExecutionOutcome::Dropped(error) => {
                panic!(
                    "expected executed trade with EntryIV attribution, got dropped: {} {:?}",
                    error.reason, error.details
                );
            }
        }
    }

    #[test]
    fn app13_degraded_bpr_attribution_and_daily_marks_are_recorded_on_result() {
        use cs_domain::testing::{StubEquityRepo, StubOptionsRepo};

        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 1, 30).and_hms_opt(20, 45, 0).unwrap().and_utc();
        let short_exp = ymd(2025, 2, 7);
        let long_exp = ymd(2025, 2, 21);
        let leg = |expiration| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::new(100, 0)).unwrap(),
                expiration,
                cs_domain::CallPut::Call,
            )
        };
        let trade = StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            cs_domain::CallPut::Call,
            vec![
                (leg(short_exp), LegPosition::Short),
                (leg(long_exp), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let bars = chain(entry, &[(short_exp, 2.00), (long_exp, 3.00)]);
        let pricer = CompositePricer::default();
        let entry_pricing = pricer.price(&trade, &bars, 100.0, entry, None).unwrap();
        let data = PreparedData {
            spot: SpotPrice::new(Decimal::new(100, 0), entry),
            surface: cs_analytics::IVSurface::new(
                Vec::new(),
                "TEST".into(),
                entry,
                Decimal::new(100, 0),
            ),
            entry_chain: bars.clone(),
        };
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 28),
            EarningsTime::BeforeMarketOpen,
        );
        let exec_config = ExecutionConfig::new(None)
            .with_margin_config(MarginConfig {
                mode: MarginMode::RegT,
                ..MarginConfig::default()
            })
            .with_hedging(HedgeConfig {
                strategy: HedgeStrategy::DeltaThreshold { threshold: 100.0 },
                delta_computation: DeltaComputation::GammaApproximation,
                ..HedgeConfig::default()
            })
            .with_attribution(AttributionConfig {
                enabled: true,
                vol_source: cs_domain::VolatilitySource::CurrentMarketIV,
                snapshot_times: cs_domain::SnapshotTimes::OpenClose,
            })
            .with_capture_daily_marks(true);
        let equity: Arc<dyn EquityDataRepository> =
            Arc::new(StubEquityRepo::constant_spot(Decimal::new(100, 0)));

        // Case 1: Intermediate day missing -> DailyMarksPartial + AttributionPartial
        let partial_bars = bars.clone();
        let partial_after = bars.clone();
        let missing_day = ymd(2025, 1, 28);
        let options_partial = Arc::new(
            StubOptionsRepo::new()
                .with_at_time(move |_, time| {
                    if time.date_naive() == missing_day {
                        not_found()
                    } else {
                        Ok(partial_bars.clone())
                    }
                })
                .with_at_or_after(move |_, time, _| Ok((partial_after.clone(), time))),
        );
        let outcome = tokio_test::block_on(simulate_and_finalize_trade(
            trade.clone(),
            &pricer,
            entry_pricing.clone(),
            Some(entry),
            &data,
            options_partial,
            Arc::clone(&equity),
            &exec_config,
            &event,
            entry,
            exit,
            StructureKind::Calendar,
        ))
        .unwrap();
        let TradeExecutionOutcome::Executed(res) = outcome else {
            let TradeExecutionOutcome::Dropped(err) = outcome else {
                unreachable!()
            };
            panic!(
                "expected executed trade (case 1), got drop: {} {:?}",
                err.reason, err.details
            );
        };
        assert!(
            res.degraded_enrichments
                .contains(&EnrichmentDegradation::AttributionPartial),
            "expected AttributionPartial in {:?}",
            res.degraded_enrichments
        );
        assert!(
            res.degraded_enrichments
                .contains(&EnrichmentDegradation::DailyMarksPartial),
            "expected DailyMarksPartial in {:?}",
            res.degraded_enrichments
        );
        let json = serde_json::to_value(&res).unwrap();
        let tags: Vec<String> = json["degraded_enrichments"]
            .as_array()
            .expect("degraded_enrichments must be serialized when non-empty")
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert!(
            tags.contains(&"attribution_partial".to_string()),
            "{tags:?}"
        );
        assert!(
            tags.contains(&"daily_marks_partial".to_string()),
            "{tags:?}"
        );

        // Case 2: All non-entry/exit option fetches fail -> AttributionFailed
        let failed_bars = bars.clone();
        let failed_after = bars.clone();
        let options_failed = Arc::new(
            StubOptionsRepo::new()
                .with_at_time(move |_, time| {
                    if time != entry && time != exit {
                        Err(RepositoryError::NotFound("no intermediate chain".into()))
                    } else {
                        Ok(failed_bars.clone())
                    }
                })
                .with_at_or_after(move |_, time, _| Ok((failed_after.clone(), time))),
        );
        let outcome2 = tokio_test::block_on(simulate_and_finalize_trade(
            trade.clone(),
            &pricer,
            entry_pricing.clone(),
            Some(entry),
            &data,
            options_failed,
            equity,
            &exec_config,
            &event,
            entry,
            exit,
            StructureKind::Calendar,
        ))
        .unwrap();
        let TradeExecutionOutcome::Executed(res2) = outcome2 else {
            let TradeExecutionOutcome::Dropped(err) = outcome2 else {
                unreachable!()
            };
            panic!(
                "expected executed trade (case 2), got drop: {} {:?}",
                err.reason, err.details
            );
        };
        assert!(
            res2.degraded_enrichments
                .contains(&EnrichmentDegradation::AttributionFailed),
            "expected AttributionFailed in {:?}",
            res2.degraded_enrichments
        );
        let json2 = serde_json::to_value(&res2).unwrap();
        let tags2: Vec<String> = json2["degraded_enrichments"]
            .as_array()
            .expect("degraded_enrichments must be serialized when attribution fails")
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect();
        assert!(
            tags2.contains(&"attribution_failed".to_string()),
            "{tags2:?}"
        );

        // Case 3: BPR build skips a hedge timestamp where options fail -> BprTimelinePartial
        let hedge_ts = ymd(2025, 1, 28).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let bpr_bars = bars.clone();
        let bpr_after = bars;
        let bpr_options = StubOptionsRepo::new()
            .with_at_time(move |_, time| {
                if time == hedge_ts {
                    Err(RepositoryError::Storage("bpr options failure".into()))
                } else {
                    Ok(bpr_bars.clone())
                }
            })
            .with_at_or_after(move |_, time, _| Ok((bpr_after.clone(), time)));
        let bpr_equity = StubEquityRepo::new().with_spot(move |_, time| {
            let spot = if time == hedge_ts {
                Decimal::new(115, 0)
            } else {
                Decimal::new(100, 0)
            };
            Ok(SpotPrice::new(spot, time))
        });
        let mut hedge = HedgePosition::new();
        hedge.add_hedge(HedgeAction {
            timestamp: hedge_ts,
            shares: -10,
            spot_price: 115.0,
            delta_before: 0.1,
            delta_after: 0.0,
            cost: Decimal::ZERO,
        });
        let mut bpr_res = res;
        bpr_res.degraded_enrichments.clear();
        bpr_res.hedge_position = Some(hedge);
        tokio_test::block_on(enrichment::attach_bpr_timeline(
            &mut bpr_res,
            &trade,
            &pricer,
            &bpr_options,
            &bpr_equity,
            entry,
            exit,
            None,
            &exec_config,
        ));
        assert!(
            bpr_res
                .degraded_enrichments
                .contains(&EnrichmentDegradation::BprTimelinePartial),
            "expected BprTimelinePartial in {:?}",
            bpr_res.degraded_enrichments
        );
    }

    #[test]
    fn unhedged_simulate_and_finalize_runs_attribution_and_records_failure() {
        use cs_domain::testing::{StubEquityRepo, StubOptionsRepo};

        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 1, 30).and_hms_opt(20, 45, 0).unwrap().and_utc();
        let short_exp = ymd(2025, 2, 7);
        let long_exp = ymd(2025, 2, 21);
        let leg = |expiration| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::new(100, 0)).unwrap(),
                expiration,
                cs_domain::CallPut::Call,
            )
        };
        let trade = StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            cs_domain::CallPut::Call,
            vec![
                (leg(short_exp), LegPosition::Short),
                (leg(long_exp), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let bars = chain(entry, &[(short_exp, 2.00), (long_exp, 3.00)]);
        let pricer = CompositePricer::default();
        let entry_pricing = pricer.price(&trade, &bars, 100.0, entry, None).unwrap();
        let data = PreparedData {
            spot: SpotPrice::new(Decimal::new(100, 0), entry),
            surface: cs_analytics::IVSurface::new(
                Vec::new(),
                "TEST".into(),
                entry,
                Decimal::new(100, 0),
            ),
            entry_chain: bars.clone(),
        };
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 28),
            EarningsTime::BeforeMarketOpen,
        );
        let exec_config = ExecutionConfig::new(None)
            .with_margin_config(MarginConfig {
                mode: MarginMode::Off,
                ..MarginConfig::default()
            })
            .with_attribution(AttributionConfig {
                enabled: true,
                vol_source: cs_domain::VolatilitySource::CurrentMarketIV,
                snapshot_times: cs_domain::SnapshotTimes::OpenClose,
            });
        let equity: Arc<dyn EquityDataRepository> =
            Arc::new(StubEquityRepo::constant_spot(Decimal::new(100, 0)));

        // Healthy unhedged attribution populates position_attribution.
        let ok_bars = bars.clone();
        let ok_after = bars.clone();
        let ok_options = Arc::new(
            StubOptionsRepo::new()
                .with_at_time(move |_, _| Ok(ok_bars.clone()))
                .with_at_or_after(move |_, time, _| Ok((ok_after.clone(), time))),
        );
        let TradeExecutionOutcome::Executed(ok_res) =
            tokio_test::block_on(simulate_and_finalize_trade(
                trade.clone(),
                &pricer,
                entry_pricing.clone(),
                Some(entry),
                &data,
                ok_options,
                Arc::clone(&equity),
                &exec_config,
                &event,
                entry,
                exit,
                StructureKind::Calendar,
            ))
            .unwrap()
        else {
            panic!("expected executed unhedged trade with attribution");
        };
        assert!(ok_res.hedge_position.is_none());
        let attr = ok_res
            .position_attribution
            .as_ref()
            .expect("unhedged attribution should populate directly in runner");
        assert!(!attr.daily.is_empty());
        assert!(ok_res.degraded_enrichments.is_empty());

        // Storage failure during attribution records AttributionFailed on unhedged result.
        let fail_after = bars;
        let fail_options = Arc::new(
            StubOptionsRepo::new()
                .with_at_time(move |_, _| Err(RepositoryError::Storage("corrupt options".into())))
                .with_at_or_after(move |_, time, _| Ok((fail_after.clone(), time))),
        );
        let TradeExecutionOutcome::Executed(fail_res) =
            tokio_test::block_on(simulate_and_finalize_trade(
                trade,
                &pricer,
                entry_pricing,
                Some(entry),
                &data,
                fail_options,
                equity,
                &exec_config,
                &event,
                entry,
                exit,
                StructureKind::Calendar,
            ))
            .unwrap()
        else {
            panic!("expected executed unhedged trade with degraded attribution");
        };
        assert!(fail_res.hedge_position.is_none());
        assert!(fail_res.position_attribution.is_none());
        assert_eq!(
            fail_res.degraded_enrichments,
            std::collections::BTreeSet::from([EnrichmentDegradation::AttributionFailed])
        );
    }

    /// Spot differs at the option print minute, so sticky strike and sticky moneyness disagree.
    struct SpotAtPrint(DateTime<Utc>);

    #[async_trait::async_trait]
    impl EquityDataRepository for SpotAtPrint {
        async fn get_spot_price(
            &self,
            _: &str,
            time: DateTime<Utc>,
        ) -> Result<SpotPrice, RepositoryError> {
            let spot = if time == self.0 { 98 } else { 100 };
            Ok(SpotPrice::new(Decimal::new(spot, 0), time))
        }
        async fn get_bars(&self, _: &str, _: NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> {
            not_found()
        }
    }

    #[test]
    fn attribution_follows_the_run_pricing_model() {
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();
        let printed = ymd(2025, 1, 27).and_hms_opt(14, 30, 0).unwrap().and_utc();
        let (front, back) = (ymd(2025, 1, 31), ymd(2025, 2, 14));
        // Traded strike (100) prints first; the 95 strike prints a minute later at another spot.
        let later = printed + chrono::Duration::minutes(1);
        let skewed = [
            (95, front, 6.0, later),
            (100, front, 2.0, printed),
            (95, back, 7.5, later),
            (100, back, 3.5, printed),
        ]
        .map(|(strike, expiration, close, at)| OptionBar {
            strike: f64::from(strike),
            expiration,
            option_type: CallPut::Call,
            close: Some(close),
            timestamp: Some(at),
        })
        .to_vec();
        let leg = |expiration| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::new(100, 0)).unwrap(),
                expiration,
                CallPut::Call,
            )
        };
        let trade = StructuredTrade::new(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(front), LegPosition::Short),
                (leg(back), LegPosition::Long),
            ],
            None,
            false,
        )
        .unwrap();
        let exec_config = ExecutionConfig::new(None).with_attribution(AttributionConfig {
            enabled: true,
            vol_source: cs_domain::VolatilitySource::CurrentMarketIV,
            snapshot_times: cs_domain::SnapshotTimes::OpenClose,
        });

        let iv_open = |model: PricingModel| {
            let flat = FixedMarket {
                chain: chain(entry, &[(front, 2.00), (back, 3.00)]),
                spot: Some(Decimal::new(100, 0)),
                serves_exit: true,
                within_missing: false,
            };
            let TradeExecutionOutcome::Executed(mut result) = execute_calendar(flat.clone()) else {
                panic!("calendar should execute");
            };
            let market = FixedMarket {
                chain: skewed.clone(),
                ..flat
            };
            tokio_test::block_on(enrichment::attach_post_trade_enrichments(
                &mut result,
                &trade,
                &CompositePricer::with_pricing_model(model),
                Arc::new(market),
                Arc::new(SpotAtPrint(printed)),
                enrichment::PostTradeEnrichmentContext {
                    bpr_contexts: &[],
                    scheduled_entry_time: entry,
                    scheduled_exit_time: exit,
                    sim_entry_time: entry,
                    sim_exit_time: exit,
                    sim_entry_spot: 100.0,
                    sim_exit_spot: 100.0,
                },
                &exec_config,
            ));
            result.position_attribution.expect("attribution").daily[0].iv_open
        };

        let strike = iv_open(PricingModel::StickyStrike);
        let moneyness = iv_open(PricingModel::StickyMoneyness);
        assert!(
            (strike - moneyness).abs() > 1e-6,
            "sticky strike {strike} vs sticky moneyness {moneyness}"
        );
    }
}
