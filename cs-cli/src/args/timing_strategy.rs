//! CLI wrapper for the timing strategy with ValueEnum support

use clap::ValueEnum;
use std::fmt;

/// When a trade enters and exits relative to the earnings event
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum TimingStrategyArg {
    /// Enter and exit before the event (--entry-days-before, --exit-days-before)
    #[value(alias = "PreEarnings")]
    PreEarnings,
    /// Enter after the event (--entry-offset, --holding-days)
    #[value(alias = "PostEarnings")]
    PostEarnings,
    /// Enter before and exit after the event (--entry-days-before, --exit-days-after)
    #[value(alias = "CrossEarnings")]
    CrossEarnings,
}

/// The `[timing] timing_strategy` spelling the config reads
impl fmt::Display for TimingStrategyArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TimingStrategyArg::PreEarnings => write!(f, "PreEarnings"),
            TimingStrategyArg::PostEarnings => write!(f, "PostEarnings"),
            TimingStrategyArg::CrossEarnings => write!(f, "CrossEarnings"),
        }
    }
}
