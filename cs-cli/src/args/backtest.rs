//! Backtest command arguments

use super::{CommonRunArgs, StrategyArgs};
use clap::Args;
use std::path::PathBuf;

/// Arguments for the backtest command
#[derive(Debug, Clone, Args)]
pub struct BacktestArgs {
    #[command(flatten)]
    pub common: CommonRunArgs,

    /// Output file path
    #[arg(long)]
    pub output: Option<PathBuf>,

    #[command(flatten)]
    pub strategy: StrategyArgs,
}
