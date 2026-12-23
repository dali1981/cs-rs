//! Unified structured option trade entities and exact terminal payoff bounds.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use finq_core::OptionType;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::entities::OptionLeg;
use crate::trade::{CompositeTrade, LegPosition};
use crate::trading_costs::TradeType;
use crate::value_objects::{Strike, StructureKind, TradeDirection, ValidationError};

/// Single-expiry vertical spread (one long leg + one short leg, same option type, distinct strikes).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerticalSpread {
    pub long_leg: OptionLeg,
    pub short_leg: OptionLeg,
}

impl VerticalSpread {
    pub fn new(long_leg: OptionLeg, short_leg: OptionLeg) -> Result<Self, ValidationError> {
        if long_leg.symbol != short_leg.symbol {
            return Err(ValidationError::SymbolMismatch(
                long_leg.symbol,
                short_leg.symbol,
            ));
        }
        if long_leg.expiration != short_leg.expiration {
            return Err(ValidationError::ExpirationMismatch {
                short: short_leg.expiration,
                long: long_leg.expiration,
            });
        }
        if long_leg.option_type != short_leg.option_type {
            return Err(ValidationError::OptionTypeMismatch {
                short: format!("{:?}", short_leg.option_type),
                long: format!("{:?}", long_leg.option_type),
            });
        }
        if long_leg.strike == short_leg.strike {
            return Err(ValidationError::InvalidStrikeOrder(format!(
                "Vertical spread legs must have distinct strikes, got {}",
                long_leg.strike.value()
            )));
        }
        Ok(Self {
            long_leg,
            short_leg,
        })
    }

    pub fn symbol(&self) -> &str {
        &self.long_leg.symbol
    }

    pub fn option_type(&self) -> OptionType {
        self.long_leg.option_type
    }

    pub fn expiration(&self) -> NaiveDate {
        self.long_leg.expiration
    }

    pub fn width(&self) -> Decimal {
        (self.long_leg.strike.value() - self.short_leg.strike.value()).abs()
    }

    pub fn dte(&self, from: NaiveDate) -> i32 {
        (self.expiration() - from).num_days() as i32
    }
}

impl CompositeTrade for VerticalSpread {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        vec![
            (&self.long_leg, LegPosition::Long),
            (&self.short_leg, LegPosition::Short),
        ]
    }
}

/// Standard single-type 1-2-1 butterfly (`+1 lower, -2 center, +1 upper` when long).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StandardButterfly {
    pub lower_wing: OptionLeg,
    pub center_leg: OptionLeg,
    pub upper_wing: OptionLeg,
    pub is_long: bool,
}

impl StandardButterfly {
    pub fn new(
        lower_wing: OptionLeg,
        center_leg: OptionLeg,
        upper_wing: OptionLeg,
        is_long: bool,
    ) -> Result<Self, ValidationError> {
        if lower_wing.symbol != center_leg.symbol {
            return Err(ValidationError::SymbolMismatch(
                lower_wing.symbol,
                center_leg.symbol,
            ));
        }
        if upper_wing.symbol != center_leg.symbol {
            return Err(ValidationError::SymbolMismatch(
                center_leg.symbol,
                upper_wing.symbol,
            ));
        }
        if lower_wing.expiration != center_leg.expiration {
            return Err(ValidationError::ExpirationMismatch {
                short: lower_wing.expiration,
                long: center_leg.expiration,
            });
        }
        if upper_wing.expiration != center_leg.expiration {
            return Err(ValidationError::ExpirationMismatch {
                short: center_leg.expiration,
                long: upper_wing.expiration,
            });
        }
        if lower_wing.option_type != center_leg.option_type {
            return Err(ValidationError::OptionTypeMismatch {
                short: format!("{:?}", lower_wing.option_type),
                long: format!("{:?}", center_leg.option_type),
            });
        }
        if upper_wing.option_type != center_leg.option_type {
            return Err(ValidationError::OptionTypeMismatch {
                short: format!("{:?}", center_leg.option_type),
                long: format!("{:?}", upper_wing.option_type),
            });
        }
        if !(lower_wing.strike < center_leg.strike && center_leg.strike < upper_wing.strike) {
            return Err(ValidationError::InvalidStrikeOrder(format!(
                "Butterfly requires strict ordering lower < center < upper, got {} / {} / {}",
                lower_wing.strike.value(),
                center_leg.strike.value(),
                upper_wing.strike.value()
            )));
        }
        Ok(Self {
            lower_wing,
            center_leg,
            upper_wing,
            is_long,
        })
    }

