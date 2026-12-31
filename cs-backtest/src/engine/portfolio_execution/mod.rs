//! Chronological portfolio execution: one event-time clock driving the causal `Portfolio`.

use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, NaiveDate, Utc};
use cs_domain::datetime::EASTERN;
use cs_domain::portfolio::{EntryUnitSnapshot, TradeUnitSnapshot, UnitRiskMeasure};
use cs_domain::{StructuredTradeResult, TradableEvent};
use cs_position::sizing::{
    entry_snapshot_from_prepared, unit_snapshot_from_structured_result, PreparedEntrySnapshotInput,
};
use cs_strategy::{SignalSpec, VehicleSpec};
use rust_decimal::Decimal;

use crate::backtest_use_case::{BacktestError, BacktestUseCase, TradeGenerationError};
use crate::engine::matrix::event_execution::{EventExecutionContext, PreparedEntryCandidate};
use crate::portfolio::error::PortfolioError;
use crate::portfolio::metrics::{
    build_strategy_attributions, compute_realized_metrics, summarize_response_point,
};
use crate::portfolio::pnl::{classify_series_mode, TradeCostOverride};
use crate::portfolio::state::{
    EntryBudgetPolicy, PlannedStrategyEntry, Portfolio, UnresolvedExitInput,
};
use crate::portfolio::RiskTargetConfig;
use crate::runner::{drop_error, TradeExecutionOutcome};

mod clock;
mod config;
#[cfg(test)]
mod tests;

use clock::DayClock;
pub use config::{
    PortfolioAllocationMode, PortfolioBacktestResult, PortfolioExecutionConfig,
    PortfolioStrategyStream,
};

const SINGLE_STRATEGY_ID: &str = "strategy";

/// Everything one run accumulates beside the ledger.
#[derive(Default)]
struct RunLog {
    dropped_events: Vec<(String, TradeGenerationError)>,
    executed_results: Vec<StructuredTradeResult>,
    simulated: Vec<TradeUnitSnapshot>,
}

type Pending = HashMap<String, (usize, PreparedEntryCandidate)>;

/// Prepare every event firing at one instant and build its entry-only snapshots.
async fn prepare_entries(
    contexts: &[EventExecutionContext],
    events: Vec<(usize, TradableEvent)>,
    risk_free_rate: f64,
    log: &mut RunLog,
) -> Result<(Vec<(usize, EntryUnitSnapshot)>, Pending), BacktestError> {
    let mut snapshots = Vec::new();
    let mut pending = Pending::new();
    // shortcut: events sharing a timestamp are prepared one by one; run them through
    // `BatchRunner` if a portfolio run is ever too slow.
    for (stream, tradable) in events {
        let context = &contexts[stream];
        let prepared = context.prepare_event_entries(tradable).await?;
        log.dropped_events.extend(prepared.dropped);
        for candidate in prepared.candidates {
            let Some(entry_spot) = candidate.data.spot.try_to_f64() else {
                let error = drop_error(
                    &candidate.event,
                    "PRICING_FAILED",
                    "entry spot is not representable".to_string(),
                    "entry",
                );
                log.dropped_events.push((candidate.vehicle_id, error));
                continue;
            };
            let snapshot = entry_snapshot_from_prepared(PreparedEntrySnapshotInput {
                signal_name: &context.signal.name,
                trade: &candidate.trade,
                entry_pricing: &candidate.entry_pricing,
                event_symbol: &candidate.event.symbol,
                entry_time: candidate.entry_time,
                exit_time: candidate.exit_time,
                entry_spot,
                surface_features: &candidate.surface_features,
                risk_free_rate,
            });
            snapshot
                .validate()
                .map_err(|e| PortfolioError::InvalidInput(e.to_string()))?;
            let trade_id = snapshot.trade_id.clone();
            if pending
                .insert(trade_id.clone(), (stream, candidate))
                .is_some()
            {
                return Err(PortfolioError::DuplicateTradeId {
                    trade_id,
                    context: "portfolio execution entries",
                }
                .into());
            }
            snapshots.push((stream, snapshot));
        }
    }
    Ok((snapshots, pending))
}

