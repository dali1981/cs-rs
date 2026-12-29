//! Post-trade optional enrichment attachment for `StructuredTradeResult`.

use std::sync::Arc;

use chrono::{DateTime, Timelike, Utc};
use cs_domain::{
    CompositeTrade, EnrichmentDegradation, EquityDataRepository, HedgePosition, MarginMode,
    OptionChainRepository, SnapshotTimes, StructuredTradeResult, CONTRACT_MULTIPLIER,
};
use cs_position::{
    build_bpr_timeline, collect_daily_marks, compute_position_attribution, BprPricingContext,
    DailyMarksInput, ExecutionConfig,
};
use cs_pricing::composite_pricer::CompositePricer;

/// Attach the optional BPR timeline onto `result`, recording degradation tags on
/// partial or failed builds.
pub(crate) async fn attach_bpr_timeline<T>(
    result: &mut StructuredTradeResult,
    trade: &T,
    pricer: &CompositePricer,
    options_repo: &dyn OptionChainRepository,
    equity_repo: &dyn EquityDataRepository,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
    pricing_contexts: Option<&[BprPricingContext]>,
    exit_spot_error: Option<&str>,
    exec_config: &ExecutionConfig,
) where
    T: CompositeTrade + Clone + Send + Sync,
{
    if matches!(exec_config.margin_config.mode, MarginMode::Off) {
        return;
    }

    match build_bpr_timeline(
        trade,
        pricer,
        options_repo,
        equity_repo,
        entry_time,
        exit_time,
        result.hedge_position.as_ref(),
        pricing_contexts,
        &exec_config.margin_config,
    )
    .await
    {
        Ok(out) => {
            if let Some(timeline) = out.timeline {
                result.bpr_timeline = Some(timeline);
                if !out.failed_timestamps.is_empty() {
                    tracing::warn!(
                        symbol = %result.symbol,
                        failed_timestamps = out.failed_timestamps.len(),
                        "BPR timeline skipped one or more timestamps"
                    );
                }
                // A bad exit spot is marked even if the repository could supply one.
                if !out.failed_timestamps.is_empty() || exit_spot_error.is_some() {
                    result.record_degraded_enrichment(EnrichmentDegradation::BprTimelinePartial);
                }
            } else {
                tracing::warn!(
                    symbol = %result.symbol,
                    failed_timestamps = out.failed_timestamps.len(),
                    "BPR timeline produced no snapshots"
                );
                result.record_degraded_enrichment(EnrichmentDegradation::BprTimelineFailed);
            }
        }
        Err(err) => {
            tracing::warn!(error = %err, "BPR timeline build failed");
            result.record_degraded_enrichment(EnrichmentDegradation::BprTimelineFailed);
        }
    }
}

async fn attach_position_attribution<T>(
    result: &mut StructuredTradeResult,
    trade: &T,
    pricer: &CompositePricer,
    options_repo: Arc<dyn OptionChainRepository>,
    equity_repo: Arc<dyn EquityDataRepository>,
    scheduled_entry_time: DateTime<Utc>,
    scheduled_exit_time: DateTime<Utc>,
    exec_config: &ExecutionConfig,
) where
    T: CompositeTrade + Clone,
{
    let Some(attr_config) = exec_config
        .attribution_config
        .as_ref()
        .filter(|c| c.enabled)
    else {
        return;
    };

    let empty_hedge = HedgePosition::new();
    let hedge_pos = result.hedge_position.as_ref().unwrap_or(&empty_hedge);
    let total_pnl = result.total_pnl_with_hedge.unwrap_or(result.pnl);

    match compute_position_attribution(
        trade.clone(),
        hedge_pos,
        scheduled_entry_time,
        scheduled_exit_time,
        total_pnl.value(),
        attr_config,
        result.iv_entry,
        options_repo,
        equity_repo,
        CONTRACT_MULTIPLIER,
        pricer.inner().pricing_model(),
    )
    .await
    {
        Ok(attr) => {
            if attr.missing_days > 0 {
                result.record_degraded_enrichment(EnrichmentDegradation::AttributionPartial);
            }
            result.position_attribution = Some(attr);
        }
        Err(err) => {
            tracing::warn!(
                symbol = %result.symbol,
                error = %err,
                "Attribution computation failed"
            );
            result.record_degraded_enrichment(EnrichmentDegradation::AttributionFailed);
        }
    }
}

