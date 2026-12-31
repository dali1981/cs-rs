use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::args::{
    AttributionArgs, BacktestArgs, CommonRunArgs, DataSourceArg, GlobalArgs, HedgingArgs,
    MetricsArgs, RulesArgs, SelectionArgs, StrategyArgs, TimingArgs,
};
use crate::config::BacktestConfigBuilder;

fn unique_test_path(name: &str) -> PathBuf {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("dal154_builder_{name}_{ts}"))
}

fn minimal_backtest_args(conf: Vec<PathBuf>) -> BacktestArgs {
    BacktestArgs {
        portfolio: Default::default(),
        output: None,
        common: CommonRunArgs {
            conf,
            data_source: DataSourceArg::Finq,
            ib_data_dir: None,
            earnings_source: None,
            earnings_dir: None,
            earnings_file: None,
            start: "2024-01-01".to_string(),
            end: "2024-02-01".to_string(),
            symbols: None,
            pricing_model: None,
            fill_policy: None,
            missing_quote_policy: None,
            deep_itm_policy: None,
            calendar_arb_policy: None,
            vol_model: None,
            strike_match_mode: None,
            no_parallel: false,
            timing: TimingArgs {
                entry_time: None,
                exit_time: None,
                timing_strategy: None,
                entry_days_before: None,
                exit_days_before: None,
                entry_offset: None,
                holding_days: None,
                exit_days_after: None,
            },
            selection: SelectionArgs {
                min_short_dte: None,
                max_short_dte: None,
                min_long_dte: None,
                max_long_dte: None,
                min_exit_dte: None,
                target_delta: None,
                min_iv_ratio: None,
                min_iv_ratio_basis: None,
                min_market_cap: None,
                min_notional: None,
                max_option_bar_age: None,
            },
            hedging: HedgingArgs {
                hedge: false,
                hedge_strategy: None,
                hedge_interval_hours: None,
                delta_threshold: None,
                max_rehedges: None,
                hedge_cost_per_share: None,
                hedge_delta_mode: None,
                hv_window: None,
                track_realized_vol: false,
                hedge_capital_basis: None,
            },
            attribution: AttributionArgs {
                attribution: false,
                attribution_vol_source: None,
                attribution_snapshots: None,
            },
            rules: RulesArgs::default(),
            metrics: MetricsArgs::default(),
        },
        strategy: StrategyArgs {
            spread: None,
            selection: None,
            option_type: None,
            delta_range: None,
            delta_scan_steps: None,
            wing_width: None,
            straddle_entry_days: None,
            straddle_exit_days: None,
            min_entry_price: None,
            max_entry_price: None,
            post_earnings_holding_days: None,
        },
    }
}

#[test]
fn build_raw_config_rejects_unknown_cost_model() {
    let conf_path = unique_test_path("unknown_cost_model.toml");
    fs::write(
        &conf_path,
        r#"
[trading_costs]
model = "not_a_real_model"
"#,
    )
    .unwrap();

    let args = minimal_backtest_args(vec![conf_path.clone()]);
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };

    let result = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&args.common.conf)
        .unwrap()
        .build_raw_config();

    assert!(result.is_err(), "expected unknown cost model to fail");
    let err_msg = format!("{:#}", result.unwrap_err());
    assert!(
        err_msg.contains("unknown variant")
            || err_msg.contains("trading_costs")
            || err_msg.contains("model"),
        "unexpected error message: {err_msg}"
    );

    let _ = fs::remove_file(conf_path);
}

/// ADR-0007: both IV caps are read from the config file
#[test]
fn the_iv_caps_in_the_config_file_reach_the_config_and_the_rules() {
    let conf_path = unique_test_path("iv_caps.toml");
    fs::write(&conf_path, "max_entry_iv = 0.5\nmax_leg_iv = 2.0\n").unwrap();
    let args = minimal_backtest_args(vec![conf_path.clone()]);
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };

    let config = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&args.common.conf)
        .unwrap()
        .build_raw_config()
        .unwrap()
        .0;
    let _ = fs::remove_file(conf_path);

    assert_eq!(config.max_entry_iv, Some(0.5));
    assert_eq!(config.max_leg_iv, Some(2.0));
    let rules = config.build_rules_config().unwrap();
    assert!(rules
        .market
        .contains(&cs_domain::MarketRule::MaxEntryIv { threshold: 0.5 }));
}

