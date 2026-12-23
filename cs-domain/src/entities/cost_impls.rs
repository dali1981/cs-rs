//! HasTradingCost and ApplyCosts trait implementations for all trade result types

use crate::entities::{
    ButterflyResult, CalendarSpreadResult, CalendarStraddleResult, CondorResult, CostSummary,
    IronButterflyResult, IronCondorResult, StraddleResult, StrangleResult, StructuredTradeResult,
};
use crate::trading_costs::{ApplyCosts, HasTradingCost, TradingCost};
use crate::CONTRACT_MULTIPLIER;
use rust_decimal::Decimal;

// ============================================================================
// HasTradingCost implementations
// ============================================================================

impl HasTradingCost for CalendarSpreadResult {
    fn cost_summary(&self) -> Option<&CostSummary> {
        self.cost_summary.as_ref()
    }
}

impl HasTradingCost for IronButterflyResult {
    fn cost_summary(&self) -> Option<&CostSummary> {
        self.cost_summary.as_ref()
    }
}

impl HasTradingCost for StraddleResult {
    fn cost_summary(&self) -> Option<&CostSummary> {
        self.cost_summary.as_ref()
    }
}

impl HasTradingCost for CalendarStraddleResult {
    fn cost_summary(&self) -> Option<&CostSummary> {
        self.cost_summary.as_ref()
    }
}

impl HasTradingCost for StrangleResult {
    fn cost_summary(&self) -> Option<&CostSummary> {
        self.cost_summary.as_ref()
    }
}

impl HasTradingCost for ButterflyResult {
    fn cost_summary(&self) -> Option<&CostSummary> {
        self.cost_summary.as_ref()
    }
}

impl HasTradingCost for CondorResult {
    fn cost_summary(&self) -> Option<&CostSummary> {
        self.cost_summary.as_ref()
    }
}

impl HasTradingCost for IronCondorResult {
    fn cost_summary(&self) -> Option<&CostSummary> {
        self.cost_summary.as_ref()
    }
}

impl HasTradingCost for StructuredTradeResult {
    fn cost_summary(&self) -> Option<&CostSummary> {
        self.cost_summary.as_ref()
    }
}

// ============================================================================
// ApplyCosts implementations
// ============================================================================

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

impl ApplyCosts for CalendarSpreadResult {
    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn apply_costs(&mut self, costs: TradingCost) {
        if costs.total > Decimal::ZERO {
            let gross_pnl = self.pnl;
            self.pnl = gross_pnl - costs.total;
            self.pnl_per_contract = self.pnl;
            self.pnl_pct = pnl_pct_on(self.pnl, self.entry_cost);
            self.cost_summary = Some(CostSummary::new(costs, gross_pnl));
        }
    }
}

impl ApplyCosts for IronButterflyResult {
    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn apply_costs(&mut self, costs: TradingCost) {
        if costs.total > Decimal::ZERO {
            let gross_pnl = self.pnl;
            self.pnl = gross_pnl - costs.total;
            self.pnl_pct = pnl_pct_on(self.pnl, self.entry_credit);
            self.cost_summary = Some(CostSummary::new(costs, gross_pnl));
        }
    }
}

impl ApplyCosts for StraddleResult {
    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn apply_costs(&mut self, costs: TradingCost) {
        if costs.total > Decimal::ZERO {
            let gross_pnl = self.pnl;
            self.pnl = gross_pnl - costs.total;
            self.pnl_pct = pnl_pct_on(self.pnl, self.entry_debit);
            self.cost_summary = Some(CostSummary::new(costs, gross_pnl));
        }
    }
}

impl ApplyCosts for CalendarStraddleResult {
    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn apply_costs(&mut self, costs: TradingCost) {
        if costs.total > Decimal::ZERO {
            let gross_pnl = self.pnl;
            self.pnl = gross_pnl - costs.total;
            self.pnl_pct = pnl_pct_on(self.pnl, self.entry_cost);
            self.cost_summary = Some(CostSummary::new(costs, gross_pnl));
        }
    }
}

impl ApplyCosts for StrangleResult {
    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn apply_costs(&mut self, costs: TradingCost) {
        if costs.total > Decimal::ZERO {
            let gross_pnl = self.pnl;
            self.pnl = gross_pnl - costs.total;
            // entry_debit is per share; pnl is per contract
            self.pnl_pct = pnl_pct_on(
                self.pnl,
                self.entry_debit * Decimal::from(CONTRACT_MULTIPLIER),
            );
            self.cost_summary = Some(CostSummary::new(costs, gross_pnl));
        }
    }
}

impl ApplyCosts for ButterflyResult {
    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn apply_costs(&mut self, costs: TradingCost) {
        if costs.total > Decimal::ZERO {
            let gross_pnl = self.pnl;
            self.pnl = gross_pnl - costs.total;
            // entry_debit is per share; pnl is per contract
            self.pnl_pct = pnl_pct_on(
                self.pnl,
                self.entry_debit * Decimal::from(CONTRACT_MULTIPLIER),
            );
            self.cost_summary = Some(CostSummary::new(costs, gross_pnl));
        }
    }
}

impl ApplyCosts for CondorResult {
    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn apply_costs(&mut self, costs: TradingCost) {
        if costs.total > Decimal::ZERO {
            let gross_pnl = self.pnl;
            self.pnl = gross_pnl - costs.total;
            // entry_debit is per share; pnl is per contract
            self.pnl_pct = pnl_pct_on(
                self.pnl,
                self.entry_debit * Decimal::from(CONTRACT_MULTIPLIER),
            );
            self.cost_summary = Some(CostSummary::new(costs, gross_pnl));
        }
    }
}

