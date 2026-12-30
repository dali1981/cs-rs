//! One signal across two payoff vehicles, saved as an artifact, read back and evaluated.
//!
//! From the workspace root (or with `DEMO_FIXTURES_DIR` set):
//! `cargo run --no-default-features -p cs-app --example run_matrix_and_evaluate`

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context, Result};
use chrono::NaiveDate;
use cs_app::artifacts::{read_matrix_snapshots, save_matrix_result};
use cs_app::{run_matrix, DataSourceConfig, EarningsSourceConfig, DEFAULT_MATRIX_MIN_EXIT_DTE};
use cs_backtest::investment::PureSignalEvaluator;
use cs_backtest::{BacktestConfig, SpreadType};
use cs_domain::investment::PureSignalConfig;
use cs_domain::{TimingConfig, TradeSelectionCriteria, WingWidthSpec};
use cs_strategy::VehicleSpec;

/// Removes the artifact when dropped, on success and on error
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        // The file is absent when saving it failed
        let _ = std::fs::remove_file(&self.0);
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    // The setup of configs/demo.toml
    let config = BacktestConfig {
        start_date: NaiveDate::from_ymd_opt(2024, 8, 14).context("start date")?,
        end_date: NaiveDate::from_ymd_opt(2024, 8, 28).context("end date")?,
        symbols: Some(vec!["NVDA".to_string()]),
        spread: SpreadType::Straddle,
        straddle_entry_days: 6,
        straddle_exit_days: 2,
        timing: TimingConfig {
            entry_hour: 14,
            entry_minute: 30,
            exit_hour: 14,
            exit_minute: 30,
        },
        selection: TradeSelectionCriteria {
            min_short_dte: 5,
            max_short_dte: 45,
            min_exit_dte: DEFAULT_MATRIX_MIN_EXIT_DTE,
            ..TradeSelectionCriteria::default()
        },
        parallel: false,
        ..BacktestConfig::default()
    };

    let vehicles = ["straddle-long", "straddle-short"]
        .into_iter()
        .map(|token| {
            let wing = WingWidthSpec::pct_of_spot(0.05)?;
            VehicleSpec::parse_for_schedule(token, wing, None, &config.expiry_schedule())
        })
        .collect::<Result<Vec<_>, String>>()
        .map_err(anyhow::Error::msg)?;

    let matrix = run_matrix(
        config,
        &vehicles,
        None,
        &DataSourceConfig::Demo,
        &EarningsSourceConfig::Demo,
    )
    .await?;

    let artifact = TempFile(
        std::env::temp_dir().join(format!("cs_example_matrix_{}.parquet", std::process::id())),
    );
    save_matrix_result(&matrix, &artifact.0)?;
    let snapshots = read_matrix_snapshots(&artifact.0, None, None)?;
    anyhow::ensure!(!snapshots.is_empty(), "no trade on the demo fixtures");

    let summary = matrix.summary();
    println!(
        "signal {}: {} opportunities, {} executed, {} dropped",
        summary.signal_name,
        summary.total_opportunities,
        summary.executed_trades,
        summary.dropped_trades
    );

    let mut by_vehicle = BTreeMap::<_, Vec<_>>::new();
    for snapshot in snapshots {
        by_vehicle
            .entry(snapshot.vehicle_id.clone())
            .or_default()
            .push(snapshot);
    }
    for stream in by_vehicle.values() {
        let report =
            PureSignalEvaluator.evaluate_snapshots(stream, &PureSignalConfig::default())?;
        let mean = report
            .min_capital_dist
            .as_ref()
            .map_or_else(|| "n/a".to_string(), |dist| dist.mean.to_string());
        println!(
            "{} / {}: {} trades, {} clean, mean return on minimum capital {mean}",
            report.signal_name,
            report.vehicle_id,
            report.hygiene_audit.total_trades,
            report.hygiene_audit.clean_trades,
        );
    }
    Ok(())
}
