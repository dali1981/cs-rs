//! Backtest command handler

use anyhow::{Context, Result};
use async_trait::async_trait;
use console::style;

use super::CommandHandler;
use crate::args::{BacktestArgs, GlobalArgs};
use crate::config::{BacktestConfigBuilder, PathsConfig};
use crate::factory::UseCaseFactory;
use crate::output::BacktestOutputHandler;
use cs_backtest::{DataSourceConfig, EarningsSourceConfig, RunBacktestCommand};

/// Backtest command handler.
///
/// Responsible for parsing CLI args and TOML config into an explicit
/// `RunBacktestCommand` + infrastructure providers, then delegating to
/// `UseCaseFactory`. No business logic lives here.
pub struct BacktestCommand {
    args: BacktestArgs,
    global: GlobalArgs,
}

impl BacktestCommand {
    /// Create a new backtest command handler
    pub fn new(args: BacktestArgs, global: GlobalArgs) -> Self {
        Self { args, global }
    }

    /// Parse CLI args + TOML into explicit application command and infra config.
    ///
    /// Returns `(command, data_source, earnings_source)` separately so each can
    /// be wired to the factory independently. See ADR-0003.
    fn build_command(
        &self,
    ) -> Result<(RunBacktestCommand, DataSourceConfig, EarningsSourceConfig)> {
        BacktestConfigBuilder::from_args(&self.args)
            .with_global(&self.global)
            .with_config_files(&self.args.conf)?
            .build()
            .context("Failed to build backtest command")
    }
}

#[async_trait]
impl CommandHandler for BacktestCommand {
    async fn execute(&self) -> Result<()> {
        println!("{}", style("Running backtest...").bold());

        // 1. Parse CLI args + TOML → explicit command + infra config. A bad
        // --output stops here, not after the run (RS-6.7)
        if let Some(ref output) = self.args.output {
            BacktestOutputHandler::check_output_path(output)?;
        }
        let (command, data_source, earnings_source) = self.build_command()?;
        let run_config = serde_json::to_value(UseCaseFactory::command_to_config(
            command.clone(),
            data_source.clone(),
            earnings_source.clone(),
        ))
        .context("Failed to record the run configuration")?;

        // Log configuration, naming the layer the data directory came from:
        // the label used to say "default" when [paths] set it (RS-2.8)
        let data_dir_source = match &data_source {
            DataSourceConfig::Ib { .. } => "--ib-data-dir or IB_DATA_DIR",
            DataSourceConfig::Finq { data_dir } => {
                if self.global.data_dir.is_some() {
                    "--data-dir or FINQ_DATA_DIR"
                } else if *data_dir == PathsConfig::default().data_dir {
                    "default (~/polygon/data)"
                } else {
                    "[paths] data_dir in a config file"
                }
            }
        };

        println!("  Data source: {:?}", data_source);
        println!(
            "  Data directory: {} (from {})",
            style(data_source.data_dir().display()).cyan(),
            style(data_dir_source).dim()
        );
        println!("  Earnings source: {}", style(&earnings_source).cyan());
        println!("  Strategy: {:?}", command.strategy.spread);
        println!("  Selection: {:?}", command.strategy.selection_strategy);
        println!(
            "  Period: {} to {}",
            command.period.start_date, command.period.end_date
        );
        println!();

        // 2. Wire repositories and create use case via factory
        let use_case = UseCaseFactory::create_backtest(command, data_source, earnings_source)?;

        // 3. Execute
        let result = use_case
            .execute()
            .await
            .context("Backtest execution failed")?;

        // 4. Display results
        BacktestOutputHandler::display_unified(&result);

        // 5. Save if requested
        if let Some(ref output) = self.args.output {
            BacktestOutputHandler::save_unified(&result, output, &run_config)?;
        }

        Ok(())
    }
}
