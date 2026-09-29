//! Timing-related arguments

use super::TimingStrategyArg;
use clap::Args;

/// Timing configuration arguments
#[derive(Debug, Clone, Args)]
pub struct TimingArgs {
    /// Entry time, HH:MM ET (default: [timing] in system.toml, else 10:00)
    #[arg(long)]
    pub entry_time: Option<String>,

    /// Exit time, HH:MM ET (default: [timing] in system.toml, else 15:45)
    #[arg(long)]
    pub exit_time: Option<String>,

    /// Timing strategy
    #[arg(long)]
    pub timing_strategy: Option<TimingStrategyArg>,

    /// Entry days before event (for PreEarnings/CrossEarnings)
    #[arg(long)]
    pub entry_days_before: Option<u16>,

    /// Exit days before event (for PreEarnings)
    #[arg(long)]
    pub exit_days_before: Option<u16>,

    /// Days after event to enter (for PostEarnings)
    #[arg(long)]
    pub entry_offset: Option<i16>,

    /// Holding days (for PostEarnings/HoldingPeriod)
    #[arg(long)]
    pub holding_days: Option<u16>,

    /// Exit days after event (for CrossEarnings)
    #[arg(long)]
    pub exit_days_after: Option<u16>,
}
