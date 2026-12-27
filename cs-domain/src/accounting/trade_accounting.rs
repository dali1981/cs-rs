//! Trade accounting record
//!
//! Complete financial record for a trade including cash flows,
//! capital requirements, and return calculations.

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::CapitalRequirement;

/// Direction of cash flow
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CashFlowDirection {
    /// Cash paid out (debit)
    Outflow,
    /// Cash received (credit)
    Inflow,
}

/// A single cash flow event
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CashFlow {
    /// Amount (always positive, direction indicates sign)
    pub amount: Decimal,
    /// Direction of the flow
    pub direction: CashFlowDirection,
    /// Description of the cash flow
    pub description: String,
}

impl CashFlow {
    /// Create an outflow (money paid)
    pub fn outflow(amount: Decimal, description: impl Into<String>) -> Self {
        Self {
            amount: amount.abs(),
            direction: CashFlowDirection::Outflow,
            description: description.into(),
        }
    }

    /// Create an inflow (money received)
    pub fn inflow(amount: Decimal, description: impl Into<String>) -> Self {
        Self {
            amount: amount.abs(),
            direction: CashFlowDirection::Inflow,
            description: description.into(),
        }
    }

    /// Get the signed value (negative for outflow, positive for inflow)
    pub fn signed_value(&self) -> Decimal {
        match self.direction {
            CashFlowDirection::Outflow => -self.amount,
            CashFlowDirection::Inflow => self.amount,
        }
    }
}

fn compute_roc(pnl: Decimal, capital: Option<&CapitalRequirement>) -> Option<f64> {
    let req = capital?.initial_requirement;
    if req <= Decimal::ZERO {
        return None;
    }
    (pnl / req).to_f64().filter(|v| v.is_finite())
}

/// Complete trade accounting record
///
/// This tracks all financial aspects of a trade:
/// - Capital required to enter (optional so missing capital never drops a trade from other bases)
/// - Cash flows at entry and exit
/// - Separate option P&L, hedge P&L, hedge costs, and total transaction costs
/// - Optional BPR peak/avg denominators
/// - Realized P&L and fallible return on capital
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TradeAccounting {
    /// Capital required to enter the position (`None` when unavailable or non-finite)
    pub capital_required: Option<CapitalRequirement>,

    /// Entry cash flow (negative = paid debit, positive = received credit)
    pub entry_cash_flow: Decimal,

    /// Exit cash flow (negative = paid to close, positive = received)
    pub exit_cash_flow: Decimal,

    /// Option-leg P&L (net of option trading costs, excluding stock hedge P&L and hedge costs)
    pub option_pnl: Decimal,

    /// Hedge P&L (if applicable)
    pub hedge_pnl: Option<Decimal>,

    /// Stock-hedge transaction costs (non-negative magnitude)
    pub hedge_costs: Decimal,

    /// Total transaction costs (option + hedge costs; always negative or zero)
    pub transaction_costs: Decimal,

    /// Realized total P&L (locked in at close, net of all costs and inclusive of hedge)
    pub realized_pnl: Decimal,

    /// Return on capital deployed (as decimal, e.g., 0.10 = 10%); `None` when undefined
    pub return_on_capital: Option<f64>,

    /// Maximum loss (defined-risk strategies)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_loss: Option<Decimal>,

    /// Peak BPR from captured timeline (initial or maintenance per run config)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bpr_peak: Option<Decimal>,

    /// Average BPR from captured timeline (initial or maintenance per run config)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bpr_avg: Option<Decimal>,
}

impl TradeAccounting {
    /// Create accounting for a debit trade (long options)
    ///
    /// # Arguments
    /// * `entry_debit` - Premium paid to enter (positive number)
    /// * `exit_credit` - Value received at exit (positive number)
    /// * `multiplier` - Contract multiplier (typically 100)
    pub fn for_debit_trade(entry_debit: Decimal, exit_credit: Decimal, multiplier: u32) -> Self {
        let mult = Decimal::from(multiplier);
        let entry_cash_flow = -entry_debit * mult; // Paid out
        let exit_cash_flow = exit_credit * mult; // Received
        let realized_pnl = exit_cash_flow + entry_cash_flow;

        let capital = entry_debit * mult;
        let cap_opt = Some(CapitalRequirement::for_debit(capital));
        let return_on_capital = compute_roc(realized_pnl, cap_opt.as_ref());

        Self {
            capital_required: cap_opt,
            entry_cash_flow,
            exit_cash_flow,
            option_pnl: realized_pnl,
            hedge_pnl: None,
            hedge_costs: Decimal::ZERO,
            transaction_costs: Decimal::ZERO,
            realized_pnl,
            return_on_capital,
            max_loss: None,
            bpr_peak: None,
            bpr_avg: None,
        }
    }

