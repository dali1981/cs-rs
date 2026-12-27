//! Boundary tests for the single `BacktestConfig` application boundary.
//!
//! Verifies that:
//! 1. `BacktestConfigBuilder::build` is deterministic and returns
//!    `(BacktestConfig, DataSourceConfig, EarningsSourceConfig)` separately.
//! 2. `BacktestConfig` carries zero infrastructure fields (`data_dir`,
//!    `data_source`, `earnings_source`), even when CLI `--data-dir` is given.
//! 3. `RecordedRunConfig` flattens `BacktestConfig` beside top-level
//!    `data_source` and `earnings_source` without a nested `config` or
//!    top-level `data_dir`.
//! 4. Invalid dates and unsupported spread/selection combinations fail loudly.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::Parser;
use cs_app::{DataSourceConfig, EarningsSourceConfig, RecordedRunConfig};
use cs_backtest::{BacktestConfig, ConfigError, SelectionType, SpreadType};
use cs_cli::args::GlobalArgs;
use cs_cli::cli::{Cli, Commands};
use cs_cli::config::{validate_run_input, BacktestConfigBuilder};

struct TempDir(PathBuf);

impl TempDir {
    fn non_empty(label: &str) -> Self {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "cs_s04_boundary_{label}_{}_{ts}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("marker.txt"), b"ok").unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn parse_backtest_args(extra: &[&str]) -> cs_cli::args::BacktestArgs {
    let mut argv = vec!["cs", "backtest"];
    argv.extend_from_slice(extra);
    match Cli::try_parse_from(argv).unwrap().command {
        Commands::Backtest(args) => args,
        _ => panic!("expected backtest command"),
    }
}

#[test]
fn backtest_config_builder_is_deterministic_and_separates_infra() {
    let data_dir = TempDir::non_empty("det_data");
    let earnings_dir = TempDir::non_empty("det_earnings");
    let data_str = data_dir.0.to_str().unwrap();
    let earnings_str = earnings_dir.0.to_str().unwrap();
    let args = parse_backtest_args(&[
        "--start",
        "2024-08-14",
        "--end",
        "2024-08-28",
        "--spread",
        "straddle",
        "--symbols",
        "NVDA",
        "--min-market-cap",
        "100B",
        "--straddle-entry-days",
        "6",
        "--straddle-exit-days",
        "2",
        "--earnings-dir",
        earnings_str,
    ]);
    let global = GlobalArgs {
        data_dir: Some(PathBuf::from(data_str)),
        verbose: false,
        no_system_config: true,
    };

    let (cfg1, ds1, es1) = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .build()
        .unwrap();
    let (cfg2, ds2, es2) = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .build()
        .unwrap();

    assert_eq!(cfg1.start_date, cfg2.start_date);
    assert_eq!(cfg1.end_date, cfg2.end_date);
    assert_eq!(cfg1.spread, SpreadType::Straddle);
    assert_eq!(cfg1.spread, cfg2.spread);
    assert_eq!(cfg1.selection_strategy, SelectionType::ATM);
    assert_eq!(cfg1.symbols, Some(vec!["NVDA".to_string()]));
    assert_eq!(cfg1.symbols, cfg2.symbols);
    assert_eq!(cfg1.min_market_cap, Some(100_000_000_000));
    assert_eq!(cfg1.straddle_entry_days, 6);
    assert_eq!(cfg1.straddle_exit_days, 2);
    assert_eq!(ds1, ds2);
    assert_eq!(es1, es2);
    assert_eq!(ds1, DataSourceConfig::for_data_dir(data_dir.0.clone()));
    assert!(!es1.is_file());
}

#[test]
fn built_backtest_config_carries_zero_infrastructure_fields() {
    let data_dir = TempDir::non_empty("zero_infra_data");
    let earnings_dir = TempDir::non_empty("zero_infra_earnings");
    let args = parse_backtest_args(&[
        "--start",
        "2024-08-14",
        "--end",
        "2024-08-28",
        "--earnings-dir",
        earnings_dir.0.to_str().unwrap(),
    ]);
    let global = GlobalArgs {
        data_dir: Some(data_dir.0.clone()),
        verbose: false,
        no_system_config: true,
    };

    let (config, _data_source, _earnings_source) = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .build()
        .unwrap();

    let value = serde_json::to_value(&config).unwrap();
    assert!(value.get("data_dir").is_none(), "{value}");
    assert!(value.get("data_source").is_none(), "{value}");
    assert!(value.get("earnings_source").is_none(), "{value}");
}

#[test]
fn recorded_run_config_flattens_backtest_config_beside_infra() {
    let data_dir = TempDir::non_empty("recorded_data");
    let earnings_dir = TempDir::non_empty("recorded_earnings");
    let args = parse_backtest_args(&[
        "--start",
        "2024-08-14",
        "--end",
        "2024-08-28",
        "--spread",
        "calendar",
        "--earnings-dir",
        earnings_dir.0.to_str().unwrap(),
    ]);
    let global = GlobalArgs {
        data_dir: Some(data_dir.0.clone()),
        verbose: false,
        no_system_config: true,
    };

    let (config, data_source, earnings_source) = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .build()
        .unwrap();
    let recorded = RecordedRunConfig {
        data_source: data_source.clone(),
        earnings_source: earnings_source.clone(),
        config: config.clone(),
    };

    let value = serde_json::to_value(&recorded).unwrap();
    assert_eq!(value["data_source"]["provider"], "finq");
    assert_eq!(
        value["data_source"]["data_dir"],
        data_dir.0.to_str().unwrap()
    );
    assert_eq!(value["earnings_source"]["type"], "provider");
    assert!(value.get("config").is_none(), "{value}");
    assert!(value.get("data_dir").is_none(), "{value}");
    assert_eq!(value["start_date"], "2024-08-14");
    assert_eq!(value["end_date"], "2024-08-28");

    let round_trip: RecordedRunConfig = serde_json::from_value(value).unwrap();
    assert_eq!(round_trip.data_source, data_source);
    assert_eq!(round_trip.earnings_source, earnings_source);
    assert_eq!(round_trip.config.start_date, config.start_date);
    assert_eq!(round_trip.config.spread, config.spread);
}

#[test]
fn builder_rejects_invalid_dates_and_unsupported_spread_options() {
    let data_dir = TempDir::non_empty("reject_data");
    let earnings_dir = TempDir::non_empty("reject_earnings");
    let global = GlobalArgs {
        data_dir: Some(data_dir.0.clone()),
        verbose: false,
        no_system_config: true,
    };

    let bad_dates = parse_backtest_args(&[
        "--start",
        "2024-08-28",
        "--end",
        "2024-08-14",
        "--earnings-dir",
        earnings_dir.0.to_str().unwrap(),
    ]);
    let err = BacktestConfigBuilder::from_args(&bad_dates)
        .without_system_config()
        .with_global(&global)
        .build()
        .unwrap_err();
    assert!(format!("{err:#}").contains("Invalid date range"), "{err:#}");

    let bad_cfg = BacktestConfig {
        start_date: chrono::NaiveDate::from_ymd_opt(2024, 8, 14).unwrap(),
        end_date: chrono::NaiveDate::from_ymd_opt(2024, 8, 28).unwrap(),
        spread: SpreadType::Straddle,
        selection_strategy: SelectionType::Delta,
        ..BacktestConfig::default()
    };
    assert!(matches!(
        bad_cfg.validate(),
        Err(ConfigError::UnsupportedForSpread {
            field: "selection_type",
            ..
        })
    ));

    let bad_span = BacktestConfig {
        start_date: chrono::NaiveDate::from_ymd_opt(2024, 8, 28).unwrap(),
        end_date: chrono::NaiveDate::from_ymd_opt(2024, 8, 14).unwrap(),
        ..BacktestConfig::default()
    };
    let ds = DataSourceConfig::for_data_dir(data_dir.0.clone());
    let es = EarningsSourceConfig::provider(Default::default(), earnings_dir.0.clone());
    assert!(validate_run_input(&bad_span, &ds, &es).is_err());

    let bad_spread_args = parse_backtest_args(&[
        "--start",
        "2024-08-14",
        "--end",
        "2024-08-28",
        "--spread",
        "straddle",
        "--selection",
        "delta",
        "--earnings-dir",
        earnings_dir.0.to_str().unwrap(),
    ]);
    let err = BacktestConfigBuilder::from_args(&bad_spread_args)
        .without_system_config()
        .with_global(&global)
        .build()
        .unwrap_err();
    assert!(
        format!("{err:#}").contains("Invalid backtest configuration"),
        "{err:#}"
    );
}
