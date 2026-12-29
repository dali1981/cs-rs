use chrono::NaiveDate;
use cs_domain::decimal_to_f64;
use rust_decimal::Decimal;
use std::sync::Arc;
use tracing::{debug, info, warn};

use crate::config::BacktestDependencies;
use cs_domain::pnl::{per_trade_sharpe, sample_std, PnlStatistics, ToPnlRecord, TradePnlRecord};
use cs_domain::*;

/// Backtest execution result
#[derive(Debug)]
pub struct BacktestResult<R> {
    pub results: Vec<R>,
    pub total_opportunities: usize,
    pub dropped_events: Vec<TradeGenerationError>,
    pub return_basis: ReturnBasis,
    pub margin_config: MarginConfig,
    pub hedge_capital_basis: HedgeCapitalBasis,
    pub hedge_margin_rate: f64,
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
    /// Optional enrichment degradation tags recorded on this trade result.
    fn degraded_enrichments(&self) -> &std::collections::BTreeSet<EnrichmentDegradation> {
        static EMPTY: std::collections::BTreeSet<EnrichmentDegradation> =
            std::collections::BTreeSet::new();
        &EMPTY
    }
}

impl TradeResultMethods for StructuredTradeResult {
    fn is_winner(&self) -> bool {
        self.is_winner()
    }
    fn pnl(&self) -> Decimal {
        self.pnl.value()
    }
    fn pnl_pct(&self) -> Decimal {
        self.pnl_pct
    }
    fn pnl_pct_basis(&self) -> Decimal {
        self.entry_net_cost.value()
    }
    fn has_hedge_data(&self) -> bool {
        self.hedge_pnl.is_some()
    }
    fn iv_ratio_entry(&self) -> Option<f64> {
        self.entry_iv_ratio()
    }
    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl.map(|v| v.value())
    }
    fn total_pnl_with_hedge(&self) -> Option<Decimal> {
        self.total_pnl_with_hedge.map(|v| v.value())
    }
    fn entry_price(&self) -> Option<f64> {
        self.entry_net_cost.abs().checked_to_f64()
    }
    fn degraded_enrichments(&self) -> &std::collections::BTreeSet<EnrichmentDegradation> {
        &self.degraded_enrichments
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

    /// Option-leg `total_pnl` per trade; zero when there are no trades.
    pub fn avg_pnl(&self) -> rust_decimal::Decimal {
        if self.results.is_empty() {
            Decimal::ZERO
        } else {
            self.total_pnl() / Decimal::from(self.results.len())
        }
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
            .filter_map(|r| decimal_to_f64(r.net_total_pnl_pct()))
            .map(|pct| pct / 100.0) // percentage to decimal (50% -> 0.5)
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

    /// Count how many executed trades recorded each enrichment degradation tag.
    pub fn degraded_enrichment_counts(
        &self,
    ) -> std::collections::BTreeMap<EnrichmentDegradation, usize> {
        count_degraded_enrichments(self.results.iter().map(|r| r.degraded_enrichments()))
    }

    /// Number of executed trades with at least one degraded optional enrichment.
    pub fn degraded_trade_count(&self) -> usize {
        count_degraded_trades(self.results.iter().map(|r| r.degraded_enrichments()))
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
        let pcts: Vec<f64> = results
            .iter()
            .filter_map(|r| decimal_to_f64(r.net_total_pnl_pct()))
            .map(|pct| pct / 100.0)
            .collect();
        pcts.iter().sum::<f64>() / pcts.len() as f64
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

            let Some(basis_f) = decimal_to_f64(basis) else {
                continue;
            };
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
        decimal_to_f64(total_pnl / total_basis).unwrap_or(f64::NAN)
    }

    /// Profit factor (gross profit / gross loss, hedge included)
    pub fn profit_factor(&self) -> f64 {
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
            decimal_to_f64(gross_profit / gross_loss).unwrap_or(f64::NAN)
        }
    }

    /// Get comprehensive statistics using the accounting module for an explicit return basis.
    ///
    /// Includes every executed trade (trades whose `try_capital_required()` is `None` are kept
    /// with `capital_required = None` so they still contribute to `Premium`, `MaxLoss`, `BprPeak`,
    /// `BprAvg`, P&L, and accurate `basis_coverage` denominators).
    pub fn accounting_statistics_for_basis(
        &self,
        basis: ReturnBasis,
    ) -> cs_domain::TradeStatistics {
        let accountings: Vec<_> = self
            .results
            .iter()
            .map(|r| {
                r.to_accounting_with(
                    self.hedge_capital_basis,
                    self.hedge_margin_rate,
                    self.margin_config.use_maintenance,
                )
            })
            .collect();

        cs_domain::TradeStatistics::from_trades_with_basis(&accountings, basis)
    }

    /// Get comprehensive statistics using the accounting module on the configured return basis.
    pub fn accounting_statistics(&self) -> cs_domain::TradeStatistics {
        self.accounting_statistics_for_basis(self.return_basis)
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
        let gross = self.total_gross_pnl();
        if gross.is_zero() {
            return 0.0;
        }

        let costs = self.total_trading_costs();
        decimal_to_f64(costs / gross.abs()).unwrap_or(f64::NAN) * 100.0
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
pub struct BacktestUseCase {
    earnings_repo: Arc<dyn EarningsRepository>,
    pub(crate) options_repo: Arc<dyn OptionsDataRepository>,
    pub(crate) equity_repo: Arc<dyn EquityDataRepository>,
    pub(crate) deps: BacktestDependencies,
}

impl BacktestUseCase {
    pub fn new<Opt, Eq>(
        earnings_repo: Box<dyn EarningsRepository>,
        options_repo: Opt,
        equity_repo: Eq,
        deps: BacktestDependencies,
    ) -> Self
    where
        Opt: OptionsDataRepository + 'static,
        Eq: EquityDataRepository + 'static,
    {
        Self::from_shared(
            earnings_repo,
            Arc::new(options_repo),
            Arc::new(equity_repo),
            deps,
        )
    }

    pub fn from_shared(
        earnings_repo: Box<dyn EarningsRepository>,
        options_repo: Arc<dyn OptionsDataRepository>,
        equity_repo: Arc<dyn EquityDataRepository>,
        deps: BacktestDependencies,
    ) -> Self {
        Self {
            earnings_repo: Arc::from(earnings_repo),
            options_repo,
            equity_repo,
            deps,
        }
    }

    pub(crate) fn base_pricer(&self) -> cs_pricing::composite_pricer::CompositePricer {
        cs_pricing::composite_pricer::CompositePricer::with_pricing_model(self.deps.pricing_model)
            .with_fill_policy(self.deps.fill_policy)
            .with_condition_pricing(self.deps.condition_pricing)
            .with_max_bar_age_minutes(self.deps.max_option_bar_age_minutes)
    }

    /// Execute backtest using the injected `ComposedStrategy` through the single
    /// unified structured-trade execution pipeline.
    pub async fn execute(&self) -> Result<BacktestResult<StructuredTradeResult>, BacktestError> {
        let matrix = self
            .execute_structured_vehicles(
                self.deps.strategy.signal(),
                std::slice::from_ref(self.deps.strategy.vehicle()),
                Some(&self.deps.strategy),
            )
            .await?;
        let dropped_events = matrix
            .dropped_events
            .into_iter()
            .map(|(_, err)| err)
            .collect();

        Ok(BacktestResult {
            results: matrix.results,
            total_opportunities: matrix.total_opportunities,
            dropped_events,
            return_basis: matrix.return_basis,
            margin_config: matrix.margin_config,
            hedge_capital_basis: matrix.hedge_capital_basis,
            hedge_margin_rate: matrix.hedge_margin_rate,
        })
    }

    pub(crate) async fn load_and_filter_events(
        &self,
        rule_evaluator: &cs_strategy::RuleEvaluator,
        run_label: &str,
    ) -> Result<Vec<TradableEvent>, BacktestError> {
        let exec_config = &self.deps.exec_config;
        let trading_range = &self.deps.trading_range;
        let timing_spec = &self.deps.timing_spec;
        let filter_criteria = &self.deps.filter_criteria;

        info!(
            strategy = run_label,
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
            .await?;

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
            "  - Entry checks: premium per share >= {}, per-leg IV <= {}",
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

        Ok(filtered_events)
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

    #[test]
    fn avg_pnl_is_total_pnl_over_trades() {
        assert_eq!(backtest(&[]).avg_pnl(), Decimal::ZERO);
        let trades = backtest(&[Decimal::from(10), Decimal::from(-4), Decimal::from(3)]);
        assert_eq!(trades.avg_pnl(), Decimal::from(3));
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

    #[test]
    fn dom05_accounting_statistics_keeps_trades_separates_costs_and_supports_bpr() {
        use chrono::{NaiveDate, TimeZone, Utc};
        use cs_domain::entities::CostSummary;
        use cs_domain::trading_costs::{TradeSide, TradingCost};

        let d = Decimal::from;
        let make_trade = |cap: Option<Decimal>, bpr: Option<BprTimeline>, hedge: bool| {
            let gross_pnl = d(100);
            let trading_costs = d(10);
            let option_pnl = d(90);
            let (hedge_position, hedge_pnl, total_pnl_with_hedge) = if hedge {
                (
                    Some(HedgePosition {
                        total_cost: d(15),
                        peak_long_shares: 10,
                        peak_long_spot: 100.0,
                        ..HedgePosition::default()
                    }),
                    Some(d(40)),
                    Some(d(115)),
                )
            } else {
                (None, None, None)
            };
            StructuredTradeResult {
                signal_name: "s".into(),
                vehicle_id: "straddle-long".into(),
                structure_kind: StructureKind::Straddle,
                direction: TradeDirection::Long,
                option_type: CallPut::Call,
                symbol: "TEST".into(),
                earnings_date: None,
                earnings_time: None,
                entry_time: Utc.with_ymd_and_hms(2025, 1, 10, 15, 0, 0).unwrap(),
                exit_time: Utc.with_ymd_and_hms(2025, 1, 15, 15, 0, 0).unwrap(),
                n_legs: 2,
                center_strike: Some(Strike::new(d(100)).unwrap()),
                lower_strike: None,
                upper_strike: None,
                front_expiry: Some(NaiveDate::from_ymd_opt(2025, 1, 17).unwrap()),
                back_expiry: None,
                wing_width_abs: None,
                wing_width_pct_spot: None,
                is_asymmetric_wings: false,
                surface_features: SurfaceFeatureSnapshot::default(),
                iv_entry: None,
                iv_exit: None,
                iv_change: None,
                spot_at_entry: 100.0,
                spot_at_exit: 101.0,
                spot_ret_pct: Some(1.0),
                is_0dte_exit: false,
                entry_net_cost: PerContract::new(d(500)),
                exit_net_cost: PerContract::new(d(600)),
                capital_required_val: cap.map(PerContract::new),
                theoretical_max_loss: Some(PerContract::new(d(500))),
                has_static_arb_violation: false,
                entry_leg_sources: LegSources::default(),
                exit_leg_sources: LegSources::default(),
                entry_pricing_conditions: Vec::new(),
                exit_pricing_conditions: Vec::new(),
                entry_surface_time: None,
                exit_surface_time: None,
                legs: Vec::new(),
                net_delta: None,
                net_gamma: None,
                net_theta: None,
                net_vega: None,
                front_vega: None,
                back_vega: None,
                weighted_vega: None,
                gamma_1pct_delta_drift: None,
                vega_pct_spot: None,
                theta_pct_spot: None,
                gross_pnl: PerContract::new(gross_pnl),
                trading_costs: PerContract::new(trading_costs),
                pnl: PerContract::new(option_pnl),
                pnl_pct: d(18),
                ret_on_max_loss_pct: Some(d(18)),
                hedge_position,
                hedge_pnl: hedge_pnl.map(PerContract::new),
                total_pnl_with_hedge: total_pnl_with_hedge.map(PerContract::new),
                cost_summary: Some(CostSummary::new(
                    TradingCost::slippage(trading_costs, TradeSide::RoundTrip),
                    gross_pnl,
                )),
                position_attribution: None,
                bpr_timeline: bpr,
                daily_marks: None,
                delta_pnl: None,
                gamma_pnl: None,
                theta_pnl: None,
                vega_pnl: None,
                unexplained_pnl: None,
                degraded_enrichments: std::collections::BTreeSet::new(),
                success: true,
            }
        };

        let tl = BprTimeline::new(vec![BprSnapshot {
            ts: Utc.with_ymd_and_hms(2025, 1, 10, 15, 0, 0).unwrap(),
            option_initial: d(1000),
            option_maint: d(800),
            hedge_initial: d(500),
            hedge_maint: d(400),
        }]);

        let bt = BacktestResult {
            results: vec![
                make_trade(Some(d(500)), Some(tl), true),
                make_trade(None, None, false),
            ],
            total_opportunities: 2,
            dropped_events: Vec::new(),
            return_basis: ReturnBasis::Premium,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        };
        let stats = bt.accounting_statistics();
        assert_eq!(stats.total_trades, 2, "missing capital must not drop trade");
        assert_eq!(stats.basis_coverage, (2, 2));
        assert_eq!(
            stats.total_option_pnl,
            d(180),
            "option pnl must not absorb hedge costs"
        );
        assert_eq!(
            stats.total_transaction_costs,
            d(35),
            "option + hedge costs missing"
        );
        let cap_stats = bt.accounting_statistics_for_basis(ReturnBasis::CapitalRequired);
        assert_eq!(cap_stats.total_trades, 2);
        assert_eq!(cap_stats.basis_coverage, (1, 2));

        let bpr_stats = bt.accounting_statistics_for_basis(ReturnBasis::BprPeak);
        // MarginConfig::default().use_maintenance is true -> 800 + 400 = 1200.
        assert_eq!(bpr_stats.total_capital_deployed, Some(d(1200)));
        assert_eq!(bpr_stats.basis_coverage, (1, 2));

        let initial_bt = BacktestResult {
            margin_config: MarginConfig {
                use_maintenance: false,
                ..MarginConfig::default()
            },
            ..bt
        };
        // use_maintenance == false -> 1000 + 500 = 1500.
        assert_eq!(
            initial_bt
                .accounting_statistics_for_basis(ReturnBasis::BprPeak)
                .total_capital_deployed,
            Some(d(1500))
        );

        // Non-finite hedge capital clears capital_required rather than falling back to option-only.
        let mut nan_hedge = make_trade(Some(d(500)), None, true);
        nan_hedge.hedge_position.as_mut().unwrap().peak_long_spot = f64::NAN;
        let nan_acct = nan_hedge.to_accounting_with(
            HedgeCapitalBasis::PeakMargin,
            DEFAULT_HEDGE_MARGIN_RATE,
            false,
        );
        assert!(nan_acct.capital_required.is_none());
        let nan_bt = BacktestResult {
            results: vec![nan_hedge],
            total_opportunities: 1,
            dropped_events: Vec::new(),
            return_basis: ReturnBasis::CapitalRequired,
            margin_config: MarginConfig::default(),
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: DEFAULT_HEDGE_MARGIN_RATE,
        };
        let nan_cap_stats = nan_bt.accounting_statistics_for_basis(ReturnBasis::CapitalRequired);
        assert_eq!(nan_cap_stats.total_trades, 1);
        assert_eq!(nan_cap_stats.basis_coverage, (0, 1));
        assert_eq!(nan_cap_stats.total_capital_deployed, None);
        let nan_prem_stats = nan_bt.accounting_statistics_for_basis(ReturnBasis::Premium);
        assert_eq!(nan_prem_stats.basis_coverage, (1, 1));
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
    #[error("{0}")]
    DataRead(#[from] ReadFailure),
    #[error("Repository error: {0}")]
    Repository(#[from] RepositoryError),
    #[error("Config error: {0}")]
    Config(String),
    #[error("Strategy error: {0}")]
    Strategy(String),
    #[error("Pricing error: {0}")]
    Pricing(String),
}
