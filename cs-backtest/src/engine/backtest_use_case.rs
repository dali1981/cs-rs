use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::sync::Arc;
use tracing::{debug, info, warn};

use crate::bpr::HasBprTimeline;
use crate::config::{BacktestConfig, SelectionType};
use crate::execution::ExecutionConfig;
use crate::trade_strategy::{StrategyDispatch, TradeExecutionOutcome, TradeStrategy};
use cs_domain::pnl::{per_trade_sharpe, sample_std, PnlStatistics, ToPnlRecord, TradePnlRecord};
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::*;
use cs_pricing::strike_selection::{ATMStrategy, DeltaStrategy, StrikeSelector};

/// Backtest execution result
#[derive(Debug)]
pub struct BacktestResult<R> {
    pub results: Vec<R>,
    pub sessions_processed: usize,
    pub total_entries: usize,
    pub total_opportunities: usize,
    pub dropped_events: Vec<TradeGenerationError>,
    pub return_basis: ReturnBasis,
    pub margin_config: MarginConfig,
    pub hedge_capital_basis: HedgeCapitalBasis,
    pub hedge_margin_rate: f64,
}

/// Unified backtest result that can hold any strategy result type
#[derive(Debug)]
pub enum UnifiedBacktestResult {
    CalendarSpread(BacktestResult<CalendarSpreadResult>),
    IronButterfly(BacktestResult<IronButterflyResult>),
    Straddle(BacktestResult<StraddleResult>),
    CalendarStraddle(BacktestResult<CalendarStraddleResult>),
    PostEarningsStraddle(BacktestResult<StraddleResult>),
}

// Trait to unify result types for BacktestResult
pub trait TradeResultMethods {
    fn is_winner(&self) -> bool;
    fn pnl(&self) -> Decimal;
    fn pnl_pct(&self) -> Decimal;
    /// The entry basis `pnl_pct` is measured on, per contract
    fn pnl_pct_basis(&self) -> Decimal;
    fn has_hedge_data(&self) -> bool {
        false
    }
    fn hedge_pnl(&self) -> Option<Decimal> {
        None
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        None
    }
    /// The trade's P&L with its hedge, when it was hedged
    fn net_total_pnl(&self) -> Decimal {
        self.total_pnl_with_hedge().unwrap_or_else(|| self.pnl())
    }
    /// `net_total_pnl` as a percentage of the `pnl_pct` basis
    fn net_total_pnl_pct(&self) -> Decimal {
        match self.total_pnl_with_hedge() {
            Some(total) => cs_domain::entities::cost_impls::pnl_pct_on(total, self.pnl_pct_basis()),
            None => self.pnl_pct(),
        }
    }
    /// Entry price for trade-level rule evaluation
    fn entry_price(&self) -> Option<f64> {
        None
    }
}

impl TradeResultMethods for CalendarSpreadResult {
    fn is_winner(&self) -> bool {
        self.is_winner()
    }
    fn pnl(&self) -> Decimal {
        self.pnl
    }
    fn pnl_pct(&self) -> Decimal {
        self.pnl_pct
    }
    fn pnl_pct_basis(&self) -> Decimal {
        self.entry_cost
    }
    fn has_hedge_data(&self) -> bool {
        self.hedge_pnl.is_some()
    }
    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }
    fn entry_price(&self) -> Option<f64> {
        use rust_decimal::prelude::ToPrimitive;
        self.entry_cost.abs().to_f64()
    }
}

impl TradeResultMethods for StraddleResult {
    fn is_winner(&self) -> bool {
        self.is_winner()
    }
    fn pnl(&self) -> Decimal {
        self.pnl
    }
    fn pnl_pct(&self) -> Decimal {
        self.pnl_pct
    }
    fn pnl_pct_basis(&self) -> Decimal {
        self.entry_debit
    }
    fn has_hedge_data(&self) -> bool {
        self.hedge_pnl.is_some()
    }
    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }
    fn entry_price(&self) -> Option<f64> {
        use rust_decimal::prelude::ToPrimitive;
        self.entry_debit.abs().to_f64()
    }
}

impl TradeResultMethods for IronButterflyResult {
    fn is_winner(&self) -> bool {
        self.is_winner()
    }
    fn pnl(&self) -> Decimal {
        self.pnl
    }
    fn pnl_pct(&self) -> Decimal {
        self.pnl_pct
    }
    fn pnl_pct_basis(&self) -> Decimal {
        self.entry_credit
    }
    fn has_hedge_data(&self) -> bool {
        self.hedge_pnl.is_some()
    }
    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }
}

impl TradeResultMethods for CalendarStraddleResult {
    fn is_winner(&self) -> bool {
        self.is_winner()
    }
    fn pnl(&self) -> Decimal {
        self.pnl
    }
    fn pnl_pct(&self) -> Decimal {
        self.pnl_pct
    }
    fn pnl_pct_basis(&self) -> Decimal {
        self.entry_cost
    }
    fn has_hedge_data(&self) -> bool {
        self.hedge_pnl.is_some()
    }
    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge
    }
}

