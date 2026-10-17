//! Strategy-level PnL statistics
//!
//! Implements section 6 of the PnL computation spec.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::TradePnlRecord;

/// Annualization factor: sqrt(252 trading days)
const SQRT_252: f64 = 15.874507866387544; // sqrt(252)

/// Sample standard deviation (n - 1). `None` for fewer than two values.
pub fn sample_std(values: &[f64]) -> Option<f64> {
    let n = values.len();
    if n < 2 {
        return None;
    }
    let mean = values.iter().sum::<f64>() / n as f64;
    let variance = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1) as f64;
    Some(variance.sqrt())
}

/// Per-trade Sharpe: the mean of per-trade values over their sample standard
/// deviation.
///
/// Not annualised: trades overlap and last days, so they are not a daily
/// series and sqrt(252) does not apply. `PnlStatistics::sharpe_ratio` is the
/// one annualised Sharpe. `None` for fewer than two values or no dispersion.
pub fn per_trade_sharpe(values: &[f64]) -> Option<f64> {
    let std = sample_std(values)?;
    if std == 0.0 {
        return None;
    }
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    Some(mean / std)
}

/// Strategy-level PnL statistics computed from a collection of trades.
///
/// All metrics use daily-normalized returns for cross-strategy comparability.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PnlStatistics {
    /// Number of trades
    pub trade_count: usize,

    /// Total PnL across all trades (sum of Total_PnL_i)
    pub total_pnl: Decimal,

    /// Total capital deployed (sum of peak_capital_i)
    pub total_capital: Decimal,

    /// Trades that lost more than their capital: no daily-normalized
    /// return, so they are left out of the mean, std and Sharpe (RS-4.9)
    #[serde(default)]
    pub trades_beyond_total_loss: usize,

    /// Mean of daily-normalized returns
    pub mean_daily_return: f64,

    /// Standard deviation of daily-normalized returns; `None` for fewer than two trades
    pub std_daily_return: Option<f64>,

    /// Annualized Sharpe ratio (spec section 6), the only annualised Sharpe;
    /// every other one is per trade (`per_trade_sharpe`).
    /// `Sharpe = mean(r_i_daily) / std(r_i_daily) × sqrt(252)`
    /// `None` when the standard deviation is undefined or zero: not a Sharpe of 0.
    pub sharpe_ratio: Option<f64>,

    /// Mean hedge cost ratio across trades
    pub mean_hedge_cost_ratio: f64,

    /// Number of trades with excessive hedge costs (>30%)
    pub trades_with_excessive_hedge_costs: usize,

    /// Win rate (proportion of trades with positive total PnL)
    pub win_rate: f64,

    /// Average trade duration in days
    pub avg_duration_days: f64,
}

impl PnlStatistics {
    /// Compute statistics from a slice of trade records.
    ///
    /// Returns `None` if the slice is empty.
    pub fn from_records(records: &[TradePnlRecord]) -> Option<Self> {
        if records.is_empty() {
            return None;
        }

        let n = records.len();

        // Collect daily returns; a loss beyond capital has none
        let daily_returns: Vec<f64> = records.iter().filter_map(|r| r.daily_return()).collect();
        let trades_beyond_total_loss = n - daily_returns.len();

        // Basic aggregates
        let total_pnl: Decimal = records.iter().map(|r| r.total_pnl()).sum();
        let total_capital: Decimal = records.iter().map(|r| r.peak_capital).sum();

        // Mean daily return
        let mean_daily_return = if daily_returns.is_empty() {
            0.0
        } else {
            daily_returns.iter().sum::<f64>() / daily_returns.len() as f64
        };

        // Standard deviation of daily returns (sample std dev, n-1)
        let std_daily_return = sample_std(&daily_returns);

        // Sharpe ratio (annualized); undefined without dispersion
        let sharpe_ratio = std_daily_return
            .filter(|std| *std > 0.0)
            .map(|std| (mean_daily_return / std) * SQRT_252);

        // Hedge cost metrics
        let hedge_cost_ratios: Vec<f64> = records.iter().map(|r| r.hedge_cost_ratio()).collect();
        let mean_hedge_cost_ratio = hedge_cost_ratios.iter().sum::<f64>() / n as f64;
        let trades_with_excessive_hedge_costs = records
            .iter()
            .filter(|r| r.has_excessive_hedge_costs())
            .count();

        // Win rate
        let winners = records
            .iter()
            .filter(|r| r.total_pnl() > Decimal::ZERO)
            .count();
        let win_rate = winners as f64 / n as f64;

        // Average duration
        let total_days: i64 = records.iter().map(|r| r.duration_days).sum();
        let avg_duration_days = total_days as f64 / n as f64;

        Some(Self {
            trade_count: n,
            total_pnl,
            total_capital,
            trades_beyond_total_loss,
            mean_daily_return,
            std_daily_return,
            sharpe_ratio,
            mean_hedge_cost_ratio,
            trades_with_excessive_hedge_costs,
            win_rate,
            avg_duration_days,
        })
    }

