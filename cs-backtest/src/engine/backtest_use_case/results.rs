//! `BacktestResult` and its trade, accounting, cost and P&L statistics.

use cs_domain::decimal_to_f64;
use rust_decimal::Decimal;
use tracing::warn;

use super::TradeGenerationError;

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
