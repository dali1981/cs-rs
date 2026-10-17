//! Campaign command handler

use anyhow::{Context, Result};
use async_trait::async_trait;
use console::style;

use super::CommandHandler;
use crate::args::{CampaignArgs, GlobalArgs};
use crate::config::CampaignConfigBuilder;
use crate::factory::UseCaseFactory;
use crate::output::CampaignOutputHandler;
use cs_backtest::CampaignConfig;

/// Campaign command handler
pub struct CampaignCommand {
    args: CampaignArgs,
    global: GlobalArgs,
}

/// Fail before the run, not after it, when an output path cannot be written: `--output` must be
/// a file in an existing directory, `--output-dir` must be a directory or not exist yet.
fn check_output_paths(args: &CampaignArgs) -> Result<()> {
    if let Some(output) = &args.output {
        anyhow::ensure!(
            !output.is_dir(),
            "--output {} is a directory; give a file path",
            output.display()
        );
        let parent = match output.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => std::path::Path::new("."),
        };
        anyhow::ensure!(
            parent.is_dir(),
            "--output {}: the directory {} does not exist",
            output.display(),
            parent.display()
        );
    }
    if let Some(dir) = &args.output_dir {
        anyhow::ensure!(
            !dir.exists() || dir.is_dir(),
            "--output-dir {} exists and is not a directory",
            dir.display()
        );
    }
    Ok(())
}

impl CampaignCommand {
    /// Create a new campaign command handler
    pub fn new(args: CampaignArgs, global: GlobalArgs) -> Self {
        Self { args, global }
    }

    /// Build CampaignConfig using CampaignConfigBuilder
    fn build_config(&self) -> Result<CampaignConfig> {
        let config = CampaignConfigBuilder::from_args(&self.args)
            .with_global(&self.global)
            .build()?;

        Ok(config)
    }
}

#[async_trait]
impl CommandHandler for CampaignCommand {
    async fn execute(&self) -> Result<()> {
        println!("{}", style("Running campaign...").bold());

        check_output_paths(&self.args)?;

        // 1. Build config from args (includes dates, earnings, everything)
        let config = self
            .build_config()
            .context("Failed to build campaign config")?;

        // Log configuration
        let data_dir_source = if self.global.data_dir.is_some() {
            "CLI argument"
        } else if std::env::var("FINQ_DATA_DIR").is_ok() {
            "FINQ_DATA_DIR env"
        } else {
            "default (~/polygon/data)"
        };

        println!(
            "  Data directory: {} (from {})",
            style(config.data_dir.display()).cyan(),
            style(data_dir_source).dim()
        );

        // Display earnings source configuration
        println!(
            "  Earnings source: {}",
            style(&config.earnings_source).cyan()
        );

        println!("  Symbols: {}", config.symbols.join(", "));
        println!("  Strategy: {:?}", config.strategy);
        println!("  Direction: {:?}", config.trade_direction);
        println!("  Period: {} to {}", config.start_date, config.end_date);
        println!();

        // 2. Create use case via factory
        let use_case = UseCaseFactory::create_campaign(config)?;

        // 3. Execute
        let result = use_case
            .execute()
            .await
            .context("Campaign execution failed")?;

        // 4. Display results
        CampaignOutputHandler::display(&result);

        // 5. Save if requested
        if let Some(ref output) = self.args.output {
            CampaignOutputHandler::save(&result, output)?;
        }

        if let Some(ref output_dir) = self.args.output_dir {
            CampaignOutputHandler::save_detailed(&result, output_dir)?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn args_with(output: Option<PathBuf>, output_dir: Option<PathBuf>) -> CampaignArgs {
        CampaignArgs {
            symbols: vec!["AAPL".into()],
            strategy: "calendar".into(),
            period_policy: None,
            roll_policy: None,
            start: "2025-01-01".into(),
            end: "2025-06-30".into(),
            earnings_file: None,
            entry_time: None,
            exit_time: None,
            entry_days_before: None,
            exit_days_after: None,
            inter_entry_days_after: None,
            inter_exit_days_before: None,
            roll_day: None,
            direction: None,
            output,
            output_dir,
        }
    }

    /// A bad `--output` used to surface only after the whole campaign ran
    #[test]
    fn output_paths_are_checked_before_the_run() {
        let dir = std::env::temp_dir().join(format!("campaign_out_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        assert!(check_output_paths(&args_with(None, None)).is_ok());
        assert!(check_output_paths(&args_with(Some(dir.join("r.json")), None)).is_ok());
        // a directory is not a file
        let err = check_output_paths(&args_with(Some(dir.clone()), None)).unwrap_err();
        assert!(err.to_string().contains("--output"), "{err}");
        // the parent must exist
        let err =
            check_output_paths(&args_with(Some(dir.join("missing/r.json")), None)).unwrap_err();
        assert!(err.to_string().contains("--output"), "{err}");
        // --output-dir may not be an existing file
        let file = dir.join("plain.txt");
        std::fs::write(&file, b"x").unwrap();
        let err = check_output_paths(&args_with(None, Some(file))).unwrap_err();
        assert!(err.to_string().contains("--output-dir"), "{err}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