    pub fn symbol(&self) -> &str {
        &self.center_leg.symbol
    }

    pub fn option_type(&self) -> OptionType {
        self.center_leg.option_type
    }

    pub fn expiration(&self) -> NaiveDate {
        self.center_leg.expiration
    }

    pub fn lower_strike(&self) -> Strike {
        self.lower_wing.strike
    }

    pub fn center_strike(&self) -> Strike {
        self.center_leg.strike
    }

    pub fn upper_strike(&self) -> Strike {
        self.upper_wing.strike
    }

    /// Wider wing distance in dollars.
    pub fn wing_width(&self) -> Decimal {
        let upper_dist = self.upper_wing.strike.value() - self.center_leg.strike.value();
        let lower_dist = self.center_leg.strike.value() - self.lower_wing.strike.value();
        upper_dist.max(lower_dist)
    }

    pub fn is_asymmetric(&self) -> bool {
        let upper_dist = self.upper_wing.strike.value() - self.center_leg.strike.value();
        let lower_dist = self.center_leg.strike.value() - self.lower_wing.strike.value();
        upper_dist != lower_dist
    }

    pub fn dte(&self, from: NaiveDate) -> i32 {
        (self.expiration() - from).num_days() as i32
    }
}

impl CompositeTrade for StandardButterfly {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        let (wing_pos, center_pos) = if self.is_long {
            (LegPosition::Long, LegPosition::Short)
        } else {
            (LegPosition::Short, LegPosition::Long)
        };
        vec![
            (&self.lower_wing, wing_pos),
            (&self.center_leg, center_pos),
            (&self.center_leg, center_pos),
            (&self.upper_wing, wing_pos),
        ]
    }
}

/// Structure-agnostic signed-multiset trade carrying vehicle metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructuredTrade {
    pub vehicle_id: String,
    pub structure_kind: StructureKind,
    pub direction: TradeDirection,
    pub option_type: OptionType,
    pub legs: Vec<(OptionLeg, LegPosition)>,
    pub wing_width_abs: Option<Decimal>,
    pub is_asymmetric_wings: bool,
}

impl StructuredTrade {
    pub fn new(
        vehicle_id: impl Into<String>,
        structure_kind: StructureKind,
        direction: TradeDirection,
        option_type: OptionType,
        legs: Vec<(OptionLeg, LegPosition)>,
        wing_width_abs: Option<Decimal>,
        is_asymmetric_wings: bool,
    ) -> Result<Self, ValidationError> {
        let Some((first, _)) = legs.first() else {
            return Err(ValidationError::InvalidOptionType(
                "StructuredTrade requires at least one leg".to_string(),
            ));
        };
        for (leg, _) in &legs[1..] {
            if leg.symbol != first.symbol {
                return Err(ValidationError::SymbolMismatch(
                    first.symbol.clone(),
                    leg.symbol.clone(),
                ));
            }
        }
        Ok(Self {
            vehicle_id: vehicle_id.into(),
            structure_kind,
            direction,
            option_type,
            legs,
            wing_width_abs,
            is_asymmetric_wings,
        })
    }

    pub fn front_expiry(&self) -> Option<NaiveDate> {
        self.legs.iter().map(|(leg, _)| leg.expiration).min()
    }