#[test]
fn cli_option_type_reaches_config() {
    let mut args = minimal_backtest_args(Vec::new());
    args.strategy.option_type = Some(crate::args::OptionTypeArg::Put);
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };

    let config = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&args.common.conf)
        .unwrap()
        .build_raw_config()
        .unwrap()
        .0;

    assert_eq!(config.option_type, Some(cs_domain::CallPut::Put));
}

#[test]
fn cli_min_iv_ratio_basis_reaches_config() {
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };
    let build = |basis: Option<crate::args::IvRatioBasisArg>| {
        let mut args = minimal_backtest_args(Vec::new());
        args.common.selection.min_iv_ratio = Some(1.3);
        args.common.selection.min_iv_ratio_basis = basis;
        BacktestConfigBuilder::from_args(&args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.common.conf)
            .unwrap()
            .build_raw_config()
            .unwrap()
            .0
            .selection
    };

    let default = build(None);
    assert_eq!(default.min_iv_ratio, Some(1.3));
    assert_eq!(
        default.min_iv_ratio_basis,
        cs_domain::IvRatioBasis::Atm7Over30
    );
    let traded = build(Some(crate::args::IvRatioBasisArg::TradedLegs));
    assert_eq!(
        traded.min_iv_ratio_basis,
        cs_domain::IvRatioBasis::TradedLegs
    );
}

#[test]
fn entry_checks_read_from_toml() {
    let conf_path = unique_test_path("entry_checks.toml");
    fs::write(
        &conf_path,
        r#"
[entry_checks.min_entry_cost]
calendar = 0.10
"#,
    )
    .unwrap();
    let args = minimal_backtest_args(vec![conf_path.clone()]);
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };

    let config = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&args.common.conf)
        .unwrap()
        .build_raw_config()
        .unwrap()
        .0;
    let _ = fs::remove_file(conf_path);

    let min = &config.entry_checks.min_entry_cost;
    assert_eq!(min.calendar, rust_decimal::Decimal::new(10, 2));
    assert_eq!(min.straddle, rust_decimal::Decimal::new(50, 2));
}

#[test]
fn expiries_table_loads_from_toml_and_rejects_legacy_cli_dte_flags() {
    let conf_path = unique_test_path("expiries.toml");
    fs::write(
        &conf_path,
        r#"
[expiries.main]
min_entry_dte = 7
max_entry_dte = 45
min_exit_dte = 1

[expiries.far]
min_entry_dte = 14
max_entry_dte = 90
min_exit_dte = 1
after = "main"
"#,
    )
    .unwrap();
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };

    let args = minimal_backtest_args(vec![conf_path.clone()]);
    let config = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&args.common.conf)
        .unwrap()
        .build_raw_config()
        .unwrap()
        .0;
    let sched = config.expiry_schedule();
    assert_eq!(sched.ordered_chain().unwrap(), vec!["main", "far"]);
    assert_eq!(sched.get("main").unwrap().min_entry_dte, 7);
    assert_eq!(sched.get("far").unwrap().after.as_deref(), Some("main"));

    let mut conflict = minimal_backtest_args(vec![conf_path.clone()]);
    conflict.common.selection.min_short_dte = Some(3);
    assert!(BacktestConfigBuilder::from_args(&conflict)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&conflict.common.conf)
        .unwrap()
        .build_raw_config()
        .is_err());

    let _ = fs::remove_file(conf_path);
}

#[test]
fn cli_target_delta_rejected_under_atm_selection() {
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };
    let mut bad = minimal_backtest_args(Vec::new());
    bad.common.selection.target_delta = Some(0.25);
    assert!(BacktestConfigBuilder::from_args(&bad)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&bad.common.conf)
        .unwrap()
        .build_raw_config()
        .is_err());

    let mut ok = minimal_backtest_args(Vec::new());
    ok.strategy.selection = Some(crate::args::SelectionTypeArg::Delta);
    ok.common.selection.target_delta = Some(0.25);
    assert!(BacktestConfigBuilder::from_args(&ok)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&ok.common.conf)
        .unwrap()
        .build_raw_config()
        .is_ok());
}

