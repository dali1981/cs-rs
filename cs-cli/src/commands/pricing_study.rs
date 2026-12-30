//! Pricing study command handler

use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use chrono::{Duration, NaiveDate, NaiveTime};
use console::style;
use cs_analytics::PricingModel;

use super::CommandHandler;
use crate::args::{GlobalArgs, PricingStudyArgs};
use crate::cli_args::{CliOverrides, CliPricing};
use crate::config::load_app_config;
use cs_studies::pricing_study::{Row, StudyConfig};

/// Runs the strategy-free pricing study and writes its rows to CSV
pub struct PricingStudyCommand {
    args: PricingStudyArgs,
    global: GlobalArgs,
}

impl PricingStudyCommand {
    pub fn new(args: PricingStudyArgs, global: GlobalArgs) -> Self {
        Self { args, global }
    }

    fn config(&self, pricing_model: PricingModel) -> Result<StudyConfig> {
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
            pricing_model,
            merge_types: a.merge_types,
        })
    }
}

#[async_trait]
impl CommandHandler for PricingStudyCommand {
    async fn execute(&self) -> Result<()> {
        let overrides = CliOverrides {
            pricing: Some(CliPricing {
                model: self.args.pricing_model.map(Into::into),
                ..Default::default()
            }),
            ..Default::default()
        };
        let app_config = load_app_config(&self.global, &self.args.conf, overrides)?;
        let cfg = self.config(app_config.pricing.model)?;
        let data_source = self
            .args
            .data_source
            .into_data_source_config(app_config.paths.data_dir, self.args.ib_data_dir.clone())?;

        println!("{}", style("Pricing study").bold().cyan());
        println!("Data source: {:?}", data_source);
        println!("Pricing model: {:?}", cfg.pricing_model);
        let (rows, counts) = cs_app::run_pricing_study(&cfg, &data_source).await?;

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
