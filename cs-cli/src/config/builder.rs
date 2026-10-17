//! BacktestConfig builder from CLI args

use anyhow::{Context, Result};
use chrono::NaiveDate;
use std::path::PathBuf;

use super::validation::validate_run_input;
use crate::args::{BacktestArgs, GlobalArgs};
use crate::cli_args::CliOverrides;
use crate::config::{load_config, load_config_with_system};
use crate::mapping::map_config_to_command;
use cs_backtest::{BacktestConfig, DataSourceConfig, EarningsSourceConfig, RunBacktestCommand};

/// Builder for BacktestConfig from CLI args
pub struct BacktestConfigBuilder {
    config_files: Vec<PathBuf>,
    global: Option<GlobalArgs>,
    args: Option<BacktestArgs>,
    /// Read the machine's system.toml (off in tests)
    read_system_config: bool,
}

impl BacktestConfigBuilder {
    /// Create builder with defaults
    pub fn new() -> Self {
        Self {
            config_files: Vec::new(),
            global: None,
            args: None,
            read_system_config: true,
        }
    }

    /// Create builder from backtest args
    pub fn from_args(args: &BacktestArgs) -> Self {
        Self {
            config_files: Vec::new(),
            global: None,
            args: Some(args.clone()),
            read_system_config: true,
        }
    }

    /// Apply global args
    pub fn with_global(mut self, global: &GlobalArgs) -> Self {
        self.global = Some(global.clone());
        self
    }

    /// Ignore the machine's system.toml, so a test build depends only on
    /// its inputs
    #[cfg(test)]
    pub fn without_system_config(mut self) -> Self {
        self.read_system_config = false;
        self
    }

    /// Merge TOML config files (lower priority than CLI)
    pub fn with_config_files(mut self, files: &[PathBuf]) -> Result<Self> {
        self.config_files = files.to_vec();
        Ok(self)
    }

    /// Build and split business intent from infrastructure configuration.
    ///
    /// Returns `(command, data_source, earnings_source)` separately so the
    /// factory can wire each independently (ADR-0003).
    pub fn build(self) -> Result<(RunBacktestCommand, DataSourceConfig, EarningsSourceConfig)> {
        let config = self.build_raw_config()?;
        config
            .timing_spec()
            .map_err(|e| anyhow::anyhow!("Invalid timing strategy configuration: {e}"))?;
        // Stop before any data loads when a legacy filter cannot be migrated,
        // a rule is not implemented or the structure does not support an
        // option (RS-1.5, RS-1.6, RS-1.8)
        config
            .validate()
            .context("Invalid backtest configuration")?;
        let data_source = config.data_source.clone();
        let earnings_source = config.earnings_source.clone();
        let command = map_config_to_command(&config);
        validate_run_input(&command, &data_source, &earnings_source)
            .context("Backtest input validation failed")?;
        Ok((command, data_source, earnings_source))
    }

