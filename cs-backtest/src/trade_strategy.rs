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
            cs_domain::FillPolicy::Legacy => None,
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
        let hedge_pnl = pos.calculate_pnl(sim.exit_spot);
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

// ============================================================================
// Concrete Strategy Implementations
// ============================================================================

/// Calendar Spread Strategy
pub struct CalendarSpreadStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    option_type: finq_core::OptionType,
    rule_evaluator: RuleEvaluator,
}

impl CalendarSpreadStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            option_type: config.option_type.unwrap_or(finq_core::OptionType::Call),
            rule_evaluator,
        })
    }

    pub fn with_option_type(mut self, option_type: finq_core::OptionType) -> Self {
        self.option_type = option_type;
        self
    }
}

impl TradeStrategy<CalendarSpreadResult> for CalendarSpreadStrategy {
    type Trade = CalendarSpread;
    type Pricer = CalendarSpreadPricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        CalendarSpreadPricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        ctx.selector.select_calendar_spread(
            &ctx.data.spot,
            &ctx.data.surface,
            self.option_type,
            ctx.criteria,
        )
    }

    /// Receives `min_iv_ratio` only on the traded-legs basis
    fn apply_filter(&self, result: &CalendarSpreadResult, min_iv_ratio: Option<f64>) -> bool {
        passes_min_iv_ratio(result.success, result.iv_ratio_entry, min_iv_ratio)
    }

    fn create_filter_error(
        &self,
        result: &CalendarSpreadResult,
        event: &EarningsEvent,
    ) -> Option<TradeGenerationError> {
        Some(iv_ratio_drop_error(event, result.iv_ratio_entry))
    }
    // Uses default execute_trade implementation
}

/// Iron Butterfly Strategy
pub struct IronButterflyStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    wing_width: Decimal,
    rule_evaluator: RuleEvaluator,
}

impl IronButterflyStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            wing_width: Decimal::from_f64_retain(config.wing_width)
                .unwrap_or_else(|| Decimal::new(5, 0)),
            rule_evaluator,
        })
    }

    pub fn with_wing_width(mut self, wing_width: Decimal) -> Self {
        self.wing_width = wing_width;
        self
    }
}

impl TradeStrategy<IronButterflyResult> for IronButterflyStrategy {
    type Trade = IronButterfly;
    type Pricer = IronButterflyCompositePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        IronButterflyCompositePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        ctx.selector.select_iron_butterfly(
            &ctx.data.spot,
            &ctx.data.surface,
            self.wing_width,
            ctx.criteria.min_short_dte,
            ctx.criteria.max_short_dte,
        )
    }
    // Uses default execute_trade implementation
}

/// Long Iron Butterfly Strategy (buy ATM straddle, sell wings - profits from volatility)
pub struct LongIronButterflyStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    wing_width: Decimal,
    rule_evaluator: RuleEvaluator,
}

impl LongIronButterflyStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            wing_width: Decimal::from_f64_retain(config.wing_width)
                .unwrap_or_else(|| Decimal::new(5, 0)),
            rule_evaluator,
        })
    }

    pub fn with_wing_width(mut self, wing_width: Decimal) -> Self {
        self.wing_width = wing_width;
        self
    }
}

impl TradeStrategy<IronButterflyResult> for LongIronButterflyStrategy {
    type Trade = LongIronButterfly;
    type Pricer = LongIronButterflyCompositePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        LongIronButterflyCompositePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        ctx.selector.select_long_iron_butterfly(
            &ctx.data.spot,
            &ctx.data.surface,
            self.wing_width,
            ctx.criteria.min_short_dte,
            ctx.criteria.max_short_dte,
        )
    }
    // Uses default execute_trade implementation
}

/// Long Straddle Strategy (pre-earnings)
pub struct LongStraddleStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    /// Entry rules evaluator (checks IV slope, etc.)
    rule_evaluator: RuleEvaluator,
    /// Minimum days from entry to expiration
    min_straddle_dte: i32,
}

impl LongStraddleStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_straddle(
            config.timing,
            config.straddle_entry_days,
            config.straddle_exit_days,
        );
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);

        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            rule_evaluator,
            min_straddle_dte: config.min_straddle_dte,
        })
    }
}

