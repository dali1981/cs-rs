//! Every `backtest` / `matrix` flag must visibly reach the built configuration,
//! or be listed as a non-config flag. A new flag with no row here fails the test.

use clap::{Args, Parser};

use crate::args::{BacktestArgs, MatrixArgs};
use crate::cli::{Cli, Commands};
use crate::config::BacktestConfigBuilder;

/// Flags consumed by the command handlers, not by the config builder
const NOT_CONFIG: &[&str] = &[
    "conf",
    "output",
    "drops_output",
    "daily_marks_output",
    "vehicles",
    "wing_pct",
    "wing_delta",
    "wing_width_abs",
    "body_pct",
    "body_delta",
    "body_width",
    "signal_name",
    // portfolio sizing: covered by the tests in args/backtest.rs
    "account_equity",
    "sizing_policy",
    "target_risk",
    "risk_measure",
    "daily_marks",
    "option_only",
];

/// (arg id, flags both runs need, flags under test)
type Case = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

const H: &[&str] = &["--hedge"];
const A: &[&str] = &["--attribution"];
const SLOPE: &[&str] = &["--entry-iv-slope"];
const HV: &[&str] = &["--entry-iv-vs-hv"];

const CASES: &[Case] = &[
    ("data_source", &[], &["--data-source", "demo"]),
    (
        "ib_data_dir",
        &["--data-source", "ib"],
        &["--ib-data-dir", "/ib-b"],
    ),
    ("earnings_source", &[], &["--earnings-source", "yahoo"]),
    ("earnings_dir", &[], &["--earnings-dir", "/e"]),
    ("earnings_file", &[], &["--earnings-file", "/f.json"]),
    ("start", &[], &["--start", "2024-01-05"]),
    ("end", &[], &["--end", "2024-02-05"]),
    ("symbols", &[], &["--symbols", "AAPL"]),
    ("pricing_model", &[], &["--pricing-model", "sticky-strike"]),
    ("fill_policy", &[], &["--fill-policy", "density"]),
    (
        "missing_quote_policy",
        &[],
        &["--missing-quote-policy", "opposite-type-parity"],
    ),
    (
        "deep_itm_policy",
        &[],
        &["--deep-itm-policy", "intrinsic-delta-one"],
    ),
    (
        "calendar_arb_policy",
        &[],
        &["--calendar-arb-policy", "reject"],
    ),
    ("vol_model", &[], &["--vol-model", "svi"]),
    (
        "strike_match_mode",
        &[],
        &["--strike-match-mode", "same-delta"],
    ),
    ("no_parallel", &[], &["--no-parallel"]),
    ("entry_time", &[], &["--entry-time", "09:45"]),
    ("exit_time", &[], &["--exit-time", "15:00"]),
    (
        "timing_strategy",
        &[],
        &["--timing-strategy", "cross-earnings"],
    ),
    ("entry_days_before", &[], &["--entry-days-before", "7"]),
    ("exit_days_before", &[], &["--exit-days-before", "2"]),
    ("entry_offset", &[], &["--entry-offset", "2"]),
    ("holding_days", &[], &["--holding-days", "4"]),
    ("exit_days_after", &[], &["--exit-days-after", "2"]),
    ("min_short_dte", &[], &["--min-short-dte", "5"]),
    ("max_short_dte", &[], &["--max-short-dte", "40"]),
    ("min_long_dte", &[], &["--min-long-dte", "20"]),
    ("max_long_dte", &[], &["--max-long-dte", "80"]),
    ("min_exit_dte", &[], &["--min-exit-dte", "4"]),
    ("target_delta", &[], &["--target-delta", "0.3"]),
    ("min_iv_ratio", &[], &["--min-iv-ratio", "1.1"]),
    (
        "min_iv_ratio_basis",
        &["--min-iv-ratio", "1.1"],
        &["--min-iv-ratio-basis", "traded-legs"],
    ),
    ("min_market_cap", &[], &["--min-market-cap", "1B"]),
    ("min_notional", &[], &["--min-notional", "1000"]),
    ("max_option_bar_age", &[], &["--max-option-bar-age", "30"]),
    ("spread", &[], &["--spread", "straddle"]),
    ("selection", &[], &["--selection", "delta"]),
    ("option_type", &[], &["--option-type", "put"]),
    ("delta_range", &[], &["--delta-range", "0.3,0.7"]),
    ("delta_scan_steps", &[], &["--delta-scan-steps", "7"]),
    ("wing_width", &[], &["--wing-width", "3"]),
    ("straddle_entry_days", &[], &["--straddle-entry-days", "6"]),
    ("straddle_exit_days", &[], &["--straddle-exit-days", "2"]),
    ("min_entry_price", &[], &["--min-entry-price", "1"]),
    ("max_entry_price", &[], &["--max-entry-price", "9"]),
    (
        "post_earnings_holding_days",
        &[],
        &["--post-earnings-holding-days", "3"],
    ),
    ("hedge", &[], H),
    ("hedge_strategy", H, &["--hedge-strategy", "time"]),
    (
        "hedge_interval_hours",
        &["--hedge", "--hedge-strategy", "time"],
        &["--hedge-interval-hours", "2"],
    ),
    ("delta_threshold", H, &["--delta-threshold", "0.2"]),
    ("max_rehedges", H, &["--max-rehedges", "3"]),
    (
        "hedge_cost_per_share",
        H,
        &["--hedge-cost-per-share", "0.02"],
    ),
    ("hedge_delta_mode", H, &["--hedge-delta-mode", "entry-hv"]),
    (
        "hv_window",
        &["--hedge", "--hedge-delta-mode", "entry-hv"],
        &["--hv-window", "33"],
    ),
    ("track_realized_vol", H, &["--track-realized-vol"]),
    (
        "hedge_capital_basis",
        H,
        &["--hedge-capital-basis", "average-price"],
    ),
    ("attribution", &[], A),
    (
        "attribution_vol_source",
        A,
        &["--attribution-vol-source", "entry_hv"],
    ),
    (
        "attribution_snapshots",
        A,
        &["--attribution-snapshots", "close_only"],
    ),
    ("entry_iv_slope", &[], SLOPE),
    ("iv_slope_short_dte", SLOPE, &["--iv-slope-short-dte", "9"]),
    ("iv_slope_long_dte", SLOPE, &["--iv-slope-long-dte", "33"]),
    (
        "iv_slope_threshold",
        SLOPE,
        &["--iv-slope-threshold", "0.09"],
    ),
    ("entry_iv_vs_hv", &[], HV),
    ("iv_hv_window", HV, &["--iv-hv-window", "33"]),
    ("iv_hv_ratio", HV, &["--iv-hv-ratio", "1.3"]),
    ("return_basis", &[], &["--return-basis", "max-loss"]),
];

