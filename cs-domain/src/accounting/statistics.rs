//! Trade Statistics Calculator
//!
//! Provides comprehensive trade statistics including capital-weighted returns,
//! profit factor, drawdown, expectancy, and other risk metrics.

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::{ReturnBasis, TradeAccounting};
use crate::pnl::{per_trade_sharpe, sample_std};

/// Comprehensive trade statistics
///
/// This struct calculates and holds all key performance metrics for a set of trades,
/// including the critical capital-weighted return that properly accounts for position sizing.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TradeStatistics {
    // === Basic Counts ===
    /// Total number of trades
    pub total_trades: usize,
    /// Number of winning trades (P&L > 0)
    pub winning_trades: usize,
    /// Number of losing trades (P&L < 0)
    pub losing_trades: usize,
    /// Number of scratch trades (P&L = 0)
    pub scratch_trades: usize,
    /// `(supported, total)` trades with a positive finite denominator on the selected basis
    pub basis_coverage: (usize, usize),

    // === Dollar P&L ===
    /// Total realized P&L (option + hedge - costs)
    pub total_pnl: Decimal,
    /// Total P&L from options only (net of option trading costs, excluding hedge P&L and hedge costs)
    pub total_option_pnl: Decimal,
    /// Total P&L from hedging (before hedge costs)
    pub total_hedge_pnl: Decimal,
    /// Total transaction costs (option + hedge costs, non-negative magnitude)
    pub total_transaction_costs: Decimal,

    // === Return Metrics ===
    /// Simple mean return (unweighted average of percentage returns); `None` when no trades have valid basis
    pub simple_mean_return: Option<f64>,

    /// Capital-weighted return (weighted by positive basis denominator); `None` when no trades have valid basis
    pub capital_weighted_return: Option<f64>,

    /// Time-weighted return (geometric mean of per-trade growth); `None` when no trades have valid basis
    pub time_weighted_return: Option<f64>,

    // === Risk Metrics ===
    /// Sample standard deviation of per-trade returns; `None` for fewer than two trades
    pub std_deviation: Option<f64>,
    /// Per-trade Sharpe of the returns (not annualised; see `per_trade_sharpe`); `None` without
    /// at least two trades and some dispersion
    pub per_trade_sharpe: Option<f64>,
    /// Maximum drawdown (in dollars)
    pub max_drawdown: Decimal,
    /// Win rate (fraction of profitable trades); `None` when `total_trades == 0`
    pub win_rate: Option<f64>,

    // === Winner/Loser Analysis ===
    /// Average winning trade (in dollars); `None` when no winners
    pub avg_winner_dollars: Option<Decimal>,
    /// Average winning trade (fractional return); `None` when no winners with valid basis
    pub avg_winner_pct: Option<f64>,
    /// Average losing trade (in dollars); `None` when no losers
    pub avg_loser_dollars: Option<Decimal>,
    /// Average losing trade (fractional return); `None` when no losers with valid basis
    pub avg_loser_pct: Option<f64>,
    /// Profit factor (gross profit / gross loss); `None` when both are zero, `Some(inf)` when no losses
    pub profit_factor: Option<f64>,
    /// Payoff ratio (avg winner / |avg loser|); `None` when no winners and no losers, `Some(inf)` when no losers
    pub payoff_ratio: Option<f64>,

    // === Capital Efficiency ===
    /// Total capital deployed across trades with positive basis; `None` when no trade has valid basis
    pub total_capital_deployed: Option<Decimal>,
    /// Peak capital required at any single trade; `None` when no trade has valid basis
    pub peak_capital_required: Option<Decimal>,
    /// Return on total capital deployed; `None` when no trade has valid basis
    pub return_on_total_capital: Option<f64>,
    /// Return on peak capital (more conservative); `None` when no trade has valid basis
    pub return_on_peak_capital: Option<f64>,
}

fn mean_option(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        None
    } else {
        let m = values.iter().sum::<f64>() / values.len() as f64;
        m.is_finite().then_some(m)
    }
}

