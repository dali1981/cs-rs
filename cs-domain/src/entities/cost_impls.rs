//! HasTradingCost and ApplyCosts trait implementations for `StructuredTradeResult`.

use crate::entities::{CostSummary, StructuredTradeResult};
use crate::trading_costs::{ApplyCosts, HasTradingCost, TradingCost};
use crate::value_objects::PerContract;
use rust_decimal::Decimal;

impl HasTradingCost for StructuredTradeResult {
    fn cost_summary(&self) -> Option<&CostSummary> {
        self.cost_summary.as_ref()
    }
}

/// Percentage return of `pnl` on the entry basis, both per contract.
///
/// `apply_costs` recomputes `pnl_pct` with it, so the percentage is net of
/// costs like `pnl` is. Zero when the basis is zero, as at construction.
pub fn pnl_pct_on(pnl: Decimal, basis_per_contract: Decimal) -> Decimal {
    if basis_per_contract.is_zero() {
        Decimal::ZERO
    } else {
        pnl / basis_per_contract.abs() * Decimal::from(100)
    }
}

impl ApplyCosts for StructuredTradeResult {
    fn pnl(&self) -> Decimal {
        self.pnl.value()
    }

    fn apply_costs(&mut self, costs: TradingCost) {
        if costs.total > Decimal::ZERO {
            let gross_pnl = if self.cost_summary.is_some() {
                self.gross_pnl
            } else {
                self.pnl
            };
            let total = PerContract::new(costs.total);
            let net_pnl = gross_pnl - total;
            self.gross_pnl = gross_pnl;
            self.trading_costs = total;
            self.pnl = net_pnl;
            self.pnl_pct = pnl_pct_on(net_pnl.value(), self.entry_net_cost.value());
            self.ret_on_max_loss_pct = self
                .theoretical_max_loss
                .filter(|ml| *ml > PerContract::ZERO)
                .map(|ml| net_pnl.value() / ml.value() * Decimal::from(100));
            let hedge_cost = self
                .hedge_position
                .as_ref()
                .map(|p| p.total_cost)
                .unwrap_or(Decimal::ZERO);
            let hedge_cost = PerContract::new(hedge_cost);
            self.total_pnl_with_hedge = self.hedge_pnl.map(|h| net_pnl + h - hedge_cost);
            self.cost_summary = Some(CostSummary::new(costs, gross_pnl.value()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::test_fixtures::{calendar_result, structured_result};
    use crate::trading_costs::TradeSide;
    use crate::value_objects::{StructureKind, TradeDirection};
    use chrono::{TimeZone, Utc};
    use rust_decimal_macros::dec;

    fn round_trip(total: Decimal) -> TradingCost {
        TradingCost::slippage(total, TradeSide::RoundTrip)
    }

    #[test]
    fn structured_keeps_hedge_position() {
        use crate::hedging::{HedgeAction, HedgePosition};
        use crate::trade::TradeResult;

        let mut position = HedgePosition::new();
        for (minute, shares) in [(35, -40), (45, 15), (55, -10)] {
            position.add_hedge(HedgeAction {
                timestamp: Utc.with_ymd_and_hms(2025, 1, 13, 15, minute, 0).unwrap(),
                shares,
                spot_price: 100.0,
                delta_before: 0.0,
                delta_after: 0.0,
                cost: dec!(0.50),
            });
        }
        let mut result = structured_result(
            StructureKind::Strangle,
            TradeDirection::Long,
            dec!(400),
            dec!(425),
            Some(dec!(400)),
            Some(dec!(400)),
        );
        result.apply_hedge_results(
            position,
            PerContract::new(dec!(12.00)),
            PerContract::new(dec!(35.50)),
            None,
        );

        let kept = result.hedge_position().expect("hedge position kept");
        assert_eq!(kept.rehedge_count(), 3);
        assert_eq!(kept.total_cost, dec!(1.50));
    }

    #[test]
    fn apply_costs_recomputes_pnl_pct() {
        // AMZN, 2025-01-28: $85.00 debit, +$13.00 gross, $89.14 of costs
        let mut result = calendar_result(dec!(85.00), dec!(13.00));
        result.apply_costs(round_trip(dec!(89.14)));

        assert_eq!(result.pnl, PerContract::new(dec!(-76.14)));
        assert_eq!(result.pnl_pct.round_dp(2), dec!(-89.58));
        assert_eq!(result.cost_summary.unwrap().gross_pnl, dec!(13.00));
    }

    #[test]
    fn apply_costs_without_costs_keeps_gross_figures() {
        let mut result = calendar_result(dec!(85.00), dec!(13.00));
        let gross_pct = result.pnl_pct;
        result.apply_costs(TradingCost::zero());

        assert_eq!(result.pnl, PerContract::new(dec!(13.00)));
        assert_eq!(result.pnl_pct, gross_pct);
        assert!(result.cost_summary.is_none());
    }
}
