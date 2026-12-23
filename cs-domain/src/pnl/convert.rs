//! Conversion traits for creating TradePnlRecord from trade results

use rust_decimal::Decimal;

use super::TradePnlRecord;
use crate::accounting::HasAccounting;
use crate::entities::{
    CalendarSpreadResult, CalendarStraddleResult, IronButterflyResult, StraddleResult,
    StructuredTradeResult,
};
use crate::hedging::{HedgeCapitalBasis, HedgePosition};

/// Trait for converting trade results to TradePnlRecord
pub trait ToPnlRecord {
    /// Convert this result to a TradePnlRecord for normalized return computation.
    fn to_pnl_record(
        &self,
        hedge_capital_basis: HedgeCapitalBasis,
        margin_rate: f64,
    ) -> Result<TradePnlRecord, String>;
}

/// Transaction costs of the stock hedge: its rebalances and its unwind.
///
/// The option leg's trading costs are not among them: `ApplyCosts` has
/// already taken those out of the result's `pnl`, the record's `option_pnl`.
fn hedge_costs(hedge_position: Option<&HedgePosition>) -> Decimal {
    hedge_position
        .map(|pos| pos.total_cost)
        .unwrap_or(Decimal::ZERO)
}

fn hedge_capital_for(
    symbol: &str,
    hedge_position: Option<&HedgePosition>,
    basis: HedgeCapitalBasis,
    margin_rate: f64,
) -> Result<Decimal, String> {
    let Some(pos) = hedge_position else {
        return Ok(Decimal::ZERO);
    };
    pos.capital_required(basis, margin_rate)
        .ok_or_else(|| format!("{symbol}: non-finite hedge capital inputs"))
}

fn option_capital_for<T: HasAccounting>(symbol: &str, result: &T) -> Result<Decimal, String> {
    result
        .try_capital_required()
        .map(|req| req.initial_requirement)
        .ok_or_else(|| format!("{symbol}: non-finite capital inputs"))
}

impl ToPnlRecord for StraddleResult {
    fn to_pnl_record(
        &self,
        hedge_capital_basis: HedgeCapitalBasis,
        margin_rate: f64,
    ) -> Result<TradePnlRecord, String> {
        let duration_days = (self.exit_time - self.entry_time).num_days();
        let option_premium = self.entry_debit.abs();
        let option_capital = option_capital_for(&self.symbol, self)?;
        let option_pnl = self.pnl;
        let hedge_pnl = self.hedge_pnl.unwrap_or(Decimal::ZERO);
        let hedge_costs = hedge_costs(self.hedge_position.as_ref());
        let hedge_capital = hedge_capital_for(
            &self.symbol,
            self.hedge_position.as_ref(),
            hedge_capital_basis,
            margin_rate,
        )?;

        Ok(TradePnlRecord::new(
            option_premium,
            option_pnl,
            hedge_pnl,
            hedge_costs,
            option_capital + hedge_capital,
            duration_days,
        ))
    }
}

impl ToPnlRecord for CalendarSpreadResult {
    fn to_pnl_record(
        &self,
        hedge_capital_basis: HedgeCapitalBasis,
        margin_rate: f64,
    ) -> Result<TradePnlRecord, String> {
        let duration_days = (self.exit_time - self.entry_time).num_days();
        let option_premium = self.entry_cost.abs();
        let option_capital = option_capital_for(&self.symbol, self)?;
        let option_pnl = self.pnl;
        let hedge_pnl = self.hedge_pnl.unwrap_or(Decimal::ZERO);
        let hedge_costs = hedge_costs(self.hedge_position.as_ref());
        let hedge_capital = hedge_capital_for(
            &self.symbol,
            self.hedge_position.as_ref(),
            hedge_capital_basis,
            margin_rate,
        )?;

        Ok(TradePnlRecord::new(
            option_premium,
            option_pnl,
            hedge_pnl,
            hedge_costs,
            option_capital + hedge_capital,
            duration_days,
        ))
    }
}

impl ToPnlRecord for IronButterflyResult {
    fn to_pnl_record(
        &self,
        hedge_capital_basis: HedgeCapitalBasis,
        margin_rate: f64,
    ) -> Result<TradePnlRecord, String> {
        let duration_days = (self.exit_time - self.entry_time).num_days();
        let option_premium = self.entry_credit.abs();
        let option_capital = option_capital_for(&self.symbol, self)?;
        let option_pnl = self.pnl;
        let hedge_pnl = self.hedge_pnl.unwrap_or(Decimal::ZERO);
        let hedge_costs = hedge_costs(self.hedge_position.as_ref());
        let hedge_capital = hedge_capital_for(
            &self.symbol,
            self.hedge_position.as_ref(),
            hedge_capital_basis,
            margin_rate,
        )?;

        Ok(TradePnlRecord::new(
            option_premium,
            option_pnl,
            hedge_pnl,
            hedge_costs,
            option_capital + hedge_capital,
            duration_days,
        ))
    }
}

impl ToPnlRecord for CalendarStraddleResult {
    fn to_pnl_record(
        &self,
        hedge_capital_basis: HedgeCapitalBasis,
        margin_rate: f64,
    ) -> Result<TradePnlRecord, String> {
        let duration_days = (self.exit_time - self.entry_time).num_days();
        let option_premium = self.entry_cost.abs();
        let option_capital = option_capital_for(&self.symbol, self)?;
        let option_pnl = self.pnl;
        let hedge_pnl = self.hedge_pnl.unwrap_or(Decimal::ZERO);
        let hedge_costs = hedge_costs(self.hedge_position.as_ref());
        let hedge_capital = hedge_capital_for(
            &self.symbol,
            self.hedge_position.as_ref(),
            hedge_capital_basis,
            margin_rate,
        )?;

        Ok(TradePnlRecord::new(
            option_premium,
            option_pnl,
            hedge_pnl,
            hedge_costs,
            option_capital + hedge_capital,
            duration_days,
        ))
    }
}

