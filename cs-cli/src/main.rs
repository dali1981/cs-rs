// cs-cli: Command-line interface for calendar spread backtesting

use anyhow::Result;
use clap::Parser;
use console::style;
use tracing_subscriber::EnvFilter;

use cs_cli::args::{
    AllocateArgs, BacktestArgs, EvaluateArgs, GlobalArgs, MatrixArgs, RiskSweepArgs,
};
#[cfg(feature = "experimental-cli")]
use cs_cli::args::{
    AnalyzeArgs, AtmIvArgs, CampaignArgs, EarningsAnalysisArgs, PriceArgs, PricingStudyArgs,
};
use cs_cli::cli::{Cli, Commands};

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    // Setup logging - supports RUST_LOG env var with --verbose as fallback
    let default_level = if cli.global.verbose { "debug" } else { "info" };
    let filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(default_level));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    println!(
        "{}",
        style("Calendar Spread Backtest - Rust Edition")
            .bold()
            .cyan()
    );
    println!();

    // Dispatch to the appropriate command handler
    match &cli.command {
        Commands::Backtest(args) => handle_backtest(args, cli.global).await,
        Commands::Matrix(args) => handle_matrix(args, cli.global).await,
        Commands::Evaluate(args) => handle_evaluate(args, cli.global).await,
        Commands::RiskSweep(args) => handle_risk_sweep(args, cli.global).await,
        Commands::Allocate(args) => handle_allocate(args, cli.global).await,
        #[cfg(feature = "experimental-cli")]
        Commands::PricingStudy(args) => handle_pricing_study(args, cli.global).await,
        #[cfg(feature = "experimental-cli")]
        Commands::Analyze(args) => handle_analyze(args, cli.global).await,
        #[cfg(feature = "experimental-cli")]
        Commands::Price(args) => handle_price(args, cli.global).await,
        #[cfg(feature = "experimental-cli")]
        Commands::AtmIv(args) => handle_atm_iv(args, cli.global).await,
        #[cfg(feature = "experimental-cli")]
        Commands::EarningsAnalysis(args) => handle_earnings_analysis(args, cli.global).await,
        #[cfg(feature = "experimental-cli")]
        Commands::Campaign(args) => handle_campaign(args, cli.global).await,
    }
}

// ============================================================================
// Command Handlers - create handlers and execute
// ============================================================================

#[cfg(feature = "experimental-cli")]
use cs_cli::commands::{
    analyze::AnalyzeCommand, atm_iv::AtmIvCommand, campaign::CampaignCommand,
    earnings::EarningsAnalysisCommand, price::PriceCommand, pricing_study::PricingStudyCommand,
};
use cs_cli::commands::{
    backtest::BacktestCommand,
    investment::{AllocateCommand, EvaluateCommand, RiskSweepCommand},
    matrix::MatrixCommand,
    CommandHandler,
};

async fn handle_backtest(args: &BacktestArgs, global: GlobalArgs) -> Result<()> {
    let command = BacktestCommand::new(args.clone(), global);
    command.execute().await
}

async fn handle_matrix(args: &MatrixArgs, global: GlobalArgs) -> Result<()> {
    let command = MatrixCommand::new(args.clone(), global);
    command.execute().await
}

async fn handle_evaluate(args: &EvaluateArgs, global: GlobalArgs) -> Result<()> {
    let command = EvaluateCommand::new(args.clone(), global);
    command.execute().await
}

async fn handle_risk_sweep(args: &RiskSweepArgs, global: GlobalArgs) -> Result<()> {
    let command = RiskSweepCommand::new(args.clone(), global);
    command.execute().await
}

async fn handle_allocate(args: &AllocateArgs, global: GlobalArgs) -> Result<()> {
    let command = AllocateCommand::new(args.clone(), global);
    command.execute().await
}

#[cfg(feature = "experimental-cli")]
async fn handle_pricing_study(args: &PricingStudyArgs, global: GlobalArgs) -> Result<()> {
    let command = PricingStudyCommand::new(args.clone(), global);
    command.execute().await
}

#[cfg(feature = "experimental-cli")]
async fn handle_analyze(args: &AnalyzeArgs, global: GlobalArgs) -> Result<()> {
    let command = AnalyzeCommand::new(args.clone(), global);
    command.execute().await
}

#[cfg(feature = "experimental-cli")]
async fn handle_price(args: &PriceArgs, global: GlobalArgs) -> Result<()> {
    let command = PriceCommand::new(args.clone(), global);
    command.execute().await
}

#[cfg(feature = "experimental-cli")]
async fn handle_atm_iv(args: &AtmIvArgs, global: GlobalArgs) -> Result<()> {
    let command = AtmIvCommand::new(args.clone(), global);
    command.execute().await
}

#[cfg(feature = "experimental-cli")]
async fn handle_earnings_analysis(args: &EarningsAnalysisArgs, global: GlobalArgs) -> Result<()> {
    let command = EarningsAnalysisCommand::new(args.clone(), global);
    command.execute().await
}

#[cfg(feature = "experimental-cli")]
async fn handle_campaign(args: &CampaignArgs, global: GlobalArgs) -> Result<()> {
    let command = CampaignCommand::new(args.clone(), global);
    command.execute().await
}
