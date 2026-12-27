//! Backtest command handler

use anyhow::{Context, Result};
use async_trait::async_trait;
use console::style;

use super::CommandHandler;
use crate::args::{BacktestArgs, GlobalArgs};
use crate::config::{BacktestConfigBuilder, PathsConfig};
use crate::output::BacktestOutputHandler;
use cs_app::{DataSourceConfig, EarningsSourceConfig, RecordedRunConfig, UseCaseFactory};
use cs_backtest::BacktestConfig;

/// Backtest command handler.
///
/// Responsible for parsing CLI args and TOML config into a validated
/// `BacktestConfig` + infrastructure providers, then delegating to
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

    /// Parse CLI args + TOML into validated backtest configuration and infra config.
    ///
    /// Returns `(config, data_source, earnings_source)` separately so each can
    /// be wired to the factory independently.
    fn build_config(&self) -> Result<(BacktestConfig, DataSourceConfig, EarningsSourceConfig)> {
        let mut builder = BacktestConfigBuilder::from_args(&self.args)
            .with_global(&self.global)
            .with_config_files(&self.args.conf)?;
        if self.global.no_system_config {
            builder = builder.without_system_config();
        }
        builder
            .build()
            .context("Failed to build backtest configuration")
    }
}

#[async_trait]
impl CommandHandler for BacktestCommand {
    async fn execute(&self) -> Result<()> {
        println!("{}", style("Running backtest...").bold());

        // 1. Parse CLI args + TOML → validated config + infra config. A bad
        // --output stops here, not after the run (RS-6.7)
        if let Some(ref output) = self.args.output {
            BacktestOutputHandler::check_output_path(output)?;
        }
        let (config, data_source, earnings_source) = self.build_config()?;
        let run_config = serde_json::to_value(RecordedRunConfig {
            data_source: data_source.clone(),
            earnings_source: earnings_source.clone(),
            config: config.clone(),
        })
        .context("Failed to record the run configuration")?;

        // Log configuration, naming the layer the data directory came from:
        // the label used to say "default" when [paths] set it (RS-2.8)
        let data_dir_source = data_source.describe_dir_source(
            self.global.data_dir.is_some(),
            &PathsConfig::default().data_dir,
        );

        let demo_dir;
        let data_dir_display = match data_source.data_dir() {
            Some(dir) => dir.display(),
            None => {
                demo_dir = cs_app::demo_fixtures_dir();
                demo_dir.display()
            }
        };

        println!("  Data source: {:?}", data_source);
        println!(
            "  Data directory: {} (from {})",
            style(data_dir_display).cyan(),
            style(data_dir_source).dim()
        );
        println!("  Earnings source: {}", style(&earnings_source).cyan());
        println!("  Strategy: {:?}", config.spread);
        println!("  Selection: {:?}", config.selection_strategy);
        println!("  Period: {} to {}", config.start_date, config.end_date);
        println!();

        // 2. Wire repositories and create use case via cs-app
        let use_case = UseCaseFactory::create_backtest(config, &data_source, &earnings_source)?;

        // 3. Execute
        let result = use_case
            .execute()
            .await
            .context("Backtest execution failed")?;

        // 4. Display results
        BacktestOutputHandler::display_with_accounting(&result);

        // 5. Save if requested
        if let Some(ref output) = self.args.output {
            BacktestOutputHandler::save(&result, output, &run_config)?;
        }

        Ok(())
    }
}
