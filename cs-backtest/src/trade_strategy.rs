//! Trade Strategy Pattern for Backtest Execution
//!
//! This module provides a Strategy pattern abstraction for executing different
//! trade types (calendar spreads, straddles, iron butterflies, etc.) with a
//! unified interface.
//!
//! # Architecture
//!
//! ```text
//! BacktestUseCase::execute()
//!     │
//!     ├── create_strategy(SpreadType) → Box<dyn TradeStrategy<R>>
//!     │
//!     └── execute_with_strategy(strategy)
//!             │
//!             ├── iterate session dates
//!             ├── load earnings events
//!             ├── filter for entry
//!             └── execute_batch (parallel or sequential)
//!                     │
//!                     └── strategy.execute_trade(...)
//! ```
//!
//! # Adding a New Strategy
//!
//! 1. Create a struct implementing `TradeStrategy<YourResultType>`
//! 2. Add a variant to `SpreadType` in config.rs
//! 3. Update `strategy_factory::create_strategy()` to handle the new variant

use crate::backtest_use_case::{TradeGenerationError, TradeResultMethods};
use crate::backtest_use_case_helpers::{PreparedData, TradeSimulator};
use crate::bpr::{build_bpr_timeline, BprPricingContext, HasBprTimeline};
use crate::composite_pricer::{
    CalendarSpreadPricer, CalendarStraddleCompositePricer, CompositePricer, CompositePricing,
    IronButterflyCompositePricer, LongIronButterflyCompositePricer, ShortStraddlePricer,
};
use crate::config::{BacktestConfig, ConfigError};
use crate::execution::cost_helpers::apply_costs_to_result;
use crate::execution::{ExecutableTrade, ExecutionConfig, TradePricer};
use crate::hedging_simulator::{
    simulate_with_hedging_prepriced, EntryPricingContext, HedgedSimulationOutput,
};
use crate::rules::RuleEvaluator;
use crate::strike_selection::StrikeSelector;
use crate::timing_strategy::TimingStrategy;
use chrono::{DateTime, NaiveDate, Utc};
use cs_analytics::PricingModel;
use cs_domain::strike_selection::{ExpirationCriteria, SelectionError};
use cs_domain::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Context for trade selection - contains all inputs needed for selection and validation
#[derive(Clone)]
pub struct SelectionContext<'a> {
    pub selector: &'a dyn StrikeSelector,
    pub data: &'a PreparedData,
    pub criteria: &'a ExpirationCriteria,
    pub event: &'a EarningsEvent,
    pub entry_time: DateTime<Utc>,
}