impl<R: TradeResultMethods> BacktestResult<R> {
    /// Share of trades whose P&L, hedge included, is positive. The option
    /// leg alone counted a hedged trade that made money as a loser (RS-4.4).
    pub fn win_rate(&self) -> f64 {
        let winners = self
            .results
            .iter()
            .filter(|r| r.net_total_pnl() > Decimal::ZERO)
            .count();
        let successful_trades = self.results.len();
        if successful_trades == 0 {
            0.0
        } else {
            winners as f64 / successful_trades as f64
        }
    }

    pub fn total_pnl(&self) -> rust_decimal::Decimal {
        self.results.iter().map(|r| r.pnl()).sum()
    }

    /// Check if any trades have hedging data
    pub fn has_hedging(&self) -> bool {
        self.results.iter().any(|r| r.has_hedge_data())
    }

    /// Total hedge P&L from all trades
    pub fn total_hedge_pnl(&self) -> rust_decimal::Decimal {
        self.results.iter().filter_map(|r| r.hedge_pnl()).sum()
    }

    /// Total P&L including hedges
    pub fn total_pnl_with_hedge(&self) -> rust_decimal::Decimal {
        self.results
            .iter()
            .map(|r| r.total_pnl_with_hedge().unwrap_or(r.pnl()))
            .sum()
    }

    pub fn successful_trades(&self) -> usize {
        self.results.len()
    }

    /// Percentage returns, hedge included, for statistical analysis
    fn pnl_pcts(&self) -> Vec<f64> {
        self.results
            .iter()
            .map(|r| {
                let pnl_pct: f64 = r.net_total_pnl_pct().try_into().unwrap_or(0.0);
                pnl_pct / 100.0 // Convert from percentage to decimal (50% -> 0.5)
            })
            .collect()
    }

    /// Mean return (as decimal, e.g., 0.05 = 5%)
    pub fn mean_return(&self) -> f64 {
        let returns = self.pnl_pcts();
        if returns.is_empty() {
            0.0
        } else {
            returns.iter().sum::<f64>() / returns.len() as f64
        }
    }

    /// Sample standard deviation of returns; `None` for fewer than two trades
    pub fn std_return(&self) -> Option<f64> {
        sample_std(&self.pnl_pcts())
    }

    /// Per-trade Sharpe of the returns: mean / sample std, not annualised.
    /// Trades overlap and last days, so sqrt(252) does not apply; the one
    /// annualised Sharpe is `pnl_statistics().sharpe_ratio`.
    /// `None` for fewer than two trades or no dispersion.
    pub fn per_trade_sharpe(&self) -> Option<f64> {
        per_trade_sharpe(&self.pnl_pcts())
    }

    fn winners(&self) -> Vec<&R> {
        self.results
            .iter()
            .filter(|r| r.net_total_pnl() > Decimal::ZERO)
            .collect()
    }

    fn losers(&self) -> Vec<&R> {
        self.results
            .iter()
            .filter(|r| r.net_total_pnl() < Decimal::ZERO)
            .collect()
    }

    /// Average winning trade (in dollars, hedge included)
    pub fn avg_winner(&self) -> rust_decimal::Decimal {
        average_pnl(&self.winners())
    }

    /// Average winning trade (in percent, hedge included)
    pub fn avg_winner_pct(&self) -> f64 {
        average_pnl_pct(&self.winners())
    }

    /// Average losing trade (in dollars, hedge included)
    pub fn avg_loser(&self) -> rust_decimal::Decimal {
        average_pnl(&self.losers())
    }

    /// Average losing trade (in percent, hedge included)
    pub fn avg_loser_pct(&self) -> f64 {
        average_pnl_pct(&self.losers())
    }
}

fn average_pnl<R: TradeResultMethods>(results: &[&R]) -> Decimal {
    if results.is_empty() {
        Decimal::ZERO
    } else {
        let sum: Decimal = results.iter().map(|r| r.net_total_pnl()).sum();
        sum / Decimal::from(results.len())
    }
}

fn average_pnl_pct<R: TradeResultMethods>(results: &[&R]) -> f64 {
    if results.is_empty() {
        0.0
    } else {
        let sum: f64 = results
            .iter()
            .map(|r| {
                let pct: f64 = r.net_total_pnl_pct().try_into().unwrap_or(0.0);
                pct / 100.0
            })
            .sum();
        sum / results.len() as f64
    }
}

