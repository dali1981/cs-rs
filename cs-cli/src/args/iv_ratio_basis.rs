//! CLI wrapper for IvRatioBasis with ValueEnum support

use clap::ValueEnum;
use cs_domain::IvRatioBasis;
use std::fmt;

/// CLI argument type for what `--min-iv-ratio` compares (with clap ValueEnum)
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum IvRatioBasisArg {
    /// ATM IV at 7 DTE over ATM IV at 30 DTE, before selection (default)
    #[value(name = "atm-7-30")]
    Atm7Over30,
    /// The traded calendar's short-leg IV over its long-leg IV (calendars only)
    TradedLegs,
}

impl From<IvRatioBasisArg> for IvRatioBasis {
    fn from(arg: IvRatioBasisArg) -> Self {
        match arg {
            IvRatioBasisArg::Atm7Over30 => IvRatioBasis::Atm7Over30,
            IvRatioBasisArg::TradedLegs => IvRatioBasis::TradedLegs,
        }
    }
}

impl fmt::Display for IvRatioBasisArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IvRatioBasisArg::Atm7Over30 => write!(f, "atm-7-30"),
            IvRatioBasisArg::TradedLegs => write!(f, "traded-legs"),
        }
    }
}
