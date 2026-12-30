//! Core option and trade primitives.

use chrono::NaiveDate;
use rust_decimal::Decimal;

use super::Strike;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum ValidationError {
    #[error("Strike must be positive, got {0}")]
    InvalidStrike(Decimal),
    #[error("Expiration mismatch: short {short} must be before long {long}")]
    ExpirationMismatch { short: NaiveDate, long: NaiveDate },
    #[error("Symbol mismatch: {0} != {1}")]
    SymbolMismatch(String, String),
    #[error("Option type mismatch: short leg is a {short}, long leg is a {long}")]
    OptionTypeMismatch { short: String, long: String },
    #[error("Strike mismatch: call strike != put strike")]
    StrikeMismatch { call: Strike, put: Strike },
    #[error("Invalid strike order: {0}")]
    InvalidStrikeOrder(String),
    #[error("Invalid option type: {0}")]
    InvalidOptionType(String),
    #[error("StructuredTrade requires at least one leg")]
    NoLegs,
    #[error("Invalid market time: {hour:02}:{minute:02}")]
    InvalidMarketTime { hour: u32, minute: u32 },
    #[error("{field} must be 0-{max} (got {value})")]
    InvalidTimingField {
        field: &'static str,
        value: u32,
        max: u32,
    },
}

/// Option type: Call or Put
///
/// Domain enum for option type with canonical string representation.
/// Use `as_str()` for DataFrame column values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CallPut {
    Call,
    Put,
}

impl CallPut {
    /// Canonical string representation for DataFrame columns
    pub fn as_str(&self) -> &'static str {
        match self {
            CallPut::Call => "call",
            CallPut::Put => "put",
        }
    }

    /// Check if this is a call option
    pub fn is_call(&self) -> bool {
        matches!(self, CallPut::Call)
    }

    /// Check if this is a put option
    pub fn is_put(&self) -> bool {
        matches!(self, CallPut::Put)
    }
}

impl std::fmt::Display for CallPut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Trade failure reasons
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureReason {
    NoSpotPrice,
    NoOptionsData,
    DegenerateSpread,
    InsufficientExpirations,
    IVRatioFilter,
    PricingError(String),
    /// A configured hedge could not run; the trade is not reported unhedged
    HedgeFailed(String),
}

/// Direction of a multi-leg trade (long or short)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TradeDirection {
    Long,
    #[default]
    Short,
}

/// Strict: an unknown direction is an error. `From<&str>` mapped any
/// string but "long" to `Short` (RS-2.14).
impl std::str::FromStr for TradeDirection {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "long" => Ok(TradeDirection::Long),
            "short" => Ok(TradeDirection::Short),
            other => Err(format!(
                "unknown trade direction '{other}': use long or short"
            )),
        }
    }
}

impl std::fmt::Display for TradeDirection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TradeDirection::Long => write!(f, "long"),
            TradeDirection::Short => write!(f, "short"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_failure_reason_equality() {
        assert_eq!(FailureReason::NoSpotPrice, FailureReason::NoSpotPrice);
        assert_ne!(FailureReason::NoSpotPrice, FailureReason::NoOptionsData);

        let err1 = FailureReason::PricingError("test".to_string());
        let err2 = FailureReason::PricingError("test".to_string());
        assert_eq!(err1, err2);
    }

    #[test]
    fn test_trade_direction_default() {
        assert_eq!(TradeDirection::default(), TradeDirection::Short);
    }

    #[test]
    fn test_trade_direction_from_str() {
        assert_eq!("long".parse::<TradeDirection>(), Ok(TradeDirection::Long));
        assert_eq!("Long".parse::<TradeDirection>(), Ok(TradeDirection::Long));
        assert_eq!("LONG".parse::<TradeDirection>(), Ok(TradeDirection::Long));
        assert_eq!("short".parse::<TradeDirection>(), Ok(TradeDirection::Short));
        assert_eq!("Short".parse::<TradeDirection>(), Ok(TradeDirection::Short));
        assert!("invalid".parse::<TradeDirection>().is_err());
    }

    #[test]
    fn test_trade_direction_display() {
        assert_eq!(TradeDirection::Long.to_string(), "long");
        assert_eq!(TradeDirection::Short.to_string(), "short");
    }

    #[test]
    fn test_call_put_serde_display_debug() {
        assert_eq!(serde_json::to_string(&CallPut::Call).unwrap(), "\"call\"");
        assert_eq!(serde_json::to_string(&CallPut::Put).unwrap(), "\"put\"");
        assert_eq!(
            serde_json::from_str::<CallPut>("\"call\"").unwrap(),
            CallPut::Call
        );
        assert_eq!(
            serde_json::from_str::<CallPut>("\"put\"").unwrap(),
            CallPut::Put
        );

        assert_eq!(CallPut::Call.to_string(), "call");
        assert_eq!(CallPut::Put.to_string(), "put");

        assert_eq!(format!("{:?}", CallPut::Call), "Call");
        assert_eq!(format!("{:?}", CallPut::Put), "Put");
    }
}