impl ApplyCosts for IronCondorResult {
    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn apply_costs(&mut self, costs: TradingCost) {
        if costs.total > Decimal::ZERO {
            let gross_pnl = self.pnl;
            self.pnl = gross_pnl - costs.total;
            // entry_credit is per share; pnl is per contract
            self.pnl_pct = pnl_pct_on(
                self.pnl,
                self.entry_credit * Decimal::from(CONTRACT_MULTIPLIER),
            );
            self.cost_summary = Some(CostSummary::new(costs, gross_pnl));
        }
    }
}

impl ApplyCosts for StructuredTradeResult {
    fn pnl(&self) -> Decimal {
        self.pnl
    }

    fn apply_costs(&mut self, costs: TradingCost) {
        if costs.total > Decimal::ZERO {
            let gross_pnl = if self.cost_summary.is_some() {
                self.gross_pnl
            } else {
                self.pnl
            };
            let net_pnl = gross_pnl - costs.total;
            self.gross_pnl = gross_pnl;
            self.trading_costs = costs.total;
            self.pnl = net_pnl;
            self.pnl_pct = pnl_pct_on(net_pnl, self.entry_net_cost);
            self.ret_on_max_loss_pct = self
                .theoretical_max_loss
                .filter(|ml| *ml > Decimal::ZERO)
                .map(|ml| net_pnl / ml * Decimal::from(100));
            let hedge_cost = self
                .hedge_position
                .as_ref()
                .map(|p| p.total_cost)
                .unwrap_or(Decimal::ZERO);
            self.total_pnl_with_hedge = self.hedge_pnl.map(|h| net_pnl + h - hedge_cost);
            self.cost_summary = Some(CostSummary::new(costs, gross_pnl));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::test_fixtures::calendar_result;
    use crate::trading_costs::TradeSide;
    use crate::value_objects::Strike;
    use chrono::{NaiveDate, TimeZone, Utc};
    use rust_decimal_macros::dec;

    /// entry_debit per share, pnl per contract, as the strangle executor builds them.
    fn strangle_result(entry_debit: Decimal, pnl: Decimal) -> StrangleResult {
        StrangleResult {
            symbol: "TEST".to_string(),
            earnings_date: None,
            earnings_time: None,
            call_strike: Strike::new(dec!(105)).unwrap(),
            put_strike: Strike::new(dec!(95)).unwrap(),
            expiration: NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            entry_time: Utc.with_ymd_and_hms(2025, 1, 10, 14, 35, 0).unwrap(),
            call_entry_price: entry_debit / dec!(2),
            put_entry_price: entry_debit / dec!(2),
            entry_debit,
            exit_time: Utc.with_ymd_and_hms(2025, 1, 15, 20, 55, 0).unwrap(),
            call_exit_price: entry_debit / dec!(2),
            put_exit_price: entry_debit / dec!(2),
            exit_credit: entry_debit + pnl / dec!(100),
            pnl,
            pnl_pct: pnl / (entry_debit * dec!(100)) * dec!(100),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            spot_at_entry: 100.0,
            spot_at_exit: 100.0,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
        }
    }

    fn round_trip(total: Decimal) -> TradingCost {
        TradingCost::slippage(total, TradeSide::RoundTrip)
    }

    /// The strangle keeps its hedge position, as the straddle does (RS-4.8)
    #[test]
    fn strangle_keeps_hedge_position() {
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
        let mut result = strangle_result(dec!(4.00), dec!(25.00));
        result.apply_hedge_results(position, dec!(12.00), dec!(35.50), None);

        let kept = result.hedge_position().expect("hedge position kept");
        assert_eq!(kept.rehedge_count(), 3);
        assert_eq!(kept.total_cost, dec!(1.50));
    }

    #[test]
    fn apply_costs_recomputes_pnl_pct() {
        // AMZN, 2025-01-28: $85.00 debit, +$13.00 gross, $89.14 of costs
        let mut result = calendar_result(dec!(85.00), dec!(13.00));
        result.apply_costs(round_trip(dec!(89.14)));

        assert_eq!(result.pnl, dec!(-76.14));
        assert_eq!(result.pnl_per_contract, dec!(-76.14));
        assert_eq!(result.pnl_pct.round_dp(2), dec!(-89.58));
        assert_eq!(result.cost_summary.unwrap().gross_pnl, dec!(13.00));
    }

    #[test]
    fn apply_costs_converts_a_per_share_basis() {
        // $2.00 a share is $200 a contract: +$50 gross is 25%, +$40 net is 20%
        let mut result = strangle_result(dec!(2.00), dec!(50));
        assert_eq!(result.pnl_pct, dec!(25));
        result.apply_costs(round_trip(dec!(10)));

        assert_eq!(result.pnl, dec!(40));
        assert_eq!(result.pnl_pct, dec!(20));
    }

    #[test]
    fn apply_costs_without_costs_keeps_gross_figures() {
        let mut result = calendar_result(dec!(85.00), dec!(13.00));
        let gross_pct = result.pnl_pct;
        result.apply_costs(TradingCost::zero());

        assert_eq!(result.pnl, dec!(13.00));
        assert_eq!(result.pnl_per_contract, dec!(13.00));
        assert_eq!(result.pnl_pct, gross_pct);
        assert!(result.cost_summary.is_none());
    }
}
