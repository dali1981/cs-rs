//! BacktestConfig builder from CLI args

use anyhow::{Context, Result};
use chrono::NaiveDate;
use std::path::PathBuf;

use super::validation::validate_run_input;
use crate::args::{BacktestArgs, GlobalArgs};
use crate::cli_args::CliOverrides;
use crate::config::{load_config_with_base, load_config_with_system_and_base, AppConfig};
use crate::mapping::map_config_to_command;
use cs_backtest::{BacktestConfig, DataSourceConfig, EarningsSourceConfig, RunBacktestCommand};

/// Builder for BacktestConfig from CLI args
pub struct BacktestConfigBuilder {
    config_files: Vec<PathBuf>,
    global: Option<GlobalArgs>,
    args: Option<BacktestArgs>,
    /// Optional lowest-priority default for `selection.min_exit_dte`.
    default_min_exit_dte: Option<i64>,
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
            default_min_exit_dte: None,
            read_system_config: true,
        }
    }

    /// Create builder from backtest args
    pub fn from_args(args: &BacktestArgs) -> Self {
        Self {
            config_files: Vec::new(),
            global: None,
            args: Some(args.clone()),
            default_min_exit_dte: None,
            read_system_config: true,
        }
    }

    /// Set the lowest-priority default for `selection.min_exit_dte`, so TOML
    /// configs and explicit CLI flags still override it cleanly.
    pub fn with_default_min_exit_dte(mut self, min_exit_dte: i64) -> Self {
        self.default_min_exit_dte = Some(min_exit_dte);
        self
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
        let mut base = AppConfig::default();
        if let Some(min_exit_dte) = self.default_min_exit_dte {
            base.selection.min_exit_dte = min_exit_dte;
        }
        let app_config = if self.read_system_config {
            load_config_with_base(base, &self.config_files, cli_overrides)
        } else {
            load_config_with_system_and_base(base, None, &self.config_files, cli_overrides)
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
            if let Some(missing_quote_policy) = args.missing_quote_policy {
                pricing.missing_quote_policy = Some(missing_quote_policy.into());
                has_pricing_override = true;
            }
            if let Some(deep_itm_policy) = args.deep_itm_policy {
                pricing.deep_itm_policy = Some(deep_itm_policy.into());
                has_pricing_override = true;
            }
            if let Some(calendar_arb_policy) = args.calendar_arb_policy {
                pricing.calendar_arb_policy = Some(calendar_arb_policy.into());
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
                min_exit_dte: args.selection.min_exit_dte,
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
                capital_basis: hedging.hedge_capital_basis.map(Into::into),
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
mod tests;
