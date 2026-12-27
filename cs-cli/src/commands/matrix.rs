//! Shared-snapshot multi-vehicle matrix command handler.

use std::collections::HashMap;

use anyhow::{Context, Result};
use async_trait::async_trait;
use console::style;
use cs_backtest::MatrixBacktestResult;
use cs_domain::{HasAccounting, ReturnBasis, TradingPeriodSpec};
use cs_strategy::{RuleEvaluator, SignalSpec, TimingStrategy};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use tabled::{Table, Tabled};

use super::CommandHandler;
use crate::args::{GlobalArgs, MatrixArgs};
use crate::config::{validate_run_input, BacktestConfigBuilder};
use crate::mapping::map_config_to_command;
use crate::output;
use cs_app::UseCaseFactory;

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

fn infer_signal_name(spec: &TradingPeriodSpec) -> String {
    match spec {
        TradingPeriodSpec::PreEarnings {
            entry_days_before,
            exit_days_before,
            ..
        } => format!("pre-earnings-{entry_days_before}-{exit_days_before}"),
        TradingPeriodSpec::CrossEarnings {
            entry_days_before,
            exit_days_after,
            ..
        } => format!("cross-earnings-{entry_days_before}-{exit_days_after}"),
        TradingPeriodSpec::PostEarnings {
            entry_offset,
            holding_days,
            ..
        } => format!("post-earnings-{entry_offset}-{holding_days}"),
        TradingPeriodSpec::FixedDates {
            entry_date,
            exit_date,
            ..
        } => format!("fixed-dates-{entry_date}-{exit_date}"),
        TradingPeriodSpec::HoldingPeriod {
            entry_date,
            holding_days,
            ..
        } => format!("holding-period-{entry_date}-{holding_days}"),
    }
}

