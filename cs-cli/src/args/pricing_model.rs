//! CLI wrappers for the pricing and vol interpolation models, with ValueEnum support

use clap::ValueEnum;
use cs_analytics::{InterpolationMode, PricingModel};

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
