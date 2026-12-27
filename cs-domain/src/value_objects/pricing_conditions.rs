//! Opt-in condition-tagged pricing policies and provenance tags.
//!
//! All non-standard pricing policies default to OFF / diagnostic-only (`Allow`) so default
//! backtests remain strictly fail-loud. Condition tags are decoupled from P&L and attached
//! as searchable, serializable metadata on legs and completed trade results.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Explicit, searchable provenance tag for non-standard pricing conditions.
///
/// Decoupled from P&L: every leg and trade priced under an opt-in condition policy
/// (or flagged diagnostically under default `CalendarArbPolicy::Allow`) carries these
/// tags in serialized JSON so downstream analysis can filter, count, and audit them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PricingConditionTag {
    /// Missing same-type surface quotes priced via opt-in opposite-type surface parity.
    OppositeTypeIvFallback,
    /// Missing in-window same-type quotes priced via opt-in earlier same-day same-type print/IV.
    SameDaySameTypeFallback,
    /// Deep-ITM delta-1 / intrinsic-dominated contract priced outside core IV surface builder.
    DeepItmIntrinsic,
    /// Modeled calendar spread exhibited σ₁²T₁ > σ₂²T₂ or negative modeled value (diagnostic under `Allow`).
    CalendarStaticArbDetected,
    /// Calendar spread short-leg total variance clamped to σ₂²T₂ under `CalendarArbPolicy::Clamp`.
    CalendarStaticArbClamped,
    /// Option leg price derived from the opposite option type via European put-call parity.
    PutCallParityPrice,
}

/// Policy when same-type surface interpolation fails (no matching-type quotes in window).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingQuotePolicy {
    /// Default: fail loudly and drop the trade when required same-type quotes are absent.
    #[default]
    Error,
    /// Opt-in: query the opposite-type IV surface (put-call parity in IV space) and tag
    /// `PricingConditionTag::OppositeTypeIvFallback`.
    OppositeTypeParity,
    /// Opt-in: use earlier same-day same-type option prints (`<= pricing_time`, zero look-ahead)
    /// to build a minute-aligned same-day surface for the missing leg and tag
    /// `PricingConditionTag::SameDaySameTypeFallback`.
    SameDaySameTypePrint,
}

impl fmt::Display for MissingQuotePolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Error => write!(f, "error"),
            Self::OppositeTypeParity => write!(f, "opposite_type_parity"),
            Self::SameDaySameTypePrint => write!(f, "same_day_same_type_print"),
        }
    }
}

impl FromStr for MissingQuotePolicy {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().replace('-', "_").as_str() {
            "error" => Ok(Self::Error),
            "opposite_type_parity" => Ok(Self::OppositeTypeParity),
            "same_day_same_type_print" | "same_day_print" => Ok(Self::SameDaySameTypePrint),
            other => Err(format!(
                "unknown missing_quote_policy '{other}': use error, opposite_type_parity, or same_day_same_type_print"
            )),
        }
    }
}

/// Policy for deep-ITM delta-1 / intrinsic-dominated contracts outside the core IV surface builder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeepItmPolicy {
    /// Default: off (standard surface pricing only).
    #[default]
    Off,
    /// Opt-in: price deep-ITM delta-1 contracts (`|Δ_ref| >= 0.95` from OTM/ATM surface vol)
    /// via discounted intrinsic outside `iv_surface_builder` and tag
    /// `PricingConditionTag::DeepItmIntrinsic`.
    IntrinsicDeltaOne,
}

impl fmt::Display for DeepItmPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Off => write!(f, "off"),
            Self::IntrinsicDeltaOne => write!(f, "intrinsic_delta_one"),
        }
    }
}

impl FromStr for DeepItmPolicy {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().replace('-', "_").as_str() {
            "off" => Ok(Self::Off),
            "intrinsic_delta_one" => Ok(Self::IntrinsicDeltaOne),
            other => Err(format!(
                "unknown deep_itm_policy '{other}': use off or intrinsic_delta_one"
            )),
        }
    }
}

