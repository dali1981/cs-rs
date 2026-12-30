//! Margin Calculator
//!
//! Implements CBOE strategy-based margin rules for options and Reg-T
//! margin rules for equities.
//!
//! # Which capital figure each report uses
//!
//! - **Entry initial capital** (`StructuredTradeResult::capital_required_val`,
//!   `HasAccounting::try_capital_required`): computed with [`MarginCalculator`] at
//!   settlement. Authoritative for the `capital-required` basis in `cs backtest` /
//!   `cs matrix`, and the option part of Stage 2 causal sizing (`entry_initial_margin`).
//! - **BPR timeline** (`RegTOptionEngine` + `RegTStockEngine` in `accounting/bpr`):
//!   mark-to-market Reg-T option and stock-hedge margin across the holding window.
//!   Authoritative for the `bpr-peak` and `bpr-avg` bases.
//! - **Ex-post capital floor** (`compute_min_capital_floor` in `cs-position`): option
//!   floor (for undefined-risk shorts, the larger of entry margin and peak option BPR)
//!   plus hedge capital when hedge P&L is included. Authoritative for the Stage 1
//!   `PureSignalReport` and ex-post hygiene.
//! - **Premium** (`ReturnBasis::Premium`, `|entry_net_cost|`): authoritative only for
//!   the `premium` return row, never as a margin or risk floor.
//!
//! # References
//! - [CBOE Strategy-based Margin](https://www.cboe.com/us/options/strategy_based_margin)
//! - [CBOE Margin Manual](https://cdn.cboe.com/resources/membership/Margin_Manual.pdf)

use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};

use super::CapitalRequirement;
use crate::value_objects::{PerContract, PerShare};

/// Margin calculation configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarginCalculator {
    /// Stock margin requirement for long positions (default 50% for Reg-T)
    pub stock_margin_long: Decimal,

    /// Stock margin requirement for short positions (default 150% for Reg-T)
    pub stock_margin_short: Decimal,

    /// Use portfolio margin rules (typically lower requirements)
    pub use_portfolio_margin: bool,

    /// Minimum margin for a naked short option, per contract ($50 Reg-T);
    /// the margin functions are per share and divide it by the multiplier
    pub min_option_margin: PerContract,
}

impl Default for MarginCalculator {
    fn default() -> Self {
        Self {
            stock_margin_long: dec!(0.50),  // 50% for Reg-T long
            stock_margin_short: dec!(1.50), // 150% for Reg-T short
            use_portfolio_margin: false,
            min_option_margin: PerContract::new(dec!(50)), // $50 minimum per contract
        }
    }
}

impl MarginCalculator {
    /// Create a calculator with full cash (no margin)
    pub fn cash() -> Self {
        Self {
            stock_margin_long: dec!(1.0),  // 100% for cash
            stock_margin_short: dec!(1.0), // Not allowed, but 100% if it were
            use_portfolio_margin: false,
            min_option_margin: PerContract::new(dec!(50)),
        }
    }

    /// Create a calculator with Reg-T margin
    pub fn reg_t() -> Self {
        Self::default()
    }

    /// Create a calculator with portfolio margin
    pub fn portfolio_margin() -> Self {
        Self {
            stock_margin_long: dec!(0.15),  // ~15% for PM
            stock_margin_short: dec!(0.30), // ~30% for PM
            use_portfolio_margin: true,
            min_option_margin: PerContract::new(dec!(25)),
        }
    }

    /// Calculate margin for a long option position
    ///
    /// CBOE Rules:
    /// - Options with DTE <= 9 months: 100% of premium
    /// - Options with DTE > 9 months: 75% of premium
    pub fn long_option_margin(&self, premium: PerShare, dte: u32) -> PerShare {
        if dte <= 270 {
            // 9 months (270 days) or less: full premium
            premium
        } else {
            // More than 9 months: 75% of premium
            PerShare::new(premium.value() * dec!(0.75))
        }
    }

