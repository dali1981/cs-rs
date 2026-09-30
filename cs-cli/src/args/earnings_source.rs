//! CLI wrapper for EarningsProvider with ValueEnum support

use clap::ValueEnum;
use cs_backtest::EarningsProvider;
use std::fmt;

/// CLI argument type for `--earnings-source` (with clap ValueEnum)
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum EarningsSourceArg {
    /// Nasdaq calendar (default)
    Nasdaq,
    /// TradingView scanner snapshots
    #[value(alias = "tv")]
    Tradingview,
    /// Yahoo Finance
    #[value(alias = "yf")]
    Yahoo,
}

impl From<EarningsSourceArg> for EarningsProvider {
    fn from(arg: EarningsSourceArg) -> Self {
        match arg {
            EarningsSourceArg::Nasdaq => EarningsProvider::Nasdaq,
            EarningsSourceArg::Tradingview => EarningsProvider::TradingView,
            EarningsSourceArg::Yahoo => EarningsProvider::Yahoo,
        }
    }
}

impl fmt::Display for EarningsSourceArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EarningsSourceArg::Nasdaq => write!(f, "nasdaq"),
            EarningsSourceArg::Tradingview => write!(f, "tradingview"),
            EarningsSourceArg::Yahoo => write!(f, "yahoo"),
        }
    }
}
