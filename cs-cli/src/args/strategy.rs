//! Strategy-specific arguments

use super::{OptionTypeArg, SelectionTypeArg, SpreadTypeArg};
use crate::cli_args::CliStrategy;
use crate::parsing::parse_delta_range;
use clap::Args;

/// Strategy configuration arguments
#[derive(Debug, Clone, Args)]
pub struct StrategyArgs {
    /// Trade structure
    #[arg(long)]
    pub spread: Option<SpreadTypeArg>,

    /// Strike selection method
    #[arg(long)]
    pub selection: Option<SelectionTypeArg>,

    /// Calendar spreads: trade calls or puts (default: call); other structures reject it
    #[arg(long)]
    pub option_type: Option<OptionTypeArg>,

    /// Delta range for delta-scan strategy (format: "0.25,0.75")
    #[arg(long)]
    pub delta_range: Option<String>,

    /// Number of delta steps for delta-scan strategy
    #[arg(long)]
    pub delta_scan_steps: Option<usize>,

    /// Wing width for iron butterfly strategy
    #[arg(long)]
    pub wing_width: Option<f64>,

    /// Straddle: Entry N trading days before earnings
    #[arg(long)]
    pub straddle_entry_days: Option<usize>,

    /// Straddle: Exit N trading days before earnings
    #[arg(long)]
    pub straddle_exit_days: Option<usize>,

    /// Straddle: Minimum entry price
    #[arg(long)]
    pub min_entry_price: Option<f64>,

    /// Straddle: Maximum entry price
    #[arg(long)]
    pub max_entry_price: Option<f64>,

    /// Post-earnings straddle: holding period in trading days
    #[arg(long)]
    pub post_earnings_holding_days: Option<usize>,
}

impl StrategyArgs {
    pub fn to_cli_strategy(&self) -> anyhow::Result<CliStrategy> {
        Ok(CliStrategy {
            spread_type: self.spread.map(|s| s.to_string()),
            selection_type: self.selection.map(|s| s.to_string()),
            option_type: self.option_type.map(Into::into),
            target_delta: None,
            delta_range: parse_delta_range(self.delta_range.clone())?,
            delta_scan_steps: self.delta_scan_steps,
            wing_width: self.wing_width,
            straddle_entry_days: self.straddle_entry_days,
            straddle_exit_days: self.straddle_exit_days,
            min_entry_price: self.min_entry_price,
            max_entry_price: self.max_entry_price,
            post_earnings_holding_days: self.post_earnings_holding_days,
        })
    }
}