/// Core trait for trade execution strategies
///
/// Each strategy encapsulates:
/// - Timing logic (when to enter/exit)
/// - Trade selection logic (strategy-specific)
/// - Common execution flow (pricing, simulation, cost application)
///
/// # Associated Types
/// - `Trade`: The trade type (CalendarSpread, LongStraddle, etc.)
/// - `Pricer`: The pricer type for this trade
///
/// # Default Implementation
/// The `execute_trade` method has a default implementation that:
/// 1. Prepares market data
/// 2. Checks market-level rules
/// 3. Calls `select_trade` (strategy-specific)
/// 4. Calls `validate_selection` (optional, for DTE checks etc.)
/// 5. Prices and simulates the trade
/// 6. **Applies trading costs**
/// 7. Attaches BPR timeline and hedge results
///
/// Strategies only need to implement the required methods.
pub trait TradeStrategy<R>: Send + Sync
where
    R: TradeResultMethods + TradeResult + ApplyCosts + HasBprTimeline + Send,
{
    /// The trade type this strategy works with
    type Trade: ExecutableTrade<Pricing = CompositePricing, Result = R, Pricer = Self::Pricer>
        + CompositeTrade
        + Clone
        + Send
        + Sync;

    /// The pricer type for this trade
    type Pricer: TradePricer<Trade = Self::Trade, Pricing = CompositePricing>
        + Send
        + Sync
        + 'static;

    // ========================================================================
    // Required methods - each strategy must implement these
    // ========================================================================

    /// Get the timing strategy for this trade type
    fn timing(&self) -> &TimingStrategy;

    /// Get the rule evaluator for entry/trade rules
    fn rule_evaluator(&self) -> &RuleEvaluator;

    /// Create the pricer for this strategy
    fn create_pricer(&self) -> Self::Pricer;

    /// Select a trade using strategy-specific logic
    ///
    /// Returns the selector's error when no valid trade can be selected; the
    /// caller reports it as a `SELECTION_FAILED` drop (RS-1.2).
    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError>;

    // ========================================================================
    // Optional methods with defaults
    // ========================================================================

    /// Validate the selected trade (e.g., DTE range checks for straddles)
    ///
    /// Default: no validation (always passes)
    fn validate_selection(
        &self,
        _trade: &Self::Trade,
        _ctx: &SelectionContext<'_>,
    ) -> Result<(), TradeGenerationError> {
        Ok(())
    }

    /// Apply post-execution filters to the result
    ///
    /// Returns `true` if the result passes all filters, `false` if it should be dropped.
    fn apply_filter(&self, _result: &R, _min_iv_ratio: Option<f64>) -> bool {
        true
    }

    /// Create a filter rejection error for dropped trades
    fn create_filter_error(
        &self,
        result: &R,
        event: &EarningsEvent,
    ) -> Option<TradeGenerationError> {
        let _ = (result, event);
        None
    }

    /// Calculate lookahead days for earnings loading
    fn lookahead_days(&self) -> i64 {
        self.timing().lookahead_days()
    }

    /// Get the entry date for an event
    fn entry_date(&self, event: &EarningsEvent) -> NaiveDate {
        self.timing().entry_date(event)
    }

    /// Get entry datetime for an event
    fn entry_datetime(&self, event: &EarningsEvent) -> DateTime<Utc> {
        self.timing().entry_datetime(event)
    }

    /// Get exit datetime for an event
    fn exit_datetime(&self, event: &EarningsEvent) -> DateTime<Utc> {
        self.timing().exit_datetime(event)
    }

    // ========================================================================
    // Default execute_trade implementation
    // ========================================================================

    /// Execute a single trade
    ///
    /// This default implementation handles the common execution flow:
    /// 1. Prepare market data
    /// 2. Check market-level rules
    /// 3. Select trade (calls `select_trade`)
    /// 4. Validate selection (calls `validate_selection`)
    /// 5. Price and simulate with hedging
    /// 6. **Apply trading costs**
    /// 7. Attach BPR timeline and hedge results
    /// 8. **Compute P&L attribution** (if configured)
    fn execute_trade<'a>(
        &'a self,
        options_repo: Arc<dyn OptionsDataRepository>,
        equity_repo: Arc<dyn EquityDataRepository>,
        selector: &'a dyn StrikeSelector,
        criteria: &'a ExpirationCriteria,
        exec_config: &'a ExecutionConfig,
        event: &'a EarningsEvent,
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
    ) -> Pin<Box<dyn Future<Output = TradeExecutionOutcome<R>> + Send + 'a>> {
        let timing = self.timing().clone();
        let rule_evaluator = self.rule_evaluator().clone();
        let pricer = self.create_pricer();

        Box::pin(async move {
            let simulator = TradeSimulator::new(
                options_repo.as_ref(),
                equity_repo.as_ref(),
                &event.symbol,
                entry_time,
                exit_time,
                exec_config,
            );

            // 1. Prepare market data. A failure is a reported drop, not a
            // silent skip (RS-1.2)
            let data = match simulator.prepare().await {
                Ok(data) => data,
                Err(err) => {
                    return TradeExecutionOutcome::Dropped(drop_error(
                        event,
                        "NO_MARKET_DATA",
                        err.to_string(),
                        "data",
                    ))
                }
            };

            // 2. Check market-level entry rules
            if let Err(error) = passes_market_rules(&rule_evaluator, event, &data) {
                return TradeExecutionOutcome::Dropped(error);
            }

            // 3. Build selection context
            let ctx = SelectionContext {
                selector,
                data: &data,
                criteria,
                event,
                entry_time,
            };

            // 4. Select trade (strategy-specific). The selector's error used
            // to be thrown away with `.ok()` (RS-1.2)
            let trade = match self.select_trade(&ctx) {
                Ok(trade) => trade,
                Err(err) => {
                    return TradeExecutionOutcome::Dropped(drop_error(
                        event,
                        "SELECTION_FAILED",
                        err.to_string(),
                        "selection",
                    ))
                }
            };

            // 5. Validate selection (strategy-specific, e.g., DTE checks)
            if let Err(error) = self.validate_selection(&trade, &ctx) {
                return TradeExecutionOutcome::Dropped(error);
            }

            // 6. Execute common flow (pricing, simulation, costs, hedge results, attribution)
            execute_common(
                trade,
                pricer,
                &data,
                &rule_evaluator,
                &timing,
                options_repo.clone(),
                equity_repo.clone(),
                exec_config,
                event,
                entry_time,
                exit_time,
            )
            .await
        })
    }
}

