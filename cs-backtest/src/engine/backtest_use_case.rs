use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::sync::Arc;
use tracing::{debug, info, warn};

use crate::config::BacktestDependencies;
use crate::runner::{execute_trade_lifecycle, TradeExecutionOutcome};
use cs_domain::pnl::{per_trade_sharpe, sample_std, PnlStatistics, ToPnlRecord, TradePnlRecord};
use cs_domain::*;
use cs_position::{ExecutionConfig, HasBprTimeline};
use cs_pricing::composite_pricer::{
    CalendarSpreadPricer, CalendarStraddleCompositePricer, CompositePricer, CompositePricing,
    IronButterflyCompositePricer, LongIronButterflyCompositePricer, ShortStraddlePricer,
};
use cs_pricing::TradePricer;
use cs_strategy::strategies::StrategyCatalog;
use cs_strategy::{EntryMetrics, OptionsStrategy};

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
    fn iv_ratio_entry(&self) -> Option<f64> {
        None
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
    fn iv_ratio_entry(&self) -> Option<f64> {
        self.iv_ratio_entry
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

/// Main backtest use case (pure simulation runner with injected dependencies)
pub struct BacktestUseCase<Opt, Eq>
where
    Opt: OptionsDataRepository,
    Eq: EquityDataRepository,
{
    earnings_repo: Arc<dyn EarningsRepository>,
    options_repo: Arc<Opt>,
    equity_repo: Arc<Eq>,
    deps: BacktestDependencies,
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
        deps: BacktestDependencies,
    ) -> Self {
        Self {
            earnings_repo: Arc::from(earnings_repo),
            options_repo: Arc::new(options_repo),
            equity_repo: Arc::new(equity_repo),
            deps,
        }
    }

    fn base_pricer(&self) -> CompositePricer {
        CompositePricer::with_pricing_model(self.deps.pricing_model)
            .with_fill_policy(self.deps.fill_policy)
            .with_condition_pricing(self.deps.condition_pricing)
    }

    /// Execute backtest using the injected `StrategyCatalog`.
    pub async fn execute(&self) -> Result<UnifiedBacktestResult, BacktestError> {
        let base = self.base_pricer();
        match &self.deps.strategy {
            StrategyCatalog::CalendarSpread(s) => {
                let result = self
                    .execute_with_strategy(s, &CalendarSpreadPricer(base))
                    .await?;
                Ok(UnifiedBacktestResult::CalendarSpread(result))
            }
            StrategyCatalog::ShortIronButterfly(s) => {
                let result = self
                    .execute_with_strategy(s, &IronButterflyCompositePricer(base))
                    .await?;
                Ok(UnifiedBacktestResult::IronButterfly(result))
            }
            StrategyCatalog::LongIronButterfly(s) => {
                let result = self
                    .execute_with_strategy(s, &LongIronButterflyCompositePricer(base))
                    .await?;
                Ok(UnifiedBacktestResult::IronButterfly(result))
            }
            StrategyCatalog::LongStraddle(s) => {
                let result = self.execute_with_strategy(s, &base).await?;
                Ok(UnifiedBacktestResult::Straddle(result))
            }
            StrategyCatalog::ShortStraddle(s) => {
                let result = self
                    .execute_with_strategy(s, &ShortStraddlePricer(base))
                    .await?;
                Ok(UnifiedBacktestResult::Straddle(result))
            }
            StrategyCatalog::PostEarningsStraddle(s) => {
                let result = self.execute_with_strategy(s, &base).await?;
                Ok(UnifiedBacktestResult::PostEarningsStraddle(result))
            }
            StrategyCatalog::CalendarStraddle(s) => {
                let result = self
                    .execute_with_strategy(s, &CalendarStraddleCompositePricer(base))
                    .await?;
                Ok(UnifiedBacktestResult::CalendarStraddle(result))
            }
        }
    }

    /// Generic backtest executor for any pure `OptionsStrategy` + `TradePricer`.
    pub async fn execute_with_strategy<S, Pr, R>(
        &self,
        strategy: &S,
        pricer: &Pr,
    ) -> Result<BacktestResult<R>, BacktestError>
    where
        S: OptionsStrategy + Sync,
        S::Trade: cs_position::ExecutableTrade<Pricer = Pr, Pricing = CompositePricing, Result = R>
            + CompositeTrade
            + Clone
            + Send
            + Sync,
        Pr: TradePricer<Trade = S::Trade, Pricing = CompositePricing> + Send + Sync,
        R: TradeResultMethods + TradeResult + ApplyCosts + HasBprTimeline + Send + Clone,
    {
        let mut all_results: Vec<R> = Vec::new();
        let mut dropped_events: Vec<TradeGenerationError> = Vec::new();

        let exec_config = &self.deps.exec_config;
        let rule_evaluator = strategy.rules();
        let trading_range = &self.deps.trading_range;
        let timing_spec = &self.deps.timing_spec;
        let filter_criteria = &self.deps.filter_criteria;

        info!(
            strategy = strategy.name(),
            start = %trading_range.start,
            end = %trading_range.end,
            "Starting trade-centric backtest"
        );

        let (search_start, search_end) = timing_spec.event_search_range(trading_range);

        debug!(
            search_start = %search_start,
            search_end = %search_end,
            "Loading events in search range"
        );

        let all_events = self
            .earnings_repo
            .load_earnings(search_start, search_end, filter_criteria.symbols.as_deref())
            .await
            .map_err(|e| BacktestError::Repository(e.to_string()))?;

        info!(events_loaded = all_events.len(), "Events loaded");
        if all_events.is_empty() {
            warn!(
                source = %self.deps.earnings_source_label,
                from = %search_start,
                to = %search_end,
                "No earnings events loaded; check the earnings source"
            );
        }
        if let Some(wanted) = filter_criteria.symbols.as_deref() {
            let missing = symbols_without_events(wanted, &all_events);
            if !missing.is_empty() {
                warn!(
                    ?missing,
                    source = %self.deps.earnings_source_label,
                    "No earnings events for these symbols"
                );
            }
        }

        let tradable_events = trading_range.discover_tradable_events(&all_events, timing_spec);

        info!(
            tradable_events = tradable_events.len(),
            "Tradable events discovered"
        );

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
                if te.event.market_cap.is_none() {
                    filtered_no_cap += 1;
                } else {
                    filtered_by_cap += 1;
                }
                continue;
            }
            if !rules_ok {
                filtered_by_event_rules += 1;
                continue;
            }

            filtered_events.push(te);
        }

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

        let tradable_refs: Vec<&TradableEvent> = filtered_events.iter().collect();
        let batch_results = self
            .execute_tradable_batch(&tradable_refs, strategy, pricer, exec_config)
            .await;

        for (outcome, tradable) in batch_results.into_iter().zip(filtered_events.iter()) {
            match outcome {
                TradeExecutionOutcome::Executed(result) => {
                    let metrics = EntryMetrics {
                        success: result.success(),
                        iv_ratio_entry: result.iv_ratio_entry(),
                    };
                    match strategy.check_entry_metrics(&metrics) {
                        Ok(()) => all_results.push(result),
                        Err(rej) => dropped_events.push(TradeGenerationError {
                            symbol: tradable.event.symbol.clone(),
                            earnings_date: tradable.event.earnings_date,
                            earnings_time: tradable.event.earnings_time,
                            reason: rej.reason.into(),
                            details: Some(rej.details),
                            phase: rej.phase.into(),
                        }),
                    }
                }
                TradeExecutionOutcome::Dropped(error) => {
                    dropped_events.push(error);
                }
            }
        }

        let sessions_processed = 1usize;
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
            return_basis: self.deps.return_basis,
            margin_config: exec_config.margin_config.clone(),
            hedge_capital_basis: self.deps.hedge_capital_basis,
            hedge_margin_rate: self.deps.hedge_margin_rate,
        })
    }

    async fn execute_tradable_batch<S, Pr, R>(
        &self,
        tradable_events: &[&TradableEvent],
        strategy: &S,
        pricer: &Pr,
        exec_config: &ExecutionConfig,
    ) -> Vec<TradeExecutionOutcome<R>>
    where
        S: OptionsStrategy + Sync,
        S::Trade: cs_position::ExecutableTrade<Pricer = Pr, Pricing = CompositePricing, Result = R>
            + CompositeTrade
            + Clone
            + Send
            + Sync,
        Pr: TradePricer<Trade = S::Trade, Pricing = CompositePricing> + Send + Sync,
        R: TradeResultMethods + TradeResult + ApplyCosts + HasBprTimeline + Send,
    {
        let options_repo = Arc::clone(&self.options_repo);
        let equity_repo = Arc::clone(&self.equity_repo);
        let selector = self.deps.selector.as_ref();
        let criteria = &self.deps.criteria;
        crate::batch::BatchRunner::run(tradable_events, self.deps.parallel, |tradable| {
            let tradable = *tradable;
            let event = &tradable.event;
            execute_trade_lifecycle(
                strategy,
                pricer,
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
