//! Conversion traits for creating TradePnlRecord from trade results

use rust_decimal::Decimal;

use super::TradePnlRecord;
use crate::entities::{
    CalendarSpreadResult, CalendarStraddleResult, IronButterflyResult, StraddleResult,
};
use crate::hedging::HedgePosition;

/// Trait for converting trade results to TradePnlRecord
pub trait ToPnlRecord {
    /// Convert this result to a TradePnlRecord for normalized return computation.
    fn to_pnl_record(&self) -> TradePnlRecord;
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

impl ToPnlRecord for StraddleResult {
    fn to_pnl_record(&self) -> TradePnlRecord {
        let duration_days = (self.exit_time - self.entry_time).num_days();

        // Option premium is the entry debit magnitude
        let option_premium = self.entry_debit.abs();

        // Option P&L (before hedge, net of option trading costs)
        let option_pnl = self.pnl;

        // Hedge P&L
        let hedge_pnl = self.hedge_pnl.unwrap_or(Decimal::ZERO);

        // Hedge costs (option trading costs are already in option_pnl)
        let hedge_costs = hedge_costs(self.hedge_position.as_ref());

        // Peak capital: option premium + hedge capital (if hedging)
        let hedge_capital = self
            .hedge_position
            .as_ref()
            .map(|pos| {
                let peak_shares = pos.peak_long_shares.max(pos.peak_short_shares);
                let avg_price = Decimal::try_from(pos.avg_hedge_price).unwrap_or(Decimal::ZERO);
                // 50% margin for Reg-T
                Decimal::from(peak_shares) * avg_price * Decimal::new(50, 2)
            })
            .unwrap_or(Decimal::ZERO);

        let peak_capital = option_premium + hedge_capital;

        TradePnlRecord::new(
            option_premium,
            option_pnl,
            hedge_pnl,
            hedge_costs,
            peak_capital,
            duration_days,
        )
    }
}

impl ToPnlRecord for CalendarSpreadResult {
    fn to_pnl_record(&self) -> TradePnlRecord {
        let duration_days = (self.exit_time - self.entry_time).num_days();

        // Option premium is the absolute entry cost
        let option_premium = self.entry_cost.abs();

        // Option P&L (before hedge, net of option trading costs)
        let option_pnl = self.pnl;

        // Hedge P&L
        let hedge_pnl = self.hedge_pnl.unwrap_or(Decimal::ZERO);

        // Hedge costs (option trading costs are already in option_pnl)
        let hedge_costs = hedge_costs(self.hedge_position.as_ref());

        // Peak capital: option premium + hedge capital (if hedging)
        let hedge_capital = self
            .hedge_position
            .as_ref()
            .map(|pos| {
                let peak_shares = pos.peak_long_shares.max(pos.peak_short_shares);
                let avg_price = Decimal::try_from(pos.avg_hedge_price).unwrap_or(Decimal::ZERO);
                Decimal::from(peak_shares) * avg_price * Decimal::new(50, 2)
            })
            .unwrap_or(Decimal::ZERO);

        let peak_capital = option_premium + hedge_capital;

        TradePnlRecord::new(
            option_premium,
            option_pnl,
            hedge_pnl,
            hedge_costs,
            peak_capital,
            duration_days,
        )
    }
}

impl ToPnlRecord for IronButterflyResult {
    fn to_pnl_record(&self) -> TradePnlRecord {
        let duration_days = (self.exit_time - self.entry_time).num_days();

        // For credit spreads, use credit received as "premium" basis
        // This is conservative - actual capital at risk depends on wing width
        let option_premium = self.entry_credit.abs();

        // Option P&L (before hedge, net of option trading costs)
        let option_pnl = self.pnl;

        // Hedge P&L
        let hedge_pnl = self.hedge_pnl.unwrap_or(Decimal::ZERO);

        // Hedge costs (option trading costs are already in option_pnl)
        let hedge_costs = hedge_costs(self.hedge_position.as_ref());

        // Peak capital
        let hedge_capital = self
            .hedge_position
            .as_ref()
            .map(|pos| {
                let peak_shares = pos.peak_long_shares.max(pos.peak_short_shares);
                let avg_price = Decimal::try_from(pos.avg_hedge_price).unwrap_or(Decimal::ZERO);
                Decimal::from(peak_shares) * avg_price * Decimal::new(50, 2)
            })
            .unwrap_or(Decimal::ZERO);

        let peak_capital = option_premium + hedge_capital;

        TradePnlRecord::new(
            option_premium,
            option_pnl,
            hedge_pnl,
            hedge_costs,
            peak_capital,
            duration_days,
        )
    }
}

impl ToPnlRecord for CalendarStraddleResult {
    fn to_pnl_record(&self) -> TradePnlRecord {
        let duration_days = (self.exit_time - self.entry_time).num_days();

        // Option premium is the absolute entry cost
        let option_premium = self.entry_cost.abs();

        // Option P&L (before hedge, net of option trading costs)
        let option_pnl = self.pnl;

        // Hedge P&L
        let hedge_pnl = self.hedge_pnl.unwrap_or(Decimal::ZERO);

        // Hedge costs (option trading costs are already in option_pnl)
        let hedge_costs = hedge_costs(self.hedge_position.as_ref());

        // Peak capital
        let hedge_capital = self
            .hedge_position
            .as_ref()
            .map(|pos| {
                let peak_shares = pos.peak_long_shares.max(pos.peak_short_shares);
                let avg_price = Decimal::try_from(pos.avg_hedge_price).unwrap_or(Decimal::ZERO);
                Decimal::from(peak_shares) * avg_price * Decimal::new(50, 2)
            })
            .unwrap_or(Decimal::ZERO);

        let peak_capital = option_premium + hedge_capital;

        TradePnlRecord::new(
            option_premium,
            option_pnl,
            hedge_pnl,
            hedge_costs,
            peak_capital,
            duration_days,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::test_fixtures::calendar_result;
    use crate::trading_costs::{ApplyCosts, TradeSide, TradingCost};
    use rust_decimal_macros::dec;

    #[test]
    fn to_pnl_record_counts_costs_once() {
        // AMZN, 2025-01-28, unhedged: +$13.00 gross less $89.14 of costs
        let mut result = calendar_result(dec!(85.00), dec!(13.00));
        result.apply_costs(TradingCost::slippage(dec!(89.14), TradeSide::RoundTrip));
        let record = result.to_pnl_record();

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
        let record = result.to_pnl_record();

        assert_eq!(record.hedge_costs, dec!(12.50));
        assert_eq!(record.total_pnl(), result.total_pnl_with_hedge.unwrap());
    }
}