/// --max-option-bar-age and the TOML key both reach the config; the
/// default is 15 minutes (RS-6.2)
#[test]
fn max_option_bar_age_reaches_config() {
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };
    let build = |args: &crate::args::BacktestArgs| {
        BacktestConfigBuilder::from_args(args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.common.conf)
            .unwrap()
            .build_raw_config()
            .unwrap()
            .0
            .max_option_bar_age_minutes
    };

    assert_eq!(build(&minimal_backtest_args(Vec::new())), 15);

    let mut args = minimal_backtest_args(Vec::new());
    args.common.selection.max_option_bar_age = Some(60);
    assert_eq!(build(&args), 60);

    let conf_path = unique_test_path("max_option_bar_age.toml");
    fs::write(&conf_path, "max_option_bar_age_minutes = 30\n").unwrap();
    let from_toml = build(&minimal_backtest_args(vec![conf_path.clone()]));
    let _ = fs::remove_file(conf_path);
    assert_eq!(from_toml, 30);
}

/// The fill policy is `FixedWindow` unless the flag or `[pricing.fill]` says otherwise
#[test]
fn fill_policy_reaches_config() {
    use cs_domain::{DensityFill, FillPolicy};
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };
    let build = |args: &crate::args::BacktestArgs| {
        BacktestConfigBuilder::from_args(args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.common.conf)
            .unwrap()
            .build_raw_config()
            .unwrap()
            .0
            .fill_policy
    };

    assert_eq!(
        build(&minimal_backtest_args(Vec::new())),
        FillPolicy::FixedWindow
    );

    let mut args = minimal_backtest_args(Vec::new());
    args.common.fill_policy = Some(crate::args::FillPolicyArg::FixedWindow);
    assert_eq!(build(&args), FillPolicy::FixedWindow);

    args.common.fill_policy = Some(crate::args::FillPolicyArg::Density);
    assert_eq!(build(&args), FillPolicy::Density(DensityFill::default()));

    let conf_path = unique_test_path("fill_policy.toml");
    fs::write(
        &conf_path,
        "[pricing.fill]\nkind = \"density\"\nsurface_window_minutes = 60\n",
    )
    .unwrap();
    let from_toml = build(&minimal_backtest_args(vec![conf_path.clone()]));
    let _ = fs::remove_file(conf_path);
    match from_toml {
        FillPolicy::Density(d) => assert_eq!(d.surface_window_minutes, 60),
        FillPolicy::FixedWindow => panic!("expected the density policy from the TOML"),
    }
}

/// Condition-pricing policies default to Error / Off / Allow and layer TOML -> CLI cleanly
#[test]
fn condition_pricing_policies_reach_config() {
    use cs_domain::{CalendarArbPolicy, ConditionPricingConfig, DeepItmPolicy, MissingQuotePolicy};
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };
    let build = |args: &crate::args::BacktestArgs| {
        BacktestConfigBuilder::from_args(args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.common.conf)
            .unwrap()
            .build_raw_config()
            .unwrap()
            .0
            .condition_pricing
    };

    assert_eq!(
        build(&minimal_backtest_args(Vec::new())),
        ConditionPricingConfig::default()
    );

    let conf_path = unique_test_path("condition_pricing.toml");
    fs::write(
        &conf_path,
        concat!(
            "[pricing]\n",
            "missing_quote_policy = \"opposite_type_parity\"\n",
            "deep_itm_policy = \"intrinsic_delta_one\"\n",
            "calendar_arb_policy = \"clamp\"\n",
        ),
    )
    .unwrap();
    let from_toml = build(&minimal_backtest_args(vec![conf_path.clone()]));
    assert_eq!(
        from_toml,
        ConditionPricingConfig {
            missing_quote_policy: MissingQuotePolicy::OppositeTypeParity,
            deep_itm_policy: DeepItmPolicy::IntrinsicDeltaOne,
            calendar_arb_policy: CalendarArbPolicy::Clamp,
        }
    );

    // CLI flag overrides TOML
    let mut args = minimal_backtest_args(vec![conf_path.clone()]);
    args.common.missing_quote_policy =
        Some(crate::args::MissingQuotePolicyArg::SameDaySameTypePrint);
    args.common.calendar_arb_policy = Some(crate::args::CalendarArbPolicyArg::Reject);
    let overridden = build(&args);
    let _ = fs::remove_file(conf_path);
    assert_eq!(
        overridden,
        ConditionPricingConfig {
            missing_quote_policy: MissingQuotePolicy::SameDaySameTypePrint,
            deep_itm_policy: DeepItmPolicy::IntrinsicDeltaOne,
            calendar_arb_policy: CalendarArbPolicy::Reject,
        }
    );
}