    /// Build the intermediate `BacktestConfig` (TOML DTO). Used internally and
    /// retained for backward-compatible callers that need the raw config (e.g.
    /// display logic that reads `config.data_source` before the use case runs).
    pub fn build_raw_config(self) -> Result<BacktestConfig> {
        // Build CliOverrides from args
        let cli_overrides = self.build_cli_overrides()?;

        // Load config using figment (merges defaults, system config, strategy configs, CLI)
        let app_config = if self.read_system_config {
            load_config(&self.config_files, cli_overrides)
        } else {
            load_config_with_system(None, &self.config_files, cli_overrides)
        }
        .context("Failed to load configuration")?;

        // A hedge or attribution sub-flag with the feature still off would be
        // ignored; stop instead (RS-2.6)
        if let Some(ref args) = self.args {
            if args.hedging.sub_flags_given() && !app_config.hedging.enabled {
                anyhow::bail!(
                    "hedging flags were given but hedging is off: \
                     add --hedge or set [hedging] enabled = true"
                );
            }
            if args.attribution.sub_flags_given() && !app_config.attribution.enabled {
                anyhow::bail!(
                    "attribution flags were given but attribution is off: \
                     add --attribution or set [attribution] enabled = true"
                );
            }
        }

        // Convert AppConfig to BacktestConfig
        let mut config = app_config.to_backtest_config()?;

        // Handle data source configuration from CLI args
        if let Some(ref args) = self.args {
            // Build DataSourceConfig based on --data-source flag
            match args.data_source.to_lowercase().as_str() {
                "ib" => {
                    let ib_data_dir = args
                        .ib_data_dir
                        .clone()
                        .or_else(|| {
                            std::env::var("IB_DATA_DIR")
                                .ok()
                                .map(std::path::PathBuf::from)
                        })
                        .ok_or_else(|| {
                            anyhow::anyhow!(
                                "IB data directory required when using --data-source ib. \
                             Set --ib-data-dir or IB_DATA_DIR environment variable."
                            )
                        })?;
                    config.data_source = DataSourceConfig::Ib {
                        data_dir: ib_data_dir,
                    };
                }
                "finq" => {
                    // --data-dir (or FINQ_DATA_DIR) is already layered over
                    // [paths] data_dir; rebuilding it here from CLI, env and
                    // home ignored the TOML (RS-2.8)
                    config.data_source = DataSourceConfig::Finq {
                        data_dir: app_config.paths.data_dir.clone(),
                    };
                }
                unknown => {
                    return Err(anyhow::anyhow!(
                        "Unsupported data source '{}'. Valid values: finq, ib",
                        unknown
                    ));
                }
            }
        }

        // Parse and set dates from args (required)
        if let Some(ref args) = self.args {
            config.start_date = Self::parse_date(&args.start)?;
            config.end_date = Self::parse_date(&args.end)?;

            // Build unified EarningsSourceConfig from CLI args
            // Priority: file > provider
            use cs_backtest::EarningsProvider;

            config.earnings_source = if let Some(ref earnings_file) = args.earnings_file {
                EarningsSourceConfig::file(earnings_file.clone())
            } else {
                // --earnings-dir (or EARNINGS_DATA_DIR) over [paths] earnings_dir
                let dir = app_config.paths.earnings_dir.clone();
                let source: EarningsProvider = args.earnings_source.into();
                EarningsSourceConfig::provider(source, dir)
            };

            // CLI rule flags layer over the file's [[rules.market]] like any
            // other flag: a CLI rule replaces the file's rule of the same
            // type, and the file's other rules stay. Replacing the whole list
            // used to drop them silently (found with RS-1.6).
            let cli_market_rules = Self::market_rules_from_cli(&args.rules)?;
            if !cli_market_rules.is_empty() {
                let mut market = config.rules.market.take().unwrap_or_default();
                for rule in cli_market_rules {
                    market.retain(|existing| existing.name() != rule.name());
                    market.push(rule);
                }
                config.rules.market = Some(market);
            }
        }

        Ok(config)
    }

    /// Market rules requested by CLI flags
    fn market_rules_from_cli(args: &crate::args::RulesArgs) -> Result<Vec<cs_domain::MarketRule>> {
        use cs_domain::MarketRule;

        // A tuning flag does nothing without the flag that enables its rule; it used to be
        // dropped silently
        let tuned_slope = args.iv_slope_short_dte.is_some()
            || args.iv_slope_long_dte.is_some()
            || args.iv_slope_threshold.is_some();
        anyhow::ensure!(
            args.entry_iv_slope || !tuned_slope,
            "--iv-slope-short-dte, --iv-slope-long-dte and --iv-slope-threshold need --entry-iv-slope"
        );
        let tuned_hv = args.iv_hv_window.is_some() || args.iv_hv_ratio.is_some();
        anyhow::ensure!(
            args.entry_iv_vs_hv || !tuned_hv,
            "--iv-hv-window and --iv-hv-ratio need --entry-iv-vs-hv"
        );

        let mut market_rules = Vec::new();

        // IV Slope rule
        if args.entry_iv_slope {
            market_rules.push(MarketRule::IvSlope {
                short_dte: args.iv_slope_short_dte.unwrap_or(7),
                long_dte: args.iv_slope_long_dte.unwrap_or(20),
                threshold_pp: args.iv_slope_threshold.unwrap_or(0.05),
            });
        }

        // IV vs HV rule
        if args.entry_iv_vs_hv {
            market_rules.push(MarketRule::IvVsHv {
                hv_window_days: args.iv_hv_window.unwrap_or(20),
                min_ratio: args.iv_hv_ratio.unwrap_or(1.0),
            });
        }

        Ok(market_rules)
    }

    /// Parse date string to NaiveDate
    fn parse_date(s: &str) -> Result<NaiveDate> {
        NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .with_context(|| format!("Invalid date format: {}. Use YYYY-MM-DD", s))
    }