/// What happened to one event. Every event that reaches execution is either
/// executed or dropped with a reason; nothing disappears (RS-1.2).
pub enum TradeExecutionOutcome<R> {
    Executed(R),
    Dropped(TradeGenerationError),
}

fn drop_error(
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

fn passes_market_rules(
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

fn passes_trade_rules(
    rule_evaluator: &RuleEvaluator,
    event: &EarningsEvent,
    entry_price: f64,
) -> Result<(), TradeGenerationError> {
    if !rule_evaluator.has_trade_rules() {
        return Ok(());
    }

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

fn entry_price_per_contract(pricing: &CompositePricing) -> f64 {
    (pricing.net_cost.abs() * Decimal::from(CONTRACT_MULTIPLIER))
        .to_f64()
        .unwrap_or(0.0)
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

fn ensure_straddle_max_dte(
    event: &EarningsEvent,
    entry_date: NaiveDate,
    expiration: NaiveDate,
    max_short_dte: i32,
) -> Result<(), TradeGenerationError> {
    let dte = (expiration - entry_date).num_days() as i32;
    if dte <= max_short_dte {
        Ok(())
    } else {
        Err(TradeGenerationError {
            symbol: event.symbol.clone(),
            earnings_date: event.earnings_date,
            earnings_time: event.earnings_time,
            reason: "EXPIRATION_OUT_OF_RANGE".into(),
            details: Some(format!("DTE {} > max_short_dte {}", dte, max_short_dte)),
            phase: "filter".into(),
        })
    }
}

/// `min_iv_ratio` on the traded-legs basis: the calendar's entry IV ratio,
/// short leg over long leg (RS-1.7). A failed trade passes so it keeps its
/// own failure reason; a priced trade without a ratio (a leg IV is missing)
/// cannot be checked and fails.
fn passes_min_iv_ratio(
    success: bool,
    iv_ratio_entry: Option<f64>,
    min_iv_ratio: Option<f64>,
) -> bool {
    match (min_iv_ratio, iv_ratio_entry) {
        (None, _) => true,
        _ if !success => true,
        (Some(min), Some(ratio)) => ratio >= min,
        (Some(_), None) => false,
    }
}

fn iv_ratio_drop_error(event: &EarningsEvent, iv_ratio_entry: Option<f64>) -> TradeGenerationError {
    match iv_ratio_entry {
        Some(ratio) => drop_error(
            event,
            "IV_RATIO_BELOW_MIN",
            format!("iv_ratio_entry: {:.3}", ratio),
            "filter",
        ),
        None => drop_error(
            event,
            "IV_RATIO_UNAVAILABLE",
            "iv_ratio_entry: missing leg IV".to_string(),
            "filter",
        ),
    }
}

/// First expiration a straddle may use. `min_straddle_dte` (default 7) is a
/// floor on top of `min_short_dte`; it used to be validated and then never
/// read (RS-1.9).
fn straddle_min_expiration(
    entry_date: NaiveDate,
    min_short_dte: i32,
    min_straddle_dte: i32,
) -> NaiveDate {
    let min_dte = min_short_dte.max(min_straddle_dte).max(0);
    entry_date + chrono::Duration::days(min_dte as i64)
}

async fn maybe_attach_bpr_timeline<T, Pr, R>(
    result: &mut R,
    trade: &T,
    pricer: &Pr,
    options_repo: &dyn OptionsDataRepository,
    equity_repo: &dyn EquityDataRepository,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
    timing: &TimingStrategy,
    hedge_position: Option<&HedgePosition>,
    pricing_contexts: Option<&[BprPricingContext]>,
    exec_config: &ExecutionConfig,
) where
    T: ExecutableTrade<Pricer = Pr> + CompositeTrade + Clone + Send + Sync,
    Pr: TradePricer<Trade = T, Pricing = CompositePricing>,
    R: HasBprTimeline,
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
        timing,
        hedge_position,
        pricing_contexts,
        &exec_config.margin_config,
    )
    .await
    {
        Ok(Some(timeline)) => {
            result.set_bpr_timeline(Some(timeline));
        }
        Ok(None) => {}
        Err(err) => {
            tracing::debug!(error = %err, "BPR timeline build failed");
        }
    }
}

// ============================================================================
// Common Execution Helper
// ============================================================================

/// Common execution flow for all strategies
///
/// This function handles the common execution logic after trade selection,
/// including pricing, simulation, cost application, hedge result handling,
/// and P&L attribution computation.
///
/// # Type Parameters
/// - `T`: The trade type (CalendarSpread, LongStraddle, etc.)
/// - `Pr`: The pricer type (must produce CompositePricing)
/// - `R`: The result type (CalendarSpreadResult, StraddleResult, etc.)
///
/// # Returns
/// `TradeExecutionOutcome<R>` - the trade result with costs and attribution applied
async fn execute_common<T, Pr, R>(
    trade: T,
    pricer: Pr,
    data: &PreparedData,
    rule_evaluator: &RuleEvaluator,
    timing: &TimingStrategy,
    options_repo: Arc<dyn OptionsDataRepository>,
    equity_repo: Arc<dyn EquityDataRepository>,
    exec_config: &ExecutionConfig,
    event: &EarningsEvent,
    entry_time: DateTime<Utc>,
    exit_time: DateTime<Utc>,
) -> TradeExecutionOutcome<R>
where
    T: ExecutableTrade<Pricer = Pr, Pricing = CompositePricing, Result = R>
        + CompositeTrade
        + Clone
        + Send
        + Sync,
    Pr: TradePricer<Trade = T, Pricing = CompositePricing> + Send + Sync,
    R: TradeResultMethods + TradeResult + ApplyCosts + HasBprTimeline + Send,
{
    // 1. Price entry. Selection used the fresh chain in `data`; the density policy prices
    // from a longer window of prints (its surface carries IV, which ages slowly)
    let long_window: Option<(Vec<cs_domain::OptionBar>, Option<cs_analytics::IVSurface>)> =
        match pricer.fill_policy() {
            cs_domain::FillPolicy::FixedWindow => None,
            cs_domain::FillPolicy::Density(fill) => {
                let symbol = ExecutableTrade::symbol(&trade);
                let chain = match options_repo
                    .get_option_bars_at_time_within(
                        symbol,
                        entry_time,
                        chrono::Duration::minutes(fill.surface_window_minutes.into()),
                    )
                    .await
                {
                    Ok(chain) => chain,
                    Err(err) => {
                        return TradeExecutionOutcome::Dropped(drop_error(
                            event,
                            "PRICING_FAILED",
                            err.to_string(),
                            "entry",
                        ));
                    }
                };
                let surface = crate::iv_surface_builder::build_iv_surface_minute_aligned(
                    &chain,
                    equity_repo.as_ref(),
                    symbol,
                )
                .await;
                Some((chain, surface))
            }
        };
    let (pricing_chain, pricing_surface) = match &long_window {
        Some((chain, surface)) => (chain.as_slice(), surface.as_ref()),
        None => (data.entry_chain.as_slice(), Some(&data.surface)),
    };
    let entry_pricing = match pricer.price_with_surface(
        &trade,
        pricing_chain,
        data.spot.to_f64(),
        entry_time,
        pricing_surface,
    ) {
        Ok(pricing) => pricing,
        // A trade that cannot be priced was never entered: counted as one
        // with $0 P&L, it diluted the win rate and the mean (RS-4.3)
        Err(err) => {
            return TradeExecutionOutcome::Dropped(drop_error(
                event,
                "PRICING_FAILED",
                err.to_string(),
                "entry",
            ));
        }
    };

    // 2. Entry checks ([entry_checks] and max_entry_iv): the structure's
    // debit or credit sign, its minimum premium, per-leg max IV. The backtest
    // path never called validate_entry, so credit calendars and $0.01
    // spreads were traded (RS-1.1)
    if let Err(err) = T::validate_entry(&entry_pricing, exec_config) {
        return TradeExecutionOutcome::Dropped(drop_error(
            event,
            "ENTRY_VALIDATION_FAILED",
            err.to_string(),
            "entry",
        ));
    }

    // 3. Check trade-level rules
    let entry_price = entry_price_per_contract(&entry_pricing);
    if let Err(error) = passes_trade_rules(rule_evaluator, event, entry_price) {
        return TradeExecutionOutcome::Dropped(error);
    }

    // 4. Simulate WITH HEDGING
    let bpr_entry_context = BprPricingContext {
        ts: entry_time,
        spot: data.spot.value,
        pricing: entry_pricing.clone(),
    };
    let entry_context = EntryPricingContext {
        pricing: entry_pricing,
        spot: data.spot.to_f64(),
        // the surface that priced the entry: the long-window one under density
        surface_time: pricing_surface.map(|s| s.as_of_time()),
    };
    let sim = match simulate_with_hedging_prepriced(
        &trade,
        &pricer,
        Arc::clone(&options_repo),
        Arc::clone(&equity_repo),
        entry_time,
        exit_time,
        exec_config.hedge_config.as_ref(),
        timing,
        entry_context,
    )
    .await
    {
        Ok(s) => s,
        // The exit spot, chain or pricing failed: the trade's outcome is
        // unknown, so it is reported as a drop, not as $0 P&L (RS-4.3)
        Err(err) => {
            return TradeExecutionOutcome::Dropped(drop_error(
                event,
                "PRICING_FAILED",
                err.to_string(),
                "exit",
            ));
        }
    };

    // A configured hedge that could not run drops the trade: kept, it would
    // count as a hedged trade that never was one (RS-5.2)
    if let Some(reason) = sim.hedge_error {
        return TradeExecutionOutcome::Dropped(drop_error(event, "HEDGE_FAILED", reason, "hedge"));
    }

    // 5. Build result
    let bpr_contexts = build_bpr_contexts(bpr_entry_context, &sim);
    let mut result = trade.to_result(
        sim.entry_pricing.clone(),
        sim.exit_pricing.clone(),
        &crate::execution::SimulationOutput::new(
            sim.entry_time,
            sim.exit_time,
            sim.entry_spot,
            sim.exit_spot,
            sim.entry_surface_time,
            sim.exit_surface_time,
        ),
        Some(event),
    );

    // 6. APPLY TRADING COSTS (the fix!)
    if exec_config.has_trading_costs() {
        apply_costs_to_result(
            &mut result,
            &sim.entry_pricing,
            &sim.exit_pricing,
            &event.symbol,
            sim.entry_spot,
            sim.exit_spot,
            sim.entry_time,
            sim.exit_time,
            T::trade_type(),
            exec_config,
        );
    }

    // 7. Attach BPR timeline
    maybe_attach_bpr_timeline(
        &mut result,
        &trade,
        &pricer,
        options_repo.as_ref(),
        equity_repo.as_ref(),
        entry_time,
        exit_time,
        timing,
        sim.hedge_position.as_ref(),
        Some(&bpr_contexts),
        exec_config,
    )
    .await;

    // 8. Apply hedge results and compute attribution if present
    if let Some(pos) = sim.hedge_position {
        let hedge_pnl = match pos.try_calculate_pnl(sim.exit_spot) {
            Ok(pnl) => pnl,
            Err(reason) => {
                return TradeExecutionOutcome::Dropped(drop_error(
                    event,
                    "HEDGE_FAILED",
                    reason,
                    "hedge",
                ));
            }
        };
        let total_pnl = TradeResult::pnl(&result) + hedge_pnl - pos.total_cost;

        // 9. Compute P&L attribution if configured AND hedges occurred
        let attribution = match exec_config.attribution_config.as_ref() {
            Some(attr_config) if attr_config.enabled && !pos.hedges.is_empty() => {
                match crate::attribution::compute_position_attribution(
                    trade.clone(),
                    &pos,
                    entry_time,
                    exit_time,
                    total_pnl,
                    attr_config,
                    options_repo.clone(),
                    equity_repo.clone(),
                    CONTRACT_MULTIPLIER,
                )
                .await
                {
                    Ok(attr) => Some(attr),
                    Err(err) => {
                        tracing::debug!(error = %err, "Attribution computation failed");
                        None
                    }
                }
            }
            _ => None,
        };

        result.apply_hedge_results(pos, hedge_pnl, total_pnl, attribution);
    }

    TradeExecutionOutcome::Executed(result)
}

mod strategies;
pub use strategies::*;

#[cfg(test)]
mod tests;
