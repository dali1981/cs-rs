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

mod entry_pricing;
mod rules;

#[cfg(test)]
mod bpr_context_tests;
#[cfg(test)]
mod enrichment_tests;
#[cfg(test)]
mod fixtures_tests;
#[cfg(test)]
mod hedging_tests;
#[cfg(test)]
mod lifecycle_tests;

pub(crate) use entry_pricing::{prepare_density_entry_window, price_entry_with_fill_policy};
pub(crate) use rules::{entry_price_per_contract, passes_market_rules, passes_trade_rules};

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

struct BprContextBuild {
    contexts: Vec<BprPricingContext>,
    exit_spot_error: Option<String>,
}

fn build_bpr_contexts(
    entry_context: BprPricingContext,
    sim: &HedgedSimulationOutput<CompositePricing>,
) -> BprContextBuild {
    let mut contexts = Vec::with_capacity(2);
    let mut exit_spot_error = None;
    let entry_ts = entry_context.ts;
    contexts.push(entry_context);

    if sim.exit_time != entry_ts {
        match Decimal::try_from(sim.exit_spot) {
            Ok(spot) => contexts.push(BprPricingContext {
                ts: sim.exit_time,
                spot,
                pricing: sim.exit_pricing.clone(),
            }),
            Err(err) => {
                exit_spot_error = Some(format!(
                    "exit spot {} is not representable as Decimal: {err}",
                    sim.exit_spot
                ));
            }
        }
    }

    BprContextBuild {
        contexts,
        exit_spot_error,
    }
}

pub(crate) async fn simulate_and_finalize_trade<T>(
    trade: T,
    pricer: &CompositePricer,
    entry_pricing: CompositePricing,
    entry_surface_time: Option<DateTime<Utc>>,
    data: &PreparedData,
    options: OptionDataPorts,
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
        options.clone(),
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

    let bpr = build_bpr_contexts(bpr_entry_context, &sim);
    if let Some(reason) = bpr.exit_spot_error.as_deref() {
        tracing::error!(
            symbol = %event.symbol,
            exit_time = %sim.exit_time,
            exit_spot = sim.exit_spot,
            error = %reason,
            "Failed to convert exit spot to Decimal for BPR context; omitting exit context"
        );
    }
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
        options.chain,
        equity_repo,
        enrichment::PostTradeEnrichmentContext {
            bpr_contexts: &bpr.contexts,
            bpr_exit_spot_error: bpr.exit_spot_error.as_deref(),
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
    options: OptionDataPorts,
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
        options.chain.as_ref(),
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
        options.chain.as_ref(),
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
        options,
        equity_repo,
        exec_config,
        event,
        entry_time,
        exit_time,
        structure_kind,
    )
    .await
}