fn positive_ratio(numerator: Decimal, denominator_abs: Decimal) -> Option<f64> {
    if !denominator_abs.is_zero() {
        (numerator / denominator_abs)
            .to_f64()
            .filter(|v| v.is_finite())
    } else if numerator > Decimal::ZERO {
        Some(f64::INFINITY)
    } else {
        None
    }
}

impl TradeStatistics {
    /// Calculate statistics from a slice of trade accounting records using `CapitalRequired` basis.
    pub fn from_trades(trades: &[TradeAccounting]) -> Self {
        Self::from_trades_with_basis(trades, ReturnBasis::CapitalRequired)
    }

    /// Calculate statistics using an explicit return basis.
    pub fn from_trades_with_basis(trades: &[TradeAccounting], basis: ReturnBasis) -> Self {
        if trades.is_empty() {
            return Self::default();
        }

        // Basic counts
        let total_trades = trades.len();
        let winning_trades = trades
            .iter()
            .filter(|t| t.realized_pnl > Decimal::ZERO)
            .count();
        let losing_trades = trades
            .iter()
            .filter(|t| t.realized_pnl < Decimal::ZERO)
            .count();
        let scratch_trades = trades
            .iter()
            .filter(|t| t.realized_pnl == Decimal::ZERO)
            .count();

        // Dollar P&L (kept strictly separate so hedge costs never leak into option P&L)
        let total_pnl: Decimal = trades.iter().map(|t| t.realized_pnl).sum();
        let total_option_pnl: Decimal = trades.iter().map(|t| t.option_pnl).sum();
        let total_hedge_pnl: Decimal = trades.iter().filter_map(|t| t.hedge_pnl).sum();
        let total_transaction_costs: Decimal =
            trades.iter().map(|t| t.transaction_costs.abs()).sum();

        // Collect trades with strictly positive basis values and finite returns.
        let mut basis_entries: Vec<(Decimal, Decimal, f64)> = Vec::new();
        for t in trades {
            let Some(basis_value) = t.return_basis_value(basis) else {
                continue;
            };
            if basis_value <= Decimal::ZERO {
                continue;
            }
            if let Some(ret) = (t.realized_pnl / basis_value)
                .to_f64()
                .filter(|v| v.is_finite())
            {
                basis_entries.push((basis_value, t.realized_pnl, ret));
            }
        }

        let supported = basis_entries.len();
        let basis_coverage = (supported, total_trades);

        let (total_capital_deployed, peak_capital_required, basis_pnl) = if supported == 0 {
            (None, None, Decimal::ZERO)
        } else {
            let total_cap: Decimal = basis_entries.iter().map(|(b, _, _)| *b).sum();
            let peak_cap = basis_entries.iter().map(|(b, _, _)| *b).max();
            let pnl_sum: Decimal = basis_entries.iter().map(|(_, p, _)| *p).sum();
            (Some(total_cap), peak_cap, pnl_sum)
        };

        let returns: Vec<f64> = basis_entries.iter().map(|(_, _, r)| *r).collect();
        let simple_mean_return = mean_option(&returns);

        let capital_weighted_return = total_capital_deployed.and_then(|total_cap| {
            let total_basis_f = total_cap.to_f64().filter(|v| v.is_finite() && *v > 0.0)?;
            let mut weighted_sum = 0.0;
            for (basis_value, _, ret) in &basis_entries {
                let bf = basis_value.to_f64().filter(|v| v.is_finite() && *v > 0.0)?;
                weighted_sum += bf * ret;
            }
            let w = weighted_sum / total_basis_f;
            w.is_finite().then_some(w)
        });

        let time_weighted_return = time_weighted_return(&returns);
        let std_deviation = sample_std(&returns);
        let per_trade_sharpe = per_trade_sharpe(&returns);
        let win_rate = Some(winning_trades as f64 / total_trades as f64);

        // Winner/Loser analysis
        let winners: Vec<&TradeAccounting> = trades
            .iter()
            .filter(|t| t.realized_pnl > Decimal::ZERO)
            .collect();
        let losers: Vec<&TradeAccounting> = trades
            .iter()
            .filter(|t| t.realized_pnl < Decimal::ZERO)
            .collect();

        let avg_winner_dollars = (!winners.is_empty()).then(|| {
            winners.iter().map(|t| t.realized_pnl).sum::<Decimal>() / Decimal::from(winners.len())
        });
        let avg_loser_dollars = (!losers.is_empty()).then(|| {
            losers.iter().map(|t| t.realized_pnl).sum::<Decimal>() / Decimal::from(losers.len())
        });

        let winner_returns: Vec<f64> = winners
            .iter()
            .filter_map(|t| t.return_on_basis(basis))
            .collect();
        let avg_winner_pct = mean_option(&winner_returns);

        let loser_returns: Vec<f64> = losers
            .iter()
            .filter_map(|t| t.return_on_basis(basis))
            .collect();
        let avg_loser_pct = mean_option(&loser_returns);

        // Profit factor
        let gross_profit: Decimal = winners.iter().map(|t| t.realized_pnl).sum();
        let gross_loss: Decimal = losers.iter().map(|t| t.realized_pnl.abs()).sum();
        let profit_factor = positive_ratio(gross_profit, gross_loss);

        // Payoff ratio
        let payoff_ratio = match (avg_winner_dollars, avg_loser_dollars) {
            (Some(w), Some(l)) => positive_ratio(w, l.abs()),
            (Some(_), None) => Some(f64::INFINITY),
            _ => None,
        };

        let max_drawdown = Self::calculate_max_drawdown(trades);

        let return_on_total_capital = total_capital_deployed
            .and_then(|total_cap| (basis_pnl / total_cap).to_f64().filter(|v| v.is_finite()));
        let return_on_peak_capital = peak_capital_required
            .filter(|peak| *peak > Decimal::ZERO)
            .and_then(|peak| (basis_pnl / peak).to_f64().filter(|v| v.is_finite()));

        Self {
            total_trades,
            winning_trades,
            losing_trades,
            scratch_trades,
            basis_coverage,
            total_pnl,
            total_option_pnl,
            total_hedge_pnl,
            total_transaction_costs,
            simple_mean_return,
            capital_weighted_return,
            time_weighted_return,
            std_deviation,
            per_trade_sharpe,
            max_drawdown,
            win_rate,
            avg_winner_dollars,
            avg_winner_pct,
            avg_loser_dollars,
            avg_loser_pct,
            profit_factor,
            payoff_ratio,
            total_capital_deployed,
            peak_capital_required,
            return_on_total_capital,
            return_on_peak_capital,
        }
    }