    /// Capital-weighted return (alternative to mean daily return).
    ///
    /// This weights each trade's return by its capital deployed.
    pub fn capital_weighted_return(&self, records: &[TradePnlRecord]) -> f64 {
        if records.is_empty() {
            return 0.0;
        }

        // Trades beyond total loss have no daily return and no weight
        let weighted: Vec<(f64, f64)> = records
            .iter()
            .filter_map(|r| {
                let capital: f64 = r.peak_capital.try_into().unwrap_or(0.0);
                Some((capital, r.daily_return()?))
            })
            .collect();
        let weighted_sum: f64 = weighted.iter().map(|(c, d)| c * d).sum();
        let total_capital: f64 = weighted.iter().map(|(c, _)| c).sum();

        if total_capital > 0.0 {
            weighted_sum / total_capital
        } else {
            0.0
        }
    }

    /// Check if strategy has problematic hedge cost friction.
    ///
    /// Returns true if mean hedge cost ratio > 30% or >20% of trades have excessive costs.
    pub fn has_hedge_cost_problem(&self) -> bool {
        self.mean_hedge_cost_ratio > 0.30
            || (self.trade_count > 0
                && self.trades_with_excessive_hedge_costs as f64 / self.trade_count as f64 > 0.20)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn make_record(
        option_pnl: Decimal,
        peak_capital: Decimal,
        duration_days: i64,
    ) -> TradePnlRecord {
        TradePnlRecord::new(
            peak_capital, // option_premium = peak_capital for simplicity
            option_pnl,
            Decimal::ZERO, // no hedge pnl
            Decimal::ZERO, // no hedge costs
            peak_capital,
            duration_days,
        )
    }

    #[test]
    fn per_trade_sharpe_is_not_annualized() {
        // mean 0.0833, sample std 0.1258
        let sharpe = per_trade_sharpe(&[0.10, -0.05, 0.20]).unwrap();
        assert!((sharpe - 0.662).abs() < 0.001, "got {sharpe}");
    }

    #[test]
    fn per_trade_sharpe_needs_two_values_and_dispersion() {
        assert_eq!(per_trade_sharpe(&[0.10]), None);
        assert_eq!(per_trade_sharpe(&[0.10, 0.10]), None);
        assert_eq!(sample_std(&[0.10]), None);
    }

    /// 12 of the default calendar week's 115 trades lost more than their
    /// debit; they are counted, not averaged as one-day returns (RS-4.9)
    #[test]
    fn losses_beyond_capital_are_counted_not_averaged() {
        let records = vec![
            make_record(dec!(10), dec!(100), 1),
            make_record(dec!(-417.3), dec!(100), 2), // IBM
            make_record(dec!(-5), dec!(100), 1),
        ];

        let stats = PnlStatistics::from_records(&records).unwrap();

        assert_eq!(stats.trade_count, 3);
        assert_eq!(stats.trades_beyond_total_loss, 1);
        assert!((stats.mean_daily_return - 0.025).abs() < 1e-12);
        assert_eq!(stats.total_pnl, dec!(-412.3));
        assert!((stats.capital_weighted_return(&records) - 0.025).abs() < 1e-12);
    }

    #[test]
    fn test_statistics_basic() {
        let records = vec![
            make_record(dec!(10), dec!(100), 5),  // +10% over 5 days
            make_record(dec!(20), dec!(100), 10), // +20% over 10 days
            make_record(dec!(-5), dec!(100), 5),  // -5% over 5 days
        ];

        let stats = PnlStatistics::from_records(&records).unwrap();

        assert_eq!(stats.trade_count, 3);
        assert_eq!(stats.total_pnl, dec!(25)); // 10 + 20 - 5
        assert_eq!(stats.total_capital, dec!(300));
        assert!((stats.win_rate - 0.6667).abs() < 0.01); // 2/3 winners
        assert!((stats.avg_duration_days - 6.667).abs() < 0.01);
    }

    #[test]
    fn test_sharpe_positive() {
        // All positive returns should give positive Sharpe
        let records = vec![
            make_record(dec!(10), dec!(100), 10),
            make_record(dec!(15), dec!(100), 10),
            make_record(dec!(12), dec!(100), 10),
        ];

        let stats = PnlStatistics::from_records(&records).unwrap();

        assert!(stats.sharpe_ratio.unwrap() > 0.0);
        assert!(stats.mean_daily_return > 0.0);
    }

    #[test]
    fn test_sharpe_negative() {
        // All negative returns should give negative Sharpe
        let records = vec![
            make_record(dec!(-10), dec!(100), 10),
            make_record(dec!(-15), dec!(100), 10),
            make_record(dec!(-12), dec!(100), 10),
        ];

        let stats = PnlStatistics::from_records(&records).unwrap();

        assert!(stats.sharpe_ratio.unwrap() < 0.0);
        assert!(stats.mean_daily_return < 0.0);
    }

    #[test]
    fn test_hedge_cost_tracking() {
        let records = vec![
            TradePnlRecord::new(
                dec!(100),
                dec!(10),
                dec!(0),
                dec!(40), // 40% hedge cost - excessive!
                dec!(150),
                5,
            ),
            TradePnlRecord::new(
                dec!(100),
                dec!(15),
                dec!(0),
                dec!(10), // 10% hedge cost - ok
                dec!(120),
                5,
            ),
        ];

        let stats = PnlStatistics::from_records(&records).unwrap();

        assert!((stats.mean_hedge_cost_ratio - 0.25).abs() < 0.01); // (40+10)/(100+100) avg
        assert_eq!(stats.trades_with_excessive_hedge_costs, 1);
    }

    #[test]
    fn test_empty_records() {
        let records: Vec<TradePnlRecord> = vec![];
        assert!(PnlStatistics::from_records(&records).is_none());
    }

    #[test]
    fn test_single_trade() {
        let records = vec![make_record(dec!(10), dec!(100), 5)];

        let stats = PnlStatistics::from_records(&records).unwrap();

        assert_eq!(stats.trade_count, 1);
        // One trade has no dispersion: undefined, not a Sharpe or a std of 0
        assert_eq!(stats.std_daily_return, None);
        assert_eq!(stats.sharpe_ratio, None);
        assert!(stats.mean_daily_return > 0.0);
    }

    #[test]
    fn test_capital_weighted_return() {
        // Trade A: $75 capital, +10% daily return
        // Trade B: $170 capital, -50% daily return (for simplicity, 1-day trades)
        // Trade C: $50 capital, +50% daily return
        let records = vec![
            TradePnlRecord::unhedged(dec!(75), dec!(7.5), 1), // +10%
            TradePnlRecord::unhedged(dec!(170), dec!(-85), 1), // -50%
            TradePnlRecord::unhedged(dec!(50), dec!(25), 1),  // +50%
        ];

        let stats = PnlStatistics::from_records(&records).unwrap();

        // Simple mean: (10 - 50 + 50) / 3 = 3.33% (misleading - positive!)
        // Capital-weighted: (75*0.10 + 170*(-0.50) + 50*0.50) / 295 = -52.5/295 = -17.8%
        let cw_return = stats.capital_weighted_return(&records);

        // The capital-weighted return should be negative (reflects true economics)
        assert!(cw_return < 0.0);
        assert!((cw_return - (-0.178)).abs() < 0.01);
    }
}