    pub fn back_expiry(&self) -> Option<NaiveDate> {
        let front = self.front_expiry()?;
        self.legs
            .iter()
            .map(|(leg, _)| leg.expiration)
            .max()
            .filter(|&max_exp| max_exp > front)
    }

    pub fn is_multi_expiry(&self) -> bool {
        self.back_expiry().is_some()
    }

    fn distinct_strikes_sorted(&self) -> Vec<Strike> {
        let mut set = BTreeSet::new();
        for (leg, _) in &self.legs {
            set.insert(leg.strike);
        }
        set.into_iter().collect()
    }

    pub fn center_strike(&self) -> Option<Strike> {
        let strikes = self.distinct_strikes_sorted();
        match self.structure_kind {
            StructureKind::Butterfly | StructureKind::IronButterfly => {
                (strikes.len() == 3).then_some(strikes[1])
            }
            StructureKind::Straddle | StructureKind::Calendar | StructureKind::CalendarStraddle => {
                let front = self.front_expiry()?;
                self.legs
                    .iter()
                    .find(|(leg, _)| leg.expiration == front)
                    .map(|(leg, _)| leg.strike)
            }
            StructureKind::Strangle | StructureKind::Vertical => None,
        }
    }

    pub fn lower_strike(&self) -> Option<Strike> {
        let strikes = self.distinct_strikes_sorted();
        (strikes.len() >= 2).then_some(strikes[0])
    }

    pub fn upper_strike(&self) -> Option<Strike> {
        let strikes = self.distinct_strikes_sorted();
        (strikes.len() >= 2).then_some(strikes[strikes.len() - 1])
    }

    pub fn trade_type(&self) -> TradeType {
        match self.structure_kind {
            StructureKind::Straddle => TradeType::Straddle,
            StructureKind::Strangle => TradeType::Strangle,
            StructureKind::Butterfly => TradeType::Butterfly,
            StructureKind::IronButterfly => TradeType::IronButterfly,
            StructureKind::Vertical => TradeType::VerticalSpread,
            StructureKind::Calendar => TradeType::CalendarSpread,
            StructureKind::CalendarStraddle => TradeType::CalendarStraddle,
        }
    }

    fn terminal_pnl_breakpoints(
        &self,
        entry_net_cost_per_share: Decimal,
    ) -> Option<(Decimal, Vec<Decimal>)> {
        if self.legs.is_empty() || self.is_multi_expiry() {
            return None;
        }

        let slope_inf: Decimal = self
            .legs
            .iter()
            .filter(|(leg, _)| leg.option_type == OptionType::Call)
            .map(|(_, pos)| pos.sign_decimal())
            .sum();

        let mut breakpoints = BTreeSet::new();
        breakpoints.insert(Decimal::ZERO);
        for (leg, _) in &self.legs {
            breakpoints.insert(leg.strike.value());
        }

        let pnls = breakpoints
            .into_iter()
            .map(|s| {
                let terminal_value: Decimal = self
                    .legs
                    .iter()
                    .map(|(leg, pos)| {
                        let k = leg.strike.value();
                        let intrinsic = match leg.option_type {
                            OptionType::Call => (s - k).max(Decimal::ZERO),
                            OptionType::Put => (k - s).max(Decimal::ZERO),
                        };
                        pos.sign_decimal() * intrinsic
                    })
                    .sum();
                terminal_value - entry_net_cost_per_share
            })
            .collect();

        Some((slope_inf, pnls))
    }

    /// Exact minimum terminal P&L per share over `S in [0, +infinity)` for single-expiry trades.
    ///
    /// Uses `entry_net_cost_per_share > 0` for debit paid and `< 0` for credit received.
    /// Returns `None` for multi-expiry structures or positions with unbounded right-tail loss
    /// (negative asymptotic call slope as `S -> +infinity`).
    pub fn unclamped_min_terminal_pnl_per_share(
        &self,
        entry_net_cost_per_share: Decimal,
    ) -> Option<Decimal> {
        let (slope_inf, pnls) = self.terminal_pnl_breakpoints(entry_net_cost_per_share)?;
        if slope_inf < Decimal::ZERO {
            return None;
        }
        pnls.into_iter().min()
    }

