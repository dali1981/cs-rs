//! Shared-snapshot multi-vehicle matrix command handler.

use anyhow::{Context, Result};
use async_trait::async_trait;
use console::style;
use cs_backtest::MatrixBacktestResult;
use tabled::{Table, Tabled};

use cs_app::artifacts;

use super::CommandHandler;
use crate::args::{GlobalArgs, MatrixArgs};
use crate::config::{validate_run_input, BacktestConfigBuilder};
use crate::output;

/// Thin composition-root handler for `cs matrix`.
pub struct MatrixCommand {
    args: MatrixArgs,
    global: GlobalArgs,
}

impl MatrixCommand {
    pub fn new(args: MatrixArgs, global: GlobalArgs) -> Self {
        Self { args, global }
    }
}

#[derive(Tabled)]
struct VehicleSummaryRow {
    #[tabled(rename = "Vehicle")]
    vehicle: String,
    #[tabled(rename = "N")]
    n: usize,
    #[tabled(rename = "Win%")]
    win_pct: String,
    #[tabled(rename = "Total P&L")]
    total_pnl: String,
    #[tabled(rename = "Mean P&L")]
    mean_pnl: String,
    #[tabled(rename = "Mean Ret%")]
    mean_ret_pct: String,
    #[tabled(rename = "All Print")]
    all_print: usize,
    #[tabled(rename = "Arb")]
    arb: usize,
    #[tabled(rename = "0DTE")]
    dte0: usize,
    #[tabled(rename = "Drops")]
    drops: usize,
}

fn print_summary_table(result: &MatrixBacktestResult) {
    let summary = result.summary();
    let rows: Vec<VehicleSummaryRow> = summary
        .vehicles
        .iter()
        .map(|v| VehicleSummaryRow {
            vehicle: v.vehicle_id.clone(),
            n: v.n,
            win_pct: match v.win_rate {
                Some(rate) => format!("{:.1}%", rate * 100.0),
                None => "n/a".to_string(),
            },
            total_pnl: format!("${:.2}", v.total_pnl),
            mean_pnl: match v.mean_pnl {
                Some(m) => format!("${m:.2}"),
                None => "n/a".to_string(),
            },
            mean_ret_pct: output::or_na(v.mean_return_pct, 2, "%"),
            all_print: v.all_print,
            arb: v.arb_violations,
            dte0: v.dte0_exits,
            drops: v.drops,
        })
        .collect();

    println!("{}", style("Matrix Results:").bold().green());
    println!("  Signal: {}", style(&summary.signal_name).cyan());
    println!(
        "  Opportunities: {} | Executed: {} | Dropped: {}",
        summary.total_opportunities, summary.executed_trades, summary.dropped_trades
    );
    let degraded = &summary.degraded_enrichments;
    if !degraded.is_empty() {
        let counts = degraded
            .iter()
            .map(|(tag, count)| format!("{tag}={count}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "  {}",
            style(format!(
                "Degraded enrichments ({} trade(s)): {counts}",
                summary.degraded_trade_count
            ))
            .yellow()
        );
    }
    println!("{}", Table::new(rows));
}

#[async_trait]
impl CommandHandler for MatrixCommand {
    async fn execute(&self) -> Result<()> {
        println!("{}", style("Running vehicle matrix...").bold());

        if let Some(ref output_path) = self.args.output {
            output::check_parent_dir(output_path, "--output")?;
            artifacts::validate_output_extension(output_path, "--output")?;
        }
        if let Some(ref drops_path) = self.args.drops_output {
            output::check_parent_dir(drops_path, "--drops-output")?;
            artifacts::validate_output_extension(drops_path, "--drops-output")?;
        }
        if let Some(ref marks_path) = self.args.daily_marks_output {
            output::check_parent_dir(marks_path, "--daily-marks-output")?;
            artifacts::validate_output_extension(marks_path, "--daily-marks-output")?;
        }

        let mut builder = BacktestConfigBuilder::from_common(&self.args.common)
            .with_global(&self.global)
            .with_env_earnings_dir(BacktestConfigBuilder::env_earnings_dir())
            .with_default_min_exit_dte(cs_app::DEFAULT_MATRIX_MIN_EXIT_DTE)
            .with_config_files(&self.args.common.conf)?;
        if self.global.no_system_config {
            builder = builder.without_system_config();
        }
        let (mut config, data_source, earnings_source) = builder
            .build_raw_config()
            .context("Failed to load matrix configuration")?;
        if self.args.daily_marks_output.is_some() {
            config.capture_daily_marks = true;
        }
        let vehicles = self
            .args
            .parse_vehicles_for_schedule(&config.expiry_schedule())?;

        let signal =
            cs_app::resolve_matrix_signal(&config, &vehicles, self.args.signal_name.clone())?;

        validate_run_input(&config, &data_source, &earnings_source)
            .context("Matrix input validation failed")?;

        println!("  Period: {} to {}", config.start_date, config.end_date);
        println!("  Signal: {}", style(&signal.name).cyan());
        println!("  Vehicles ({}): {}", vehicles.len(), self.args.vehicles);
        println!(
            "  Wing sizing: {:?}",
            vehicles.first().map(|v| v.wing_width)
        );
        if let Some(bw) = vehicles.iter().find_map(|v| v.body_width) {
            println!("  Body sizing: {:?}", bw);
        }
        println!("  Min exit DTE: {}", config.selection.min_exit_dte);
        println!("  Earnings source: {}", style(&earnings_source).cyan());
        println!();

        let result = cs_app::run_matrix(
            config,
            &vehicles,
            Some(signal.name),
            &data_source,
            &earnings_source,
        )
        .await?;

        print_summary_table(&result);

        if let Some(ref output_path) = self.args.output {
            artifacts::save_matrix_result(&result, output_path).with_context(|| {
                format!("Failed to save matrix output to {}", output_path.display())
            })?;
            println!(
                "  Saved matrix results to {}",
                style(output_path.display()).cyan()
            );
        }

        if let Some(ref drops_path) = self.args.drops_output {
            artifacts::save_matrix_drops(&result.dropped_events, drops_path).with_context(
                || format!("Failed to save matrix drops to {}", drops_path.display()),
            )?;
            println!(
                "  Saved matrix drops to {}",
                style(drops_path.display()).cyan()
            );
        }

        if let Some(ref marks_path) = self.args.daily_marks_output {
            artifacts::write_daily_marks(&result, marks_path).with_context(|| {
                format!("Failed to save daily marks to {}", marks_path.display())
            })?;
            println!(
                "  Saved daily marks to {}",
                style(marks_path.display()).cyan()
            );
        }

        Ok(())
    }
}