// Additional methods for types that implement HasAccounting
impl<R: TradeResultMethods + cs_domain::HasAccounting> BacktestResult<R> {
    /// Capital-weighted return using the configured return basis.
    ///
    /// This weights each trade's return by the capital deployed, ensuring that
    /// trades with larger positions contribute proportionally more to the
    /// overall return calculation.
    ///
    /// Formula: sum(basis_i * return_i) / sum(basis_i)
    ///
    /// This fixes the issue where simple mean return can show positive returns
    /// while total P&L is negative (when larger positions have losses).
    pub fn capital_weighted_return(&self) -> f64 {
        use rust_decimal::prelude::ToPrimitive;

        let mut weighted_sum = 0.0;
        let mut total_basis = 0.0;

        for r in &self.results {
            let Some(basis) = r.return_basis_value_with(
                self.return_basis,
                self.hedge_capital_basis,
                self.hedge_margin_rate,
            ) else {
                continue;
            };
            let Some(ret) = r.return_on_basis_with(
                self.return_basis,
                self.hedge_capital_basis,
                self.hedge_margin_rate,
            ) else {
                continue;
            };

            let basis_f = basis.to_f64().unwrap_or(0.0);
            if basis_f > 0.0 {
                weighted_sum += basis_f * ret;
                total_basis += basis_f;
            }
        }

        if total_basis > 0.0 {
            weighted_sum / total_basis
        } else {
            0.0
        }
    }

    /// Total basis deployed across all trades
    pub fn total_capital_deployed(&self) -> Decimal {
        self.results
            .iter()
            .filter_map(|r| {
                r.return_basis_value_with(
                    self.return_basis,
                    self.hedge_capital_basis,
                    self.hedge_margin_rate,
                )
            })
            .sum()
    }

    /// Return on total basis (total P&L / total basis)
    pub fn return_on_capital(&self) -> f64 {
        use rust_decimal::prelude::ToPrimitive;
        let mut total_basis = Decimal::ZERO;
        let mut total_pnl = Decimal::ZERO;

        for r in &self.results {
            if let Some(basis) = r.return_basis_value_with(
                self.return_basis,
                self.hedge_capital_basis,
                self.hedge_margin_rate,
            ) {
                total_basis += basis;
                total_pnl += r.realized_pnl();
            }
        }

        if total_basis.is_zero() {
            return 0.0;
        }
        (total_pnl / total_basis).to_f64().unwrap_or(0.0)
    }

    /// Profit factor (gross profit / gross loss, hedge included)
    pub fn profit_factor(&self) -> f64 {
        use rust_decimal::prelude::ToPrimitive;
        let gross_profit: Decimal = self
            .results
            .iter()
            .map(|r| r.net_total_pnl())
            .filter(|pnl| *pnl > Decimal::ZERO)
            .sum();
        let gross_loss: Decimal = self
            .results
            .iter()
            .map(|r| r.net_total_pnl())
            .filter(|pnl| *pnl < Decimal::ZERO)
            .map(|pnl| pnl.abs())
            .sum();

        if gross_loss.is_zero() {
            if gross_profit > Decimal::ZERO {
                f64::INFINITY
            } else {
                0.0
            }
        } else {
            (gross_profit / gross_loss).to_f64().unwrap_or(0.0)
        }
    }

    /// Get comprehensive statistics using the accounting module
    pub fn accounting_statistics(&self) -> cs_domain::TradeStatistics {
        let accountings: Vec<_> = self
            .results
            .iter()
            .map(|r| r.to_accounting_with(self.hedge_capital_basis, self.hedge_margin_rate))
            .collect();

        cs_domain::TradeStatistics::from_trades_with_basis(&accountings, self.return_basis)
    }

    /// Number of trades that provide the configured return basis.
    pub fn return_basis_coverage(&self) -> (usize, usize) {
        let total = self.results.len();
        let supported = self
            .results
            .iter()
            .filter(|r| {
                r.return_basis_value_with(
                    self.return_basis,
                    self.hedge_capital_basis,
                    self.hedge_margin_rate,
                )
                .is_some()
            })
            .count();
        (supported, total)
    }
}

// PnL statistics methods for types that implement ToPnlRecord
impl<R: TradeResultMethods + ToPnlRecord> BacktestResult<R> {
    /// Convert all results to TradePnlRecords
    pub fn to_pnl_records(&self) -> Vec<TradePnlRecord> {
        self.results
            .iter()
            .filter_map(|r| {
                match r.to_pnl_record(self.hedge_capital_basis, self.hedge_margin_rate) {
                    Ok(record) => Some(record),
                    Err(err) => {
                        warn!(error = %err, "Skipping trade from PnL statistics");
                        None
                    }
                }
            })
            .collect()
    }

    /// Get comprehensive PnL statistics using daily-normalized returns.
    ///
    /// This implements the spec's normalized return computation:
    /// - Daily returns: r_daily = (1 + r)^(1/T) - 1
    /// - Sharpe: mean(r_daily) / std(r_daily) × sqrt(252)
    /// - Hedge cost ratio: Σ HedgeCost / C_opt
    pub fn pnl_statistics(&self) -> Option<PnlStatistics> {
        let records = self.to_pnl_records();
        PnlStatistics::from_records(&records)
    }
}

