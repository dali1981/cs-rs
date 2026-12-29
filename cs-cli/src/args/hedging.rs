//! Delta hedging configuration arguments

use super::{HedgeCapitalBasisArg, HedgeDeltaModeArg, HedgeStrategyArg};
use crate::cli_args::CliHedging;
use clap::Args;

/// Delta hedging arguments
#[derive(Debug, Clone, Args)]
pub struct HedgingArgs {
    /// Enable delta hedging
    #[arg(long)]
    pub hedge: bool,

    /// Hedging strategy
    #[arg(long)]
    pub hedge_strategy: Option<HedgeStrategyArg>,

    /// For time-based: rehedge interval in hours
    #[arg(long)]
    pub hedge_interval_hours: Option<u64>,

    /// For delta-based: threshold to trigger rehedge
    #[arg(long)]
    pub delta_threshold: Option<f64>,

    /// Maximum number of rehedges per trade
    #[arg(long)]
    pub max_rehedges: Option<usize>,

    /// Transaction cost per share
    #[arg(long)]
    pub hedge_cost_per_share: Option<f64>,

    /// Delta computation mode
    #[arg(long)]
    pub hedge_delta_mode: Option<HedgeDeltaModeArg>,

    /// HV window for HV-based delta modes
    #[arg(long)]
    pub hv_window: Option<u32>,

    /// Enable realized volatility tracking during hedging
    #[arg(long)]
    pub track_realized_vol: bool,

    /// How stock-hedge capital is measured for return metrics (ADR-0008)
    #[arg(long)]
    pub hedge_capital_basis: Option<HedgeCapitalBasisArg>,
}

impl HedgingArgs {
    /// Whether any flag other than --hedge was given
    pub fn sub_flags_given(&self) -> bool {
        self.hedge_strategy.is_some()
            || self.hedge_interval_hours.is_some()
            || self.delta_threshold.is_some()
            || self.max_rehedges.is_some()
            || self.hedge_cost_per_share.is_some()
            || self.hedge_delta_mode.is_some()
            || self.hv_window.is_some()
            || self.track_realized_vol
            || self.hedge_capital_basis.is_some()
    }
}

impl HedgingArgs {
    /// Every flag overrides its `[hedging]` key and only `--hedge` turns hedging on
    pub fn to_cli_hedging(&self) -> CliHedging {
        CliHedging {
            enabled: self.hedge.then_some(true),
            strategy: self.hedge_strategy.map(|s| s.to_string()),
            delta_threshold: self.delta_threshold,
            interval_hours: self.hedge_interval_hours,
            max_rehedges: self.max_rehedges,
            delta_mode: self.hedge_delta_mode.map(|m| m.to_string()),
            hv_window: self.hv_window,
            cost_per_share: self.hedge_cost_per_share,
            track_realized_vol: self.track_realized_vol.then_some(true),
            capital_basis: self.hedge_capital_basis.map(Into::into),
        }
    }
}
