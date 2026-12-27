//! CLI wrapper for earnings source selection with clap ValueEnum support.

use clap::ValueEnum;
use cs_app::{EarningsProvider, EarningsSourceConfig};
use std::fmt;
use std::path::PathBuf;

/// CLI argument type for `--earnings-source` (with clap ValueEnum)
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum EarningsSourceArg {
    /// Nasdaq calendar (default for non-demo data sources)
    Nasdaq,
    /// TradingView scanner snapshots
    #[value(alias = "tv")]
    Tradingview,
    /// Yahoo Finance
    #[value(alias = "yf")]
    Yahoo,
    /// Demo earnings fixtures (DEMO_FIXTURES_DIR or ./fixtures)
    Demo,
}

impl EarningsSourceArg {
    /// Convert CLI argument plus directory into [`EarningsSourceConfig`].
    pub fn into_earnings_source_config(self, dir: PathBuf) -> EarningsSourceConfig {
        match self {
            EarningsSourceArg::Nasdaq => {
                EarningsSourceConfig::provider(EarningsProvider::Nasdaq, dir)
            }
            EarningsSourceArg::Tradingview => {
                EarningsSourceConfig::provider(EarningsProvider::TradingView, dir)
            }
            EarningsSourceArg::Yahoo => {
                EarningsSourceConfig::provider(EarningsProvider::Yahoo, dir)
            }
            EarningsSourceArg::Demo => EarningsSourceConfig::Demo,
        }
    }
}

impl fmt::Display for EarningsSourceArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EarningsSourceArg::Nasdaq => write!(f, "nasdaq"),
            EarningsSourceArg::Tradingview => write!(f, "tradingview"),
            EarningsSourceArg::Yahoo => write!(f, "yahoo"),
            EarningsSourceArg::Demo => write!(f, "demo"),
        }
    }
}