/// A rule's tuning flag without the flag that enables the rule used to be dropped silently
/// ADR-0007: both IV caps are config-file settings; the flag is gone
#[test]
fn max_entry_iv_is_not_a_flag() {
    use clap::Parser;
    let err = crate::cli::Cli::try_parse_from([
        "cs",
        "backtest",
        "--start",
        "2025-01-02",
        "--end",
        "2025-01-31",
        "--max-entry-iv",
        "1.5",
    ])
    .err()
    .expect("--max-entry-iv must be rejected")
    .to_string();
    assert!(err.contains("--max-entry-iv"), "{err}");
}

#[test]
fn a_rule_tuning_flag_without_its_rule_flag_is_an_error() {
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };
    let build = |args: &crate::args::BacktestArgs| {
        BacktestConfigBuilder::from_args(args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.common.conf)
            .unwrap()
            .build_raw_config()
    };
    let cases: [(&str, fn(&mut crate::args::BacktestArgs)); 4] = [
        ("--entry-iv-vs-hv", |a| {
            a.common.rules.iv_hv_ratio = Some(1.5)
        }),
        ("--entry-iv-vs-hv", |a| {
            a.common.rules.iv_hv_window = Some(30)
        }),
        ("--entry-iv-slope", |a| {
            a.common.rules.iv_slope_threshold = Some(0.1)
        }),
        ("--entry-iv-slope", |a| {
            a.common.rules.iv_slope_short_dte = Some(5)
        }),
    ];
    for (parent, set) in cases {
        let mut args = minimal_backtest_args(Vec::new());
        set(&mut args);
        let err = build(&args).unwrap_err().to_string();
        assert!(err.contains(parent), "{parent}: {err}");
    }
    // with the parent flag the same tuning is accepted
    let mut args = minimal_backtest_args(Vec::new());
    args.common.rules.entry_iv_vs_hv = true;
    args.common.rules.iv_hv_ratio = Some(1.5);
    assert!(build(&args).is_ok());
}

#[test]
fn cli_min_notional_reaches_config() {
    let mut args = minimal_backtest_args(Vec::new());
    args.common.selection.min_notional = Some(100_000.0);
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };

    let config = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&args.common.conf)
        .unwrap()
        .build_raw_config()
        .unwrap()
        .0;

    assert_eq!(config.min_notional, Some(100_000.0));
}

#[test]
fn cli_rule_flags_keep_the_file_rules_of_other_types() {
    let conf_path = unique_test_path("file_market_rules.toml");
    fs::write(
        &conf_path,
        r#"
[[rules.market]]
type = "max_entry_iv"
threshold = 1.5

[[rules.market]]
type = "iv_slope"
short_dte = 7
long_dte = 30
threshold_pp = 0.10
"#,
    )
    .unwrap();
    let mut args = minimal_backtest_args(vec![conf_path.clone()]);
    args.common.rules.entry_iv_slope = true;
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };

    let config = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&args.common.conf)
        .unwrap()
        .build_raw_config()
        .unwrap()
        .0;
    let _ = fs::remove_file(conf_path);

    let market = config.rules.market.unwrap();
    assert_eq!(market.len(), 2);
    assert!(market.contains(&cs_domain::MarketRule::MaxEntryIv { threshold: 1.5 }));
    // The CLI's iv_slope (defaults 7/20/0.05) replaced the file's
    assert!(market.contains(&cs_domain::MarketRule::IvSlope {
        short_dte: 7,
        long_dte: 20,
        threshold_pp: 0.05,
    }));
}