impl ToPnlRecord for StructuredTradeResult {
    fn to_pnl_record(
        &self,
        hedge_capital_basis: HedgeCapitalBasis,
        margin_rate: f64,
    ) -> Result<TradePnlRecord, String> {
        let duration_days = (self.exit_time - self.entry_time).num_days();
        let option_premium = self.entry_net_cost.abs();
        let option_capital = option_capital_for(&self.symbol, self)?;
        let option_pnl = self.pnl;
        let hedge_pnl = self.hedge_pnl.unwrap_or(Decimal::ZERO);
        let hedge_costs = hedge_costs(self.hedge_position.as_ref());
        let hedge_capital = hedge_capital_for(
            &self.symbol,
            self.hedge_position.as_ref(),
            hedge_capital_basis,
            margin_rate,
        )?;

        Ok(TradePnlRecord::new(
            option_premium,
            option_pnl,
            hedge_pnl,
            hedge_costs,
            option_capital + hedge_capital,
            duration_days,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::{HasAccounting, ReturnBasis};
    use crate::entities::test_fixtures::calendar_result;
    use crate::hedging::DEFAULT_HEDGE_MARGIN_RATE;
    use crate::trading_costs::{ApplyCosts, TradeSide, TradingCost};
    use rust_decimal_macros::dec;

    #[test]
    fn to_pnl_record_counts_costs_once() {
        // AMZN, 2025-01-28, unhedged: +$13.00 gross less $89.14 of costs
        let mut result = calendar_result(dec!(85.00), dec!(13.00));
        result.apply_costs(TradingCost::slippage(dec!(89.14), TradeSide::RoundTrip));
        let record = result
            .to_pnl_record(HedgeCapitalBasis::PeakMargin, DEFAULT_HEDGE_MARGIN_RATE)
            .unwrap();

        assert_eq!(record.option_pnl, dec!(-76.14));
        assert_eq!(record.hedge_costs, Decimal::ZERO);
        assert_eq!(record.total_pnl(), dec!(-76.14));
        assert_eq!(record.hedge_cost_ratio(), 0.0);
        assert!(!record.has_excessive_hedge_costs());
    }

    #[test]
    fn to_pnl_record_takes_hedge_costs_from_the_hedge() {
        let mut result = calendar_result(dec!(85.00), dec!(13.00));
        result.apply_costs(TradingCost::slippage(dec!(89.14), TradeSide::RoundTrip));
        let position = HedgePosition {
            total_cost: dec!(12.50),
            ..HedgePosition::default()
        };
        result.hedge_position = Some(position);
        result.hedge_pnl = Some(dec!(40.00));
        // As the executors set it: option pnl + hedge pnl - hedge costs
        result.total_pnl_with_hedge = Some(dec!(-76.14) + dec!(40.00) - dec!(12.50));
        let record = result
            .to_pnl_record(HedgeCapitalBasis::PeakMargin, DEFAULT_HEDGE_MARGIN_RATE)
            .unwrap();

        assert_eq!(record.hedge_costs, dec!(12.50));
        assert_eq!(record.total_pnl(), result.total_pnl_with_hedge.unwrap());
    }

    #[test]
    fn hedge_capital_matches_has_accounting_under_both_bases() {
        let mut result = calendar_result(dec!(100.00), dec!(25.00));
        let pos = HedgePosition {
            peak_long_shares: 100,
            peak_long_spot: 120.0,
            avg_hedge_price: 110.0,
            ..HedgePosition::default()
        };
        result.hedge_position = Some(pos);

        // PeakMargin: 100 + 100 * 120 = 12_100
        let rec_peak = result
            .to_pnl_record(HedgeCapitalBasis::PeakMargin, DEFAULT_HEDGE_MARGIN_RATE)
            .unwrap();
        let acct_peak = result
            .return_basis_value_with(
                ReturnBasis::CapitalRequired,
                HedgeCapitalBasis::PeakMargin,
                DEFAULT_HEDGE_MARGIN_RATE,
            )
            .unwrap();
        assert_eq!(rec_peak.peak_capital, dec!(12100));
        assert_eq!(acct_peak, dec!(12100));

        // AveragePrice: 100 + 100 * 110 * 0.5 = 5_600
        let rec_avg = result
            .to_pnl_record(HedgeCapitalBasis::AveragePrice, DEFAULT_HEDGE_MARGIN_RATE)
            .unwrap();
        let acct_avg = result
            .return_basis_value_with(
                ReturnBasis::CapitalRequired,
                HedgeCapitalBasis::AveragePrice,
                DEFAULT_HEDGE_MARGIN_RATE,
            )
            .unwrap();
        assert_eq!(rec_avg.peak_capital, dec!(5600));
        assert_eq!(acct_avg, dec!(5600));
    }

    #[test]
    fn to_pnl_record_rejects_non_finite_hedge_capital_naming_symbol() {
        let mut result = calendar_result(dec!(100.00), dec!(25.00));
        result.symbol = "NVDA".into();
        result.hedge_position = Some(HedgePosition {
            peak_long_shares: 100,
            peak_long_spot: f64::NAN,
            ..HedgePosition::default()
        });
        let err = result
            .to_pnl_record(HedgeCapitalBasis::PeakMargin, DEFAULT_HEDGE_MARGIN_RATE)
            .unwrap_err();
        assert!(err.contains("NVDA"), "{err}");
    }
}