impl TradeStrategy<StraddleResult> for LongStraddleStrategy {
    type Trade = LongStraddle;
    type Pricer = CompositePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        CompositePricer::with_pricing_model(self.pricing_model).with_fill_policy(self.fill_policy)
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let min_expiration = straddle_min_expiration(
            ctx.entry_time.date_naive(),
            ctx.criteria.min_short_dte,
            self.min_straddle_dte,
        );
        ctx.selector
            .select_long_straddle(&ctx.data.spot, &ctx.data.surface, min_expiration)
    }

    fn validate_selection(
        &self,
        trade: &Self::Trade,
        ctx: &SelectionContext<'_>,
    ) -> Result<(), TradeGenerationError> {
        let entry_date = ctx.entry_time.date_naive();
        ensure_straddle_max_dte(
            ctx.event,
            entry_date,
            trade.expiration(),
            ctx.criteria.max_short_dte,
        )
    }
    // Uses default execute_trade implementation
}

/// Short Straddle Strategy (pre-earnings)
pub struct ShortStraddleStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    /// Entry rules evaluator (checks IV slope, etc.)
    rule_evaluator: RuleEvaluator,
    /// Minimum days from entry to expiration
    min_straddle_dte: i32,
}

impl ShortStraddleStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_straddle(
            config.timing,
            config.straddle_entry_days,
            config.straddle_exit_days,
        );
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);

        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            rule_evaluator,
            min_straddle_dte: config.min_straddle_dte,
        })
    }
}

impl TradeStrategy<StraddleResult> for ShortStraddleStrategy {
    type Trade = ShortStraddle;
    type Pricer = ShortStraddlePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        ShortStraddlePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let min_expiration = straddle_min_expiration(
            ctx.entry_time.date_naive(),
            ctx.criteria.min_short_dte,
            self.min_straddle_dte,
        );
        ctx.selector
            .select_short_straddle(&ctx.data.spot, &ctx.data.surface, min_expiration)
    }

    fn validate_selection(
        &self,
        trade: &Self::Trade,
        ctx: &SelectionContext<'_>,
    ) -> Result<(), TradeGenerationError> {
        let entry_date = ctx.entry_time.date_naive();
        ensure_straddle_max_dte(
            ctx.event,
            entry_date,
            trade.expiration(),
            ctx.criteria.max_short_dte,
        )
    }
    // Uses default execute_trade implementation
}

/// Post-Earnings Straddle Strategy
pub struct PostEarningsStraddleStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    rule_evaluator: RuleEvaluator,
    /// Minimum days from entry to expiration
    min_straddle_dte: i32,
}

impl PostEarningsStraddleStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing =
            TimingStrategy::for_post_earnings(config.timing, config.post_earnings_holding_days);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            rule_evaluator,
            min_straddle_dte: config.min_straddle_dte,
        })
    }
}

impl TradeStrategy<StraddleResult> for PostEarningsStraddleStrategy {
    type Trade = LongStraddle;
    type Pricer = CompositePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        CompositePricer::with_pricing_model(self.pricing_model).with_fill_policy(self.fill_policy)
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        let min_expiration = straddle_min_expiration(
            ctx.entry_time.date_naive(),
            ctx.criteria.min_short_dte,
            self.min_straddle_dte,
        );
        ctx.selector
            .select_long_straddle(&ctx.data.spot, &ctx.data.surface, min_expiration)
    }

    fn validate_selection(
        &self,
        trade: &Self::Trade,
        ctx: &SelectionContext<'_>,
    ) -> Result<(), TradeGenerationError> {
        let entry_date = ctx.entry_time.date_naive();
        ensure_straddle_max_dte(
            ctx.event,
            entry_date,
            trade.expiration(),
            ctx.criteria.max_short_dte,
        )
    }
    // Uses default execute_trade implementation
}

/// Calendar Straddle Strategy
pub struct CalendarStraddleStrategy {
    timing: TimingStrategy,
    /// How a leg without a market price is interpolated off the surface
    pricing_model: PricingModel,
    fill_policy: cs_domain::FillPolicy,
    rule_evaluator: RuleEvaluator,
}

