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

use crate::args::GlobalArgs;
use crate::cli::{Cli, Commands};
use crate::cli_args::CliOverrides;
use crate::config::app::load_config_with_system;
use crate::config::{validate_run_input, BacktestConfigBuilder};
use clap::Parser;
use cs_app::{DataSourceConfig, EarningsSourceConfig, RecordedRunConfig};
use cs_backtest::{BacktestConfig, ConfigError, SelectionType, SpreadType};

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

fn parse_backtest_args(extra: &[&str]) -> crate::args::BacktestArgs {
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

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

#[test]
fn all_committed_configs_load_cleanly() {
    let paths: Vec<PathBuf> = fs::read_dir(repo_root().join("configs"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    assert!(!paths.is_empty(), "no configs/*.toml found");
    for path in paths {
        load_config_with_system(None, std::slice::from_ref(&path), CliOverrides::default())
            .and_then(|config| config.to_backtest_config())
            .unwrap_or_else(|e| panic!("{}: {e:#}", path.display()));
    }
}

/// Every `cs` command in a fenced block of the docs must parse with the real CLI.
#[test]
fn documented_cli_commands_parse_cleanly() {
    let mut parsed = 0;
    let mut broken = Vec::new();
    for doc in [
        "README.md",
        "configs/README.md",
        "docs/execution_paths.md",
        "docs/ARCHITECTURE_AND_RUN_SPEC.md",
    ] {
        let text = fs::read_to_string(repo_root().join(doc)).unwrap();
        // odd chunks of a split on the fence marker are the fenced blocks
        for block in text.split("```").skip(1).step_by(2) {
            for command in block.replace("\\\n", " ").lines() {
                let command = command.split('#').next().unwrap_or_default().trim();
                let args = if let Some(args) = command.strip_prefix("./target/release/cs ") {
                    args
                } else if let Some((cargo, args)) = command
                    .strip_prefix("cargo run")
                    .and_then(|rest| rest.split_once(" -- "))
                {
                    if !cargo.contains("-p cs-cli") {
                        broken.push(format!("{doc}: ambiguous binary: {command}"));
                    }
                    args
                } else {
                    continue;
                };
                parsed += 1;
                if let Err(e) =
                    Cli::try_parse_from(["cs"].into_iter().chain(args.split_whitespace()))
                {
                    broken.push(format!("{doc}: {command}\n{e}"));
                }
            }
        }
    }
    assert!(parsed >= 4, "only {parsed} documented commands found");
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
