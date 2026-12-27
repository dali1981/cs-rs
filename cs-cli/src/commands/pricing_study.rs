//! Pricing study command handler

use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use chrono::{Duration, NaiveDate, NaiveTime};
use console::style;

use super::CommandHandler;
use crate::args::{GlobalArgs, PricingStudyArgs};
use cs_app::{DataSourceConfig, RepositoryFactory};
use cs_studies::pricing_study::{self, Row, StudyConfig};

/// Runs the strategy-free pricing study and writes its rows to CSV
pub struct PricingStudyCommand {
    args: PricingStudyArgs,
    global: GlobalArgs,
}

impl PricingStudyCommand {
    pub fn new(args: PricingStudyArgs, global: GlobalArgs) -> Self {
        Self { args, global }
    }

    fn config(&self) -> Result<StudyConfig> {
        let a = &self.args;
        let date = |s: &str| {
            NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .with_context(|| format!("Invalid date {s}, use YYYY-MM-DD"))
        };
        let times = a
            .times
            .iter()
            .map(|s| {
                NaiveTime::parse_from_str(s, "%H:%M")
                    .with_context(|| format!("Invalid time {s}, use HH:MM"))
            })
            .collect::<Result<Vec<_>>>()?;
        if a.every_n_days == 0
            || a.contracts == 0
            || a.window_minutes <= 0
            || a.horizon_minutes <= 0
        {
            bail!("--every-n-days, --contracts, --window-minutes and --horizon-minutes must be positive");
        }
        Ok(StudyConfig {
            symbols: a.symbols.clone(),
            start: date(&a.start)?,
            end: date(&a.end)?,
            every_n_days: a.every_n_days,
            times,
            contracts_per_sample: a.contracts,
            window: Duration::minutes(a.window_minutes),
            horizon: Duration::minutes(a.horizon_minutes),
            pricing_model: a.pricing_model.into(),
            merge_types: a.merge_types,
        })
    }
}

#[async_trait]
impl CommandHandler for PricingStudyCommand {
    async fn execute(&self) -> Result<()> {
        let cfg = self.config()?;
        let data_dir = self
            .global
            .data_dir
            .clone()
            .context("Data directory not specified. Use --data-dir or set FINQ_DATA_DIR")?;

        println!("{}", style("Pricing study").bold().cyan());
        let data_source = DataSourceConfig::for_data_dir(data_dir);
        // The age bound is not used: the study reads the day's bars and applies its own window
        let (options, equity) =
            RepositoryFactory::create_market_data_repos(&data_source, Duration::minutes(15))?;

        let (rows, counts) = pricing_study::run(&cfg, options.as_ref(), equity.as_ref()).await?;

        let mut csv = String::from(Row::CSV_HEADER);
        csv.push('\n');
        for row in &rows {
            csv.push_str(&row.csv_line());
            csv.push('\n');
        }
        std::fs::write(&self.args.output, csv)
            .with_context(|| format!("Writing {}", self.args.output.display()))?;

        println!(
            "{} rows from {} samples ({} symbol-days read, {} missing; {} without spot, {} without surface) -> {}",
            rows.len(),
            counts.samples,
            counts.days_read,
            counts.days_missing,
            counts.samples_without_spot,
            counts.samples_without_surface,
            self.args.output.display()
        );
        Ok(())
    }
}