/// Simulate a sized entry when its outcome is needed, and book it in the ledger.
async fn book_entry(
    pf: &mut Portfolio,
    context: &EventExecutionContext,
    candidate: PreparedEntryCandidate,
    ts: DateTime<Utc>,
    planned: PlannedStrategyEntry,
    config: &PortfolioExecutionConfig,
    log: &mut RunLog,
) -> Result<(), BacktestError> {
    let q = planned.sized.decision.final_contracts;
    // Rolling volatility learns from every clean candidate, so a skipped one is still simulated.
    let shadow_history = planned.sized.is_entry_clean
        && matches!(
            config.unit_risk_measure,
            UnitRiskMeasure::CausalRollingVol { .. }
        );
    if q == 0 && !shadow_history {
        pf.record_skipped_entry(ts, planned)?;
        return Ok(());
    }
    let symbol = candidate.event.symbol.clone();
    let vehicle_id = candidate.vehicle_id.clone();
    let scheduled_exit_time = candidate.exit_time;
    match context.simulate_prepared_entry(candidate).await? {
        TradeExecutionOutcome::Executed(result) => {
            let snapshot = unit_snapshot_from_structured_result(
                &result,
                config.hedge_capital_basis,
                config.hedge_margin_rate,
                config.risk_free_rate,
            )
            .map_err(PortfolioError::InvalidInput)?;
            snapshot.validate().map_err(PortfolioError::InvalidInput)?;
            let cost_override = TradeCostOverride {
                cost_stress: config.cost_stress.as_ref(),
                ..TradeCostOverride::NONE
            };
            pf.open_or_settle_position(ts, planned, &snapshot, &cost_override)?;
            log.simulated.push(snapshot);
            if q > 0 {
                log.executed_results.push(result);
            }
        }
        TradeExecutionOutcome::Dropped(error) if q > 0 => {
            pf.record_unresolved_exit(
                ts,
                planned,
                UnresolvedExitInput {
                    symbol,
                    vehicle_id,
                    scheduled_exit_time,
                    reason: error.reason,
                    details: error.details,
                    phase: error.phase,
                },
            )?;
        }
        TradeExecutionOutcome::Dropped(_) => pf.record_skipped_entry(ts, planned)?,
    }
    Ok(())
}

