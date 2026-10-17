//! CLI wrappers for the hedging strategy and delta mode, with ValueEnum support
//!
//! They render to the `[hedging]` TOML spellings that `AppConfig` parses, so a
//! flag and a config file go through the same strict parser.

use clap::ValueEnum;
use std::fmt;

/// When to rehedge
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum HedgeStrategyArg {
    /// Every --hedge-interval-hours
    Time,
    /// When |delta| exceeds --delta-threshold
    Delta,
    /// When gamma moves delta by more than --delta-threshold over a 1% move
    /// (or a fixed dollar gamma: see [hedging] gamma_trigger in the config file)
    Gamma,
}

impl fmt::Display for HedgeStrategyArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HedgeStrategyArg::Time => write!(f, "time"),
            HedgeStrategyArg::Delta => write!(f, "delta"),
            HedgeStrategyArg::Gamma => write!(f, "gamma"),
        }
    }
}

/// How the hedge computes the position's delta
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum HedgeDeltaModeArg {
    /// Entry delta moved by entry gamma
    #[value(alias = "gamma-approximation")]
    Gamma,
    /// Black-Scholes at the historical vol measured at entry (--hv-window days)
    #[value(alias = "entry_hv")]
    EntryHv,
    /// Black-Scholes at the entry implied vol
    #[value(alias = "entry_iv")]
    EntryIv,
    /// Black-Scholes at the historical vol measured at each rehedge
    #[value(alias = "current_hv")]
    CurrentHv,
    /// Black-Scholes at the market implied vol at each rehedge
    #[value(alias = "current_iv", alias = "current-market-iv")]
    CurrentIv,
    /// Black-Scholes at the average implied vol over --hv-window days
    #[value(alias = "historical_iv", alias = "historical-average-iv")]
    HistoricalIv,
}

impl fmt::Display for HedgeDeltaModeArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HedgeDeltaModeArg::Gamma => write!(f, "gamma"),
            HedgeDeltaModeArg::EntryHv => write!(f, "entry-hv"),
            HedgeDeltaModeArg::EntryIv => write!(f, "entry-iv"),
            HedgeDeltaModeArg::CurrentHv => write!(f, "current-hv"),
            HedgeDeltaModeArg::CurrentIv => write!(f, "current-iv"),
            HedgeDeltaModeArg::HistoricalIv => write!(f, "historical-iv"),
        }
    }
}