    /// Create accounting for a credit trade (short options/spreads)
    ///
    /// # Arguments
    /// * `entry_credit` - Premium received at entry (positive number)
    /// * `exit_debit` - Cost to close (positive number)
    /// * `max_loss` - Maximum possible loss (for margin calculation)
    /// * `multiplier` - Contract multiplier (typically 100)
    pub fn for_credit_trade(
        entry_credit: Decimal,
        exit_debit: Decimal,
        max_loss: Decimal,
        multiplier: u32,
    ) -> Self {
        let mult = Decimal::from(multiplier);
        let entry_cash_flow = entry_credit * mult; // Received
        let exit_cash_flow = -exit_debit * mult; // Paid to close
        let realized_pnl = entry_cash_flow + exit_cash_flow;

        let cap_opt = Some(CapitalRequirement::for_credit(
            entry_credit * mult,
            max_loss * mult,
        ));
        let return_on_capital = compute_roc(realized_pnl, cap_opt.as_ref());

        Self {
            capital_required: cap_opt,
            entry_cash_flow,
            exit_cash_flow,
            option_pnl: realized_pnl,
            hedge_pnl: None,
            hedge_costs: Decimal::ZERO,
            transaction_costs: Decimal::ZERO,
            realized_pnl,
            return_on_capital,
            max_loss: None,
            bpr_peak: None,
            bpr_avg: None,
        }
    }

    /// Create accounting from explicit cash flows and capital requirement.
    pub fn from_cashflows(
        capital_required: Option<CapitalRequirement>,
        entry_cash_flow: Decimal,
        exit_cash_flow: Decimal,
        realized_pnl: Decimal,
    ) -> Self {
        let return_on_capital = compute_roc(realized_pnl, capital_required.as_ref());

        Self {
            capital_required,
            entry_cash_flow,
            exit_cash_flow,
            option_pnl: realized_pnl,
            hedge_pnl: None,
            hedge_costs: Decimal::ZERO,
            transaction_costs: Decimal::ZERO,
            realized_pnl,
            return_on_capital,
            max_loss: None,
            bpr_peak: None,
            bpr_avg: None,
        }
    }

    /// Add max loss data (for defined-risk strategies).
    pub fn with_max_loss(mut self, max_loss: Decimal) -> Self {
        self.max_loss = Some(max_loss.abs());
        self
    }

    /// Add hedge P&L to the accounting (for standalone construction; do not call on finalized results).
    pub fn with_hedge_pnl(mut self, hedge_pnl: Decimal) -> Self {
        self.hedge_pnl = Some(hedge_pnl);
        self.realized_pnl += hedge_pnl;
        self.return_on_capital = compute_roc(self.realized_pnl, self.capital_required.as_ref());
        self
    }

    /// Add hedge capital to the requirement
    pub fn with_hedge_capital(mut self, hedge_capital: Decimal) -> Self {
        self.capital_required = self
            .capital_required
            .map(|req| req.with_hedge(hedge_capital));
        self.return_on_capital = compute_roc(self.realized_pnl, self.capital_required.as_ref());
        self
    }

    /// Add transaction costs (for standalone construction; do not call on finalized results).
    pub fn with_transaction_costs(mut self, costs: Decimal) -> Self {
        let mag = costs.abs();
        self.transaction_costs = -mag; // Always negative
        self.option_pnl -= mag;
        self.realized_pnl -= mag;
        self.return_on_capital = compute_roc(self.realized_pnl, self.capital_required.as_ref());
        self
    }

    /// Get the capital deployed
    pub fn capital_deployed(&self) -> Option<Decimal> {
        self.capital_required
            .as_ref()
            .map(|c| c.initial_requirement)
    }

