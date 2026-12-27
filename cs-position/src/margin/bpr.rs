//! BPR timeline computation for trades.

use chrono::{DateTime, Utc};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use std::collections::BTreeSet;

use cs_domain::{
    margin_engine_for_config, BprInputs, BprSnapshot, BprTimeline, CalendarSpreadResult,
    CalendarStraddleResult, CompositeTrade, EquityDataRepository, HedgeInput, HedgePosition,
    IronButterflyResult, MarginConfig, MarginMode, OptionLegInput, OptionRight,
    OptionsDataRepository, StraddleResult, StructuredTradeResult, TradeResult,
};

/// Result of attaching optional BPR timeline snapshots, including any skipped timestamps.
#[derive(Debug, Clone, Default)]
pub struct BprTimelineOutput {
    pub timeline: Option<BprTimeline>,
    pub failed_timestamps: Vec<(DateTime<Utc>, String)>,
}

use crate::settlement::{ExecutableTrade, ExecutionError};
use cs_pricing::composite_pricer::CompositePricing;
use cs_pricing::iv_surface_builder::build_iv_surface_minute_aligned;
use cs_pricing::TradePricer;

pub trait HasBprTimeline {
    fn bpr_timeline(&self) -> Option<&BprTimeline>;
    fn set_bpr_timeline(&mut self, timeline: Option<BprTimeline>);
}

impl HasBprTimeline for CalendarSpreadResult {
    fn bpr_timeline(&self) -> Option<&BprTimeline> {
        self.bpr_timeline.as_ref()
    }

    fn set_bpr_timeline(&mut self, timeline: Option<BprTimeline>) {
        self.bpr_timeline = timeline;
    }
}

impl HasBprTimeline for IronButterflyResult {
    fn bpr_timeline(&self) -> Option<&BprTimeline> {
        self.bpr_timeline.as_ref()
    }

    fn set_bpr_timeline(&mut self, timeline: Option<BprTimeline>) {
        self.bpr_timeline = timeline;
    }
}

impl HasBprTimeline for StraddleResult {
    fn bpr_timeline(&self) -> Option<&BprTimeline> {
        self.bpr_timeline.as_ref()
    }

    fn set_bpr_timeline(&mut self, timeline: Option<BprTimeline>) {
        self.bpr_timeline = timeline;
    }
}

impl HasBprTimeline for CalendarStraddleResult {
    fn bpr_timeline(&self) -> Option<&BprTimeline> {
        self.bpr_timeline.as_ref()
    }

    fn set_bpr_timeline(&mut self, timeline: Option<BprTimeline>) {
        self.bpr_timeline = timeline;
    }
}

impl HasBprTimeline for StructuredTradeResult {
    fn bpr_timeline(&self) -> Option<&BprTimeline> {
        self.bpr_timeline.as_ref()
    }

    fn set_bpr_timeline(&mut self, timeline: Option<BprTimeline>) {
        self.bpr_timeline = timeline;
    }
}

#[derive(Debug, Clone)]
pub struct BprPricingContext {
    pub ts: DateTime<Utc>,
    pub spot: Decimal,
    pub pricing: CompositePricing,
}

fn hedge_shares_at(pos: &HedgePosition, ts: DateTime<Utc>) -> i32 {
    pos.hedges
        .iter()
        .filter(|h| h.timestamp <= ts)
        .map(|h| h.shares)
        .sum()
}

