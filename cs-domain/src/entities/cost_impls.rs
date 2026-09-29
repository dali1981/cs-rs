//! HasTradingCost and ApplyCosts trait implementations for all trade result types

use crate::entities::{
    ButterflyResult, CalendarSpreadResult, CalendarStraddleResult, CondorResult, CostSummary,
    IronButterflyResult, IronCondorResult, StraddleResult, StrangleResult,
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

// ============================================================================
// ApplyCosts implementations
// ============================================================================

/// Percentage return of `pnl` on the entry basis, both per contract.
///
/// `apply_costs` recomputes `pnl_pct` with it, so the percentage is net of
/// costs like `pnl` is. Zero when the basis is zero, as at construction.
fn pnl_pct_on(pnl: Decimal, basis_per_contract: Decimal) -> Decimal {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trading_costs::TradeSide;
    use crate::value_objects::{EarningsTime, Strike};
    use chrono::{NaiveDate, TimeZone, Utc};
    use finq_core::OptionType;
    use rust_decimal_macros::dec;

    fn calendar_result(entry_cost: Decimal, pnl: Decimal) -> CalendarSpreadResult {
        CalendarSpreadResult {
            symbol: "AMZN".to_string(),
            earnings_date: Some(NaiveDate::from_ymd_opt(2025, 2, 6).unwrap()),
            earnings_time: Some(EarningsTime::AfterMarketClose),
            strike: Strike::new(dec!(235)).unwrap(),
            long_strike: None,
            option_type: OptionType::Call,
            short_expiry: NaiveDate::from_ymd_opt(2025, 2, 7).unwrap(),
            long_expiry: NaiveDate::from_ymd_opt(2025, 2, 21).unwrap(),
            entry_time: Utc.with_ymd_and_hms(2025, 1, 28, 14, 35, 0).unwrap(),
            short_entry_price: dec!(500),
            long_entry_price: entry_cost + dec!(500),
            entry_cost,
            exit_time: Utc.with_ymd_and_hms(2025, 2, 4, 20, 55, 0).unwrap(),
            short_exit_price: dec!(400),
            long_exit_price: entry_cost + pnl + dec!(400),
            exit_value: entry_cost + pnl,
            entry_surface_time: None,
            exit_surface_time: None,
            pnl,
            pnl_per_contract: pnl,
            pnl_pct: pnl / entry_cost * dec!(100),
            short_delta: None,
            short_gamma: None,
            short_theta: None,
            short_vega: None,
            long_delta: None,
            long_gamma: None,
            long_theta: None,
            long_vega: None,
            iv_short_entry: None,
            iv_long_entry: None,
            iv_short_exit: None,
            iv_long_exit: None,
            iv_ratio_entry: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 235.0,
            spot_at_exit: 238.0,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            bpr_timeline: None,
        }
    }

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
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
        }
    }

    fn round_trip(total: Decimal) -> TradingCost {
        TradingCost::slippage(total, TradeSide::RoundTrip)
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