    /// Return denominator based on a chosen basis.
    pub fn return_basis_value(&self, basis: super::ReturnBasis) -> Option<Decimal> {
        match basis {
            super::ReturnBasis::Premium => Some(self.entry_cash_flow.abs()),
            super::ReturnBasis::CapitalRequired => self.capital_deployed(),
            super::ReturnBasis::MaxLoss => self.max_loss,
            super::ReturnBasis::BprPeak => self.bpr_peak,
            super::ReturnBasis::BprAvg => self.bpr_avg,
        }
    }

    /// Return on a selected basis (pnl / basis); `None` when basis is missing, non-positive, or non-finite.
    pub fn return_on_basis(&self, basis: super::ReturnBasis) -> Option<f64> {
        let denom = self.return_basis_value(basis)?;
        if denom <= Decimal::ZERO {
            return None;
        }
        (self.realized_pnl / denom)
            .to_f64()
            .filter(|v| v.is_finite())
    }

    /// Get total P&L including hedge
    pub fn total_pnl(&self) -> Decimal {
        self.realized_pnl
    }

    /// Check if trade was profitable
    pub fn is_winner(&self) -> bool {
        self.realized_pnl > Decimal::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn test_debit_trade_accounting() {
        // Buy straddle at $1.50, sell at $2.00
        let acct = TradeAccounting::for_debit_trade(
            dec!(1.50), // entry debit
            dec!(2.00), // exit credit
            100,        // multiplier
        );

        assert_eq!(acct.entry_cash_flow, dec!(-150)); // Paid $150
        assert_eq!(acct.exit_cash_flow, dec!(200)); // Received $200
        assert_eq!(acct.realized_pnl, dec!(50)); // Profit $50
        assert_eq!(acct.capital_deployed(), Some(dec!(150)));

        // Return = $50 / $150 = 33.33%
        assert!((acct.return_on_capital.unwrap() - 0.3333).abs() < 0.01);
    }

    #[test]
    fn test_credit_trade_accounting() {
        // Sell credit spread: receive $1.50, close at $0.50, max loss $5.00
        let acct = TradeAccounting::for_credit_trade(
            dec!(1.50), // entry credit
            dec!(0.50), // exit debit (cost to close)
            dec!(5.00), // max loss
            100,        // multiplier
        );

        assert_eq!(acct.entry_cash_flow, dec!(150)); // Received $150
        assert_eq!(acct.exit_cash_flow, dec!(-50)); // Paid $50 to close
        assert_eq!(acct.realized_pnl, dec!(100)); // Profit $100

        // Margin = ($500 - $150) = $350
        assert_eq!(acct.capital_deployed(), Some(dec!(350)));

        // Return = $100 / $350 = 28.57%
        assert!((acct.return_on_capital.unwrap() - 0.2857).abs() < 0.01);
    }

    #[test]
    fn zero_or_missing_capital_yields_none_return() {
        let missing = TradeAccounting::from_cashflows(None, dec!(-100), dec!(125), dec!(25));
        assert_eq!(missing.return_on_capital, None);
        assert_eq!(
            missing.return_on_basis(super::super::ReturnBasis::CapitalRequired),
            None
        );
        assert_eq!(
            missing.return_on_basis(super::super::ReturnBasis::Premium),
            Some(0.25)
        );

        let zero = TradeAccounting::from_cashflows(
            Some(CapitalRequirement::for_debit(Decimal::ZERO)),
            Decimal::ZERO,
            dec!(25),
            dec!(25),
        );
        assert_eq!(zero.return_on_capital, None);
        assert_eq!(
            zero.return_on_basis(super::super::ReturnBasis::CapitalRequired),
            None
        );
    }

    #[test]
    fn test_with_hedge() {
        let acct = TradeAccounting::for_debit_trade(dec!(1.50), dec!(2.00), 100)
            .with_hedge_pnl(dec!(-20))
            .with_hedge_capital(dec!(500));

        // Original P&L $50, hedge P&L -$20
        assert_eq!(acct.realized_pnl, dec!(30));
        assert_eq!(acct.option_pnl, dec!(50));

        // Original capital $150, hedge capital $500
        assert_eq!(acct.capital_deployed(), Some(dec!(650)));

        // Return = $30 / $650 = 4.62%
        assert!((acct.return_on_capital.unwrap() - 0.0462).abs() < 0.01);
    }
}
