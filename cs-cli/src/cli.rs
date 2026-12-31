//! Unified CLI command structure with flattened arguments

use clap::{Parser, Subcommand};

use crate::args::{
    AllocateArgs, BacktestArgs, EvaluateArgs, GlobalArgs, MatrixArgs, RiskSweepArgs,
};
#[cfg(feature = "experimental-cli")]
use crate::args::{AtmIvArgs, PricingStudyArgs};

/// Options volatility strategy backtest and research CLI
#[derive(Parser)]
#[command(name = "cs")]
#[command(about = "Options volatility strategy backtest and research CLI")]
#[command(version)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,

    #[command(flatten)]
    pub global: GlobalArgs,
}

/// CLI subcommands
#[derive(Subcommand)]
pub enum Commands {
    /// Run backtest
    #[command(about = "Run backtest simulation")]
    Backtest(BacktestArgs),

    /// Run a signal across multiple payoff vehicles on shared snapshots
    #[command(about = "Run multi-vehicle matrix on shared market snapshots")]
    Matrix(MatrixArgs),

    /// Stage 1: pure signal evaluation on 1-contract minimum-capital unit economics
    #[command(about = "Evaluate pure signal unit economics from a matrix Parquet/JSON")]
    Evaluate(EvaluateArgs),

    /// Stage 2: causal target-risk & equity response sweep
    #[command(
        name = "risk-sweep",
        about = "Sweep causal target-risk vs equity response curves"
    )]
    RiskSweep(RiskSweepArgs),

    /// Stage 3: strategy screening, dependence estimation, and walk-forward capital allocation
    #[command(about = "Allocate capital across strategies with a unified integer-lot ledger")]
    Allocate(AllocateArgs),

    /// [experimental] Test how well each way of pricing a leg predicts its next print
    #[cfg(feature = "experimental-cli")]
    #[command(about = "[experimental] Pricing study against the next print")]
    PricingStudy(PricingStudyArgs),

    /// [experimental] Generate ATM IV time series for earnings detection
    #[cfg(feature = "experimental-cli")]
    #[command(about = "[experimental] Generate ATM IV time series")]
    AtmIv(AtmIvArgs),
}
