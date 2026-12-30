//! P&L attribution analysis arguments

use crate::cli_args::CliAttribution;
use clap::Args;

/// P&L attribution arguments
#[derive(Debug, Clone, Args)]
pub struct AttributionArgs {
    /// Enable daily P&L attribution (requires --hedge; attributes both hedged and 0-rehedge trades)
    #[arg(long)]
    pub attribution: bool,

    /// Volatility source for attribution
    #[arg(long)]
    pub attribution_vol_source: Option<String>,

    /// Attribution snapshot times: open_close, close_only, or HH:MM,HH:MM (ET)
    #[arg(long)]
    pub attribution_snapshots: Option<String>,
}

impl AttributionArgs {
    /// Whether any flag other than --attribution was given
    pub fn sub_flags_given(&self) -> bool {
        self.attribution_vol_source.is_some() || self.attribution_snapshots.is_some()
    }
}

impl AttributionArgs {
    pub fn to_cli_attribution(&self) -> CliAttribution {
        CliAttribution {
            enabled: self.attribution.then_some(true),
            vol_source: self.attribution_vol_source.clone(),
            snapshot_times: self.attribution_snapshots.clone(),
        }
    }
}