#[test]
fn build_stops_on_a_legacy_filter_that_cannot_be_migrated() {
    let conf_path = unique_test_path("conflicting_max_entry_iv.toml");
    fs::write(
        &conf_path,
        r#"
max_entry_iv = 0.5

[[rules.market]]
type = "max_entry_iv"
threshold = 1.5
"#,
    )
    .unwrap();
    let args = minimal_backtest_args(vec![conf_path.clone()]);
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };

    let result = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&args.common.conf)
        .unwrap()
        .build();
    let _ = fs::remove_file(conf_path);

    let err_msg = format!("{:#}", result.unwrap_err());
    assert!(
        err_msg.contains("legacy filter `max_entry_iv` was not migrated"),
        "unexpected error message: {err_msg}"
    );
}

fn global() -> GlobalArgs {
    GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    }
}

fn build_with(args: &BacktestArgs) -> anyhow::Result<cs_backtest::BacktestConfig> {
    BacktestConfigBuilder::from_args(args)
        .without_system_config()
        .with_global(&global())
        .with_config_files(&args.common.conf)
        .unwrap()
        .build_raw_config()
        .map(|(cfg, _, _)| cfg)
}

#[test]
fn track_realized_vol_flag_reaches_hedge_config() {
    let mut args = minimal_backtest_args(Vec::new());
    args.common.hedging.hedge = true;
    let config = build_with(&args).unwrap();
    assert!(!config.hedge_config.track_realized_vol);

    args.common.hedging.track_realized_vol = true;
    let config = build_with(&args).unwrap();
    assert!(config.hedge_config.track_realized_vol);
}

#[test]
fn hedge_interval_applies_when_toml_enables_hedging() {
    let conf_path = unique_test_path("toml_hedging.toml");
    fs::write(
        &conf_path,
        r#"
[hedging]
enabled = true
strategy = "time"
interval_hours = 24
"#,
    )
    .unwrap();
    let mut args = minimal_backtest_args(vec![conf_path.clone()]);
    args.common.hedging.hedge_interval_hours = Some(4);

    let config = build_with(&args);
    let _ = fs::remove_file(conf_path);

    assert!(matches!(
        config.unwrap().hedge_config.strategy,
        cs_domain::HedgeStrategy::TimeBased { interval } if interval == chrono::Duration::hours(4)
    ));
}

#[test]
fn hedge_sub_flag_without_hedging_is_an_error() {
    let mut args = minimal_backtest_args(Vec::new());
    args.common.hedging.hedge_interval_hours = Some(4);
    let err = format!("{:#}", build_with(&args).unwrap_err());
    assert!(err.contains("hedging is off"), "{err}");

    let mut args = minimal_backtest_args(Vec::new());
    args.common.attribution.attribution_vol_source = Some("entry_iv".into());
    let err = format!("{:#}", build_with(&args).unwrap_err());
    assert!(err.contains("attribution is off"), "{err}");
}

#[test]
fn toml_paths_reach_data_and_earnings_sources() {
    let conf_path = unique_test_path("paths.toml");
    fs::write(
        &conf_path,
        r#"
[paths]
data_dir = "/scratch/rs-2.8/data"
earnings_dir = "/scratch/rs-2.8/earnings"
"#,
    )
    .unwrap();
    let args = minimal_backtest_args(vec![conf_path.clone()]);

    let config = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global())
        .with_config_files(&args.common.conf)
        .unwrap()
        .build_raw_config();
    let _ = fs::remove_file(conf_path);
    let (_config, data_source, earnings_source) = config.unwrap();

    assert_eq!(
        data_source.data_dir(),
        Some(&PathBuf::from("/scratch/rs-2.8/data"))
    );
    assert!(
        format!("{earnings_source}").contains("/scratch/rs-2.8/earnings"),
        "{earnings_source}"
    );

    // --data-dir still wins over [paths]
    let conf_path = unique_test_path("paths_cli.toml");
    fs::write(&conf_path, "[paths]\ndata_dir = \"/scratch/rs-2.8/data\"\n").unwrap();
    let args = minimal_backtest_args(vec![conf_path.clone()]);
    let global = GlobalArgs {
        data_dir: Some(PathBuf::from("/scratch/rs-2.8/cli")),
        verbose: false,
        no_system_config: false,
    };
    let config = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&args.common.conf)
        .unwrap()
        .build_raw_config();
    let _ = fs::remove_file(conf_path);
    assert_eq!(
        config.unwrap().1.data_dir(),
        Some(&PathBuf::from("/scratch/rs-2.8/cli"))
    );
}