// Cost aggregation methods for types that implement HasTradingCost
impl<R: TradeResultMethods + cs_domain::HasTradingCost> BacktestResult<R> {
    /// Check if any trades have trading costs applied
    pub fn has_trading_costs(&self) -> bool {
        self.results.iter().any(|r| r.has_costs())
    }

    /// Total trading costs across all trades
    pub fn total_trading_costs(&self) -> Decimal {
        self.results.iter().filter_map(|r| r.total_costs()).sum()
    }

    /// Total gross P&L before costs
    ///
    /// For trades with costs, uses the stored gross P&L.
    /// For trades without costs, uses the current P&L (which is gross).
    pub fn total_gross_pnl(&self) -> Decimal {
        self.results
            .iter()
            .map(|r| r.gross_pnl().unwrap_or_else(|| r.pnl()))
            .sum()
    }

    /// Total slippage costs across all trades
    pub fn total_slippage(&self) -> Decimal {
        self.results
            .iter()
            .filter_map(|r| r.cost_summary())
            .map(|cs| cs.costs.breakdown.slippage)
            .sum()
    }

    /// Total commission costs across all trades
    pub fn total_commissions(&self) -> Decimal {
        self.results
            .iter()
            .filter_map(|r| r.cost_summary())
            .map(|cs| cs.costs.breakdown.commission)
            .sum()
    }

    /// Cost impact as percentage of gross P&L
    ///
    /// Shows how much of the gross P&L was consumed by trading costs.
    /// Returns 0.0 if gross P&L is zero.
    pub fn cost_impact_pct(&self) -> f64 {
        use rust_decimal::prelude::ToPrimitive;

        let gross = self.total_gross_pnl();
        if gross.is_zero() {
            return 0.0;
        }

        let costs = self.total_trading_costs();
        (costs / gross.abs()).to_f64().unwrap_or(0.0) * 100.0
    }

    /// Number of trades that had costs applied
    pub fn trades_with_costs(&self) -> usize {
        self.results.iter().filter(|r| r.has_costs()).count()
    }

    /// Average cost per trade (only for trades with costs)
    pub fn avg_cost_per_trade(&self) -> Decimal {
        let count = self.trades_with_costs();
        if count == 0 {
            Decimal::ZERO
        } else {
            self.total_trading_costs() / Decimal::from(count)
        }
    }
}

/// Trade generation error
#[derive(Debug, Clone, serde::Serialize)]
pub struct TradeGenerationError {
    pub symbol: String,
    pub earnings_date: NaiveDate,
    pub earnings_time: EarningsTime,
    pub reason: String,
    pub details: Option<String>,
    pub phase: String,
}

/// Main backtest use case
pub struct BacktestUseCase<Opt, Eq>
where
    Opt: OptionsDataRepository,
    Eq: EquityDataRepository,
{
    earnings_repo: Arc<dyn EarningsRepository>,
    options_repo: Arc<Opt>,
    equity_repo: Arc<Eq>,
    config: BacktestConfig,
}