    /// Calculate margin for a naked short option (equity)
    ///
    /// CBOE Formula:
    /// - 100% of option proceeds + 20% of underlying - OTM amount
    /// - Minimum: 10% of underlying + premium
    pub fn naked_short_equity_margin(
        &self,
        premium: PerShare,
        underlying_price: Decimal,
        strike: Decimal,
        is_call: bool,
    ) -> PerShare {
        let otm_amount = if is_call {
            (strike - underlying_price).max(Decimal::ZERO)
        } else {
            (underlying_price - strike).max(Decimal::ZERO)
        };

        // Standard calculation: 100% + 20% - OTM
        let standard =
            PerShare::new(premium.value() + (underlying_price * dec!(0.20)) - otm_amount);

        // Minimum floor: 10% + premium
        let minimum = PerShare::new((underlying_price * dec!(0.10)) + premium.value());

        // Use the greater of standard or minimum
        standard
            .max(minimum)
            .max(self.min_option_margin_per_share())
    }

    /// Calculate margin for a naked short option (broad-based index)
    ///
    /// CBOE Formula:
    /// - 100% of option proceeds + 15% of underlying - OTM amount
    /// - Minimum: 10% of underlying + premium
    pub fn naked_short_index_margin(
        &self,
        premium: PerShare,
        underlying_price: Decimal,
        strike: Decimal,
        is_call: bool,
    ) -> PerShare {
        let otm_amount = if is_call {
            (strike - underlying_price).max(Decimal::ZERO)
        } else {
            (underlying_price - strike).max(Decimal::ZERO)
        };

        // Standard calculation: 100% + 15% - OTM
        let standard =
            PerShare::new(premium.value() + (underlying_price * dec!(0.15)) - otm_amount);

        // Minimum floor: 10% + premium
        let minimum = PerShare::new((underlying_price * dec!(0.10)) + premium.value());

        standard
            .max(minimum)
            .max(self.min_option_margin_per_share())
    }

    /// `min_option_margin` is per contract and these functions are per
    /// share: comparing the $50 floor to per-share margin set a naked short
    /// at $5,000 a contract, inflating 177 of 197 short straddles (RS-4.6)
    fn min_option_margin_per_share(&self) -> PerShare {
        self.min_option_margin.to_per_share()
    }

    /// Calculate margin for a debit spread
    ///
    /// Requirement: Pay the net debit in full
    pub fn debit_spread_margin(&self, net_debit: PerContract) -> PerContract {
        net_debit.abs()
    }

    /// Calculate margin for a credit spread
    ///
    /// Requirement: Max loss - credit received
    pub fn credit_spread_margin(
        &self,
        credit_received: PerContract,
        max_loss: PerContract,
    ) -> PerContract {
        (max_loss - credit_received).max(PerContract::ZERO)
    }

    /// Calculate margin for a straddle (long)
    ///
    /// Requirement: Sum of both leg premiums
    pub fn long_straddle_margin(&self, call_premium: PerShare, put_premium: PerShare) -> PerShare {
        call_premium + put_premium
    }

    /// Calculate margin for a straddle (short)
    ///
    /// Requirement: Greater of call or put naked margin + the other leg's premium
    pub fn short_straddle_margin(
        &self,
        call_premium: PerShare,
        put_premium: PerShare,
        underlying_price: Decimal,
        strike: Decimal,
    ) -> PerShare {
        self.short_strangle_margin(call_premium, put_premium, underlying_price, strike, strike)
    }

    /// Calculate margin for a short strangle (a straddle when the strikes are equal)
    ///
    /// Requirement: Greater of call or put naked margin + the other leg's premium
    pub fn short_strangle_margin(
        &self,
        call_premium: PerShare,
        put_premium: PerShare,
        underlying_price: Decimal,
        call_strike: Decimal,
        put_strike: Decimal,
    ) -> PerShare {
        let call_margin =
            self.naked_short_equity_margin(call_premium, underlying_price, call_strike, true);
        let put_margin =
            self.naked_short_equity_margin(put_premium, underlying_price, put_strike, false);

        // Greater of (call margin + put premium) or (put margin + call premium)
        (call_margin + put_premium).max(put_margin + call_premium)
    }

