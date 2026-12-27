//! HasAccounting trait for extracting accounting data from trade results
//!
//! This provides a non-invasive way to extract accounting information from
//! existing trade result types without modifying their structure.

use rust_decimal::Decimal;

use super::{CapitalRequirement, ReturnBasis, TradeAccounting};
use crate::hedging::{HedgeCapitalBasis, HedgePosition, DEFAULT_HEDGE_MARGIN_RATE};
use crate::BprTimeline;

/// Trait for types that can provide accounting data
///
/// Implement this for trade result types to enable capital-weighted returns
/// and other proper accounting metrics.
pub trait HasAccounting {
    /// Fallible capital requirement (non-negative option capital before hedge);
    /// returns `None` when a required input (e.g. spot or margin) is unavailable or non-finite.
    fn try_capital_required(&self) -> Option<CapitalRequirement>;

    /// Entry cash flow (negative = paid debit, positive = received credit).
    fn entry_cash_flow(&self) -> Decimal;

    /// Exit cash flow (negative = paid to close, positive = received).
    fn exit_cash_flow(&self) -> Decimal;

    /// Net option P&L (after option trading costs, before stock hedge P&L and hedge costs).
    fn option_pnl(&self) -> Decimal;

    /// Option-leg trading costs (non-negative magnitude; defaults to zero when unrecorded).
    fn option_trading_costs(&self) -> Decimal {
        Decimal::ZERO
    }

    /// Realized total P&L (option P&L net of option costs, plus hedge P&L net of hedge costs).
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

    /// Buying power requirement timeline (if captured).
    fn bpr_timeline(&self) -> Option<&BprTimeline> {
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

    /// Get return on capital (computed from realized P&L and fallible capital requirement).
    ///
    /// Returns `None` when capital is missing, non-positive, or the ratio is non-finite.
    fn return_on_capital(&self) -> Option<f64> {
        let capital = self.try_capital_required()?.initial_requirement;
        if capital <= Decimal::ZERO {
            return None;
        }
        let pnl = self.realized_pnl();
        (pnl / capital)
            .try_into()
            .ok()
            .filter(|v: &f64| v.is_finite())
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
        if denom <= Decimal::ZERO {
            return None;
        }
        let pnl = self.realized_pnl();
        (pnl / denom)
            .try_into()
            .ok()
            .filter(|v: &f64| v.is_finite())
    }

    /// Return on a selected basis (pnl / basis).
    fn return_on_basis(&self, basis: ReturnBasis) -> Option<f64> {
        self.return_on_basis_with(
            basis,
            HedgeCapitalBasis::default(),
            DEFAULT_HEDGE_MARGIN_RATE,
        )
    }

    /// Convert to full `TradeAccounting` record without dropping trades whose
    /// capital requirement cannot be computed.
    ///
    /// When `hedge_position()` is present and hedge capital cannot be computed
    /// (non-finite inputs), `capital_required` is set to `None` rather than
    /// falling back silently to option-only capital.
    fn to_accounting_with(
        &self,
        hedge_basis: HedgeCapitalBasis,
        margin_rate: f64,
        use_maintenance: bool,
    ) -> TradeAccounting {
        let capital_required = self.try_capital_required().and_then(|req| {
            if let Some(pos) = self.hedge_position() {
                let hc = pos.capital_required(hedge_basis, margin_rate)?;
                Some(req.with_hedge(hc))
            } else {
                Some(req)
            }
        });
        let (bpr_peak, bpr_avg) = match self.bpr_timeline() {
            Some(timeline) if use_maintenance => (
                Some(timeline.summary.max_total_maint),
                Some(timeline.summary.avg_total_maint),
            ),
            Some(timeline) => (
                Some(timeline.summary.max_total_initial),
                Some(timeline.summary.avg_total_initial),
            ),
            None => (None, None),
        };
        let hedge_costs = self
            .hedge_position()
            .map(|p| p.total_cost.abs())
            .unwrap_or(Decimal::ZERO);
        let option_costs = self.option_trading_costs().abs();
        let total_costs = option_costs + hedge_costs;

        let realized_pnl = self.realized_pnl();
        let return_on_capital = capital_required
            .as_ref()
            .filter(|c| c.initial_requirement > Decimal::ZERO)
            .and_then(|c| {
                (realized_pnl / c.initial_requirement)
                    .try_into()
                    .ok()
                    .filter(|v: &f64| v.is_finite())
            });

        TradeAccounting {
            capital_required,
            entry_cash_flow: self.entry_cash_flow(),
            exit_cash_flow: self.exit_cash_flow(),
            option_pnl: self.option_pnl(),
            hedge_pnl: self.hedge_pnl(),
            hedge_costs,
            transaction_costs: -total_costs,
            realized_pnl,
            return_on_capital,
            max_loss: self.max_loss().map(|v| v.abs()),
            bpr_peak,
            bpr_avg,
        }
    }

    /// Convert to full `TradeAccounting` record using default hedge capital basis
    /// and initial BPR snapshots.
    fn to_accounting(&self) -> TradeAccounting {
        self.to_accounting_with(
            HedgeCapitalBasis::default(),
            DEFAULT_HEDGE_MARGIN_RATE,
            false,
        )
    }
}