impl CalendarStraddleStrategy {
    pub fn new(config: &BacktestConfig) -> Result<Self, ConfigError> {
        let timing = TimingStrategy::for_earnings(config.timing);
        let rule_evaluator = RuleEvaluator::new(config.build_rules_config()?);
        Ok(Self {
            timing,
            pricing_model: config.pricing_model,
            fill_policy: config.fill_policy,
            rule_evaluator,
        })
    }
}

impl TradeStrategy<CalendarStraddleResult> for CalendarStraddleStrategy {
    type Trade = CalendarStraddle;
    type Pricer = CalendarStraddleCompositePricer;

    fn timing(&self) -> &TimingStrategy {
        &self.timing
    }

    fn rule_evaluator(&self) -> &RuleEvaluator {
        &self.rule_evaluator
    }

    fn create_pricer(&self) -> Self::Pricer {
        CalendarStraddleCompositePricer(
            CompositePricer::with_pricing_model(self.pricing_model)
                .with_fill_policy(self.fill_policy),
        )
    }

    fn select_trade(&self, ctx: &SelectionContext<'_>) -> Result<Self::Trade, SelectionError> {
        ctx.selector
            .select_calendar_straddle(&ctx.data.spot, &ctx.data.surface, ctx.criteria)
    }
    // Uses default execute_trade implementation
}

// ============================================================================
// Strategy Factory
// ============================================================================

use crate::config::SpreadType;

/// Enum wrapper for type-erased strategy dispatch
///
/// This allows `execute()` to work with different result types through
/// the `UnifiedBacktestResult` enum.
pub enum StrategyDispatch {
    CalendarSpread(CalendarSpreadStrategy),
    IronButterfly(IronButterflyStrategy),
    LongIronButterfly(LongIronButterflyStrategy),
    LongStraddle(LongStraddleStrategy),
    ShortStraddle(ShortStraddleStrategy),
    PostEarningsStraddle(PostEarningsStraddleStrategy),
    CalendarStraddle(CalendarStraddleStrategy),
}