    /// Calculate margin for an iron butterfly (credit strategy)
    ///
    /// Requirement: Width of the wider wing - net credit
    /// Iron butterfly is a defined-risk strategy
    pub fn iron_butterfly_margin(
        &self,
        net_credit: PerContract,
        wing_width: PerContract,
    ) -> PerContract {
        // Max loss = wing width - credit
        (wing_width - net_credit).max(PerContract::ZERO)
    }

    /// Calculate margin for an iron condor (credit strategy)
    ///
    /// Requirement: Width of the wider wing - net credit
    pub fn iron_condor_margin(
        &self,
        net_credit: PerContract,
        put_wing_width: PerContract,
        call_wing_width: PerContract,
    ) -> PerContract {
        // Max loss = max(put wing, call wing) - credit
        let max_wing = put_wing_width.max(call_wing_width);
        (max_wing - net_credit).max(PerContract::ZERO)
    }

    /// Calculate capital for a stock hedge position
    ///
    /// Uses Reg-T margin rates by default
    pub fn stock_hedge_capital(&self, shares: i32, price: Decimal) -> Decimal {
        let notional = Decimal::from(shares.abs()) * price;
        if shares > 0 {
            // Long stock: use long margin rate
            notional * self.stock_margin_long
        } else {
            // Short stock: use short margin rate
            notional * self.stock_margin_short
        }
    }