fn print_summary_table(result: &MatrixBacktestResult) {
    let mut drop_counts: HashMap<&str, usize> = HashMap::new();
    for (vehicle_id, _) in &result.dropped_events {
        *drop_counts.entry(vehicle_id.as_str()).or_insert(0) += 1;
    }

    let rows: Vec<VehicleSummaryRow> = result
        .vehicles
        .iter()
        .map(|vehicle_id| {
            let trades: Vec<_> = result
                .results
                .iter()
                .filter(|r| &r.vehicle_id == vehicle_id)
                .collect();
            let n = trades.len();
            let wins = trades
                .iter()
                .filter(|r| r.total_pnl_with_hedge.unwrap_or(r.pnl) > Decimal::ZERO)
                .count();
            let total_pnl: Decimal = trades
                .iter()
                .map(|r| r.total_pnl_with_hedge.unwrap_or(r.pnl))
                .sum();
            let mean_pnl = (n > 0).then(|| total_pnl / Decimal::from(n));
            let ret_vals: Vec<f64> = trades
                .iter()
                .filter_map(|r| {
                    let denom = r.return_basis_value_with(
                        ReturnBasis::CapitalRequired,
                        result.hedge_capital_basis,
                        result.hedge_margin_rate,
                    )?;
                    if denom <= Decimal::ZERO {
                        return None;
                    }
                    let pnl = r.total_pnl_with_hedge.unwrap_or(r.pnl);
                    (pnl / denom * Decimal::from(100)).to_f64()
                })
                .collect();
            let mean_ret = if ret_vals.is_empty() {
                None
            } else {
                Some(ret_vals.iter().sum::<f64>() / ret_vals.len() as f64)
            };
            let all_print = trades
                .iter()
                .filter(|r| {
                    r.n_legs > 0
                        && usize::from(r.entry_leg_sources.print) == r.n_legs
                        && usize::from(r.exit_leg_sources.print) == r.n_legs
                })
                .count();
            let arb = trades.iter().filter(|r| r.has_static_arb_violation).count();
            let dte0 = trades.iter().filter(|r| r.is_0dte_exit).count();
            let drops = drop_counts.get(vehicle_id.as_str()).copied().unwrap_or(0);

            VehicleSummaryRow {
                vehicle: vehicle_id.clone(),
                n,
                win_pct: if n > 0 {
                    format!("{:.1}%", wins as f64 / n as f64 * 100.0)
                } else {
                    "n/a".to_string()
                },
                total_pnl: format!("${total_pnl:.2}"),
                mean_pnl: match mean_pnl {
                    Some(m) => format!("${m:.2}"),
                    None => "n/a".to_string(),
                },
                mean_ret_pct: output::or_na(mean_ret, 2, "%"),
                all_print,
                arb,
                dte0,
                drops,
            }
        })
        .collect();

    println!("{}", style("Matrix Results:").bold().green());
    println!("  Signal: {}", style(&result.signal_name).cyan());
    println!(
        "  Opportunities: {} | Executed: {} | Dropped: {}",
        result.total_opportunities,
        result.results.len(),
        result.dropped_events.len()
    );
    let degraded = result.degraded_enrichment_counts();
    if !degraded.is_empty() {
        let summary = degraded
            .iter()
            .map(|(tag, count)| format!("{tag}={count}"))
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "  {}",
            style(format!(
                "Degraded enrichments ({} trade(s)): {summary}",
                result.degraded_trade_count()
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
            output::structured_df::validate_output_extension(output_path, "--output")?;
        }
        if let Some(ref drops_path) = self.args.drops_output {
            output::check_parent_dir(drops_path, "--drops-output")?;
            output::structured_df::validate_output_extension(drops_path, "--drops-output")?;
        }
        if let Some(ref marks_path) = self.args.daily_marks_output {
            output::check_parent_dir(marks_path, "--daily-marks-output")?;
            output::structured_df::validate_output_extension(marks_path, "--daily-marks-output")?;
        }

        let bt_args = self.args.to_backtest_args();
        let mut builder = BacktestConfigBuilder::from_args(&bt_args)
            .with_global(&self.global)
            .with_default_min_exit_dte(1)
            .with_config_files(&self.args.conf)?;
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

        let timing_spec = config
            .timing_spec()
            .map_err(|e| anyhow::anyhow!("Invalid timing strategy configuration: {e}"))?;
        config
            .validate_for_matrix_vehicles(&vehicles)
            .context("Invalid matrix configuration")?;

        let rules_cfg = config
            .build_rules_config()
            .context("Failed to build signal rules")?;
        let signal_name = self
            .args
            .signal_name
            .clone()
            .unwrap_or_else(|| infer_signal_name(&timing_spec));
        let signal = SignalSpec::new(
            signal_name,
            TimingStrategy::for_earnings(config.timing),
            RuleEvaluator::new(rules_cfg),
        );

        let command = map_config_to_command(&config);
        validate_run_input(&command, &data_source, &earnings_source)
            .context("Matrix input validation failed")?;

        println!(
            "  Period: {} to {}",
            command.period.start_date, command.period.end_date
        );
        println!("  Signal: {}", style(&signal.name).cyan());
        println!("  Vehicles ({}): {}", vehicles.len(), self.args.vehicles);
        println!(
            "  Wing sizing: {:?}",
            vehicles.first().map(|v| v.wing_width)
        );
        if let Some(bw) = vehicles.iter().find_map(|v| v.body_width) {
            println!("  Body sizing: {:?}", bw);
        }
        println!(
            "  Min exit DTE: {}",
            command.strategy.selection.min_exit_dte
        );
        println!("  Earnings source: {}", style(&earnings_source).cyan());
        println!();

        let use_case =
            UseCaseFactory::create_matrix_backtest(command, &data_source, &earnings_source)?;

        let result = use_case
            .execute_vehicle_matrix(&signal, &vehicles)
            .await
            .context("Matrix execution failed")?;

        print_summary_table(&result);

        if let Some(ref output_path) = self.args.output {
            output::structured_df::save_matrix_result(&result, output_path).with_context(|| {
                format!("Failed to save matrix output to {}", output_path.display())
            })?;
            println!(
                "  Saved matrix results to {}",
                style(output_path.display()).cyan()
            );
        }

        if let Some(ref drops_path) = self.args.drops_output {
            output::structured_df::save_matrix_drops(&result.dropped_events, drops_path)
                .with_context(|| {
                    format!("Failed to save matrix drops to {}", drops_path.display())
                })?;
            println!(
                "  Saved matrix drops to {}",
                style(drops_path.display()).cyan()
            );
        }

        if let Some(ref marks_path) = self.args.daily_marks_output {
            output::structured_df::write_daily_marks_parquet(&result, marks_path).with_context(
                || format!("Failed to save daily marks to {}", marks_path.display()),
            )?;
            println!(
                "  Saved daily marks to {}",
                style(marks_path.display()).cyan()
            );
        }

        Ok(())
    }
}
