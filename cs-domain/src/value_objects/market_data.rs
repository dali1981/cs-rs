//! Repository market-data value objects.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;

use super::{decimal_to_f64, CallPut};

use serde::{Deserialize, Serialize};

/// Spot price with metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpotPrice {
    pub value: Decimal,
    pub timestamp: DateTime<Utc>,
}

impl SpotPrice {
    pub fn new(value: Decimal, timestamp: DateTime<Utc>) -> Self {
        Self { value, timestamp }
    }

    pub fn try_to_f64(&self) -> Option<f64> {
        decimal_to_f64(self.value)
    }
}

/// A single option contract's market data snapshot.
///
/// Canonical domain type returned by `OptionsDataRepository` methods.
/// Repository implementations convert their internal storage format (DataFrames,
/// provider DTOs) to this type before returning. No polars types leak through this boundary.
#[derive(Debug, Clone)]
pub struct OptionBar {
    /// Underlying strike price
    pub strike: f64,
    /// Expiration date
    pub expiration: NaiveDate,
    /// Call or Put
    pub option_type: CallPut,
    /// Last/close price (None if the contract had no trade data)
    pub close: Option<f64>,
    /// Timestamp of this bar snapshot (for minute-aligned chains)
    pub timestamp: Option<DateTime<Utc>>,
}

/// A single equity price bar.
///
/// Canonical domain type returned by `EquityDataRepository::get_bars`.
/// Contains only the fields needed by backtest consumers; close price and timestamp.
#[derive(Debug, Clone)]
pub struct EquityBar {
    /// Close price for this bar
    pub close: f64,
    /// Timestamp of this bar
    pub timestamp: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spot_price_new() {
        let now = Utc::now();
        let spot = SpotPrice::new(Decimal::new(10050, 2), now); // 100.50
        assert_eq!(spot.value, Decimal::new(10050, 2));
        assert_eq!(spot.timestamp, now);
    }

    #[test]
    fn test_spot_price_try_to_f64() {
        let now = Utc::now();
        let spot = SpotPrice::new(Decimal::new(10050, 2), now); // 100.50
        assert_eq!(spot.try_to_f64(), Some(100.50));
    }

    #[test]
    fn spot_price_converts_to_f64_without_a_fallback() {
        use rust_decimal_macros::dec;
        assert_eq!(
            SpotPrice::new(dec!(101.5), Utc::now()).try_to_f64(),
            Some(101.5)
        );
        assert_eq!(
            decimal_to_f64(Decimal::MAX),
            Some(Decimal::MAX.to_string().parse().unwrap())
        );
    }
}