impl<Opt, Eq> BacktestUseCase<Opt, Eq>
where
    Opt: OptionsDataRepository + 'static,
    Eq: EquityDataRepository + 'static,
{
    pub fn new(
        earnings_repo: Box<dyn EarningsRepository>,
        options_repo: Opt,
        equity_repo: Eq,
        config: BacktestConfig,
    ) -> Self {
        Self {
            earnings_repo: Arc::from(earnings_repo),
            options_repo: Arc::new(options_repo),
            equity_repo: Arc::new(equity_repo),
            config,
        }
    }

    /// Execute backtest based on config.spread type
    ///
    /// This is the main entry point that dispatches to the appropriate strategy.
    pub async fn execute(&self) -> Result<UnifiedBacktestResult, BacktestError> {
        self.config
            .validate()
            .map_err(|e| BacktestError::Config(e.to_string()))?;
        let strategy = StrategyDispatch::from_config(self.config.spread, &self.config)
            .map_err(|e| BacktestError::Config(e.to_string()))?;

        match strategy {
            StrategyDispatch::CalendarSpread(s) => {
                let result = self.execute_with_strategy(&s).await?;
                Ok(UnifiedBacktestResult::CalendarSpread(result))
            }
            StrategyDispatch::IronButterfly(s) => {
                let result = self.execute_with_strategy(&s).await?;
                Ok(UnifiedBacktestResult::IronButterfly(result))
            }
            StrategyDispatch::LongIronButterfly(s) => {
                let result = self.execute_with_strategy(&s).await?;
                Ok(UnifiedBacktestResult::IronButterfly(result))
            }
            StrategyDispatch::LongStraddle(s) => {
                let result = self.execute_with_strategy(&s).await?;
                Ok(UnifiedBacktestResult::Straddle(result))
            }
            StrategyDispatch::ShortStraddle(s) => {
                let result = self.execute_with_strategy(&s).await?;
                Ok(UnifiedBacktestResult::Straddle(result))
            }
            StrategyDispatch::PostEarningsStraddle(s) => {
                let result = self.execute_with_strategy(&s).await?;
                Ok(UnifiedBacktestResult::PostEarningsStraddle(result))
            }
            StrategyDispatch::CalendarStraddle(s) => {
                let result = self.execute_with_strategy(&s).await?;
                Ok(UnifiedBacktestResult::CalendarStraddle(result))
            }
        }
    }

    /// Generic backtest executor for any trade strategy
    ///
    /// This method handles the common backtest loop:
    /// 1. Iterate through trading days
    /// 2. Load earnings events
    /// 3. Filter events for entry
    /// 4. Execute trades (parallel or sequential)
    /// 5. Apply post-execution filters
    /// 6. Collect results
    pub async fn execute_with_strategy<S, R>(
        &self,
        strategy: &S,
    ) -> Result<BacktestResult<R>, BacktestError>
    where
        S: TradeStrategy<R> + Sync,
        R: TradeResultMethods + TradeResult + ApplyCosts + HasBprTimeline + Send + Clone,
    {
        let mut all_results: Vec<R> = Vec::new();
        let mut dropped_events: Vec<TradeGenerationError> = Vec::new();

        let selector = self.create_selector();
        let criteria = self.build_expiration_criteria();
        let exec_config = self.create_execution_config();

        // The strategy's evaluator holds the run's rules (file rules plus the
        // migrated legacy filters, see `BacktestConfig::build_rules_config`)
        let rule_evaluator = strategy.rule_evaluator();

        // ===== NEW TRADE-CENTRIC APPROACH =====

        // 1. Determine trading range and timing spec
        let trading_range = self.config.trading_range();
        let timing_spec = self
            .config
            .timing_spec()
            .map_err(|e| BacktestError::Config(e.to_string()))?;
        let filter_criteria = self.config.filter_criteria();

        info!(
            spread = ?self.config.spread,
            start = %trading_range.start,
            end = %trading_range.end,
            "Starting trade-centric backtest"
        );

        // 2. Calculate event search range based on timing
        let (search_start, search_end) = timing_spec.event_search_range(&trading_range);

        debug!(
            search_start = %search_start,
            search_end = %search_end,
            "Loading events in search range"
        );

        // 3. Load all potentially relevant events
        let all_events = self
            .earnings_repo
            .load_earnings(search_start, search_end, self.config.symbols.as_deref())
            .await
            .map_err(|e| BacktestError::Repository(e.to_string()))?;

        info!(events_loaded = all_events.len(), "Events loaded");
        // An earnings source that yields nothing used to exit 0 with a
        // silent empty run (RS-6.1)
        if all_events.is_empty() {
            warn!(
                source = %self.config.earnings_source,
                from = %search_start,
                to = %search_end,
                "No earnings events loaded; check the earnings source"
            );
        }
        // A requested symbol the source has no event for used to vanish:
        // --symbols AAPL on TradingView ran 0 events and exited 0 (RS-6.4)
        if let Some(wanted) = self.config.symbols.as_deref() {
            let missing = symbols_without_events(wanted, &all_events);
            if !missing.is_empty() {
                warn!(
                    ?missing,
                    source = %self.config.earnings_source,
                    "No earnings events for these symbols"
                );
            }
        }

        // 4. Discover tradable events (entry date in trading range)
        let tradable_events = trading_range.discover_tradable_events(&all_events, &timing_spec);

        info!(
            tradable_events = tradable_events.len(),
            "Tradable events discovered"
        );

        // Debug: Log what's in the config
        debug!(
            "Config values: min_market_cap={:?}, symbols={:?}",
            self.config.min_market_cap, self.config.symbols
        );
        debug!(
            "FilterCriteria values: min_market_cap={:?}, symbols={:?}",
            filter_criteria.min_market_cap, filter_criteria.symbols
        );

        // Log active filters
        info!("Applying entry filters:");
        if let Some(min_cap) = filter_criteria.min_market_cap {
            info!(
                "  - Market cap >= ${:.0}B",
                min_cap as f64 / 1_000_000_000.0
            );
        } else {
            info!("  - Market cap filter: NOT CONFIGURED");
        }
        if let Some(ref symbols) = filter_criteria.symbols {
            info!("  - Symbol whitelist: {:?}", symbols);
        }
        info!(
            "  - Entry checks: premium >= ${}/share, per-leg IV <= {}",
            exec_config.min_entry_cost,
            exec_config
                .max_leg_iv
                .map_or("no limit".to_string(), |iv| format!("{:.0}%", iv * 100.0))
        );
        if rule_evaluator.has_rules() {
            let rules_config = rule_evaluator.config();
            if !rules_config.event.is_empty() {
                info!("  - Event rules: {} rule(s)", rules_config.event.len());
                for rule in &rules_config.event {
                    info!("    • {}", rule.name());
                }
            }
            if !rules_config.market.is_empty() {
                info!(
                    "  - Market rules: {} rule(s) (checked during execution)",
                    rules_config.market.len()
                );
                for rule in &rules_config.market {
                    info!("    • {}", rule.name());
                }
            }
        }

        // 5. Filter by market cap, symbols, and event-level rules
        let mut filtered_by_symbol = 0;
        let mut filtered_by_cap = 0;
        let mut filtered_no_cap = 0;
        let mut filtered_by_event_rules = 0;
        let mut filtered_events = Vec::new();

        for te in tradable_events {
            let symbol_ok = filter_criteria.symbol_matches(te.symbol());
            let cap_ok = filter_criteria.market_cap_matches(te.event.market_cap);
            let rules_ok = rule_evaluator.eval_event_rules(&te.event);

            if !symbol_ok {
                filtered_by_symbol += 1;
                continue;
            }
            if !cap_ok {
                // A missing cap fails the filter too, but is counted apart:
                // one log line hid it among the small caps (RS-6.9)
                if te.event.market_cap.is_none() {
                    filtered_no_cap += 1;
                } else {
                    filtered_by_cap += 1;
                }
                debug!(
                    symbol = te.symbol(),
                    event_market_cap = ?te.event.market_cap,
                    required_min = ?filter_criteria.min_market_cap,
                    "Event filtered out by market cap"
                );
                continue;
            }
            if !rules_ok {
                filtered_by_event_rules += 1;
                debug!(
                    symbol = te.symbol(),
                    "Event filtered out by event-level rules"
                );
                continue;
            }

            // Passed all filters
            filtered_events.push(te);
        }

        // Log filter results
        let total_filtered =
            filtered_by_symbol + filtered_by_cap + filtered_no_cap + filtered_by_event_rules;
        let total_input = filtered_events.len() + total_filtered;

        info!(
            "Event filtering: {} → {} events ({} filtered out)",
            total_input,
            filtered_events.len(),
            total_filtered
        );

        if total_filtered == 0 {
            info!("  ✓ All events passed filters");
        } else {
            if filtered_by_symbol > 0 {
                info!("  ✗ Filtered by symbol: {}", filtered_by_symbol);
            }
            if filtered_by_cap > 0 {
                info!("  ✗ Filtered by market cap: {}", filtered_by_cap);
            }
            if filtered_no_cap > 0 {
                info!(
                    "  ✗ No market cap in the earnings data: {}",
                    filtered_no_cap
                );
            }
            if filtered_by_event_rules > 0 {
                info!("  ✗ Filtered by event rules: {}", filtered_by_event_rules);
            }
        }

        let total_opportunities = filtered_events.len();

        // 6. Execute trades (trade-by-trade)
        let tradable_refs: Vec<&TradableEvent> = filtered_events.iter().collect();
        let batch_results = self
            .execute_tradable_batch(
                &tradable_refs,
                strategy,
                &*selector,
                &criteria,
                &exec_config,
            )
            .await;

        // 7. Collect and apply post-execution filters. Only the traded-legs
        // basis of min_iv_ratio is checked here; the ATM 7/30 basis is a
        // market rule, checked before selection (RS-1.7)
        let min_iv_ratio = match self.config.selection.min_iv_ratio_basis {
            IvRatioBasis::TradedLegs => self.config.selection.min_iv_ratio,
            IvRatioBasis::Atm7Over30 => None,
        };
        for (outcome, tradable) in batch_results.into_iter().zip(filtered_events.iter()) {
            match outcome {
                TradeExecutionOutcome::Executed(result) => {
                    if strategy.apply_filter(&result, min_iv_ratio) {
                        all_results.push(result);
                    } else if let Some(error) =
                        strategy.create_filter_error(&result, &tradable.event)
                    {
                        dropped_events.push(error);
                    }
                }
                TradeExecutionOutcome::Dropped(error) => {
                    dropped_events.push(error);
                }
            }
        }

        let sessions_processed = 1usize; // Single pass in new model

        let total_entries = all_results.len();

        info!(
            sessions_processed,
            total_opportunities,
            results_count = total_entries,
            dropped_count = dropped_events.len(),
            "Backtest completed"
        );

        Ok(BacktestResult {
            results: all_results,
            sessions_processed,
            total_entries,
            total_opportunities,
            dropped_events,
            return_basis: self.config.return_basis,
            margin_config: self.config.margin.clone(),
            hedge_capital_basis: self.config.hedge_config.capital_basis,
            hedge_margin_rate: self.config.hedge_config.margin_rate,
        })
    }

    /// Execute a batch of tradable events (NEW: trade-centric)
    ///
    /// Takes resolved TradableEvent objects with pre-computed entry/exit times.
    async fn execute_tradable_batch<S, R>(
        &self,
        tradable_events: &[&TradableEvent],
        strategy: &S,
        selector: &dyn StrikeSelector,
        criteria: &ExpirationCriteria,
        exec_config: &ExecutionConfig,
    ) -> Vec<TradeExecutionOutcome<R>>
    where
        S: TradeStrategy<R> + Sync,
        R: TradeResultMethods + TradeResult + ApplyCosts + HasBprTimeline + Send,
    {
        let options_repo = Arc::clone(&self.options_repo);
        let equity_repo = Arc::clone(&self.equity_repo);
        crate::batch::BatchRunner::run(tradable_events, self.config.parallel, |tradable| {
            let tradable = *tradable;
            let event = &tradable.event;
            strategy.execute_trade(
                Arc::clone(&options_repo) as Arc<dyn OptionsDataRepository>,
                Arc::clone(&equity_repo) as Arc<dyn EquityDataRepository>,
                selector,
                criteria,
                exec_config,
                event,
                tradable.entry_datetime(),
                tradable.exit_datetime(),
            )
        })
        .await
    }

    /// Create strike selector based on config
    pub fn create_selector(&self) -> Box<dyn StrikeSelector> {
        match self.config.selection_strategy {
            SelectionType::ATM => Box::new(
                ATMStrategy::new(self.config.selection.clone())
                    .with_strike_match_mode(self.config.strike_match_mode),
            ),
            SelectionType::Delta => Box::new(
                DeltaStrategy::fixed(self.config.target_delta, self.config.selection.clone())
                    .with_strike_match_mode(self.config.strike_match_mode)
                    .with_vol_model(self.config.vol_model),
            ),
            SelectionType::DeltaScan => Box::new(
                DeltaStrategy::scanning(
                    self.config.delta_range,
                    self.config.delta_scan_steps,
                    self.config.selection.clone(),
                )
                .with_strike_match_mode(self.config.strike_match_mode)
                .with_vol_model(self.config.vol_model),
            ),
        }
    }

    /// Build expiration criteria from config
    fn build_expiration_criteria(&self) -> ExpirationCriteria {
        ExpirationCriteria::new(
            self.config.selection.min_short_dte,
            self.config.selection.max_short_dte,
            self.config.selection.min_long_dte,
            self.config.selection.max_long_dte,
        )
    }

    /// Create execution config based on spread type
    fn create_execution_config(&self) -> ExecutionConfig {
        trade_execution_config(&self.config)
    }
}

