//! The `cs` command line. [`run`] is the whole public surface.

mod args;
mod cli;
mod cli_args;
mod commands;
mod config;
mod display;
mod output;
mod parsing;

use anyhow::Result;
use clap::Parser;
use tracing_subscriber::EnvFilter;

use cli::{Cli, Commands};
#[cfg(feature = "experimental-cli")]
use commands::{
    analyze::AnalyzeCommand, atm_iv::AtmIvCommand, earnings::EarningsAnalysisCommand,
    price::PriceCommand, pricing_study::PricingStudyCommand,
};
use commands::{
    backtest::BacktestCommand,
    investment::{AllocateCommand, EvaluateCommand, RiskSweepCommand},
    matrix::MatrixCommand,
    CommandHandler,
};

/// Parse the command line and run the chosen command
pub async fn run() -> Result<()> {
    let cli = Cli::parse();

    // Setup logging - supports RUST_LOG env var with --verbose as fallback
    let default_level = if cli.global.verbose { "debug" } else { "info" };
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_level));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    let global = cli.global;
    match cli.command {
        Commands::Backtest(args) => BacktestCommand::new(args, global).execute().await,
        Commands::Matrix(args) => MatrixCommand::new(args, global).execute().await,
        Commands::Evaluate(args) => EvaluateCommand::new(args, global).execute().await,
        Commands::RiskSweep(args) => RiskSweepCommand::new(args, global).execute().await,
        Commands::Allocate(args) => AllocateCommand::new(args, global).execute().await,
        #[cfg(feature = "experimental-cli")]
        Commands::PricingStudy(args) => PricingStudyCommand::new(args, global).execute().await,
        #[cfg(feature = "experimental-cli")]
        Commands::Analyze(args) => AnalyzeCommand::new(args, global).execute().await,
        #[cfg(feature = "experimental-cli")]
        Commands::Price(args) => PriceCommand::new(args, global).execute().await,
        #[cfg(feature = "experimental-cli")]
        Commands::AtmIv(args) => AtmIvCommand::new(args, global).execute().await,
        #[cfg(feature = "experimental-cli")]
        Commands::EarningsAnalysis(args) => {
            EarningsAnalysisCommand::new(args, global).execute().await
        }
    }
}