#[test]
fn load_config_rejects_unknown_keys() {
    for (name, toml, key) in [
        ("strategy_type", "[strategy]\ntype = \"delta\"\n", "type"),
        ("hedging_typo", "[hedging]\nstratgy = \"time\"\n", "stratgy"),
        // After a table header a key belongs to that table
        ("misplaced", "[timing]\nstraddle_entry_days = 20\n", "straddle_entry_days"),
        ("rule_typo", "[[rules.market]]\ntype = \"iv_slope\"\nshrt_dte = 5\nlong_dte = 30\nthreshold_pp = 0.05\n", "shrt_dte"),
    ] {
        let conf_path = unique_test_path(name);
        fs::write(&conf_path, toml).unwrap();
        let args = minimal_backtest_args(vec![conf_path.clone()]);

        let result = build_with(&args);
        let _ = fs::remove_file(conf_path);

        let err = format!("{:#}", result.unwrap_err());
        assert!(err.contains(key), "{name}: {err}");
    }
}

#[test]
fn cli_accepts_help_spellings() {
    use crate::cli::{Cli, Commands};
    use clap::Parser;

    let cli = Cli::try_parse_from([
        "cs",
        "backtest",
        "--start",
        "2025-01-02",
        "--end",
        "2025-01-31",
        "--pricing-model",
        "sticky-delta",
        "--vol-model",
        "linear",
        "--strike-match-mode",
        "same-delta",
        "--return-basis",
        "bpr-peak",
        "--timing-strategy",
        "cross-earnings",
    ])
    .unwrap();
    let Commands::Backtest(args) = cli.command else {
        panic!("expected the backtest command")
    };

    let config = build_with(&args).unwrap();
    assert_eq!(
        config.pricing_model,
        cs_analytics::PricingModel::StickyDelta
    );
    assert_eq!(
        config.strike_match_mode,
        cs_domain::StrikeMatchMode::SameDelta
    );
    assert_eq!(config.return_basis, cs_domain::ReturnBasis::BprPeak);
    assert_eq!(config.timing_strategy.as_deref(), Some("CrossEarnings"));

    // The snake_case and CamelCase spellings still parse
    assert!(Cli::try_parse_from([
        "cs",
        "backtest",
        "--start",
        "2025-01-02",
        "--end",
        "2025-01-31",
        "--pricing-model",
        "sticky_delta",
        "--timing-strategy",
        "CrossEarnings",
    ])
    .is_ok());
    // An unknown value is a parse error that lists the valid ones
    let err = Cli::try_parse_from([
        "cs",
        "backtest",
        "--start",
        "2025-01-02",
        "--end",
        "2025-01-31",
        "--pricing-model",
        "sticky",
    ])
    .err()
    .unwrap()
    .to_string();
    assert!(err.contains("sticky-strike"), "{err}");
}

#[test]
fn min_market_cap_accepts_suffixes() {
    use crate::cli::{Cli, Commands};
    use clap::Parser;

    let built = |cap: &str| {
        let cli = Cli::try_parse_from([
            "cs",
            "backtest",
            "--start",
            "2025-01-02",
            "--end",
            "2025-01-31",
            "--min-market-cap",
            cap,
        ])
        .unwrap();
        let Commands::Backtest(args) = cli.command else {
            panic!("expected the backtest command")
        };
        build_with(&args).unwrap().min_market_cap
    };

    assert_eq!(built("10K"), Some(10_000));
    assert_eq!(built("4.6M"), Some(4_600_000));
    assert_eq!(built("2B"), Some(2_000_000_000));
    assert_eq!(built("5000000000"), Some(5_000_000_000));

    let err = Cli::try_parse_from([
        "cs",
        "backtest",
        "--start",
        "2025-01-02",
        "--end",
        "2025-01-31",
        "--min-market-cap",
        "5X",
    ])
    .err()
    .unwrap()
    .to_string();
    assert!(err.contains("K, M, B or T"), "{err}");
}