async fn attach_daily_marks<T>(
    result: &mut StructuredTradeResult,
    trade: &T,
    pricer: &CompositePricer,
    options_repo: &dyn OptionChainRepository,
    equity_repo: &dyn EquityDataRepository,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
    entry_spot: f64,
    exit_spot: f64,
    exec_config: &ExecutionConfig,
) where
    T: CompositeTrade + Send + Sync,
{
    if !exec_config.capture_daily_marks {
        return;
    }

    let (close_hour, close_minute) = exec_config
        .attribution_config
        .as_ref()
        .and_then(|cfg| cfg.snapshot_times.eastern_times().ok())
        .map(|(_, close)| (close.hour(), close.minute()))
        .unwrap_or((
            SnapshotTimes::DEFAULT_CLOSE_HOUR,
            SnapshotTimes::DEFAULT_CLOSE_MINUTE,
        ));

    let entry_net_cost = result.entry_net_cost;
    let exit_net_cost = result.exit_net_cost;
    let trading_costs = (exit_net_cost - entry_net_cost) - result.pnl;
    let input = DailyMarksInput {
        symbol: &result.symbol,
        entry_time,
        exit_time,
        entry_spot,
        exit_spot,
        entry_net_cost: entry_net_cost.value(),
        exit_net_cost: exit_net_cost.value(),
        trading_costs: trading_costs.value(),
        hedge_position: result.hedge_position.as_ref(),
        bpr_timeline: result.bpr_timeline.as_ref(),
        contract_multiplier: CONTRACT_MULTIPLIER,
        close_hour,
        close_minute,
    };

    match collect_daily_marks(trade, pricer, options_repo, equity_repo, input).await {
        Ok(output) => {
            if !output.missing_dates.is_empty() {
                tracing::warn!(
                    symbol = %result.symbol,
                    missing_days = output.missing_dates.len(),
                    "Daily MTM mark collection skipped missing intermediate trading day(s)"
                );
                result.record_degraded_enrichment(EnrichmentDegradation::DailyMarksPartial);
            }
            result.daily_marks = Some(output.snapshots);
        }
        Err(err) => {
            tracing::warn!(
                symbol = %result.symbol,
                error = %err,
                "Daily MTM mark collection failed"
            );
            result.record_degraded_enrichment(EnrichmentDegradation::DailyMarksFailed);
        }
    }
}

/// Timing, spot, and precomputed pricing context for post-trade enrichments.
pub(crate) struct PostTradeEnrichmentContext<'a> {
    pub(crate) bpr_contexts: &'a [BprPricingContext],
    pub(crate) bpr_exit_spot_error: Option<&'a str>,
    pub(crate) scheduled_entry_time: DateTime<Utc>,
    pub(crate) scheduled_exit_time: DateTime<Utc>,
    pub(crate) sim_entry_time: DateTime<Utc>,
    pub(crate) sim_exit_time: DateTime<Utc>,
    pub(crate) sim_entry_spot: f64,
    pub(crate) sim_exit_spot: f64,
}

/// Attach BPR timeline, daily P&L attribution, and daily MTM marks in dependency order.
///
/// Precondition: `result.hedge_position` and `result.total_pnl_with_hedge` (if hedged)
/// are already finalized. `daily_marks` runs last because it consumes `bpr_timeline`
/// and `hedge_position`.
pub(crate) async fn attach_post_trade_enrichments<T>(
    result: &mut StructuredTradeResult,
    trade: &T,
    pricer: &CompositePricer,
    options_repo: Arc<dyn OptionChainRepository>,
    equity_repo: Arc<dyn EquityDataRepository>,
    ctx: PostTradeEnrichmentContext<'_>,
    exec_config: &ExecutionConfig,
) where
    T: CompositeTrade + Clone + Send + Sync,
{
    attach_bpr_timeline(
        result,
        trade,
        pricer,
        options_repo.as_ref(),
        equity_repo.as_ref(),
        ctx.sim_entry_time,
        ctx.sim_exit_time,
        Some(ctx.bpr_contexts),
        ctx.bpr_exit_spot_error,
        exec_config,
    )
    .await;

    attach_position_attribution(
        result,
        trade,
        pricer,
        Arc::clone(&options_repo),
        Arc::clone(&equity_repo),
        ctx.scheduled_entry_time,
        ctx.scheduled_exit_time,
        exec_config,
    )
    .await;

    attach_daily_marks(
        result,
        trade,
        pricer,
        options_repo.as_ref(),
        equity_repo.as_ref(),
        ctx.sim_entry_time,
        ctx.sim_exit_time,
        ctx.sim_entry_spot,
        ctx.sim_exit_spot,
        exec_config,
    )
    .await;
}