    /// Exact maximum terminal P&L per share over `S in [0, +infinity)` for single-expiry trades.
    ///
    /// Uses `entry_net_cost_per_share > 0` for debit paid and `< 0` for credit received.
    /// Returns `None` for multi-expiry structures or positions with unbounded right-tail gain
    /// (positive asymptotic call slope as `S -> +infinity`).
    pub fn unclamped_max_terminal_pnl_per_share(
        &self,
        entry_net_cost_per_share: Decimal,
    ) -> Option<Decimal> {
        let (slope_inf, pnls) = self.terminal_pnl_breakpoints(entry_net_cost_per_share)?;
        if slope_inf > Decimal::ZERO {
            return None;
        }
        pnls.into_iter().max()
    }

    /// Exact theoretical maximum loss per share (`>= 0`) for bounded single-expiry trades.
    ///
    /// Returns `None` for multi-expiry trades or unbounded right-tail loss.
    pub fn theoretical_max_loss_per_share(
        &self,
        entry_net_cost_per_share: Decimal,
    ) -> Option<Decimal> {
        self.unclamped_min_terminal_pnl_per_share(entry_net_cost_per_share)
            .map(|min_pnl| (-min_pnl).max(Decimal::ZERO))
    }
}

impl CompositeTrade for StructuredTrade {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        self.legs.iter().map(|(leg, pos)| (leg, *pos)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn leg(strike: Decimal, exp: NaiveDate, opt: OptionType) -> OptionLeg {
        OptionLeg::new("TEST".to_string(), Strike::new(strike).unwrap(), exp, opt)
    }

    fn structured(
        id: &str,
        kind: StructureKind,
        dir: TradeDirection,
        opt: OptionType,
        legs: Vec<(OptionLeg, LegPosition)>,
    ) -> StructuredTrade {
        StructuredTrade::new(id, kind, dir, opt, legs, None, false).unwrap()
    }

    #[test]
    fn standard_butterfly_emits_four_signed_legs_and_validates_order() {
        let exp = ymd(2025, 2, 21);
        let long_bfly = StandardButterfly::new(
            leg(dec!(95), exp, OptionType::Call),
            leg(dec!(100), exp, OptionType::Call),
            leg(dec!(110), exp, OptionType::Call),
            true,
        )
        .unwrap();
        let signs: Vec<Decimal> = long_bfly
            .legs()
            .iter()
            .map(|(_, pos)| pos.sign_decimal())
            .collect();
        assert_eq!(signs, vec![dec!(1), dec!(-1), dec!(-1), dec!(1)]);
        assert_eq!(long_bfly.wing_width(), dec!(10));
        assert!(long_bfly.is_asymmetric());

        let short_bfly = StandardButterfly::new(
            leg(dec!(95), exp, OptionType::Put),
            leg(dec!(100), exp, OptionType::Put),
            leg(dec!(105), exp, OptionType::Put),
            false,
        )
        .unwrap();
        let short_signs: Vec<Decimal> = short_bfly
            .legs()
            .iter()
            .map(|(_, pos)| pos.sign_decimal())
            .collect();
        assert_eq!(short_signs, vec![dec!(-1), dec!(1), dec!(1), dec!(-1)]);
        assert!(!short_bfly.is_asymmetric());

        // Non-strict strike order rejected
        let collapsed = StandardButterfly::new(
            leg(dec!(100), exp, OptionType::Call),
            leg(dec!(100), exp, OptionType::Call),
            leg(dec!(105), exp, OptionType::Call),
            true,
        );
        assert!(matches!(
            collapsed,
            Err(ValidationError::InvalidStrikeOrder(_))
        ));
    }

    #[test]
    fn vertical_spread_rejects_duplicate_strike_and_mixed_type() {
        let exp = ymd(2025, 2, 21);
        assert!(VerticalSpread::new(
            leg(dec!(100), exp, OptionType::Call),
            leg(dec!(100), exp, OptionType::Call),
        )
        .is_err());
        assert!(VerticalSpread::new(
            leg(dec!(100), exp, OptionType::Call),
            leg(dec!(105), exp, OptionType::Put),
        )
        .is_err());
    }

    #[test]
    fn piecewise_linear_max_loss_across_all_structures() {
        let front = ymd(2025, 2, 21);
        let back = ymd(2025, 3, 21);

        // Symmetric long call butterfly (90/100/110), debit $2
        let bfly_call_long = StandardButterfly::new(
            leg(dec!(90), front, OptionType::Call),
            leg(dec!(100), front, OptionType::Call),
            leg(dec!(110), front, OptionType::Call),
            true,
        )
        .unwrap();
        let trade = structured(
            "butterfly-call-long",
            StructureKind::Butterfly,
            TradeDirection::Long,
            OptionType::Call,
            bfly_call_long
                .legs()
                .into_iter()
                .map(|(l, p)| (l.clone(), p))
                .collect(),
        );
        assert_eq!(trade.theoretical_max_loss_per_share(dec!(2)), Some(dec!(2)));
        assert_eq!(trade.center_strike(), Some(Strike::new(dec!(100)).unwrap()));
        assert_eq!(trade.lower_strike(), Some(Strike::new(dec!(90)).unwrap()));
        assert_eq!(trade.upper_strike(), Some(Strike::new(dec!(110)).unwrap()));
        assert_eq!(trade.trade_type(), TradeType::Butterfly);

        // Impossible credit (-$1) on long call butterfly: unclamped min PnL = +$1 > 0
        assert_eq!(
            trade.unclamped_min_terminal_pnl_per_share(dec!(-1)),
            Some(dec!(1))
        );
        assert_eq!(
            trade.theoretical_max_loss_per_share(dec!(-1)),
            Some(dec!(0))
        );

        // Asymmetric short put butterfly (90/100/115), credit $4 => entry_net_cost = -4
        // At S=100: 115P=15, 100P=0, 90P=0 => terminal value = -15.
        // At S=0: -90 + 200 - 115 = -5; at S=115: 0. Min PnL = -15 - (-4) = -11.
        let bfly_put_short = StandardButterfly::new(
            leg(dec!(90), front, OptionType::Put),
            leg(dec!(100), front, OptionType::Put),
            leg(dec!(115), front, OptionType::Put),
            false,
        )
        .unwrap();
        let trade = structured(
            "butterfly-put-short",
            StructureKind::Butterfly,
            TradeDirection::Short,
            OptionType::Put,
            bfly_put_short
                .legs()
                .into_iter()
                .map(|(l, p)| (l.clone(), p))
                .collect(),
        );
        assert_eq!(
            trade.theoretical_max_loss_per_share(dec!(-4)),
            Some(dec!(11))
        );

        // Asymmetric short iron butterfly (90/100/115), credit $6 => max loss = 15 - 6 = $9
        let ib_short = structured(
            "iron-butterfly-short",
            StructureKind::IronButterfly,
            TradeDirection::Short,
            OptionType::Call,
            vec![
                (leg(dec!(100), front, OptionType::Call), LegPosition::Short),
                (leg(dec!(100), front, OptionType::Put), LegPosition::Short),
                (leg(dec!(115), front, OptionType::Call), LegPosition::Long),
                (leg(dec!(90), front, OptionType::Put), LegPosition::Long),
            ],
        );
        assert_eq!(
            ib_short.theoretical_max_loss_per_share(dec!(-6)),
            Some(dec!(9))
        );

        // Asymmetric long iron butterfly (90/100/115), debit $6 => max loss = $6
        let ib_long = structured(
            "iron-butterfly-long",
            StructureKind::IronButterfly,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec!(100), front, OptionType::Call), LegPosition::Long),
                (leg(dec!(100), front, OptionType::Put), LegPosition::Long),
                (leg(dec!(115), front, OptionType::Call), LegPosition::Short),
                (leg(dec!(90), front, OptionType::Put), LegPosition::Short),
            ],
        );
        assert_eq!(
            ib_long.theoretical_max_loss_per_share(dec!(6)),
            Some(dec!(6))
        );

        // Bull call debit vertical (100/110), debit $4 => max loss = $4
        let bull_call = structured(
            "vertical-call-long",
            StructureKind::Vertical,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec!(100), front, OptionType::Call), LegPosition::Long),
                (leg(dec!(110), front, OptionType::Call), LegPosition::Short),
            ],
        );
        assert_eq!(
            bull_call.theoretical_max_loss_per_share(dec!(4)),
            Some(dec!(4))
        );
        assert_eq!(bull_call.trade_type(), TradeType::VerticalSpread);

        // Bear call credit vertical (100/110), credit $4 => max loss = $6
        let bear_call = structured(
            "vertical-call-short",
            StructureKind::Vertical,
            TradeDirection::Short,
            OptionType::Call,
            vec![
                (leg(dec!(100), front, OptionType::Call), LegPosition::Short),
                (leg(dec!(110), front, OptionType::Call), LegPosition::Long),
            ],
        );
        assert_eq!(
            bear_call.theoretical_max_loss_per_share(dec!(-4)),
            Some(dec!(6))
        );

        // Bear put debit vertical (100/90), debit $3.50 => max loss = $3.50
        let bear_put = structured(
            "vertical-put-long",
            StructureKind::Vertical,
            TradeDirection::Long,
            OptionType::Put,
            vec![
                (leg(dec!(100), front, OptionType::Put), LegPosition::Long),
                (leg(dec!(90), front, OptionType::Put), LegPosition::Short),
            ],
        );
        assert_eq!(
            bear_put.theoretical_max_loss_per_share(dec!(3.5)),
            Some(dec!(3.5))
        );

        // Bull put credit vertical (100/90), credit $3.50 => max loss = $6.50
        let bull_put = structured(
            "vertical-put-short",
            StructureKind::Vertical,
            TradeDirection::Short,
            OptionType::Put,
            vec![
                (leg(dec!(100), front, OptionType::Put), LegPosition::Short),
                (leg(dec!(90), front, OptionType::Put), LegPosition::Long),
            ],
        );
        assert_eq!(
            bull_put.theoretical_max_loss_per_share(dec!(-3.5)),
            Some(dec!(6.5))
        );

        // Long straddle debit $8 => max loss = $8; short straddle => unbounded (None)
        let long_straddle = structured(
            "straddle-long",
            StructureKind::Straddle,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec!(100), front, OptionType::Call), LegPosition::Long),
                (leg(dec!(100), front, OptionType::Put), LegPosition::Long),
            ],
        );
        assert_eq!(
            long_straddle.theoretical_max_loss_per_share(dec!(8)),
            Some(dec!(8))
        );
        assert_eq!(long_straddle.lower_strike(), None);
        assert_eq!(long_straddle.upper_strike(), None);

        let short_straddle = structured(
            "straddle-short",
            StructureKind::Straddle,
            TradeDirection::Short,
            OptionType::Call,
            vec![
                (leg(dec!(100), front, OptionType::Call), LegPosition::Short),
                (leg(dec!(100), front, OptionType::Put), LegPosition::Short),
            ],
        );
        assert_eq!(
            short_straddle.theoretical_max_loss_per_share(dec!(-8)),
            None
        );

        // Long / short strangles (90P/110C)
        let long_strangle = structured(
            "strangle-long",
            StructureKind::Strangle,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec!(110), front, OptionType::Call), LegPosition::Long),
                (leg(dec!(90), front, OptionType::Put), LegPosition::Long),
            ],
        );
        assert_eq!(
            long_strangle.theoretical_max_loss_per_share(dec!(5)),
            Some(dec!(5))
        );

        let short_strangle = structured(
            "strangle-short",
            StructureKind::Strangle,
            TradeDirection::Short,
            OptionType::Call,
            vec![
                (leg(dec!(110), front, OptionType::Call), LegPosition::Short),
                (leg(dec!(90), front, OptionType::Put), LegPosition::Short),
            ],
        );
        assert_eq!(
            short_strangle.theoretical_max_loss_per_share(dec!(-5)),
            None
        );

        // Asymmetric long call butterfly (90/100/115), debit $2
        // At S=115: (115-90) - 2*(115-100) + 0 = -5; min PnL = -5 - 2 = -7 => max loss = $7.
        let asym_call_long = StandardButterfly::new(
            leg(dec!(90), front, OptionType::Call),
            leg(dec!(100), front, OptionType::Call),
            leg(dec!(115), front, OptionType::Call),
            true,
        )
        .unwrap();
        let asym_call_trade = structured(
            "butterfly-call-long-asym",
            StructureKind::Butterfly,
            TradeDirection::Long,
            OptionType::Call,
            asym_call_long
                .legs()
                .into_iter()
                .map(|(l, p)| (l.clone(), p))
                .collect(),
        );
        assert_eq!(
            asym_call_trade.theoretical_max_loss_per_share(dec!(2)),
            Some(dec!(7))
        );

        // Asymmetric long put butterfly (85/100/110), debit $2
        // At S=0: 85 - 200 + 110 = -5; at S=85: -30 + 25 = -5; min PnL = -5 - 2 = -7 => max loss = $7.
        let asym_put_long = StandardButterfly::new(
            leg(dec!(85), front, OptionType::Put),
            leg(dec!(100), front, OptionType::Put),
            leg(dec!(110), front, OptionType::Put),
            true,
        )
        .unwrap();
        let asym_put_trade = structured(
            "butterfly-put-long-asym",
            StructureKind::Butterfly,
            TradeDirection::Long,
            OptionType::Put,
            asym_put_long
                .legs()
                .into_iter()
                .map(|(l, p)| (l.clone(), p))
                .collect(),
        );
        assert_eq!(
            asym_put_trade.theoretical_max_loss_per_share(dec!(2)),
            Some(dec!(7))
        );

        // Short iron butterfly with impossible credit > wider wing ($18 > $15) => unclamped +3, max loss 0.
        assert_eq!(
            ib_short.unclamped_min_terminal_pnl_per_share(dec!(-18)),
            Some(dec!(3))
        );
        assert_eq!(
            ib_short.theoretical_max_loss_per_share(dec!(-18)),
            Some(dec!(0))
        );

        // Overpaid long vertical (debit $12 > width $10) => max loss = $12, max PnL = -$2.
        assert_eq!(
            bull_call.theoretical_max_loss_per_share(dec!(12)),
            Some(dec!(12))
        );
        assert_eq!(
            bull_call.unclamped_max_terminal_pnl_per_share(dec!(12)),
            Some(dec!(-2))
        );
        assert_eq!(
            long_straddle.unclamped_max_terminal_pnl_per_share(dec!(8)),
            None
        );
        assert_eq!(
            short_straddle.unclamped_max_terminal_pnl_per_share(dec!(0)),
            Some(dec!(0))
        );
        assert_eq!(
            asym_call_trade.unclamped_min_terminal_pnl_per_share(dec!(0)),
            Some(dec!(-5))
        );
        assert_eq!(
            asym_call_trade.unclamped_max_terminal_pnl_per_share(dec!(12)),
            Some(dec!(-2))
        );

        // Multi-expiry calendar => None
        let calendar = structured(
            "calendar-call",
            StructureKind::Calendar,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec!(100), front, OptionType::Call), LegPosition::Short),
                (leg(dec!(100), back, OptionType::Call), LegPosition::Long),
            ],
        );
        assert!(calendar.is_multi_expiry());
        assert_eq!(calendar.front_expiry(), Some(front));
        assert_eq!(calendar.back_expiry(), Some(back));
        assert_eq!(calendar.theoretical_max_loss_per_share(dec!(2)), None);
        assert_eq!(calendar.unclamped_min_terminal_pnl_per_share(dec!(2)), None);
        assert_eq!(calendar.unclamped_max_terminal_pnl_per_share(dec!(2)), None);

        // Multi-expiry calendar straddle => None
        let cal_straddle = structured(
            "calendar-straddle",
            StructureKind::CalendarStraddle,
            TradeDirection::Long,
            OptionType::Call,
            vec![
                (leg(dec!(100), front, OptionType::Call), LegPosition::Short),
                (leg(dec!(100), front, OptionType::Put), LegPosition::Short),
                (leg(dec!(100), back, OptionType::Call), LegPosition::Long),
                (leg(dec!(100), back, OptionType::Put), LegPosition::Long),
            ],
        );
        assert!(cal_straddle.is_multi_expiry());
        assert_eq!(cal_straddle.theoretical_max_loss_per_share(dec!(3)), None);
        assert_eq!(
            cal_straddle.unclamped_min_terminal_pnl_per_share(dec!(3)),
            None
        );
    }

    #[test]
    fn structured_trade_and_butterfly_validation_errors_report_differing_leg() {
        let front = ymd(2025, 2, 21);
        let back = ymd(2025, 3, 21);

        // Empty legs rejected.
        assert!(StructuredTrade::new(
            "empty",
            StructureKind::Straddle,
            TradeDirection::Long,
            OptionType::Call,
            Vec::new(),
            None,
            false,
        )
        .is_err());

        // Symbol mismatch rejected.
        let other_sym = OptionLeg::new(
            "OTHER".to_string(),
            Strike::new(dec!(100)).unwrap(),
            front,
            OptionType::Put,
        );
        assert!(matches!(
            StructuredTrade::new(
                "mismatch",
                StructureKind::Straddle,
                TradeDirection::Long,
                OptionType::Call,
                vec![
                    (leg(dec!(100), front, OptionType::Call), LegPosition::Long),
                    (other_sym.clone(), LegPosition::Long),
                ],
                None,
                false,
            ),
            Err(ValidationError::SymbolMismatch(a, b)) if a == "TEST" && b == "OTHER"
        ));

        // StandardButterfly reports actual differing leg for symbol/expiry/option_type.
        assert!(matches!(
            StandardButterfly::new(
                leg(dec!(95), front, OptionType::Call),
                leg(dec!(100), front, OptionType::Call),
                OptionLeg::new("OTHER".to_string(), Strike::new(dec!(105)).unwrap(), front, OptionType::Call),
                true,
            ),
            Err(ValidationError::SymbolMismatch(a, b)) if a == "TEST" && b == "OTHER"
        ));
        assert!(matches!(
            StandardButterfly::new(
                leg(dec!(95), front, OptionType::Call),
                leg(dec!(100), back, OptionType::Call),
                leg(dec!(105), front, OptionType::Call),
                true,
            ),
            Err(ValidationError::ExpirationMismatch { short, long }) if short == front && long == back
        ));
        assert!(matches!(
            StandardButterfly::new(
                leg(dec!(95), front, OptionType::Put),
                leg(dec!(100), front, OptionType::Call),
                leg(dec!(105), front, OptionType::Call),
                true,
            ),
            Err(ValidationError::OptionTypeMismatch { short, long }) if short == "Put" && long == "Call"
        ));
    }
}