/// Policy for static calendar no-arbitrage violations (`σ₁²T₁ > σ₂²T₂` or negative modeled value).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalendarArbPolicy {
    /// Default: diagnostic-only tagging (`CalendarStaticArbDetected`), zero price mutation.
    #[default]
    Allow,
    /// Opt-in: fail loudly with an explicit pricing error and drop the trade.
    Reject,
    /// Opt-in: apply Gatheral total-variance clamp (`σ₁ = sqrt(σ₂²T₂ / T₁)`), reprice the
    /// short leg via Black-Scholes, and tag `CalendarStaticArbClamped`.
    Clamp,
}

impl fmt::Display for CalendarArbPolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Allow => write!(f, "allow"),
            Self::Reject => write!(f, "reject"),
            Self::Clamp => write!(f, "clamp"),
        }
    }
}

impl FromStr for CalendarArbPolicy {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_lowercase().replace('-', "_").as_str() {
            "allow" => Ok(Self::Allow),
            "reject" => Ok(Self::Reject),
            "clamp" => Ok(Self::Clamp),
            other => Err(format!(
                "unknown calendar_arb_policy '{other}': use allow, reject, or clamp"
            )),
        }
    }
}

/// Opt-in configuration for non-standard condition pricing policies.
///
/// Defaults to strictly fail-loud / diagnostic-only (`Error`, `Off`, `Allow`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ConditionPricingConfig {
    pub missing_quote_policy: MissingQuotePolicy,
    pub deep_itm_policy: DeepItmPolicy,
    pub calendar_arb_policy: CalendarArbPolicy,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condition_pricing_defaults_are_off_and_allow() {
        let cfg = ConditionPricingConfig::default();
        assert_eq!(cfg.missing_quote_policy, MissingQuotePolicy::Error);
        assert_eq!(cfg.deep_itm_policy, DeepItmPolicy::Off);
        assert_eq!(cfg.calendar_arb_policy, CalendarArbPolicy::Allow);
    }

    #[test]
    fn condition_tags_serialize_snake_case_and_sort_deterministically() {
        let mut tags = vec![
            PricingConditionTag::PutCallParityPrice,
            PricingConditionTag::CalendarStaticArbClamped,
            PricingConditionTag::OppositeTypeIvFallback,
            PricingConditionTag::DeepItmIntrinsic,
            PricingConditionTag::OppositeTypeIvFallback,
        ];
        tags.sort_unstable();
        tags.dedup();
        let json = serde_json::to_string(&tags).unwrap();
        assert_eq!(
            json,
            r#"["opposite_type_iv_fallback","deep_itm_intrinsic","calendar_static_arb_clamped","put_call_parity_price"]"#
        );
    }

    #[test]
    fn policy_from_str_accepts_kebab_and_snake_case() {
        assert_eq!(
            "opposite-type-parity"
                .parse::<MissingQuotePolicy>()
                .unwrap(),
            MissingQuotePolicy::OppositeTypeParity
        );
        assert_eq!(
            "same_day_same_type_print"
                .parse::<MissingQuotePolicy>()
                .unwrap(),
            MissingQuotePolicy::SameDaySameTypePrint
        );
        assert_eq!(
            "same-day-print".parse::<MissingQuotePolicy>().unwrap(),
            MissingQuotePolicy::SameDaySameTypePrint
        );
        assert_eq!(
            "intrinsic-delta-one".parse::<DeepItmPolicy>().unwrap(),
            DeepItmPolicy::IntrinsicDeltaOne
        );
        assert_eq!(
            "clamp".parse::<CalendarArbPolicy>().unwrap(),
            CalendarArbPolicy::Clamp
        );
        assert!("bogus".parse::<MissingQuotePolicy>().is_err());
        assert!("bogus".parse::<DeepItmPolicy>().is_err());
        assert!("bogus".parse::<CalendarArbPolicy>().is_err());
    }
}