/// The execution config a run's trades use: entry checks, costs, margin,
/// and hedging and attribution when enabled
fn trade_execution_config(config: &BacktestConfig) -> ExecutionConfig {
    use crate::config::SpreadType;
    // the per-leg cap falls back to max_entry_iv so a config that only sets that keeps its check
    let max_leg_iv = config.max_leg_iv.or(config.max_entry_iv);
    let base_config = match config.spread {
        SpreadType::Calendar => ExecutionConfig::for_calendar_spread(max_leg_iv),
        SpreadType::IronButterfly | SpreadType::LongIronButterfly => {
            ExecutionConfig::for_iron_butterfly(max_leg_iv)
        }
        SpreadType::Straddle | SpreadType::ShortStraddle | SpreadType::PostEarningsStraddle => {
            ExecutionConfig::for_straddle(max_leg_iv)
        }
        SpreadType::CalendarStraddle => ExecutionConfig::for_calendar_straddle(max_leg_iv),
    };

    let exec_config = base_config
        .with_min_entry_cost(config.entry_checks.min_entry_cost.for_spread(config.spread))
        .with_trading_costs(config.trading_costs.clone())
        .with_margin_config(config.margin.clone());

    let exec_config = if config.hedge_config.is_enabled() {
        exec_config.with_hedging(config.hedge_config.clone())
    } else {
        exec_config
    };

    // --attribution used to stop here: execute_common always saw no
    // attribution config, so no trade got an attribution block (RS-2.2)
    match &config.attribution_config {
        Some(attribution) if attribution.enabled => {
            exec_config.with_attribution(attribution.clone())
        }
        _ => exec_config,
    }
}