    /// Calculate maximum drawdown from sequential trades
    fn calculate_max_drawdown(trades: &[TradeAccounting]) -> Decimal {
        let mut peak = Decimal::ZERO;
        let mut max_drawdown = Decimal::ZERO;
        let mut cumulative_pnl = Decimal::ZERO;

        for trade in trades {
            cumulative_pnl += trade.realized_pnl;

            if cumulative_pnl > peak {
                peak = cumulative_pnl;
            }

            let drawdown = peak - cumulative_pnl;
            if drawdown > max_drawdown {
                max_drawdown = drawdown;
            }
        }

        max_drawdown
    }

    /// Get expectancy (expected $ per trade); `None` when `total_trades == 0`.
    pub fn expectancy(&self) -> Option<Decimal> {
        (self.total_trades > 0).then(|| self.total_pnl / Decimal::from(self.total_trades))
    }

    /// Get expectancy ratio (expectancy / |average loser|); `None` when undefined.
    pub fn expectancy_ratio(&self) -> Option<f64> {
        let expectancy = self.expectancy()?.to_f64().filter(|v| v.is_finite())?;
        let avg_loser = self
            .avg_loser_dollars?
            .abs()
            .to_f64()
            .filter(|v| v.is_finite() && *v > 0.0)?;
        let ratio = expectancy / avg_loser;
        ratio.is_finite().then_some(ratio)
    }
}