impl BacktestUseCase {
    /// Run the strategies chronologically against one capital pool. At each instant due exits
    /// settle first, then every entry is prepared and sized from entry-time data only, and only
    /// then are the sized trades simulated.
    pub async fn execute_portfolio(
        &self,
        strategies: &[PortfolioStrategyStream],
        config: &PortfolioExecutionConfig,
    ) -> Result<PortfolioBacktestResult, BacktestError> {
        config.validate(strategies)?;
        for stream in strategies {
            self.validate_vehicle_execution(&stream.vehicles)?;
        }
        let ids: Vec<&str> = strategies.iter().map(|s| s.strategy_id.as_str()).collect();
        let mut pf = Portfolio::new(config.initial_equity, &ids, config.portfolio_config())?;

        let mut entries: BTreeMap<DateTime<Utc>, Vec<(usize, TradableEvent)>> = BTreeMap::new();
        let mut contexts = Vec::with_capacity(strategies.len());
        let mut total_opportunities = 0;
        for (index, stream) in strategies.iter().enumerate() {
            let events = self
                .load_and_filter_events(&stream.signal.rules, &stream.signal.name)
                .await?;
            total_opportunities += events.len() * stream.vehicles.len();
            for event in events {
                entries
                    .entry(event.entry_datetime())
                    .or_default()
                    .push((index, event));
            }
            contexts.push(self.event_context(
                &stream.signal,
                &stream.vehicles,
                stream.entry_metrics_strategy.as_ref(),
            ));
        }

        let rebalances = match &config.mode {
            PortfolioAllocationMode::WeightedAllocation {
                rebalance_history, ..
            } => rebalance_history.clone(),
            PortfolioAllocationMode::SingleStrategy { .. } => Vec::new(),
        };
        let mut clock = DayClock::new(rebalances);
        let mut log = RunLog::default();
        let mut last_exit_date: Option<NaiveDate> = None;

        loop {
            let next_entry = entries.keys().next().copied();
            let next_exit = pf.next_exit_time();
            let Some(ts) = [next_entry, next_exit].into_iter().flatten().min() else {
                break;
            };
            let date = ts.with_timezone(&EASTERN).date_naive();
            if next_exit == Some(ts) {
                clock.advance(&mut pf, date)?;
                pf.settle_due_exits(ts)?;
            }
            let Some(events) = entries.remove(&ts) else {
                continue;
            };
            let (snapshots, mut pending) =
                prepare_entries(&contexts, events, config.risk_free_rate, &mut log).await?;
            if snapshots.is_empty() {
                continue;
            }
            clock.advance(&mut pf, date)?;

            let mut batches: BTreeMap<String, Vec<&EntryUnitSnapshot>> = BTreeMap::new();
            for (stream, snapshot) in &snapshots {
                batches
                    .entry(strategies[*stream].strategy_id.clone())
                    .or_default()
                    .push(snapshot);
                last_exit_date = last_exit_date.max(Some(snapshot.exit_date));
            }
            let budget = match &config.mode {
                PortfolioAllocationMode::SingleStrategy { policy } => {
                    EntryBudgetPolicy::SingleStrategy { policy }
                }
                PortfolioAllocationMode::WeightedAllocation {
                    rebalance_history: _,
                    target_ann_vol,
                    max_bpr_utilization,
                    max_single_trade_bpr_pct,
                    stress_to_sigma_divisor,
                    assumed_pairwise_corr,
                    max_contracts_per_trade,
                } => EntryBudgetPolicy::WeightedAllocation {
                    active_rebalance: clock.active(date),
                    target_ann_vol: *target_ann_vol,
                    max_bpr_utilization: *max_bpr_utilization,
                    max_single_trade_bpr_pct: *max_single_trade_bpr_pct,
                    stress_to_sigma_divisor: *stress_to_sigma_divisor,
                    assumed_pairwise_corr: *assumed_pairwise_corr,
                    max_contracts_per_trade: *max_contracts_per_trade,
                },
            };
            for planned in pf.size_entries(ts, &batches, &budget)? {
                let (stream, candidate) =
                    pending.remove(&planned.sized.trade_id).ok_or_else(|| {
                        PortfolioError::InvalidInput(format!(
                            "no prepared entry for trade '{}'",
                            planned.sized.trade_id
                        ))
                    })?;
                book_entry(
                    &mut pf,
                    &contexts[stream],
                    candidate,
                    ts,
                    planned,
                    config,
                    &mut log,
                )
                .await?;
            }
        }
        clock.finish(&mut pf, last_exit_date)?;

        let out = pf.into_output();
        let series_mode = classify_series_mode(&log.simulated, config.include_hedge_pnl);
        let summary = match &config.mode {
            PortfolioAllocationMode::SingleStrategy { policy } => Some(summarize_response_point(
                policy,
                config.initial_equity,
                out.final_equity,
                &out.equity_curve,
                &out.decisions,
                series_mode,
                out.unresolved_exits.len(),
            )?),
            PortfolioAllocationMode::WeightedAllocation { .. } => None,
        };
        Ok(PortfolioBacktestResult {
            initial_equity: config.initial_equity,
            final_equity: out.final_equity,
            realized_metrics: compute_realized_metrics(
                config.initial_equity,
                out.final_equity,
                &out.equity_curve,
            )?,
            attributions: build_strategy_attributions(
                &ids,
                &out.strategy_stats,
                config.initial_equity,
            )?,
            equity_curve: out.equity_curve,
            sized_trades: out.sized_trades,
            decisions: out.decisions,
            unresolved_exits: out.unresolved_exits,
            series_mode,
            summary,
            rebalance_history: clock.rebalances,
            executed_results: log.executed_results,
            dropped_events: log.dropped_events,
            total_opportunities,
        })
    }

    /// `execute_portfolio` for one signal under a Stage 2 risk-target configuration.
    pub async fn execute_signal_portfolio(
        &self,
        signal: &SignalSpec,
        vehicles: &[VehicleSpec],
        initial_equity: Decimal,
        config: &RiskTargetConfig,
    ) -> Result<PortfolioBacktestResult, BacktestError> {
        let stream = PortfolioStrategyStream::from_signal(
            SINGLE_STRATEGY_ID,
            signal.clone(),
            vehicles.to_vec(),
        );
        let config = PortfolioExecutionConfig::from_risk_target(initial_equity, config);
        self.execute_portfolio(&[stream], &config).await
    }
}
