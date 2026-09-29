//! CLI wrapper for StrikeMatchMode with ValueEnum support

use clap::ValueEnum;
use cs_domain::StrikeMatchMode;

/// How a calendar's long leg strike is matched to the short leg
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum StrikeMatchModeArg {
    /// Same strike for both legs (default)
    #[value(alias = "same_strike")]
    SameStrike,
    /// Same delta for both legs (a diagonal)
    #[value(alias = "same_delta")]
    SameDelta,
}

impl From<StrikeMatchModeArg> for StrikeMatchMode {
    fn from(arg: StrikeMatchModeArg) -> Self {
        match arg {
            StrikeMatchModeArg::SameStrike => StrikeMatchMode::SameStrike,
            StrikeMatchModeArg::SameDelta => StrikeMatchMode::SameDelta,
        }
    }
}