/// Geometric mean of the per-trade growth factors (1 + return), minus 1. A return of -100% or
/// worse leaves nothing to compound, so the result is `Some(-1.0)`. Returns `None` when empty.
fn time_weighted_return(returns: &[f64]) -> Option<f64> {
    if returns.is_empty() {
        return None;
    }
    if returns.iter().any(|r| 1.0 + r <= 0.0) {
        return Some(-1.0);
    }
    let product: f64 = returns.iter().map(|r| 1.0 + r).product();
    let twr = product.powf(1.0 / returns.len() as f64) - 1.0;
    twr.is_finite().then_some(twr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    /// The geometric mean of per-trade growth, minus 1. A return of -100% or worse wipes the
    /// compounding out: [-1.0, 0.5] used to report +22.5% because the zero was dropped from the
    /// product while the count stayed 2.
    #[test]
    fn time_weighted_return_of_a_total_loss_is_minus_one() {
        assert_eq!(time_weighted_return(&[]), None);
        assert_eq!(time_weighted_return(&[-1.0]), Some(-1.0));
        assert_eq!(time_weighted_return(&[-1.0, 0.5]), Some(-1.0));
        assert_eq!(time_weighted_return(&[0.5, -1.5]), Some(-1.0));
        let twr = time_weighted_return(&[0.10, 0.21]).unwrap();
        assert!((twr - (1.1f64 * 1.21).sqrt() + 1.0).abs() < 1e-12, "{twr}");
        assert!((time_weighted_return(&[0.1, 0.1, 0.1]).unwrap() - 0.1).abs() < 1e-12);
    }

    fn make_trade(entry: Decimal, pnl: Decimal) -> TradeAccounting {
        TradeAccounting::for_debit_trade(entry, entry + pnl, 1)
    }

    #[test]
    fn test_capital_weighted_vs_simple() {
        let trades = vec![
            make_trade(dec!(75), dec!(7.50)),    // +10% return on small position
            make_trade(dec!(170), dec!(-85.00)), // -50% return on large position
            make_trade(dec!(50), dec!(25.00)),   // +50% return on small position
        ];

        let stats = TradeStatistics::from_trades(&trades);

        assert_eq!(stats.total_pnl, dec!(-52.50));
        assert!((stats.simple_mean_return.unwrap() - 0.0333).abs() < 0.01);
        assert!(stats.capital_weighted_return.unwrap() < 0.0);
        assert!((stats.capital_weighted_return.unwrap() - (-0.178)).abs() < 0.01);
        assert!(stats.simple_mean_return.unwrap() > 0.0);
        assert!(stats.capital_weighted_return.unwrap() < 0.0);
    }

    #[test]
    fn test_profit_factor() {
        let trades = vec![
            make_trade(dec!(100), dec!(50)),  // Winner
            make_trade(dec!(100), dec!(30)),  // Winner
            make_trade(dec!(100), dec!(-20)), // Loser
        ];

        let stats = TradeStatistics::from_trades(&trades);
        assert!((stats.profit_factor.unwrap() - 4.0).abs() < 0.01);
    }

    #[test]
    fn test_win_rate() {
        let trades = vec![
            make_trade(dec!(100), dec!(50)),
            make_trade(dec!(100), dec!(30)),
            make_trade(dec!(100), dec!(-20)),
            make_trade(dec!(100), dec!(-10)),
        ];

        let stats = TradeStatistics::from_trades(&trades);
        assert!((stats.win_rate.unwrap() - 0.50).abs() < 0.01);
    }

    #[test]
    fn test_max_drawdown() {
        let trades = vec![
            make_trade(dec!(100), dec!(50)),
            make_trade(dec!(100), dec!(-30)),
            make_trade(dec!(100), dec!(-40)),
            make_trade(dec!(100), dec!(100)),
            make_trade(dec!(100), dec!(-10)),
        ];

        let stats = TradeStatistics::from_trades(&trades);
        assert_eq!(stats.max_drawdown, dec!(70));
    }

    #[test]
    fn test_empty_trades() {
        let stats = TradeStatistics::from_trades(&[]);

        assert_eq!(stats.total_trades, 0);
        assert_eq!(stats.total_pnl, Decimal::ZERO);
        assert_eq!(stats.total_capital_deployed, None);
        assert_eq!(stats.capital_weighted_return, None);
        assert_eq!(stats.simple_mean_return, None);
        assert_eq!(stats.win_rate, None);
        assert_eq!(stats.profit_factor, None);
    }
}