fn resolve(command: &str, flags: &[&str]) -> Result<String, String> {
    let mut argv = vec!["cs", command];
    argv.extend_from_slice(flags);
    for (flag, value) in [("--start", "2024-01-01"), ("--end", "2024-02-01")] {
        if !flags.contains(&flag) {
            argv.extend([flag, value]);
        }
    }
    let cli = Cli::try_parse_from(&argv).map_err(|e| e.to_string())?;
    let builder = match &cli.command {
        Commands::Backtest(args) => BacktestConfigBuilder::from_args(args),
        Commands::Matrix(args) => BacktestConfigBuilder::from_common(&args.common),
        _ => return Err("unexpected command".into()),
    };
    builder
        .without_system_config()
        .build_raw_config()
        .map(|built| format!("{built:?}"))
        .map_err(|e| format!("{e:#}"))
}

#[test]
fn every_run_flag_reaches_the_configuration() {
    let commands = [
        (
            "backtest",
            BacktestArgs::augment_args(clap::Command::new("backtest")),
        ),
        (
            "matrix",
            MatrixArgs::augment_args(clap::Command::new("matrix")),
        ),
    ];
    for (name, command) in commands {
        for arg in command.get_arguments() {
            let mut id = arg.get_id().as_str();
            // matrix's --wing-width shares its id with backtest's strategy flag
            if name == "matrix" && id == "wing_width" {
                id = "wing_width_abs";
            }
            if NOT_CONFIG.contains(&id) {
                continue;
            }
            let (_, base, flags) = CASES
                .iter()
                .find(|case| case.0 == id)
                .unwrap_or_else(|| panic!("{name}: --{id} has no coverage case"));
            let before = resolve(name, base);
            let after = resolve(name, &[*base, *flags].concat());
            assert_ne!(before, after, "{name}: --{id} did not change the config");
            // Rejected as inert under the default ATM selection, which shows it arrived
            if id != "target_delta" {
                assert!(after.is_ok(), "{name}: --{id}: {after:?}");
            }
        }
    }
}

#[test]
fn unknown_data_source_is_rejected_by_clap() {
    for command in ["backtest", "matrix"] {
        let parsed = Cli::try_parse_from([
            "cs",
            command,
            "--start",
            "2024-01-01",
            "--end",
            "2024-02-01",
            "--data-source",
            "bogus",
        ]);
        assert!(parsed.is_err(), "{command} accepted --data-source bogus");
    }
}
