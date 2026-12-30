//! HasAccounting implementation for `StructuredTradeResult`.
//!
//! Provides capital accounting data for capital-weighted return calculations.

use rust_decimal::Decimal;

use crate::accounting::{CapitalRequirement, HasAccounting};
use crate::entities::StructuredTradeResult;
use crate::hedging::HedgePosition;
use crate::value_objects::{PerContract, TradeDirection};
use crate::BprTimeline;

impl HasAccounting for StructuredTradeResult {
    fn try_capital_required(&self) -> Option<CapitalRequirement> {
        let capital = self.capital_required_val?.value();
        let is_short_unbounded = self.direction == TradeDirection::Short
            && self.theoretical_max_loss.is_none()
            && self.structure_kind.is_unbounded_when_short();
        if is_short_unbounded && !(self.spot_at_entry.is_finite() && self.spot_at_entry > 0.0) {
            return None;
        }
        if self.entry_net_cost < PerContract::ZERO {
            Some(CapitalRequirement::for_credit_margin(
                self.entry_net_cost.abs().value(),
                capital.abs(),
            ))
        } else {
            Some(CapitalRequirement::for_debit(capital.abs()))
        }
    }

    fn entry_cash_flow(&self) -> Decimal {
        // entry_net_cost is signed cost (> 0 debit paid, < 0 credit received).
        -self.entry_net_cost.value()
    }

    fn exit_cash_flow(&self) -> Decimal {
        // exit_net_cost is signed close value so exit - entry == gross_pnl.
        self.exit_net_cost.value()
    }

    fn option_pnl(&self) -> Decimal {
        self.pnl.value()
    }

    fn option_trading_costs(&self) -> Decimal {
        self.trading_costs.value()
    }

    fn realized_pnl(&self) -> Decimal {
        self.total_pnl_with_hedge.unwrap_or(self.pnl).value()
    }

    fn max_loss(&self) -> Option<Decimal> {
        self.theoretical_max_loss.map(|v| v.abs().value())
    }

    fn hedge_pnl(&self) -> Option<Decimal> {
        self.hedge_pnl.map(PerContract::value)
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
    use crate::accounting::{MarginCalculator, ReturnBasis};
    use crate::entities::test_fixtures::structured_result;
    use crate::value_objects::StructureKind;
    use crate::PerShare;
    use rust_decimal_macros::dec;

    #[test]
    fn test_straddle_capital_required() {
        let result = structured_result(
            StructureKind::Straddle,
            TradeDirection::Long,
            dec!(250),
            dec!(300),
            Some(dec!(250)),
            Some(dec!(250)),
        );
        assert_eq!(
            result.try_capital_required().unwrap().initial_requirement,
            dec!(250)
        );
    }

    #[test]
    fn test_straddle_return_on_capital() {
        let result = structured_result(
            StructureKind::Straddle,
            TradeDirection::Long,
            dec!(250),
            dec!(300),
            Some(dec!(250)),
            Some(dec!(250)),
        );
        let roc = result.return_on_capital().unwrap();
        assert!((roc - 0.20).abs() < 0.01);
    }

    #[test]
    fn test_straddle_to_accounting() {
        let result = structured_result(
            StructureKind::Straddle,
            TradeDirection::Long,
            dec!(250),
            dec!(300),
            Some(dec!(250)),
            Some(dec!(250)),
        );
        let accounting = result.to_accounting();

        assert_eq!(accounting.capital_deployed(), Some(dec!(250)));
        assert_eq!(accounting.realized_pnl, dec!(50));
        assert!((accounting.return_on_capital.unwrap() - 0.20).abs() < 0.01);
    }

    #[test]
    fn short_straddle_missing_spot_returns_none_capital_and_return() {
        let mut result = structured_result(
            StructureKind::Straddle,
            TradeDirection::Short,
            dec!(-915),
            dec!(-715),
            Some(dec!(2904.20)),
            None,
        );
        result.spot_at_entry = f64::NAN;

        assert!(result.try_capital_required().is_none());
        assert_eq!(result.return_on_capital(), None);
        let acct = result.to_accounting();
        assert!(acct.capital_required.is_none());
        assert_eq!(acct.return_on_capital, None);
        assert!(
            (acct.return_on_basis(ReturnBasis::Premium).unwrap() - (200.0 / 915.0)).abs() < 1e-12
        );
    }

    #[test]
    fn short_straddle_defaults_to_cboe_margin_and_keeps_premium_basis() {
        use crate::hedging::{HedgeCapitalBasis, DEFAULT_HEDGE_MARGIN_RATE};
        use crate::pnl::ToPnlRecord;

        // ENTG short straddle: spot 99.46, strike 100, call $4.78, put $4.37, credit $915, pnl +$200
        let margin = MarginCalculator::default()
            .short_straddle_margin(
                PerShare::new(dec!(4.78)),
                PerShare::new(dec!(4.37)),
                dec!(99.46),
                dec!(100),
            )
            .to_per_contract()
            .value();
        let mut result = structured_result(
            StructureKind::Straddle,
            TradeDirection::Short,
            dec!(-915),
            dec!(-715),
            Some(margin),
            None,
        );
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
        // Short IB: $10 wing ($1000/contract), $400 credit -> margin = $600 (not $200, not $400)
        let short_ib = structured_result(
            StructureKind::IronButterfly,
            TradeDirection::Short,
            dec!(-400),
            dec!(-250),
            Some(dec!(600)),
            Some(dec!(600)),
        );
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
        let long_ib = structured_result(
            StructureKind::IronButterfly,
            TradeDirection::Long,
            dec!(400),
            dec!(550),
            Some(dec!(400)),
            Some(dec!(400)),
        );
        assert_eq!(
            long_ib.try_capital_required().unwrap().initial_requirement,
            dec!(400)
        );
    }

    #[test]
    fn short_condor_and_iron_condor_are_bounded_risk_even_with_zero_spot() {
        for kind in [StructureKind::Condor, StructureKind::IronCondor] {
            let mut short_res = structured_result(
                kind,
                TradeDirection::Short,
                dec!(-300),
                dec!(-150),
                Some(dec!(700)),
                Some(dec!(700)),
            );
            short_res.spot_at_entry = 0.0;
            assert_eq!(
                short_res
                    .try_capital_required()
                    .unwrap()
                    .initial_requirement,
                dec!(700)
            );
            assert!(
                (short_res
                    .return_on_basis(ReturnBasis::CapitalRequired)
                    .unwrap()
                    - (150.0 / 700.0))
                    .abs()
                    < 1e-9
            );
            assert!((short_res.return_on_basis(ReturnBasis::Premium).unwrap() - 0.5).abs() < 1e-9);
        }
    }
}
