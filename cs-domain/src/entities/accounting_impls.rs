//! HasAccounting implementations for trade result types
//!
//! These implementations allow trade results to provide proper capital
//! accounting data for capital-weighted return calculations.

use rust_decimal::Decimal;

use crate::accounting::{CapitalRequirement, HasAccounting, MarginCalculator};
use crate::entities::{
    CalendarSpreadResult, CalendarStraddleResult, IronButterflyDirection, IronButterflyResult,
    StraddleDirection, StraddleResult, StructuredTradeResult,
};
use crate::hedging::HedgePosition;
use crate::value_objects::{StructureKind, TradeDirection};
use crate::{BprTimeline, CONTRACT_MULTIPLIER};

fn short_straddle_capital(result: &StraddleResult, spot: Decimal) -> CapitalRequirement {
    let mult = Decimal::from(CONTRACT_MULTIPLIER);
    let call_per_share = result.call_entry_price.abs() / mult;
    let put_per_share = result.put_entry_price.abs() / mult;
    let margin_per_share = MarginCalculator::default().short_straddle_margin(
        call_per_share,
        put_per_share,
        spot,
        result.strike.value(),
    );
    CapitalRequirement::for_credit_margin(result.entry_debit.abs(), margin_per_share * mult)
}

impl HasAccounting for StraddleResult {
    fn try_capital_required(&self) -> Option<CapitalRequirement> {
        let is_short = matches!(self.direction, Some(StraddleDirection::Short))
            || self.entry_debit < Decimal::ZERO;
        if !is_short {
            return Some(CapitalRequirement::for_debit(self.entry_debit.abs()));
        }
        if !self.spot_at_entry.is_finite() || self.spot_at_entry <= 0.0 {
            return None;
        }
        let spot = Decimal::try_from(self.spot_at_entry).ok()?;
        Some(short_straddle_capital(self, spot))
    }

    fn entry_cash_flow(&self) -> Decimal {
        // Signed cash flow: pay debit (negative), receive credit (positive).
        -self.entry_debit
    }

    fn exit_cash_flow(&self) -> Decimal {
        self.exit_credit
    }

    fn option_pnl(&self) -> Decimal {
        self.pnl
    }

    fn option_trading_costs(&self) -> Decimal {
        self.cost_summary
            .as_ref()
            .map(|c| c.costs.total)
            .unwrap_or(Decimal::ZERO)
    }

    fn realized_pnl(&self) -> Decimal {
        // pnl is ALREADY per-contract (multiplied by 100 in execution)
        // Use total P&L with hedge if available, otherwise just option P&L
        self.total_pnl_with_hedge.unwrap_or(self.pnl)
    }

    fn hedge_pnl(&self) -> Option<Decimal> {
        // hedge_pnl is ALREADY per-contract
        self.hedge_pnl
    }

    fn hedge_position(&self) -> Option<&HedgePosition> {
        self.hedge_position.as_ref()
    }

    fn bpr_timeline(&self) -> Option<&BprTimeline> {
        self.bpr_timeline.as_ref()
    }
}

impl HasAccounting for CalendarSpreadResult {
    fn try_capital_required(&self) -> Option<CapitalRequirement> {
        Some(CapitalRequirement::for_debit(self.entry_cost.abs()))
    }

    fn entry_cash_flow(&self) -> Decimal {
        -self.entry_cost
    }

    fn exit_cash_flow(&self) -> Decimal {
        self.exit_value
    }

    fn option_pnl(&self) -> Decimal {
        self.pnl
    }

    fn option_trading_costs(&self) -> Decimal {
        self.cost_summary
            .as_ref()
            .map(|c| c.costs.total)
            .unwrap_or(Decimal::ZERO)
    }

    fn realized_pnl(&self) -> Decimal {
        // pnl is ALREADY per-contract (multiplied by 100 in execution)
        self.total_pnl_with_hedge.unwrap_or(self.pnl)
    }

    fn hedge_pnl(&self) -> Option<Decimal> {
        // hedge_pnl is ALREADY per-contract
        self.hedge_pnl
    }

    fn hedge_position(&self) -> Option<&HedgePosition> {
        self.hedge_position.as_ref()
    }

    fn bpr_timeline(&self) -> Option<&BprTimeline> {
        self.bpr_timeline.as_ref()
    }
}

