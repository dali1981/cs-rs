//! Structure specification value objects and organic surface feature snapshots.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Specification for OTM wing or vertical spread width.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "value")]
pub enum WingWidthSpec {
    /// Fixed dollar width (legacy/explicit; must be strictly positive).
    Absolute(Decimal),
    /// Fraction of entry spot (e.g., `0.05` = 5%; must be finite and in `(0, 1)`).
    PctOfSpot(f64),
    /// Target absolute OTM option delta (e.g., `0.25`; must be finite and in `(0, 0.5)`).
    TargetDelta(f64),
}

impl WingWidthSpec {
    /// Construct a validated absolute dollar width.
    pub fn absolute(width: Decimal) -> Result<Self, String> {
        let spec = Self::Absolute(width);
        spec.validate()?;
        Ok(spec)
    }

    /// Construct a validated spot-relative fractional width.
    pub fn pct_of_spot(pct: f64) -> Result<Self, String> {
        let spec = Self::PctOfSpot(pct);
        spec.validate()?;
        Ok(spec)
    }

    /// Construct a validated target OTM absolute delta width.
    pub fn target_delta(delta: f64) -> Result<Self, String> {
        let spec = Self::TargetDelta(delta);
        spec.validate()?;
        Ok(spec)
    }

    /// Validate finiteness and economic range bounds.
    pub fn validate(&self) -> Result<(), String> {
        match *self {
            Self::Absolute(width) => {
                if width <= Decimal::ZERO {
                    Err(format!("wing absolute width must be > 0, got {width}"))
                } else {
                    Ok(())
                }
            }
            Self::PctOfSpot(pct) => {
                if !pct.is_finite() || pct <= 0.0 || pct >= 1.0 {
                    Err(format!(
                        "wing pct_of_spot must be finite and in (0, 1), got {pct}"
                    ))
                } else {
                    Ok(())
                }
            }
            Self::TargetDelta(delta) => {
                if !delta.is_finite() || delta <= 0.0 || delta >= 0.5 {
                    Err(format!(
                        "wing target_delta must be finite and in (0, 0.5), got {delta}"
                    ))
                } else {
                    Ok(())
                }
            }
        }
    }
}

/// Canonical family of option payoff structures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StructureKind {
    Straddle,
    Strangle,
    Butterfly,
    IronButterfly,
    Vertical,
    Calendar,
    CalendarStraddle,
}

impl StructureKind {
    /// Canonical snake_case identifier.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Straddle => "straddle",
            Self::Strangle => "strangle",
            Self::Butterfly => "butterfly",
            Self::IronButterfly => "iron_butterfly",
            Self::Vertical => "vertical",
            Self::Calendar => "calendar",
            Self::CalendarStraddle => "calendar_straddle",
        }
    }

    /// Whether this structure spans multiple expirations.
    pub fn is_multi_expiry(&self) -> bool {
        matches!(self, Self::Calendar | Self::CalendarStraddle)
    }
}

impl fmt::Display for StructureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Entry-time volatility surface diagnostics captured without filtering trades.
///
/// Every metric is optional so missing quotes or absent back expiries stay `None`
/// rather than dropping an event.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct SurfaceFeatureSnapshot {
    pub atm_iv_front: Option<f64>,
    pub atm_iv_back: Option<f64>,
    /// `atm_iv_front / atm_iv_back` when `atm_iv_back > 0`.
    pub iv_term_ratio: Option<f64>,
    /// `atm_iv_front - atm_iv_back`.
    pub iv_term_diff: Option<f64>,
    /// `iv_25d_put - iv_25d_call` on the front expiration.
    pub skew_25d_front: Option<f64>,
    /// `0.5 * (iv_25d_put + iv_25d_call) - atm_iv_front` on the front expiration.
    pub butterfly_25d_front: Option<f64>,
    pub surface_point_count: usize,
    pub dte_front: Option<i32>,
    pub dte_back: Option<i32>,
    pub days_to_earnings: Option<i32>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn wing_width_spec_validates_bounds() {
        assert!(WingWidthSpec::absolute(dec!(5)).is_ok());
        assert!(WingWidthSpec::absolute(dec!(0)).is_err());
        assert!(WingWidthSpec::absolute(dec!(-2)).is_err());

        assert!(WingWidthSpec::pct_of_spot(0.05).is_ok());
        assert!(WingWidthSpec::pct_of_spot(0.0).is_err());
        assert!(WingWidthSpec::pct_of_spot(-0.05).is_err());
        assert!(WingWidthSpec::pct_of_spot(1.0).is_err());
        assert!(WingWidthSpec::pct_of_spot(f64::NAN).is_err());
        assert!(WingWidthSpec::pct_of_spot(f64::INFINITY).is_err());

        assert!(WingWidthSpec::target_delta(0.25).is_ok());
        assert!(WingWidthSpec::target_delta(0.0).is_err());
        assert!(WingWidthSpec::target_delta(0.5).is_err());
        assert!(WingWidthSpec::target_delta(-0.25).is_err());
        assert!(WingWidthSpec::target_delta(f64::NAN).is_err());
    }

    #[test]
    fn structure_kind_serde_uses_snake_case() {
        assert_eq!(
            serde_json::to_string(&StructureKind::IronButterfly).unwrap(),
            r#""iron_butterfly""#
        );
        assert_eq!(
            serde_json::to_string(&StructureKind::CalendarStraddle).unwrap(),
            r#""calendar_straddle""#
        );
        assert!(StructureKind::Calendar.is_multi_expiry());
        assert!(StructureKind::CalendarStraddle.is_multi_expiry());
        assert!(!StructureKind::Butterfly.is_multi_expiry());
    }
}