    /// Build CliOverrides from BacktestArgs and GlobalArgs
    fn build_cli_overrides(&self) -> Result<CliOverrides> {
        use crate::cli_args::{
            CliAttribution, CliHedging, CliMetrics, CliPaths, CliPricing, CliSelection,
            CliStrategy, CliTiming,
        };
        use crate::parsing::{parse_delta_range, parse_time};

        let mut overrides = CliOverrides::default();

        // Paths: --data-dir (clap reads FINQ_DATA_DIR) and --earnings-dir
        // (EARNINGS_DATA_DIR) layer over [paths] like any other override
        let data_dir = self.global.as_ref().and_then(|g| g.data_dir.clone());
        let earnings_dir = self.args.as_ref().and_then(|a| a.earnings_dir.clone());
        if data_dir.is_some() || earnings_dir.is_some() {
            overrides.paths = Some(CliPaths {
                data_dir,
                earnings_dir,
            });
        }

        // Apply backtest args
        if let Some(ref args) = self.args {
            // Strategy - only add if explicitly provided
            let mut strategy = CliStrategy::default();
            let mut has_strategy_override = false;

            if let Some(spread) = args.strategy.spread {
                strategy.spread_type = Some(format!("{}", spread));
                has_strategy_override = true;
            }

            if let Some(selection) = args.strategy.selection {
                strategy.selection_type = Some(format!("{}", selection));
                has_strategy_override = true;
            }

            // Parsed and never copied before RS-1.4, so puts traded as calls
            if let Some(option_type) = args.strategy.option_type {
                strategy.option_type = Some(option_type.into());
                has_strategy_override = true;
            }

            if let Some(delta) = args.selection.target_delta {
                strategy.target_delta = Some(delta);
                has_strategy_override = true;
            }

            if let Some(delta_range) = parse_delta_range(args.strategy.delta_range.clone())? {
                strategy.delta_range = Some(delta_range);
                has_strategy_override = true;
            }

            if let Some(delta_scan_steps) = args.strategy.delta_scan_steps {
                strategy.delta_scan_steps = Some(delta_scan_steps);
                has_strategy_override = true;
            }

            if let Some(wing_width) = args.strategy.wing_width {
                strategy.wing_width = Some(wing_width);
                has_strategy_override = true;
            }

            if let Some(straddle_entry_days) = args.strategy.straddle_entry_days {
                strategy.straddle_entry_days = Some(straddle_entry_days);
                has_strategy_override = true;
            }

            if let Some(straddle_exit_days) = args.strategy.straddle_exit_days {
                strategy.straddle_exit_days = Some(straddle_exit_days);
                has_strategy_override = true;
            }

            if let Some(min_straddle_dte) = args.strategy.min_straddle_dte {
                strategy.min_straddle_dte = Some(min_straddle_dte);
                has_strategy_override = true;
            }

            if let Some(min_entry_price) = args.strategy.min_entry_price {
                strategy.min_entry_price = Some(min_entry_price);
                has_strategy_override = true;
            }

            if let Some(max_entry_price) = args.strategy.max_entry_price {
                strategy.max_entry_price = Some(max_entry_price);
                has_strategy_override = true;
            }

            if let Some(post_earnings_holding_days) = args.strategy.post_earnings_holding_days {
                strategy.post_earnings_holding_days = Some(post_earnings_holding_days);
                has_strategy_override = true;
            }

            // Only set overrides.strategy if user provided at least one strategy field
            if has_strategy_override {
                overrides.strategy = Some(strategy);
            }

            // Timing - parse time strings to hour/minute and populate generic timing fields
            let mut timing = CliTiming::default();
            if let Some(ref entry_time) = args.timing.entry_time {
                let (hour, minute) = parse_time(Some(entry_time.clone()))?;
                timing.entry_hour = hour;
                timing.entry_minute = minute;
            }
            if let Some(ref exit_time) = args.timing.exit_time {
                let (hour, minute) = parse_time(Some(exit_time.clone()))?;
                timing.exit_hour = hour;
                timing.exit_minute = minute;
            }
            // Populate generic timing fields from CLI args
            timing.timing_strategy = args.timing.timing_strategy.map(|t| t.to_string());
            timing.entry_days_before = args.timing.entry_days_before;
            timing.exit_days_before = args.timing.exit_days_before;
            timing.entry_offset = args.timing.entry_offset;
            timing.holding_days = args.timing.holding_days;
            timing.exit_days_after = args.timing.exit_days_after;

            if timing.entry_hour.is_some()
                || timing.exit_hour.is_some()
                || timing.timing_strategy.is_some()
                || timing.entry_days_before.is_some()
                || timing.exit_days_before.is_some()
                || timing.entry_offset.is_some()
                || timing.holding_days.is_some()
                || timing.exit_days_after.is_some()
            {
                overrides.timing = Some(timing);
            }

            // Metrics
            let mut metrics = CliMetrics::default();
            let mut has_metrics_override = false;
            if let Some(return_basis) = args.metrics.return_basis {
                metrics.return_basis = Some(return_basis.into());
                has_metrics_override = true;
            }
            if has_metrics_override {
                overrides.metrics = Some(metrics);
            }

            // Pricing
            let mut pricing = CliPricing::default();
            let mut has_pricing_override = false;
            if let Some(pricing_model) = args.pricing_model {
                pricing.model = Some(pricing_model.into());
                has_pricing_override = true;
            }
            if let Some(vol_model) = args.vol_model {
                pricing.vol_model = Some(vol_model.into());
                has_pricing_override = true;
            }
            if let Some(fill_policy) = args.fill_policy {
                pricing.fill = Some(fill_policy.into());
                has_pricing_override = true;
            }
            if has_pricing_override {
                overrides.pricing = Some(pricing);
            }

            // Strike matching
            if let Some(strike_match_mode) = args.strike_match_mode {
                overrides.strike_match_mode = Some(strike_match_mode.into());
            }

            // Selection criteria
            overrides.selection = Some(CliSelection {
                min_short_dte: args.selection.min_short_dte,
                max_short_dte: args.selection.max_short_dte,
                min_long_dte: args.selection.min_long_dte,
                max_long_dte: args.selection.max_long_dte,
                min_iv_ratio: args.selection.min_iv_ratio,
                min_iv_ratio_basis: args.selection.min_iv_ratio_basis.map(Into::into),
            });

            // Symbols and filters
            if let Some(ref symbols) = args.symbols {
                if !symbols.is_empty() {
                    overrides.symbols = Some(symbols.clone());
                }
            }
            // --min-market-cap parses into SelectionArgs but is a FilterSet field,
            // so it is not carried by the CliSelection block above. Without this
            // the flag is accepted, logged as "Market cap filter: NOT CONFIGURED"
            // and silently ignored. Threshold is in DOLLARS (cs-domain
            // rules/event.rs:15), not millions.
            if let Some(min_cap) = args.selection.min_market_cap {
                overrides.min_market_cap = Some(min_cap);
            }
            // Same situation as --min-market-cap: parsed in SelectionArgs, but
            // top-level AppConfig fields. Without these two lines both flags were
            // accepted and dropped (RS-1.3).
            overrides.min_notional = args.selection.min_notional;
            overrides.max_option_bar_age_minutes = args.selection.max_option_bar_age;
            if args.no_parallel {
                overrides.parallel = Some(false);
            }

            // Hedging: every flag overrides its [hedging] key and only --hedge
            // turns hedging on. The flags used to be read only with --hedge,
            // so a TOML-enabled hedge ignored them (RS-2.6), and
            // --track-realized-vol was never read at all (RS-2.3).
            let hedging = &args.hedging;
            overrides.hedging = Some(CliHedging {
                enabled: hedging.hedge.then_some(true),
                strategy: hedging.hedge_strategy.map(|s| s.to_string()),
                delta_threshold: hedging.delta_threshold,
                interval_hours: hedging.hedge_interval_hours,
                max_rehedges: hedging.max_rehedges,
                delta_mode: hedging.hedge_delta_mode.map(|m| m.to_string()),
                hv_window: hedging.hv_window,
                cost_per_share: hedging.hedge_cost_per_share,
                track_realized_vol: hedging.track_realized_vol.then_some(true),
            });

            // Attribution: the same rule as hedging (RS-2.6)
            overrides.attribution = Some(CliAttribution {
                enabled: args.attribution.attribution.then_some(true),
                vol_source: args.attribution.attribution_vol_source.clone(),
                snapshot_times: args.attribution.attribution_snapshots.clone(),
            });
        }

        Ok(overrides)
    }
}