impl HasAccounting for IronButterflyResult {
    fn try_capital_required(&self) -> Option<CapitalRequirement> {
        match self.direction {
            IronButterflyDirection::Short => {
                let credit = self.entry_credit.abs();
                let margin = if self.wing_width > Decimal::ZERO {
                    let mult = Decimal::from(CONTRACT_MULTIPLIER);
                    MarginCalculator::default()
                        .iron_butterfly_margin(credit / mult, self.wing_width.abs())
                        * mult
                } else {
                    self.max_loss.abs()
                };
                Some(CapitalRequirement::for_credit_margin(credit, margin))
            }
            IronButterflyDirection::Long => {
                Some(CapitalRequirement::for_debit(self.entry_credit.abs()))
            }
        }
    }

    fn entry_cash_flow(&self) -> Decimal {
        // entry_credit is signed: positive credit for short, negative debit for long.
        self.entry_credit
    }

    fn exit_cash_flow(&self) -> Decimal {
        // Preserve sign (do not call .abs()) so negative close costs keep gross cash-flow identity.
        match self.direction {
            IronButterflyDirection::Short => -self.exit_cost,
            IronButterflyDirection::Long => self.exit_cost,
        }
    }

    fn option_pnl(&self) -> Decimal {
        self.pnl
    }

    fn option_trading_costs(&self) -> Decimal {
        self.cost_summary
            .as_ref()
            .map(|c| c.costs.total)
            .unwrap_or(Decimal::ZERO)
    }

    fn realized_pnl(&self) -> Decimal {
        // pnl is ALREADY per-contract (multiplied by 100 in execution)
        self.total_pnl_with_hedge.unwrap_or(self.pnl)
    }

    fn max_loss(&self) -> Option<Decimal> {
        Some(self.max_loss.abs())
    }

    fn hedge_pnl(&self) -> Option<Decimal> {
        // hedge_pnl is ALREADY per-contract
        self.hedge_pnl
    }

    fn hedge_position(&self) -> Option<&HedgePosition> {
        self.hedge_position.as_ref()
    }

    fn bpr_timeline(&self) -> Option<&BprTimeline> {
        self.bpr_timeline.as_ref()
    }
}

impl HasAccounting for CalendarStraddleResult {
    fn try_capital_required(&self) -> Option<CapitalRequirement> {
        Some(CapitalRequirement::for_debit(self.entry_cost.abs()))
    }

    fn entry_cash_flow(&self) -> Decimal {
        -self.entry_cost
    }

    fn exit_cash_flow(&self) -> Decimal {
        self.exit_value
    }

    fn option_pnl(&self) -> Decimal {
        self.pnl
    }

    fn option_trading_costs(&self) -> Decimal {
        self.cost_summary
            .as_ref()
            .map(|c| c.costs.total)
            .unwrap_or(Decimal::ZERO)
    }

    fn realized_pnl(&self) -> Decimal {
        // pnl is ALREADY per-contract (multiplied by 100 in execution)
        self.total_pnl_with_hedge.unwrap_or(self.pnl)
    }

    fn hedge_pnl(&self) -> Option<Decimal> {
        // hedge_pnl is ALREADY per-contract
        self.hedge_pnl
    }

    fn hedge_position(&self) -> Option<&HedgePosition> {
        self.hedge_position.as_ref()
    }

    fn bpr_timeline(&self) -> Option<&BprTimeline> {
        self.bpr_timeline.as_ref()
    }
}

impl HasAccounting for StructuredTradeResult {
    fn try_capital_required(&self) -> Option<CapitalRequirement> {
        let capital = self.capital_required_val?;
        let is_short_unbounded = self.direction == TradeDirection::Short
            && self.theoretical_max_loss.is_none()
            && matches!(
                self.structure_kind,
                StructureKind::Straddle
                    | StructureKind::Strangle
                    | StructureKind::Calendar
                    | StructureKind::CalendarStraddle
            );
        if is_short_unbounded && !(self.spot_at_entry.is_finite() && self.spot_at_entry > 0.0) {
            return None;
        }
        if self.entry_net_cost < Decimal::ZERO {
            Some(CapitalRequirement::for_credit_margin(
                self.entry_net_cost.abs(),
                capital.abs(),
            ))
        } else {
            Some(CapitalRequirement::for_debit(capital.abs()))
        }
    }

    fn entry_cash_flow(&self) -> Decimal {
        // entry_net_cost is signed cost (> 0 debit paid, < 0 credit received).
        -self.entry_net_cost
    }

    fn exit_cash_flow(&self) -> Decimal {
        // exit_net_cost is signed close value so exit - entry == gross_pnl.
        self.exit_net_cost
    }

    fn option_pnl(&self) -> Decimal {
        self.pnl
    }

    fn option_trading_costs(&self) -> Decimal {
        self.trading_costs
    }

    fn realized_pnl(&self) -> Decimal {
        self.total_pnl_with_hedge.unwrap_or(self.pnl)
    }