impl StrategyDispatch {
    /// Create a strategy from SpreadType and config
    pub fn from_config(
        spread_type: SpreadType,
        config: &BacktestConfig,
    ) -> Result<Self, ConfigError> {
        Ok(match spread_type {
            SpreadType::Calendar => {
                StrategyDispatch::CalendarSpread(CalendarSpreadStrategy::new(config)?)
            }
            SpreadType::IronButterfly => {
                StrategyDispatch::IronButterfly(IronButterflyStrategy::new(config)?)
            }
            SpreadType::LongIronButterfly => {
                StrategyDispatch::LongIronButterfly(LongIronButterflyStrategy::new(config)?)
            }
            SpreadType::Straddle => {
                StrategyDispatch::LongStraddle(LongStraddleStrategy::new(config)?)
            }
            SpreadType::ShortStraddle => {
                StrategyDispatch::ShortStraddle(ShortStraddleStrategy::new(config)?)
            }
            SpreadType::PostEarningsStraddle => {
                StrategyDispatch::PostEarningsStraddle(PostEarningsStraddleStrategy::new(config)?)
            }
            SpreadType::CalendarStraddle => {
                StrategyDispatch::CalendarStraddle(CalendarStraddleStrategy::new(config)?)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::BacktestConfig;

    #[test]
    fn test_strategy_factory() {
        let config = BacktestConfig::default();

        let strategy = StrategyDispatch::from_config(SpreadType::Calendar, &config).unwrap();
        assert!(matches!(strategy, StrategyDispatch::CalendarSpread(_)));

        let strategy = StrategyDispatch::from_config(SpreadType::Straddle, &config).unwrap();
        assert!(matches!(strategy, StrategyDispatch::LongStraddle(_)));

        let strategy = StrategyDispatch::from_config(SpreadType::ShortStraddle, &config).unwrap();
        assert!(matches!(strategy, StrategyDispatch::ShortStraddle(_)));
    }

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    /// Market data at `entry` with ATM calls and puts at strike 100, spot 100.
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
        // Short leg: first expiry at DTE >= 3; long leg: first at DTE >= 14
        let data = prepared_data(entry, &[ymd(2025, 1, 31), ymd(2025, 2, 14)]);
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 28),
            EarningsTime::BeforeMarketOpen,
        );
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        let selector = crate::strike_selection::ATMStrategy::default();
        let ctx = SelectionContext {
            selector: &selector,
            data: &data,
            criteria: &criteria,
            event: &event,
            entry_time: entry,
        };

        for (configured, traded) in [
            (None, finq_core::OptionType::Call),
            (Some(finq_core::OptionType::Put), finq_core::OptionType::Put),
        ] {
            let config = BacktestConfig {
                option_type: configured,
                ..BacktestConfig::default()
            };
            let spread = CalendarSpreadStrategy::new(&config)
                .unwrap()
                .select_trade(&ctx)
                .expect("a calendar");

            assert_eq!(spread.short_leg.option_type, traded);
            assert_eq!(spread.long_leg.option_type, traded);
        }
    }

    fn lvs_event() -> EarningsEvent {
        EarningsEvent::new(
            "LVS".into(),
            ymd(2025, 1, 29),
            EarningsTime::AfterMarketClose,
        )
    }

    /// LVS 2025-01: short Jan-31 at IV 73.87%, long Feb-14 at 79.07%.
    fn lvs_calendar(iv_ratio_entry: Option<f64>, success: bool) -> CalendarSpreadResult {
        let entry_time = ymd(2025, 1, 29).and_hms_opt(15, 0, 0).unwrap().and_utc();
        let exit_time = ymd(2025, 1, 30).and_hms_opt(15, 0, 0).unwrap().and_utc();
        CalendarSpreadResult {
            symbol: "LVS".into(),
            earnings_date: Some(ymd(2025, 1, 29)),
            earnings_time: Some(EarningsTime::AfterMarketClose),
            strike: Strike::new(Decimal::new(45, 0)).unwrap(),
            long_strike: None,
            option_type: finq_core::OptionType::Call,
            short_expiry: ymd(2025, 1, 31),
            long_expiry: ymd(2025, 2, 14),
            entry_time,
            short_entry_price: Decimal::new(150, 2),
            long_entry_price: Decimal::new(250, 2),
            entry_cost: Decimal::new(100, 2),
            exit_time,
            short_exit_price: Decimal::new(50, 2),
            long_exit_price: Decimal::new(150, 2),
            exit_value: Decimal::new(100, 2),
            entry_surface_time: None,
            entry_leg_sources: cs_domain::LegSources::default(),
            exit_leg_sources: cs_domain::LegSources::default(),
            exit_surface_time: None,
            pnl: Decimal::ZERO,
            pnl_per_contract: Decimal::ZERO,
            pnl_pct: Decimal::ZERO,
            short_delta: None,
            short_gamma: None,
            short_theta: None,
            short_vega: None,
            long_delta: None,
            long_gamma: None,
            long_theta: None,
            long_vega: None,
            iv_short_entry: iv_ratio_entry.map(|_| 0.7387),
            iv_long_entry: iv_ratio_entry.map(|_| 0.7907),
            iv_short_exit: None,
            iv_long_exit: None,
            iv_ratio_entry,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 45.0,
            spot_at_exit: 45.0,
            success,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
        }
    }

    fn calendar_strategy() -> CalendarSpreadStrategy {
        CalendarSpreadStrategy::new(&BacktestConfig::default()).unwrap()
    }

    #[test]
    fn calendar_filter_rejects_low_leg_ratio() {
        let result = lvs_calendar(Some(0.934), true);
        let strategy = calendar_strategy();

        assert!(!strategy.apply_filter(&result, Some(1.2)));

        let error = strategy
            .create_filter_error(&result, &lvs_event())
            .expect("a filtered calendar reports why");
        assert_eq!(error.reason, "IV_RATIO_BELOW_MIN");
        assert_eq!(error.details.as_deref(), Some("iv_ratio_entry: 0.934"));
    }

    #[test]
    fn calendar_filter_accepts_leg_ratio_at_or_above_min() {
        let strategy = calendar_strategy();

        assert!(strategy.apply_filter(&lvs_calendar(Some(1.2), true), Some(1.2)));
        assert!(strategy.apply_filter(&lvs_calendar(Some(1.35), true), Some(1.2)));
        // The ATM 7/30 basis passes no threshold here: the filter is off
        assert!(strategy.apply_filter(&lvs_calendar(Some(0.934), true), None));
    }

    #[test]
    fn calendar_filter_drops_trade_without_leg_ratio() {
        let strategy = calendar_strategy();
        let result = lvs_calendar(None, true);

        assert!(!strategy.apply_filter(&result, Some(1.2)));
        let error = strategy.create_filter_error(&result, &lvs_event()).unwrap();
        assert_eq!(error.reason, "IV_RATIO_UNAVAILABLE");
    }

    #[test]
    fn calendar_filter_keeps_failed_trade_for_its_own_reason() {
        assert!(calendar_strategy().apply_filter(&lvs_calendar(None, false), Some(1.2)));
    }

    /// One option chain and one spot price, served at every time. An empty
    /// chain or no spot reads as missing data; the exit chain is served only
    /// with `serves_exit`. There are no equity minute bars.
    struct FixedMarket {
        chain: Vec<OptionBar>,
        spot: Option<Decimal>,
        serves_exit: bool,
        /// The age-bounded chain (density pricing) is missing although the entry chain is served
        within_missing: bool,
    }

    fn not_found<T>() -> Result<T, RepositoryError> {
        Err(RepositoryError::NotFound("fixed market".into()))
    }

    #[async_trait::async_trait]
    impl OptionsDataRepository for FixedMarket {
        async fn get_option_bars_at_time_within(
            &self,
            _: &str,
            _: chrono::DateTime<chrono::Utc>,
            _: chrono::Duration,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            if self.within_missing || self.chain.is_empty() {
                not_found()
            } else {
                Ok(self.chain.clone())
            }
        }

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
        async fn get_available_expirations(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<NaiveDate>, RepositoryError> {
            not_found()
        }
        async fn get_available_strikes(
            &self,
            _: &str,
            _: NaiveDate,
            _: NaiveDate,
        ) -> Result<Vec<Strike>, RepositoryError> {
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

    /// Execute one calendar on `market`; entry Monday 2025-01-27 15:55 ET
    fn execute_calendar(market: FixedMarket) -> TradeExecutionOutcome<CalendarSpreadResult> {
        let market = Arc::new(market);
        let strategy = calendar_strategy();
        let selector = crate::strike_selection::ATMStrategy::default();
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        let exec_config = ExecutionConfig::for_calendar_spread(None);
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 28),
            EarningsTime::BeforeMarketOpen,
        );
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();

        tokio_test::block_on(strategy.execute_trade(
            market.clone(),
            market,
            &selector,
            &criteria,
            &exec_config,
            &event,
            entry,
            exit,
        ))
    }

    fn dropped_reason(outcome: TradeExecutionOutcome<CalendarSpreadResult>) -> (String, String) {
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
        // A chain with one expiry, Jan-31 (DTE 4): no long leg at 14-90 DTE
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

    /// Call and put bars at strike 100 for (expiration, close) pairs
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

    fn execute_calendar_with(
        market: FixedMarket,
        exec_config: ExecutionConfig,
    ) -> TradeExecutionOutcome<CalendarSpreadResult> {
        let market = Arc::new(market);
        let strategy = calendar_strategy();
        let selector = crate::strike_selection::ATMStrategy::default();
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 28),
            EarningsTime::BeforeMarketOpen,
        );
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();

        tokio_test::block_on(strategy.execute_trade(
            market.clone(),
            market,
            &selector,
            &criteria,
            &exec_config,
            &event,
            entry,
            exit,
        ))
    }

    /// Execute a debit calendar under the given fill policy; returns the drop's (reason, phase),
    /// or None when the trade executed
    fn execute_under(
        fill_policy: cs_domain::FillPolicy,
        within_missing: bool,
    ) -> Option<(String, String)> {
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();
        let market = Arc::new(FixedMarket {
            chain: chain(entry, &[(ymd(2025, 1, 31), 1.00), (ymd(2025, 2, 14), 2.00)]),
            spot: Some(Decimal::new(100, 0)),
            serves_exit: true,
            within_missing,
        });
        let config = BacktestConfig {
            fill_policy,
            ..BacktestConfig::default()
        };
        let strategy = CalendarSpreadStrategy::new(&config).unwrap();
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 28),
            EarningsTime::BeforeMarketOpen,
        );
        match tokio_test::block_on(strategy.execute_trade(
            market.clone(),
            market,
            &crate::strike_selection::ATMStrategy::default(),
            &ExpirationCriteria::new(3, 45, 14, 90),
            &ExecutionConfig::for_calendar_spread(None),
            &event,
            entry,
            exit,
        )) {
            TradeExecutionOutcome::Dropped(e) => Some((e.reason, e.phase)),
            TradeExecutionOutcome::Executed(_) => None,
        }
    }

    /// Density pricing reads the long-window chain at entry: when it is missing the trade is
    /// dropped at entry as PRICING_FAILED; legacy never asks for it (task A4)
    #[test]
    fn density_entry_needs_the_long_window_chain_and_legacy_does_not() {
        let density = cs_domain::FillPolicy::Density(cs_domain::DensityFill::default());
        assert_eq!(
            execute_under(density, true),
            Some(("PRICING_FAILED".to_string(), "entry".to_string()))
        );
        let with_chain = execute_under(density, false);
        assert!(
            !matches!(&with_chain, Some((_, phase)) if phase == "entry"),
            "{with_chain:?}"
        );
        let legacy = execute_under(cs_domain::FillPolicy::Legacy, true);
        assert!(
            !matches!(&legacy, Some((_, phase)) if phase == "entry"),
            "{legacy:?}"
        );
    }

    #[test]
    fn execute_common_drops_credit_calendar() {
        // CL 2025-01-27: short Feb-07 at 5.37, long Feb-21 at 2.54, a $2.83 credit.
        // Here the short Jan-31 (DTE 4) and the long Feb-14 (DTE 18).
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let market = FixedMarket {
            chain: chain(entry, &[(ymd(2025, 1, 31), 5.37), (ymd(2025, 2, 14), 2.54)]),
            spot: Some(Decimal::new(100, 0)),
            serves_exit: false,
            within_missing: false,
        };

        let (reason, details) = dropped_reason(execute_calendar_with(
            market,
            ExecutionConfig::for_calendar_spread(None),
        ));

        assert_eq!(reason, "ENTRY_VALIDATION_FAILED");
        assert!(details.contains("Negative entry cost"), "{details}");
    }

    #[test]
    fn min_entry_cost_comes_from_the_config() {
        // NOK 2025-01-27: 0.18 / 0.19, a $0.01 debit (here at strike 100)
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let market = || FixedMarket {
            chain: chain(entry, &[(ymd(2025, 1, 31), 0.18), (ymd(2025, 2, 14), 0.19)]),
            spot: Some(Decimal::new(100, 0)),
            serves_exit: false,
            within_missing: false,
        };
        let with_min =
            |min: Decimal| ExecutionConfig::for_calendar_spread(None).with_min_entry_cost(min);

        let (reason, details) = dropped_reason(execute_calendar_with(
            market(),
            with_min(Decimal::new(5, 2)),
        ));
        assert_eq!(reason, "ENTRY_VALIDATION_FAILED");
        assert!(details.contains("Entry cost too small"), "{details}");

        // At a zero minimum the entry passes; the trade then fails on the
        // missing exit data, a drop at exit rather than a $0 trade (RS-4.3)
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

    /// KKR 2025-01-27: no IV for one leg. The trade cannot be priced at
    /// entry, so it is dropped, not entered with $0 P&L (RS-4.3)
    #[test]
    fn pricing_failure_is_dropped() {
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();
        // Neither the chain nor the surface has an IV for either leg
        let data = prepared_data(entry, &[]);
        let leg = |expiration| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::new(100, 0)).unwrap(),
                expiration,
                finq_core::OptionType::Call,
            )
        };
        let trade = CalendarSpread::new(leg(ymd(2025, 1, 31)), leg(ymd(2025, 2, 14))).unwrap();
        let strategy = calendar_strategy();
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

        let outcome = tokio_test::block_on(execute_common(
            trade,
            strategy.create_pricer(),
            &data,
            strategy.rule_evaluator(),
            strategy.timing(),
            market.clone(),
            market,
            &ExecutionConfig::for_calendar_spread(None),
            &event,
            entry,
            exit,
        ));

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
        use crate::spread_pricer::LegPricing;
        use finq_core::OptionType;

        let leg = |expiration| {
            OptionLeg::new(
                "TEST".into(),
                Strike::new(Decimal::new(100, 0)).unwrap(),
                expiration,
                OptionType::Call,
            )
        };
        let trade = CalendarSpread::new(leg(ymd(2025, 1, 31)), leg(ymd(2025, 2, 14))).unwrap();
        let no_iv = |cents, expiration| LegPricing {
            price: Decimal::new(cents, 2),
            iv: None,
            greeks: None,
            expiration,
            source: cs_domain::PriceSource::Print,
        };
        let pricing = CompositePricing::from_legs(vec![
            (no_iv(200, ymd(2025, 1, 31)), LegPosition::Short),
            (no_iv(300, ymd(2025, 2, 14)), LegPosition::Long),
        ]);
        let hedge = hedge_with(DeltaComputation::EntryIV { _marker: () });
        // Exit at entry: the simulator touches no repository after the hedge
        let market = Arc::new(FixedMarket {
            chain: Vec::new(),
            spot: None,
            serves_exit: false,
            within_missing: false,
        });
        let at = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();

        let sim = tokio_test::block_on(simulate_with_hedging_prepriced(
            &trade,
            &CalendarSpreadPricer::new(),
            market.clone(),
            market,
            at,
            at,
            Some(&hedge),
            &TimingStrategy::for_earnings(TimingConfig::default()),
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
        // A $1.00 debit calendar, Jan-31 / Feb-14, priced at entry and exit
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let market = || FixedMarket {
            chain: chain(entry, &[(ymd(2025, 1, 31), 2.00), (ymd(2025, 2, 14), 3.00)]),
            spot: Some(Decimal::new(100, 0)),
            serves_exit: true,
            within_missing: false,
        };
        let hedged =
            |mode| ExecutionConfig::for_calendar_spread(None).with_hedging(hedge_with(mode));

        // The gamma hedge needs no history, so this market carries the trade
        match execute_calendar_with(market(), hedged(DeltaComputation::GammaApproximation)) {
            TradeExecutionOutcome::Executed(result) => assert!(result.success),
            TradeExecutionOutcome::Dropped(error) => {
                panic!("gamma hedge dropped: {} {:?}", error.reason, error.details)
            }
        }

        // No equity bars, so no daily closes: entry-hv cannot run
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

        let calendar = CalendarSpreadStrategy::new(&config)
            .unwrap()
            .create_pricer();
        assert_eq!(
            calendar.0.inner().pricing_model(),
            PricingModel::StickyDelta
        );
        let straddle = LongStraddleStrategy::new(&config).unwrap().create_pricer();
        assert_eq!(straddle.inner().pricing_model(), PricingModel::StickyDelta);
        let short = ShortStraddleStrategy::new(&config).unwrap().create_pricer();
        assert_eq!(short.0.inner().pricing_model(), PricingModel::StickyDelta);
        let butterfly = IronButterflyStrategy::new(&config).unwrap().create_pricer();
        assert_eq!(
            butterfly.0.inner().pricing_model(),
            PricingModel::StickyDelta
        );
    }

    #[test]
    fn straddle_respects_min_straddle_dte() {
        let config = BacktestConfig {
            min_straddle_dte: 7,
            ..BacktestConfig::default()
        };
        assert_eq!(config.selection.min_short_dte, 3);
        let strategy = LongStraddleStrategy::new(&config).unwrap();

        // Entry Monday 2025-01-27: Jan-31 is DTE 4, Feb-07 is DTE 11.
        let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let data = prepared_data(entry, &[ymd(2025, 1, 31), ymd(2025, 2, 7)]);
        let event = EarningsEvent::new(
            "TEST".into(),
            ymd(2025, 1, 28),
            EarningsTime::BeforeMarketOpen,
        );
        let criteria = ExpirationCriteria::new(3, 45, 14, 90);
        let selector = crate::strike_selection::ATMStrategy::default();
        let ctx = SelectionContext {
            selector: &selector,
            data: &data,
            criteria: &criteria,
            event: &event,
            entry_time: entry,
        };

        let straddle = strategy.select_trade(&ctx).expect("a straddle");

        assert_eq!(straddle.expiration(), ymd(2025, 2, 7));
    }
}