impl Default for BacktestConfigBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::args::{
        AttributionArgs, BacktestArgs, GlobalArgs, HedgingArgs, MetricsArgs, RulesArgs,
        SelectionArgs, StrategyArgs, TimingArgs,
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
            conf,
            data_source: "finq".to_string(),
            ib_data_dir: None,
            earnings_source: crate::args::EarningsSourceArg::Nasdaq,
            earnings_dir: None,
            earnings_file: None,
            start: "2024-01-01".to_string(),
            end: "2024-02-01".to_string(),
            symbols: None,
            output: None,
            pricing_model: None,
            fill_policy: None,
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
                target_delta: None,
                min_iv_ratio: None,
                min_iv_ratio_basis: None,
                min_market_cap: None,
                min_notional: None,
                max_option_bar_age: None,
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
                min_straddle_dte: None,
                min_entry_price: None,
                max_entry_price: None,
                post_earnings_holding_days: None,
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
            },
            attribution: AttributionArgs {
                attribution: false,
                attribution_vol_source: None,
                attribution_snapshots: None,
            },
            rules: RulesArgs::default(),
            metrics: MetricsArgs::default(),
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
        };

        let result = BacktestConfigBuilder::from_args(&args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.conf)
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
        };

        let config = BacktestConfigBuilder::from_args(&args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.conf)
            .unwrap()
            .build_raw_config()
            .unwrap();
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
        };

        let config = BacktestConfigBuilder::from_args(&args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.conf)
            .unwrap()
            .build_raw_config()
            .unwrap();

        assert_eq!(config.option_type, Some(finq_core::OptionType::Put));
    }

    #[test]
    fn cli_min_iv_ratio_basis_reaches_config() {
        let global = GlobalArgs {
            data_dir: None,
            verbose: false,
        };
        let build = |basis: Option<crate::args::IvRatioBasisArg>| {
            let mut args = minimal_backtest_args(Vec::new());
            args.selection.min_iv_ratio = Some(1.3);
            args.selection.min_iv_ratio_basis = basis;
            BacktestConfigBuilder::from_args(&args)
                .without_system_config()
                .with_global(&global)
                .with_config_files(&args.conf)
                .unwrap()
                .build_raw_config()
                .unwrap()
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
        };

        let config = BacktestConfigBuilder::from_args(&args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.conf)
            .unwrap()
            .build_raw_config()
            .unwrap();
        let _ = fs::remove_file(conf_path);

        let min = &config.entry_checks.min_entry_cost;
        assert_eq!(min.calendar, rust_decimal::Decimal::new(10, 2));
        assert_eq!(min.straddle, rust_decimal::Decimal::new(50, 2));
    }

    /// --max-option-bar-age and the TOML key both reach the config; the
    /// default is 15 minutes (RS-6.2)
    #[test]
    fn max_option_bar_age_reaches_config() {
        let global = GlobalArgs {
            data_dir: None,
            verbose: false,
        };
        let build = |args: &crate::args::BacktestArgs| {
            BacktestConfigBuilder::from_args(args)
                .without_system_config()
                .with_global(&global)
                .with_config_files(&args.conf)
                .unwrap()
                .build_raw_config()
                .unwrap()
                .max_option_bar_age_minutes
        };

        assert_eq!(build(&minimal_backtest_args(Vec::new())), 15);

        let mut args = minimal_backtest_args(Vec::new());
        args.selection.max_option_bar_age = Some(60);
        assert_eq!(build(&args), 60);

        let conf_path = unique_test_path("max_option_bar_age.toml");
        fs::write(&conf_path, "max_option_bar_age_minutes = 30\n").unwrap();
        let from_toml = build(&minimal_backtest_args(vec![conf_path.clone()]));
        let _ = fs::remove_file(conf_path);
        assert_eq!(from_toml, 30);
    }

    /// The fill policy is legacy unless the flag or `[pricing.fill]` says otherwise
    #[test]
    fn fill_policy_reaches_config() {
        use cs_domain::{DensityFill, FillPolicy};
        let global = GlobalArgs {
            data_dir: None,
            verbose: false,
        };
        let build = |args: &crate::args::BacktestArgs| {
            BacktestConfigBuilder::from_args(args)
                .without_system_config()
                .with_global(&global)
                .with_config_files(&args.conf)
                .unwrap()
                .build_raw_config()
                .unwrap()
                .fill_policy
        };

        assert_eq!(
            build(&minimal_backtest_args(Vec::new())),
            FillPolicy::Legacy
        );

        let mut args = minimal_backtest_args(Vec::new());
        args.fill_policy = Some(crate::args::FillPolicyArg::Density);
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
            FillPolicy::Legacy => panic!("expected the density policy from the TOML"),
        }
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
        };
        let build = |args: &crate::args::BacktestArgs| {
            BacktestConfigBuilder::from_args(args)
                .without_system_config()
                .with_global(&global)
                .with_config_files(&args.conf)
                .unwrap()
                .build_raw_config()
        };
        let cases: [(&str, fn(&mut crate::args::BacktestArgs)); 4] = [
            ("--entry-iv-vs-hv", |a| a.rules.iv_hv_ratio = Some(1.5)),
            ("--entry-iv-vs-hv", |a| a.rules.iv_hv_window = Some(30)),
            ("--entry-iv-slope", |a| {
                a.rules.iv_slope_threshold = Some(0.1)
            }),
            ("--entry-iv-slope", |a| a.rules.iv_slope_short_dte = Some(5)),
        ];
        for (parent, set) in cases {
            let mut args = minimal_backtest_args(Vec::new());
            set(&mut args);
            let err = build(&args).unwrap_err().to_string();
            assert!(err.contains(parent), "{parent}: {err}");
        }
        // with the parent flag the same tuning is accepted
        let mut args = minimal_backtest_args(Vec::new());
        args.rules.entry_iv_vs_hv = true;
        args.rules.iv_hv_ratio = Some(1.5);
        assert!(build(&args).is_ok());
    }

    #[test]
    fn cli_min_notional_reaches_config() {
        let mut args = minimal_backtest_args(Vec::new());
        args.selection.min_notional = Some(100_000.0);
        let global = GlobalArgs {
            data_dir: None,
            verbose: false,
        };

        let config = BacktestConfigBuilder::from_args(&args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.conf)
            .unwrap()
            .build_raw_config()
            .unwrap();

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
        args.rules.entry_iv_slope = true;
        let global = GlobalArgs {
            data_dir: None,
            verbose: false,
        };

        let config = BacktestConfigBuilder::from_args(&args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.conf)
            .unwrap()
            .build_raw_config()
            .unwrap();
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
        };

        let result = BacktestConfigBuilder::from_args(&args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.conf)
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
        }
    }

    fn build_with(args: &BacktestArgs) -> anyhow::Result<cs_backtest::BacktestConfig> {
        BacktestConfigBuilder::from_args(args)
            .without_system_config()
            .with_global(&global())
            .with_config_files(&args.conf)
            .unwrap()
            .build_raw_config()
    }

    #[test]
    fn track_realized_vol_flag_reaches_hedge_config() {
        let mut args = minimal_backtest_args(Vec::new());
        args.hedging.hedge = true;
        let config = build_with(&args).unwrap();
        assert!(!config.hedge_config.track_realized_vol);

        args.hedging.track_realized_vol = true;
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
        args.hedging.hedge_interval_hours = Some(4);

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
        args.hedging.hedge_interval_hours = Some(4);
        let err = format!("{:#}", build_with(&args).unwrap_err());
        assert!(err.contains("hedging is off"), "{err}");

        let mut args = minimal_backtest_args(Vec::new());
        args.attribution.attribution_vol_source = Some("entry_iv".into());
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

        let config = build_with(&args);
        let _ = fs::remove_file(conf_path);
        let config = config.unwrap();

        assert_eq!(
            config.data_source.data_dir(),
            &PathBuf::from("/scratch/rs-2.8/data")
        );
        assert!(
            format!("{}", config.earnings_source).contains("/scratch/rs-2.8/earnings"),
            "{}",
            config.earnings_source
        );

        // --data-dir still wins over [paths]
        let conf_path = unique_test_path("paths_cli.toml");
        fs::write(&conf_path, "[paths]\ndata_dir = \"/scratch/rs-2.8/data\"\n").unwrap();
        let args = minimal_backtest_args(vec![conf_path.clone()]);
        let global = GlobalArgs {
            data_dir: Some(PathBuf::from("/scratch/rs-2.8/cli")),
            verbose: false,
        };
        let config = BacktestConfigBuilder::from_args(&args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.conf)
            .unwrap()
            .build_raw_config();
        let _ = fs::remove_file(conf_path);
        assert_eq!(
            config.unwrap().data_source.data_dir(),
            &PathBuf::from("/scratch/rs-2.8/cli")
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
                Commands::Backtest(args) => args.symbols,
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
        let hhmm = |t: cs_domain::MarketTime| format!("{:02}:{:02}", t.hour, t.minute);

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
        };

        let result = BacktestConfigBuilder::from_args(&args)
            .without_system_config()
            .with_global(&global)
            .with_config_files(&args.conf)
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
            .with_config_files(&args.conf)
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
}
