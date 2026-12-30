//! Single-expiry typed spreads.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::entities::OptionLeg;
use crate::trade::{CompositeTrade, LegPosition};
use crate::value_objects::{CallPut, Strike, ValidationError};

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

    pub fn option_type(&self) -> CallPut {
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

    pub fn option_type(&self) -> CallPut {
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
        crate::payoff::wider_wing_width(
            self.lower_wing.strike,
            self.center_leg.strike,
            self.upper_wing.strike,
        )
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::structured_trade::validation_tests::{leg, ymd};
    use rust_decimal_macros::dec;

    #[test]
    fn standard_butterfly_emits_four_signed_legs_and_validates_order() {
        let exp = ymd(2025, 2, 21);
        let long_bfly = StandardButterfly::new(
            leg(dec!(95), exp, CallPut::Call),
            leg(dec!(100), exp, CallPut::Call),
            leg(dec!(110), exp, CallPut::Call),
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
            leg(dec!(95), exp, CallPut::Put),
            leg(dec!(100), exp, CallPut::Put),
            leg(dec!(105), exp, CallPut::Put),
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
            leg(dec!(100), exp, CallPut::Call),
            leg(dec!(100), exp, CallPut::Call),
            leg(dec!(105), exp, CallPut::Call),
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
            leg(dec!(100), exp, CallPut::Call),
            leg(dec!(100), exp, CallPut::Call),
        )
        .is_err());
        assert!(VerticalSpread::new(
            leg(dec!(100), exp, CallPut::Call),
            leg(dec!(105), exp, CallPut::Put),
        )
        .is_err());
    }

    #[test]
    fn butterfly_validation_errors_report_differing_leg() {
        let front = ymd(2025, 2, 21);
        let back = ymd(2025, 3, 21);

        // StandardButterfly reports actual differing leg for symbol/expiry/option_type.
        assert!(matches!(
            StandardButterfly::new(
                leg(dec!(95), front, CallPut::Call),
                leg(dec!(100), front, CallPut::Call),
                OptionLeg::new("OTHER".to_string(), Strike::new(dec!(105)).unwrap(), front, CallPut::Call),
                true,
            ),
            Err(ValidationError::SymbolMismatch(a, b)) if a == "TEST" && b == "OTHER"
        ));
        assert!(matches!(
            StandardButterfly::new(
                leg(dec!(95), front, CallPut::Call),
                leg(dec!(100), back, CallPut::Call),
                leg(dec!(105), front, CallPut::Call),
                true,
            ),
            Err(ValidationError::ExpirationMismatch { short, long }) if short == front && long == back
        ));
        assert!(matches!(
            StandardButterfly::new(
                leg(dec!(95), front, CallPut::Put),
                leg(dec!(100), front, CallPut::Call),
                leg(dec!(105), front, CallPut::Call),
                true,
            ),
            Err(ValidationError::OptionTypeMismatch { short, long }) if short == "Put" && long == "Call"
        ));
    }
}
