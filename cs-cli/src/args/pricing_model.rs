//! CLI wrappers for the pricing and vol interpolation models, with ValueEnum support

use clap::ValueEnum;
use cs_analytics::{InterpolationMode, PricingModel};
use cs_domain::{CalendarArbPolicy, DeepItmPolicy, DensityFill, FillPolicy, MissingQuotePolicy};

/// How a leg without a market price is interpolated off the IV surface
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum PricingModelArg {
    /// IV fixed at the strike as spot moves
    #[value(alias = "sticky_strike")]
    StickyStrike,
    /// IV fixed at the moneyness as spot moves (default)
    #[value(alias = "sticky_moneyness")]
    StickyMoneyness,
    /// IV fixed at the delta as spot moves
    #[value(alias = "sticky_delta")]
    StickyDelta,
}

impl From<PricingModelArg> for PricingModel {
    fn from(arg: PricingModelArg) -> Self {
        match arg {
            PricingModelArg::StickyStrike => PricingModel::StickyStrike,
            PricingModelArg::StickyMoneyness => PricingModel::StickyMoneyness,
            PricingModelArg::StickyDelta => PricingModel::StickyDelta,
        }
    }
}

/// How a leg takes its price from the option chain
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FillPolicyArg {
    /// Fixed-window rule (default): print within --max-option-bar-age, else parity, else surface (+30m exit look-ahead)
    #[value(alias = "fixed_window")]
    FixedWindow,
    /// Density-calibrated rule: print age capped by 15m chain density, else 120m surface, else stale print, else parity
    Density,
}

impl From<FillPolicyArg> for FillPolicy {
    fn from(arg: FillPolicyArg) -> Self {
        match arg {
            FillPolicyArg::FixedWindow => FillPolicy::FixedWindow,
            FillPolicyArg::Density => FillPolicy::Density(DensityFill::default()),
        }
    }
}

/// How the delta selector reads a vol slice between quotes
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum VolModelArg {
    /// Linear in delta (default)
    Linear,
    /// SVI fit; delta and delta-scan selection only
    Svi,
}

impl From<VolModelArg> for InterpolationMode {
    fn from(arg: VolModelArg) -> Self {
        match arg {
            VolModelArg::Linear => InterpolationMode::Linear,
            VolModelArg::Svi => InterpolationMode::SVI,
        }
    }
}

/// Policy when same-type surface interpolation fails (no matching-type quotes in window)
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum MissingQuotePolicyArg {
    /// Fail loudly and drop the trade (default)
    Error,
    /// Query opposite-type IV surface parity and tag `opposite_type_iv_fallback`
    #[value(alias = "opposite_type_parity")]
    OppositeTypeParity,
    /// Use earlier same-day same-type prints (<= pricing time, zero look-ahead) and tag `same_day_same_type_fallback`
    #[value(alias = "same_day_same_type_print", alias = "same-day-print")]
    SameDaySameTypePrint,
}

impl From<MissingQuotePolicyArg> for MissingQuotePolicy {
    fn from(arg: MissingQuotePolicyArg) -> Self {
        match arg {
            MissingQuotePolicyArg::Error => MissingQuotePolicy::Error,
            MissingQuotePolicyArg::OppositeTypeParity => MissingQuotePolicy::OppositeTypeParity,
            MissingQuotePolicyArg::SameDaySameTypePrint => MissingQuotePolicy::SameDaySameTypePrint,
        }
    }
}

/// Policy for deep-ITM delta-1 contracts outside the core IV surface builder
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum DeepItmPolicyArg {
    /// Off: standard surface pricing only (default)
    Off,
    /// Price deep-ITM delta-1 contracts (|Δ_ref| >= 0.95) via discounted intrinsic and tag `deep_itm_intrinsic`
    #[value(alias = "intrinsic_delta_one")]
    IntrinsicDeltaOne,
}

impl From<DeepItmPolicyArg> for DeepItmPolicy {
    fn from(arg: DeepItmPolicyArg) -> Self {
        match arg {
            DeepItmPolicyArg::Off => DeepItmPolicy::Off,
            DeepItmPolicyArg::IntrinsicDeltaOne => DeepItmPolicy::IntrinsicDeltaOne,
        }
    }
}

/// Policy for static calendar no-arbitrage violations on modeled calendar spreads
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CalendarArbPolicyArg {
    /// Diagnostic-only tag `calendar_static_arb_detected`, zero price mutation (default)
    Allow,
    /// Fail loudly with an explicit pricing error and drop the trade
    Reject,
    /// Clamp short-leg total variance to long-leg variance and tag `calendar_static_arb_clamped`
    Clamp,
}

impl From<CalendarArbPolicyArg> for CalendarArbPolicy {
    fn from(arg: CalendarArbPolicyArg) -> Self {
        match arg {
            CalendarArbPolicyArg::Allow => CalendarArbPolicy::Allow,
            CalendarArbPolicyArg::Reject => CalendarArbPolicy::Reject,
            CalendarArbPolicyArg::Clamp => CalendarArbPolicy::Clamp,
        }
    }
}