    /// Calculate capital requirement for a complete hedged position
    ///
    /// Combines option and stock hedge requirements
    pub fn hedged_position_capital(
        &self,
        option_margin: Decimal,
        hedge_shares: i32,
        stock_price: Decimal,
    ) -> CapitalRequirement {
        let hedge_capital = self.stock_hedge_capital(hedge_shares, stock_price);
        CapitalRequirement::for_debit(option_margin).with_hedge(hedge_capital)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_long_option_margin() {
        let calc = MarginCalculator::default();

        // Short-term option (< 9 months): 100% premium
        assert_eq!(
            calc.long_option_margin(PerShare::new(dec!(150)), 30),
            PerShare::new(dec!(150))
        );
        assert_eq!(
            calc.long_option_margin(PerShare::new(dec!(150)), 270),
            PerShare::new(dec!(150))
        );

        // Long-term option (> 9 months): 75% premium
        assert_eq!(
            calc.long_option_margin(PerShare::new(dec!(200)), 365),
            PerShare::new(dec!(150))
        );
    }

    #[test]
    fn test_naked_short_margin() {
        let calc = MarginCalculator::default();

        // ATM call: $5 premium, $100 stock, $100 strike
        // Standard = $5 + (0.20 * $100) - $0 = $25
        // Minimum = (0.10 * $100) + $5 = $15
        // Result = max($25, $15) = $25
        let margin =
            calc.naked_short_equity_margin(PerShare::new(dec!(5)), dec!(100), dec!(100), true);
        assert_eq!(margin, PerShare::new(dec!(25)));

        // OTM call: $2 premium, $100 stock, $110 strike (10 OTM)
        // Standard = $2 + $20 - $10 = $12
        // Minimum = $10 + $2 = $12
        let margin =
            calc.naked_short_equity_margin(PerShare::new(dec!(2)), dec!(100), dec!(110), true);
        assert_eq!(margin, PerShare::new(dec!(12)));

        // Far OTM, cheap: $0.05 premium, $10 stock, $20 strike. Standard is
        // negative, minimum $1.05; the $50-a-contract floor is $0.50 a share
        let margin =
            calc.naked_short_equity_margin(PerShare::new(dec!(0.05)), dec!(10), dec!(20), true);
        assert_eq!(margin, PerShare::new(dec!(1.05)));
        let margin =
            calc.naked_short_equity_margin(PerShare::new(dec!(0.05)), dec!(2), dec!(20), true);
        assert_eq!(margin, PerShare::new(dec!(0.50)));
    }

    /// ENTG short straddle: spot 99.46, strike 100, call 4.78, put 4.37.
    /// max(24.132 + 4.37, 24.262 + 4.78) = 29.042 a share, not 50 + 4.78
    #[test]
    fn short_straddle_margin_is_not_floored_per_share() {
        let calc = MarginCalculator::default();
        let margin = calc.short_straddle_margin(
            PerShare::new(dec!(4.78)),
            PerShare::new(dec!(4.37)),
            dec!(99.46),
            dec!(100),
        );
        assert_eq!(margin, PerShare::new(dec!(29.042)));
    }

    /// Spot 100: call 110 @ 2 (margin 12), put 90 @ 3 (margin 13),
    /// max(12 + 3, 13 + 2) = 15
    #[test]
    fn short_strangle_margin_uses_each_leg_strike() {
        let calc = MarginCalculator::default();
        assert_eq!(
            calc.short_strangle_margin(
                PerShare::new(dec!(2)),
                PerShare::new(dec!(3)),
                dec!(100),
                dec!(110),
                dec!(90)
            ),
            PerShare::new(dec!(15))
        );
        assert_eq!(
            calc.short_strangle_margin(
                PerShare::new(dec!(4.78)),
                PerShare::new(dec!(4.37)),
                dec!(99.46),
                dec!(100),
                dec!(100)
            ),
            calc.short_straddle_margin(
                PerShare::new(dec!(4.78)),
                PerShare::new(dec!(4.37)),
                dec!(99.46),
                dec!(100)
            )
        );
    }

    #[test]
    fn test_spread_margin() {
        let calc = MarginCalculator::default();

        // Debit spread: pay $1.50
        assert_eq!(
            calc.debit_spread_margin(PerContract::new(dec!(1.50))),
            PerContract::new(dec!(1.50))
        );

        // Credit spread: receive $1.50, max loss $5.00
        // Margin = $5.00 - $1.50 = $3.50
        assert_eq!(
            calc.credit_spread_margin(PerContract::new(dec!(1.50)), PerContract::new(dec!(5.00))),
            PerContract::new(dec!(3.50))
        );
    }

    #[test]
    fn test_iron_butterfly_margin() {
        let calc = MarginCalculator::default();

        // Iron butterfly: $2.00 credit, $5.00 wing width
        // Margin = $5.00 - $2.00 = $3.00
        assert_eq!(
            calc.iron_butterfly_margin(PerContract::new(dec!(2.00)), PerContract::new(dec!(5.00))),
            PerContract::new(dec!(3.00))
        );
    }

    #[test]
    fn test_iron_condor_margin() {
        let calc = MarginCalculator::default();

        // Symmetric wings ($5 / $5), $2.00 credit => $3.00
        assert_eq!(
            calc.iron_condor_margin(
                PerContract::new(dec!(2.00)),
                PerContract::new(dec!(5.00)),
                PerContract::new(dec!(5.00))
            ),
            PerContract::new(dec!(3.00))
        );
        // Asymmetric wings ($5 put / $10 call), $3.00 credit => $7.00
        assert_eq!(
            calc.iron_condor_margin(
                PerContract::new(dec!(3.00)),
                PerContract::new(dec!(5.00)),
                PerContract::new(dec!(10.00))
            ),
            PerContract::new(dec!(7.00))
        );
        // Credit exceeding wider wing clamps to 0
        assert_eq!(
            calc.iron_condor_margin(
                PerContract::new(dec!(12.00)),
                PerContract::new(dec!(5.00)),
                PerContract::new(dec!(10.00))
            ),
            PerContract::new(dec!(0))
        );
    }

    #[test]
    fn test_stock_hedge_capital() {
        let calc = MarginCalculator::default();

        // Long 100 shares at $50 = $5000 notional
        // Reg-T margin = 50% = $2500
        assert_eq!(calc.stock_hedge_capital(100, dec!(50)), dec!(2500));

        // Short 100 shares at $50 = $5000 notional
        // Reg-T margin = 150% = $7500
        assert_eq!(calc.stock_hedge_capital(-100, dec!(50)), dec!(7500));
    }

    #[test]
    fn test_hedged_position() {
        let calc = MarginCalculator::default();

        // Option: $150 debit
        // Hedge: long 50 shares at $100 = $5000 * 50% = $2500
        let cap = calc.hedged_position_capital(dec!(150), 50, dec!(100));

        assert_eq!(cap.initial_requirement, dec!(2650));
        assert_eq!(cap.breakdown.option_premium, dec!(150));
        assert_eq!(cap.breakdown.hedge_capital, dec!(2500));
    }
}