pub async fn build_bpr_timeline<T, Pr>(
    trade: &T,
    pricer: &Pr,
    options_repo: &dyn OptionsDataRepository,
    equity_repo: &dyn EquityDataRepository,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
    hedge_position: Option<&HedgePosition>,
    pricing_contexts: Option<&[BprPricingContext]>,
    margin_config: &MarginConfig,
) -> Result<BprTimelineOutput, ExecutionError>
where
    T: ExecutableTrade<Pricer = Pr> + CompositeTrade + Clone + Send + Sync,
    Pr: TradePricer<Trade = T, Pricing = CompositePricing>,
{
    if matches!(margin_config.mode, MarginMode::Off) {
        return Ok(BprTimelineOutput::default());
    }

    let Some(engine) = margin_engine_for_config(margin_config) else {
        return Ok(BprTimelineOutput::default());
    };

    let mut times = Vec::new();
    times.push(entry_time);
    times.push(exit_time);

    if let Some(pos) = hedge_position {
        for hedge in &pos.hedges {
            times.push(hedge.timestamp);
        }
    }

    times.sort();
    times.dedup();

    let mut snapshots = Vec::new();
    let mut failed_timestamps = Vec::new();
    let Some(symbol) = ExecutableTrade::symbol(trade).map(str::to_string) else {
        return Ok(BprTimelineOutput {
            timeline: None,
            failed_timestamps: vec![(entry_time, "trade has no legs (missing symbol)".into())],
        });
    };
    let build_snapshot = |ts: DateTime<Utc>, spot: Decimal, pricing: &CompositePricing| {
        let trade_legs = trade.legs();
        if trade_legs.len() != pricing.legs.len() {
            tracing::warn!(
                symbol = %symbol,
                time = %ts,
                trade_legs = trade_legs.len(),
                pricing_legs = pricing.legs.len(),
                "BPR leg count mismatch"
            );
            return Err(format!(
                "leg count mismatch: trade has {}, pricing has {}",
                trade_legs.len(),
                pricing.legs.len()
            ));
        }

        let mut option_legs = Vec::new();
        for (idx, (leg, position)) in trade_legs.iter().enumerate() {
            let Some((leg_pricing, _)) = pricing.legs.get(idx) else {
                break;
            };
            let right = match leg.option_type {
                cs_domain::CallPut::Call => OptionRight::Call,
                cs_domain::CallPut::Put => OptionRight::Put,
            };
            let qty = match position {
                cs_domain::trade::LegPosition::Long => 1,
                cs_domain::trade::LegPosition::Short => -1,
            };

            option_legs.push(OptionLegInput {
                right,
                strike: leg.strike.value(),
                expiry: leg.expiration,
                qty,
                mark_premium: leg_pricing.price,
            });
        }

        if option_legs.is_empty() {
            return Err("no option legs for BPR snapshot".to_string());
        }

        let hedge = hedge_position.and_then(|pos| {
            let shares = hedge_shares_at(pos, ts);
            if shares == 0 {
                None
            } else {
                Some(HedgeInput {
                    symbol: symbol.clone(),
                    shares,
                    spot,
                })
            }
        });

        let inputs = BprInputs {
            ts,
            underlying_symbol: symbol.clone(),
            underlying_spot: spot,
            option_legs,
            hedge,
        };

        Ok(engine.compute_snapshot(&inputs, margin_config))
    };

    for ts in times {
        if let Some(contexts) = pricing_contexts {
            if let Some(context) = contexts.iter().find(|ctx| ctx.ts == ts) {
                match build_snapshot(ts, context.spot, &context.pricing) {
                    Ok(snapshot) => snapshots.push(snapshot),
                    Err(reason) => failed_timestamps.push((ts, reason)),
                }
                continue;
            }
        }

        let spot = match equity_repo.get_spot_price(&symbol, ts).await {
            Ok(s) => s.value,
            Err(e) => {
                let reason = format!("spot fetch failed: {e}");
                tracing::warn!(symbol = %symbol, time = %ts, error = %e, "BPR spot fetch failed");
                failed_timestamps.push((ts, reason));
                continue;
            }
        };

        let chain = match options_repo.get_option_bars_at_time(&symbol, ts).await {
            Ok(c) => c,
            Err(e) => {
                let reason = format!("option bars fetch failed: {e}");
                tracing::warn!(symbol = %symbol, time = %ts, error = %e, "BPR option bars fetch failed");
                failed_timestamps.push((ts, reason));
                continue;
            }
        };

        let surface = match build_iv_surface_minute_aligned(&chain, equity_repo, &symbol).await {
            Ok(surface) => surface,
            Err(e) => {
                let reason = format!("surface spot fetch failed: {e}");
                tracing::warn!(symbol = %symbol, time = %ts, error = %e, "BPR surface spot fetch failed");
                failed_timestamps.push((ts, reason));
                continue;
            }
        };
        let spot_f64 = spot.to_f64().unwrap_or(0.0);
        let pricing = match pricer.price_with_surface(trade, &chain, spot_f64, ts, surface.as_ref())
        {
            Ok(p) => p,
            Err(e) => {
                let reason = format!("pricing failed: {e}");
                tracing::warn!(symbol = %symbol, time = %ts, error = %e, "BPR pricing failed");
                failed_timestamps.push((ts, reason));
                continue;
            }
        };
        match build_snapshot(ts, spot, &pricing) {
            Ok(snapshot) => snapshots.push(snapshot),
            Err(reason) => failed_timestamps.push((ts, reason)),
        }
    }

    let timeline = (!snapshots.is_empty()).then(|| BprTimeline::new(snapshots));
    Ok(BprTimelineOutput {
        timeline,
        failed_timestamps,
    })
}

fn latest_snapshot_at_or_before<'a>(
    timeline: &'a BprTimeline,
    ts: DateTime<Utc>,
) -> Option<&'a BprSnapshot> {
    let mut latest = None;
    for snap in &timeline.snapshots {
        if snap.ts <= ts {
            latest = Some(snap);
        } else {
            break;
        }
    }
    latest
}

pub fn build_portfolio_bpr_timeline<R>(results: &[R]) -> Option<BprTimeline>
where
    R: TradeResult + HasBprTimeline,
{
    let mut times = BTreeSet::new();
    let mut trades = Vec::new();

    for result in results {
        if let Some(timeline) = result.bpr_timeline() {
            for snap in &timeline.snapshots {
                times.insert(snap.ts);
            }
            trades.push((result, timeline));
        }
    }

    if trades.is_empty() || times.is_empty() {
        return None;
    }

    let mut snapshots = Vec::new();
    for ts in times {
        let mut option_initial = Decimal::ZERO;
        let mut option_maint = Decimal::ZERO;
        let mut hedge_initial = Decimal::ZERO;
        let mut hedge_maint = Decimal::ZERO;

        for &(trade, timeline) in trades.iter() {
            if ts < trade.entry_time() || ts > trade.exit_time() {
                continue;
            }

            let Some(snap) = latest_snapshot_at_or_before(timeline, ts) else {
                continue;
            };

            option_initial += snap.option_initial;
            option_maint += snap.option_maint;
            hedge_initial += snap.hedge_initial;
            hedge_maint += snap.hedge_maint;
        }

        snapshots.push(BprSnapshot {
            ts,
            option_initial,
            option_maint,
            hedge_initial,
            hedge_maint,
        });
    }

    if snapshots.is_empty() {
        return None;
    }

    Some(BprTimeline::new(snapshots))
}