#[cfg(test)]
mod execution_config_tests {
    use super::*;

    #[test]
    fn execution_config_carries_attribution() {
        let mut config = BacktestConfig::default();
        assert!(trade_execution_config(&config).attribution_config.is_none());

        config.attribution_config = Some(AttributionConfig {
            enabled: true,
            ..AttributionConfig::default()
        });
        assert!(trade_execution_config(&config).attribution_config.is_some());
    }

    /// ADR-0007: the per-leg cap is `max_leg_iv`; when unset it takes `max_entry_iv`, so a config
    /// that only sets `max_entry_iv` keeps the per-leg check it always had
    #[test]
    fn the_per_leg_cap_defaults_to_max_entry_iv() {
        let mut config = BacktestConfig::default();
        assert_eq!(trade_execution_config(&config).max_leg_iv, None);

        config.max_entry_iv = Some(1.5);
        assert_eq!(trade_execution_config(&config).max_leg_iv, Some(1.5));

        config.max_leg_iv = Some(2.0);
        assert_eq!(trade_execution_config(&config).max_leg_iv, Some(2.0));
    }
}

#[cfg(test)]
mod statistics_tests {
    use super::*;

    /// A result that carries only its percentage return.
    struct PctResult(Decimal);

    impl TradeResultMethods for PctResult {
        fn is_winner(&self) -> bool {
            self.0 > Decimal::ZERO
        }
        fn pnl(&self) -> Decimal {
            self.0
        }
        fn pnl_pct(&self) -> Decimal {
            self.0
        }
        fn pnl_pct_basis(&self) -> Decimal {
            Decimal::from(100)
        }
    }