    fn max_loss(&self) -> Option<Decimal> {
        self.theoretical_max_loss.map(|v| v.abs())
    }

    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl
    }

    fn hedge_position(&self) -> Option<&HedgePosition> {
        self.hedge_position.as_ref()
    }

    fn bpr_timeline(&self) -> Option<&BprTimeline> {
        self.bpr_timeline.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    // Helper to create minimal test results
    fn make_straddle_result(entry_debit: Decimal, pnl: Decimal) -> StraddleResult {
        use crate::entities::PricingSource;
        use crate::value_objects::Strike;
        use chrono::{TimeZone, Utc};

        StraddleResult {
            symbol: "TEST".to_string(),
            earnings_date: None,
            earnings_time: None,
            strike: Strike::new(dec!(100)).unwrap(),
            expiration: chrono::NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
            entry_time: Utc.with_ymd_and_hms(2025, 1, 10, 14, 30, 0).unwrap(),
            call_entry_price: entry_debit / dec!(2),
            put_entry_price: entry_debit / dec!(2),
            entry_debit,
            exit_time: Utc.with_ymd_and_hms(2025, 1, 15, 16, 0, 0).unwrap(),
            call_exit_price: (entry_debit + pnl) / dec!(2),
            put_exit_price: (entry_debit + pnl) / dec!(2),
            exit_credit: entry_debit + pnl,
            entry_surface_time: None,
            entry_leg_sources: crate::value_objects::LegSources::default(),
            exit_leg_sources: crate::value_objects::LegSources::default(),
            entry_pricing_conditions: Vec::new(),
            exit_pricing_conditions: Vec::new(),
            exit_surface_time: None,
            exit_pricing_method: PricingSource::Market,
            pnl,
            pnl_pct: (pnl / entry_debit) * dec!(100),
            net_delta: None,
            net_gamma: None,
            net_theta: None,
            net_vega: None,
            iv_entry: None,
            iv_exit: None,
            iv_change: None,
            delta_pnl: None,
            gamma_pnl: None,
            theta_pnl: None,
            vega_pnl: None,
            unexplained_pnl: None,
            spot_at_entry: 100.0,
            spot_at_exit: 100.0,
            spot_move: 0.0,
            spot_move_pct: 0.0,
            expected_move_pct: None,
            success: true,
            failure_reason: None,
            hedge_position: None,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            position_attribution: None,
            cost_summary: None,
            direction: None,
            bpr_timeline: None,
        }
    }

    #[test]
    fn test_straddle_capital_required() {
        let result = make_straddle_result(dec!(250), dec!(50));
        assert_eq!(
            result.try_capital_required().unwrap().initial_requirement,
            dec!(250)
        );
    }

    #[test]
    fn test_straddle_return_on_capital() {
        let result = make_straddle_result(dec!(250), dec!(50));
        let roc = result.return_on_capital().unwrap();
        assert!((roc - 0.20).abs() < 0.01);
    }

    #[test]
    fn test_straddle_to_accounting() {
        let result = make_straddle_result(dec!(250), dec!(50));
        let accounting = result.to_accounting();

        assert_eq!(accounting.capital_deployed(), Some(dec!(250)));
        assert_eq!(accounting.realized_pnl, dec!(50));
        assert!((accounting.return_on_capital.unwrap() - 0.20).abs() < 0.01);
    }

    #[test]
    fn short_straddle_missing_spot_returns_none_capital_and_return() {
        let mut result = make_straddle_result(dec!(-915), dec!(200));
        result.direction = Some(StraddleDirection::Short);
        result.spot_at_entry = f64::NAN;

        assert!(result.try_capital_required().is_none());
        assert_eq!(result.return_on_capital(), None);
        let acct = result.to_accounting();
        assert!(acct.capital_required.is_none());
        assert_eq!(acct.return_on_capital, None);
        assert!(
            (acct
                .return_on_basis(crate::accounting::ReturnBasis::Premium)
                .unwrap()
                - (200.0 / 915.0))
                .abs()
                < 1e-12
        );
    }

    #[test]
    fn short_straddle_defaults_to_cboe_margin_and_keeps_premium_basis() {
        use crate::accounting::ReturnBasis;
        use crate::hedging::{HedgeCapitalBasis, DEFAULT_HEDGE_MARGIN_RATE};
        use crate::pnl::ToPnlRecord;

        // ENTG short straddle: spot 99.46, strike 100, call $478, put $437, entry_debit -$915, pnl +$200
        let mut result = make_straddle_result(dec!(-915), dec!(200));
        result.direction = Some(StraddleDirection::Short);
        result.call_entry_price = dec!(478);
        result.put_entry_price = dec!(437);
        result.spot_at_entry = 99.46;

        assert_eq!(
            result.try_capital_required().unwrap().initial_requirement,
            dec!(2904.20)
        );
        let roc_margin = result
            .return_on_basis(ReturnBasis::CapitalRequired)
            .unwrap();
        let roc_premium = result.return_on_basis(ReturnBasis::Premium).unwrap();
        assert!((roc_margin - (200.0 / 2904.20)).abs() < 1e-6);
        assert!((roc_premium - (200.0 / 915.0)).abs() < 1e-6);

        let rec = result
            .to_pnl_record(HedgeCapitalBasis::PeakMargin, DEFAULT_HEDGE_MARGIN_RATE)
            .unwrap();
        assert_eq!(rec.peak_capital, dec!(2904.20));
        assert_eq!(rec.option_premium, dec!(915));
    }

    #[test]
    fn short_iron_butterfly_uses_margin_without_double_subtraction_and_keeps_premium_basis() {
        use crate::accounting::ReturnBasis;
        use crate::entities::PricingSource;
        use crate::value_objects::{LegSources, Strike};
        use chrono::{TimeZone, Utc};

        let make_ib =
            |direction: IronButterflyDirection, entry_credit: Decimal, max_loss: Decimal| {
                IronButterflyResult {
                    symbol: "IB".into(),
                    earnings_date: None,
                    earnings_time: None,
                    direction,
                    center_strike: Strike::new(dec!(100)).unwrap(),
                    upper_strike: Strike::new(dec!(110)).unwrap(),
                    lower_strike: Strike::new(dec!(90)).unwrap(),
                    expiration: chrono::NaiveDate::from_ymd_opt(2025, 1, 17).unwrap(),
                    wing_width: dec!(10),
                    entry_time: Utc.with_ymd_and_hms(2025, 1, 10, 14, 30, 0).unwrap(),
                    short_call_entry: dec!(300),
                    short_put_entry: dec!(300),
                    long_call_entry: dec!(100),
                    long_put_entry: dec!(100),
                    entry_credit,
                    exit_time: Utc.with_ymd_and_hms(2025, 1, 15, 16, 0, 0).unwrap(),
                    short_call_exit: dec!(150),
                    short_put_exit: dec!(150),
                    long_call_exit: dec!(25),
                    long_put_exit: dec!(25),
                    exit_cost: dec!(250),
                    entry_surface_time: None,
                    entry_leg_sources: LegSources::default(),
                    exit_leg_sources: LegSources::default(),
                    entry_pricing_conditions: Vec::new(),
                    exit_pricing_conditions: Vec::new(),
                    exit_surface_time: None,
                    pnl: dec!(150),
                    pnl_pct: dec!(37.5),
                    max_loss,
                    net_delta: None,
                    net_gamma: None,
                    net_theta: None,
                    net_vega: None,
                    iv_entry: None,
                    iv_exit: None,
                    iv_crush: None,
                    delta_pnl: None,
                    gamma_pnl: None,
                    theta_pnl: None,
                    vega_pnl: None,
                    unexplained_pnl: None,
                    spot_at_entry: 100.0,
                    spot_at_exit: 100.0,
                    spot_move: 0.0,
                    spot_move_pct: 0.0,
                    breakeven_up: 104.0,
                    breakeven_down: 96.0,
                    within_breakeven: true,
                    success: true,
                    failure_reason: None,
                    hedge_position: None,
                    hedge_pnl: None,
                    total_pnl_with_hedge: None,
                    position_attribution: None,
                    cost_summary: None,
                    bpr_timeline: None,
                }
            };

        // Short IB: $10 wing ($1000/contract), $400 credit -> margin = $600 (not $200, not $400)
        let short_ib = make_ib(IronButterflyDirection::Short, dec!(400), dec!(600));
        assert_eq!(
            short_ib.try_capital_required().unwrap().initial_requirement,
            dec!(600)
        );
        assert!(
            (short_ib
                .return_on_basis(ReturnBasis::CapitalRequired)
                .unwrap()
                - 0.25)
                .abs()
                < 1e-9
        );
        assert!((short_ib.return_on_basis(ReturnBasis::Premium).unwrap() - 0.375).abs() < 1e-9);

        // Long IB: debit $400 -> capital = $400
        let long_ib = make_ib(IronButterflyDirection::Long, dec!(-400), dec!(400));
        assert_eq!(
            long_ib.try_capital_required().unwrap().initial_requirement,
            dec!(400)
        );
        let _ = PricingSource::Market;
    }
}
