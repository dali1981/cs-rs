//! Validated strike and per-share / per-contract money units.

use super::ValidationError;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Strike price (validated positive)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "Decimal")]
pub struct Strike(Decimal);

impl Strike {
    pub fn new(value: Decimal) -> Result<Self, ValidationError> {
        if value <= Decimal::ZERO {
            return Err(ValidationError::InvalidStrike(value));
        }
        Ok(Self(value))
    }

    pub fn value(&self) -> Decimal {
        self.0
    }

    /// The strike as a positive finite `f64` for model math
    pub fn to_f64(&self) -> Option<f64> {
        f64::try_from(self.0)
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
    }
}

impl TryFrom<Decimal> for Strike {
    type Error = ValidationError;

    fn try_from(value: Decimal) -> Result<Self, Self::Error> {
        Strike::new(value)
    }
}

impl TryFrom<f64> for Strike {
    type Error = ValidationError;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        let decimal =
            Decimal::try_from(value).map_err(|_| ValidationError::InvalidStrike(Decimal::ZERO))?;
        Strike::new(decimal)
    }
}

/// Checked `Decimal` to `f64`: `None` rather than a substituted value.
pub fn decimal_to_f64(value: Decimal) -> Option<f64> {
    rust_decimal::prelude::ToPrimitive::to_f64(&value).filter(|v| v.is_finite())
}

/// A money amount in one unit. Same-unit arithmetic only, so per-share and
/// per-contract values cannot be mixed. Serializes like the raw `Decimal`.
macro_rules! money_unit {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        #[serde(transparent)]
        pub struct $name(Decimal);

        impl $name {
            pub const ZERO: Self = Self(Decimal::ZERO);

            pub const fn new(value: Decimal) -> Self {
                Self(value)
            }

            pub fn value(self) -> Decimal {
                self.0
            }

            pub fn abs(self) -> Self {
                Self(self.0.abs())
            }

            pub fn checked_to_f64(self) -> Option<f64> {
                decimal_to_f64(self.0)
            }
        }

        impl std::ops::Add for $name {
            type Output = Self;
            fn add(self, rhs: Self) -> Self {
                Self(self.0 + rhs.0)
            }
        }

        impl std::ops::Sub for $name {
            type Output = Self;
            fn sub(self, rhs: Self) -> Self {
                Self(self.0 - rhs.0)
            }
        }

        impl std::ops::Neg for $name {
            type Output = Self;
            fn neg(self) -> Self {
                Self(-self.0)
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Display::fmt(&self.0, f)
            }
        }
    };
}

money_unit!(
    /// Money per underlying share (an option quote).
    PerShare
);
money_unit!(
    /// Money per option contract (`CONTRACT_MULTIPLIER` shares).
    PerContract
);

impl PerShare {
    pub fn to_per_contract(self) -> PerContract {
        PerContract::new(self.0 * Decimal::from(crate::CONTRACT_MULTIPLIER))
    }
}

impl PerContract {
    pub fn to_per_share(self) -> PerShare {
        PerShare::new(self.0 / Decimal::from(crate::CONTRACT_MULTIPLIER))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strike_valid() {
        let strike = Strike::new(Decimal::new(100, 0));
        assert!(strike.is_ok());
        assert_eq!(strike.unwrap().value(), Decimal::new(100, 0));
    }

    #[test]
    fn test_strike_invalid_zero() {
        let strike = Strike::new(Decimal::ZERO);
        assert!(strike.is_err());
    }

    #[test]
    fn test_strike_invalid_negative() {
        let strike = Strike::new(Decimal::new(-100, 0));
        assert!(strike.is_err());
    }

    #[test]
    fn test_strike_to_f64() {
        let strike = Strike::new(Decimal::new(1055, 1)).unwrap(); // 105.5
        assert_eq!(strike.to_f64(), Some(105.5));
    }

    #[test]
    fn test_strike_ordering() {
        let s1 = Strike::new(Decimal::new(100, 0)).unwrap();
        let s2 = Strike::new(Decimal::new(105, 0)).unwrap();
        assert!(s1 < s2);
    }

    #[test]
    fn strike_deserialize_rejects_zero_and_negative() {
        for bad in ["0", "-10.5"] {
            let err = serde_json::from_str::<Strike>(bad).unwrap_err().to_string();
            assert!(err.contains("Strike") && err.contains(bad), "{err}");
        }
        let strike: Strike = serde_json::from_str("\"100.5\"").unwrap();
        assert_eq!(serde_json::to_string(&strike).unwrap(), "\"100.5\"");
    }

    #[test]
    fn per_share_and_per_contract_convert_and_serialize_like_decimal() {
        use rust_decimal_macros::dec;
        let share = PerShare::new(dec!(-1.25));
        assert_eq!(share.to_per_contract(), PerContract::new(dec!(-125)));
        assert_eq!(share.to_per_contract().to_per_share(), share);
        assert_eq!(share.abs().value(), dec!(1.25));
        assert_eq!((share - share, -share), (PerShare::ZERO, share.abs()));
        assert_eq!(format!("{:.1}", PerContract::new(dec!(2))), "2.0");
        assert_eq!(
            serde_json::to_string(&share).unwrap(),
            serde_json::to_string(&dec!(-1.25)).unwrap()
        );
        assert_eq!(
            serde_json::from_str::<PerShare>("\"-1.25\"").unwrap(),
            share
        );
        assert_eq!(share.checked_to_f64(), Some(-1.25));
    }
}