    fn backtest(pcts: &[Decimal]) -> BacktestResult<PctResult> {
        BacktestResult {
            results: pcts.iter().copied().map(PctResult).collect(),
            sessions_processed: 1,
            total_entries: pcts.len(),
            total_opportunities: pcts.len(),
            dropped_events: Vec::new(),
            return_basis: ReturnBasis::Premium,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: HedgeCapitalBasis::default(),
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        }
    }

    /// A hedged result: option P&L and total P&L with the hedge, on a
    /// $1,000 basis
    struct Hedged {
        pnl: Decimal,
        total: Option<Decimal>,
    }

    impl TradeResultMethods for Hedged {
        fn is_winner(&self) -> bool {
            self.pnl > Decimal::ZERO
        }
        fn pnl(&self) -> Decimal {
            self.pnl
        }
        fn pnl_pct(&self) -> Decimal {
            self.pnl / Decimal::from(10)
        }
        fn pnl_pct_basis(&self) -> Decimal {
            Decimal::from(1000)
        }
        fn total_pnl_with_hedge(&self) -> Option<Decimal> {
            self.total
        }
    }

    /// SAIA: option -$507.27, hedge +$739.33, total +$230.82 (RS-4.4)
    #[test]
    fn hedged_winner_counts_as_win() {
        let saia = Hedged {
            pnl: Decimal::new(-50727, 2),
            total: Some(Decimal::new(23082, 2)),
        };
        let unhedged_loser = Hedged {
            pnl: Decimal::from(-100),
            total: None,
        };
        let result = BacktestResult {
            results: vec![saia, unhedged_loser],
            sessions_processed: 1,
            total_entries: 2,
            total_opportunities: 2,
            dropped_events: Vec::new(),
            return_basis: ReturnBasis::Premium,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: HedgeCapitalBasis::default(),
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        };

        assert_eq!(result.win_rate(), 0.5);
        assert_eq!(result.avg_winner(), Decimal::new(23082, 2));
        assert!((result.avg_winner_pct() - 0.23082).abs() < 1e-12);
        assert_eq!(result.avg_loser(), Decimal::from(-100));
        // (+23.082% - 10%) / 2
        assert!((result.mean_return() - 0.06541).abs() < 1e-12);
    }

    /// AAPL on a source with no AAPL rows is reported (RS-6.4)
    #[test]
    fn reports_symbols_without_events() {
        let events = vec![EarningsEvent::new(
            "msft".into(),
            chrono::NaiveDate::from_ymd_opt(2025, 7, 30).unwrap(),
            cs_domain::EarningsTime::AfterMarketClose,
        )];
        let wanted = vec!["AAPL".to_string(), "MSFT".to_string()];
        assert_eq!(symbols_without_events(&wanted, &events), vec!["AAPL"]);
    }

    #[test]
    fn per_trade_sharpe_is_not_annualized() {
        // +10%, -5%, +20%: mean 8.33%, sample std 12.58%
        let result = backtest(&[Decimal::from(10), Decimal::from(-5), Decimal::from(20)]);

        assert!((result.std_return().unwrap() - 0.12583).abs() < 1e-4);
        assert!((result.per_trade_sharpe().unwrap() - 0.662).abs() < 1e-3);
    }

    /// One trade has no dispersion: undefined, not 0.00 (review 0.9)
    #[test]
    fn std_and_sharpe_are_undefined_for_fewer_than_two_trades() {
        assert_eq!(backtest(&[]).std_return(), None);
        let one = backtest(&[Decimal::from(10)]);
        assert_eq!(one.std_return(), None);
        assert_eq!(one.per_trade_sharpe(), None);
        // identical returns have a std of 0 and no Sharpe
        let flat = backtest(&[Decimal::from(5), Decimal::from(5)]);
        assert_eq!(flat.std_return(), Some(0.0));
        assert_eq!(flat.per_trade_sharpe(), None);
    }
}

/// The requested symbols with no event among `events` (case-insensitive)
pub fn symbols_without_events(wanted: &[String], events: &[EarningsEvent]) -> Vec<String> {
    wanted
        .iter()
        .filter(|symbol| {
            !events
                .iter()
                .any(|event| event.symbol.eq_ignore_ascii_case(symbol))
        })
        .cloned()
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub enum BacktestError {
    #[error("Repository error: {0}")]
    Repository(String),
    #[error("Config error: {0}")]
    Config(String),
    #[error("Strategy error: {0}")]
    Strategy(String),
    #[error("Pricing error: {0}")]
    Pricing(String),
}