#[test]
fn symbols_accepts_comma_list() {
    use crate::cli::{Cli, Commands};
    use clap::Parser;

    let parse = |extra: &[&str]| {
        let mut argv = vec![
            "cs",
            "backtest",
            "--start",
            "2025-01-02",
            "--end",
            "2025-01-31",
        ];
        argv.extend_from_slice(extra);
        match Cli::try_parse_from(argv).unwrap().command {
            Commands::Backtest(args) => args.common.symbols,
            #[allow(unreachable_patterns)]
            _ => panic!("expected the backtest command"),
        }
    };
    let both = Some(vec!["AAPL".to_string(), "MSFT".to_string()]);

    assert_eq!(parse(&["--symbols", "AAPL,MSFT"]), both);
    assert_eq!(parse(&["--symbols", "AAPL", "--symbols", "MSFT"]), both);
}

#[test]
fn help_defaults_match_market_time() {
    use crate::cli::Cli;
    use clap::CommandFactory;

    let mut command = Cli::command();
    let help = command
        .find_subcommand_mut("backtest")
        .unwrap()
        .render_long_help()
        .to_string();
    let hhmm = |t: cs_domain::MarketTime| format!("{:02}:{:02}", t.hour(), t.minute());

    assert!(
        help.contains(&hhmm(cs_domain::MarketTime::DEFAULT_ENTRY)),
        "{help}"
    );
    assert!(
        help.contains(&hhmm(cs_domain::MarketTime::DEFAULT_HEDGE_CHECK)),
        "{help}"
    );
    assert!(!help.contains("09:35") && !help.contains("15:55"), "{help}");
}

#[test]
fn build_rejects_unknown_hedge_strategy() {
    let conf_path = unique_test_path("hedge_typo.toml");
    fs::write(
        &conf_path,
        r#"
[hedging]
enabled = true
strategy = "tme"
"#,
    )
    .unwrap();
    let args = minimal_backtest_args(vec![conf_path.clone()]);
    let global = GlobalArgs {
        data_dir: None,
        verbose: false,
        no_system_config: false,
    };

    let result = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global)
        .with_config_files(&args.common.conf)
        .unwrap()
        .build_raw_config();
    let _ = fs::remove_file(conf_path);

    let err_msg = format!("{:#}", result.unwrap_err());
    assert!(
        err_msg.contains("'tme'"),
        "unexpected error message: {err_msg}"
    );
}

#[test]
fn build_rejects_unknown_timing_strategy() {
    // The flag is a ValueEnum now; the TOML key is still a free string
    let conf_path = unique_test_path("timing_strategy.toml");
    fs::write(
        &conf_path,
        "[timing]\ntiming_strategy = \"NotARealStrategy\"\n",
    )
    .unwrap();
    let args = minimal_backtest_args(vec![conf_path.clone()]);

    let result = BacktestConfigBuilder::from_args(&args)
        .without_system_config()
        .with_global(&global())
        .with_config_files(&args.common.conf)
        .unwrap()
        .build();
    let _ = fs::remove_file(conf_path);

    assert!(result.is_err(), "expected unknown timing strategy to fail");
    let err_msg = format!("{:#}", result.unwrap_err());
    assert!(
        err_msg.contains("Unknown timing strategy"),
        "unexpected error message: {err_msg}"
    );
}

#[test]
fn hedge_capital_basis_cli_flag_wires_through_and_requires_hedge() {
    use crate::cli::{Cli, Commands};
    use clap::Parser;

    let parse_build = |extra: &[&str]| {
        let mut argv = vec![
            "cs",
            "backtest",
            "--start",
            "2025-01-02",
            "--end",
            "2025-01-31",
        ];
        argv.extend_from_slice(extra);
        let cli = Cli::try_parse_from(argv).unwrap();
        let Commands::Backtest(args) = cli.command else {
            panic!("expected backtest command");
        };
        build_with(&args)
    };

    let err = parse_build(&["--hedge-capital-basis", "average-price"])
        .unwrap_err()
        .to_string();
    assert!(err.contains("--hedge"), "{err}");

    let cmd = parse_build(&["--hedge", "--hedge-capital-basis", "average-price"]).unwrap();
    assert_eq!(
        cmd.hedge_config.capital_basis,
        cs_domain::HedgeCapitalBasis::AveragePrice
    );
}

