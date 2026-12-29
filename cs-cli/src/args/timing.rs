//! Timing-related arguments

use super::TimingStrategyArg;
use crate::cli_args::CliTiming;
use crate::parsing::parse_time;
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

impl TimingArgs {
    pub fn to_cli_timing(&self) -> anyhow::Result<CliTiming> {
        let (entry_hour, entry_minute) = parse_time(self.entry_time.clone())?;
        let (exit_hour, exit_minute) = parse_time(self.exit_time.clone())?;
        Ok(CliTiming {
            entry_hour,
            entry_minute,
            exit_hour,
            exit_minute,
            timing_strategy: self.timing_strategy.map(|t| t.to_string()),
            entry_days_before: self.entry_days_before,
            exit_days_before: self.exit_days_before,
            entry_offset: self.entry_offset,
            holding_days: self.holding_days,
            exit_days_after: self.exit_days_after,
        })
    }
}
