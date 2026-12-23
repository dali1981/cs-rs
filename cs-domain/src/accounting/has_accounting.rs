//! HasAccounting trait for extracting accounting data from trade results
//!
//! This provides a non-invasive way to extract accounting information from
//! existing trade result types without modifying their structure.

use rust_decimal::Decimal;

use super::{CapitalRequirement, ReturnBasis, TradeAccounting};
use crate::hedging::{HedgeCapitalBasis, HedgePosition, DEFAULT_HEDGE_MARGIN_RATE};

/// Trait for types that can provide accounting data
///
/// Implement this for trade result types to enable capital-weighted returns
/// and other proper accounting metrics.
pub trait HasAccounting {
    /// Capital requirement (non-negative) derived from a capital basis.
    fn capital_required(&self) -> CapitalRequirement;

    /// Fallible capital requirement; returns `None` when a required input (e.g. spot) is non-finite.
    fn try_capital_required(&self) -> Option<CapitalRequirement> {
        Some(self.capital_required())
    }

    /// Entry cash flow (negative = paid debit, positive = received credit).
    fn entry_cash_flow(&self) -> Decimal;

    /// Exit cash flow (negative = paid to close, positive = received).
    fn exit_cash_flow(&self) -> Decimal;

    /// Get the realized P&L
    fn realized_pnl(&self) -> Decimal;

    /// Premium magnitude (absolute entry cash flow).
    fn premium_magnitude(&self) -> Decimal {
        self.entry_cash_flow().abs()
    }

    /// Maximum loss (defined-risk strategies).
    fn max_loss(&self) -> Option<Decimal> {
        None
    }

    /// Get the hedge P&L (if any)
    fn hedge_pnl(&self) -> Option<Decimal> {
        None
    }

    /// Underlying hedge position (if hedged).
    fn hedge_position(&self) -> Option<&HedgePosition> {
        None
    }

    /// Hedge capital required under an explicit basis and margin rate (ADR-0008).
    fn hedge_capital_with(&self, basis: HedgeCapitalBasis, margin_rate: f64) -> Option<Decimal> {
        self.hedge_position()?.capital_required(basis, margin_rate)
    }

    /// Get the hedge capital required under the default basis (`PeakMargin`, 0.5 margin rate).
    fn hedge_capital(&self) -> Option<Decimal> {
        self.hedge_capital_with(HedgeCapitalBasis::default(), DEFAULT_HEDGE_MARGIN_RATE)
    }

    /// Get return on capital (computed from realized P&L and fallible capital requirement)
    fn return_on_capital(&self) -> f64 {
        let Some(capital) = self.try_capital_required().map(|c| c.initial_requirement) else {
            return 0.0;
        };
        if capital.is_zero() {
            return 0.0;
        }
        let pnl = self.realized_pnl();
        (pnl / capital).try_into().unwrap_or(0.0)
    }

    /// Return denominator based on a chosen basis and hedge capital basis.
    fn return_basis_value_with(
        &self,
        basis: ReturnBasis,
        hedge_basis: HedgeCapitalBasis,
        margin_rate: f64,
    ) -> Option<Decimal> {
        match basis {
            ReturnBasis::Premium => Some(self.premium_magnitude()),
            ReturnBasis::CapitalRequired => {
                let req = self.try_capital_required()?;
                if let Some(pos) = self.hedge_position() {
                    let hc = pos.capital_required(hedge_basis, margin_rate)?;
                    Some(req.with_hedge(hc).initial_requirement)
                } else {
                    Some(req.initial_requirement)
                }
            }
            ReturnBasis::MaxLoss => self.max_loss(),
            ReturnBasis::BprPeak | ReturnBasis::BprAvg => None,
        }
    }

    /// Return denominator based on a chosen basis using default hedge capital basis.
    fn return_basis_value(&self, basis: ReturnBasis) -> Option<Decimal> {
        self.return_basis_value_with(
            basis,
            HedgeCapitalBasis::default(),
            DEFAULT_HEDGE_MARGIN_RATE,
        )
    }

    /// Return on a selected basis (pnl / basis) with explicit hedge capital basis.
    fn return_on_basis_with(
        &self,
        basis: ReturnBasis,
        hedge_basis: HedgeCapitalBasis,
        margin_rate: f64,
    ) -> Option<f64> {
        let denom = self.return_basis_value_with(basis, hedge_basis, margin_rate)?;
        if denom.is_zero() {
            return None;
        }
        let pnl = self.realized_pnl();
        (pnl / denom).try_into().ok()
    }

    /// Return on a selected basis (pnl / basis).
    fn return_on_basis(&self, basis: ReturnBasis) -> Option<f64> {
        self.return_on_basis_with(
            basis,
            HedgeCapitalBasis::default(),
            DEFAULT_HEDGE_MARGIN_RATE,
        )
    }

    /// Convert to full TradeAccounting record with explicit hedge capital basis,
    /// returning `None` when [`Self::try_capital_required`] is `None`.
    fn try_to_accounting_with(
        &self,
        hedge_basis: HedgeCapitalBasis,
        margin_rate: f64,
    ) -> Option<TradeAccounting> {
        let capital_required = self.try_capital_required()?;
        let pnl = self.realized_pnl();

        let mut accounting = TradeAccounting::from_cashflows(
            capital_required,
            self.entry_cash_flow(),
            self.exit_cash_flow(),
            pnl,
        );

        accounting.hedge_pnl = self.hedge_pnl();

        if let Some(max_loss) = self.max_loss() {
            accounting = accounting.with_max_loss(max_loss);
        }

        if let Some(hc) = self.hedge_capital_with(hedge_basis, margin_rate) {
            accounting = accounting.with_hedge_capital(hc);
        }

        Some(accounting)
    }

    /// Convert to full TradeAccounting record with explicit hedge capital basis.
    fn to_accounting_with(
        &self,
        hedge_basis: HedgeCapitalBasis,
        margin_rate: f64,
    ) -> TradeAccounting {
        let capital_required = self.capital_required();
        let pnl = self.realized_pnl();

        let mut accounting = TradeAccounting::from_cashflows(
            capital_required,
            self.entry_cash_flow(),
            self.exit_cash_flow(),
            pnl,
        );

        accounting.hedge_pnl = self.hedge_pnl();

        if let Some(max_loss) = self.max_loss() {
            accounting = accounting.with_max_loss(max_loss);
        }

        if let Some(hc) = self.hedge_capital_with(hedge_basis, margin_rate) {
            accounting = accounting.with_hedge_capital(hc);
        }

        accounting
    }

    /// Convert to full TradeAccounting record
    fn to_accounting(&self) -> TradeAccounting {
        self.to_accounting_with(HedgeCapitalBasis::default(), DEFAULT_HEDGE_MARGIN_RATE)
    }
}

/// Helper to compute capital requirement from entry debit
#[allow(dead_code)]
pub fn capital_from_debit(entry_debit: Decimal, multiplier: u32) -> CapitalRequirement {
    let capital = entry_debit * Decimal::from(multiplier);
    CapitalRequirement::for_debit(capital)
}