#[test]
fn demo_data_source_auto_defaults_earnings_and_allows_explicit_overrides() {
    use cs_app::{DataSourceConfig, EarningsProvider, EarningsSourceConfig};

    let mut demo_args = minimal_backtest_args(vec![]);
    demo_args.common.data_source = DataSourceArg::Demo;
    let (_, data_source, earnings_source) = BacktestConfigBuilder::from_args(&demo_args)
        .without_system_config()
        .with_global(&global())
        .build_raw_config()
        .unwrap();
    assert_eq!(data_source, DataSourceConfig::Demo);
    assert_eq!(earnings_source, EarningsSourceConfig::Demo);

    let mut file_args = demo_args.clone();
    file_args.common.earnings_file = Some(PathBuf::from("/tmp/custom_earnings.json"));
    let (_, _, earnings_file) = BacktestConfigBuilder::from_args(&file_args)
        .without_system_config()
        .with_global(&global())
        .build_raw_config()
        .unwrap();
    assert_eq!(
        earnings_file,
        EarningsSourceConfig::file(PathBuf::from("/tmp/custom_earnings.json"))
    );

    let mut dir_args = demo_args.clone();
    dir_args.common.earnings_dir = Some(PathBuf::from("/tmp/custom_earnings_dir"));
    let (_, _, earnings_dir) = BacktestConfigBuilder::from_args(&dir_args)
        .without_system_config()
        .with_global(&global())
        .build_raw_config()
        .unwrap();
    assert_eq!(
        earnings_dir,
        EarningsSourceConfig::provider(
            EarningsProvider::Nasdaq,
            PathBuf::from("/tmp/custom_earnings_dir")
        )
    );

    let mut src_args = demo_args;
    src_args.common.earnings_source = Some(crate::args::EarningsSourceArg::Yahoo);
    let (_, _, earnings_yahoo) = BacktestConfigBuilder::from_args(&src_args)
        .without_system_config()
        .with_global(&global())
        .build_raw_config()
        .unwrap();
    assert_eq!(
        earnings_yahoo.provider_source(),
        Some(EarningsProvider::Yahoo)
    );
}

#[test]
fn env_earnings_dir_applies_only_where_nothing_explicit_or_demo_wins() {
    use cs_app::{EarningsProvider, EarningsSourceConfig};

    let env = PathBuf::from("/env/earnings");
    let explicit = PathBuf::from("/explicit");
    let file = PathBuf::from("/explicit.json");
    let resolve = |edit: &dyn Fn(&mut CommonRunArgs)| {
        let mut args = minimal_backtest_args(vec![]);
        edit(&mut args.common);
        BacktestConfigBuilder::from_args(&args)
            .without_system_config()
            .with_global(&global())
            .with_env_earnings_dir(Some(env.clone()))
            .build_raw_config()
            .unwrap()
            .2
    };
    let nasdaq =
        |dir: &PathBuf| EarningsSourceConfig::provider(EarningsProvider::Nasdaq, dir.clone());

    assert_eq!(
        resolve(&|a| a.data_source = DataSourceArg::Demo),
        EarningsSourceConfig::Demo
    );
    assert_eq!(
        resolve(&|a| {
            a.data_source = DataSourceArg::Demo;
            a.earnings_dir = Some(explicit.clone());
        }),
        nasdaq(&explicit)
    );
    assert_eq!(
        resolve(&|a| {
            a.data_source = DataSourceArg::Demo;
            a.earnings_file = Some(file.clone());
        }),
        EarningsSourceConfig::file(file.clone())
    );
    assert_eq!(
        resolve(&|a| {
            a.data_source = DataSourceArg::Demo;
            a.earnings_source = Some(crate::args::EarningsSourceArg::Yahoo);
        }),
        EarningsSourceConfig::provider(EarningsProvider::Yahoo, env.clone())
    );
    assert_eq!(resolve(&|_| {}), nasdaq(&env));
    assert_eq!(
        resolve(&|a| a.earnings_dir = Some(explicit.clone())),
        nasdaq(&explicit)
    );
}
