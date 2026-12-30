//! BacktestConfig builder from CLI args

use anyhow::{Context, Result};
use chrono::NaiveDate;
use std::path::PathBuf;

use super::validation::validate_run_input;
use crate::args::{BacktestArgs, CommonRunArgs, DataSourceArg, GlobalArgs, StrategyArgs};
use crate::cli_args::CliOverrides;
use crate::config::{load_config_with_base, load_config_with_system_and_base, AppConfig};
use cs_app::{DataSourceConfig, EarningsProvider, EarningsSourceConfig};
use cs_backtest::BacktestConfig;

/// Builder for BacktestConfig from CLI args
pub struct BacktestConfigBuilder {
    config_files: Vec<PathBuf>,
    global: Option<GlobalArgs>,
    args: Option<CommonRunArgs>,
    /// Single-structure overrides; `matrix` has none
    strategy: Option<StrategyArgs>,
    /// Optional lowest-priority default for `selection.min_exit_dte`.
    default_min_exit_dte: Option<i64>,
    /// Read the machine's system.toml (off in tests)
    read_system_config: bool,
    /// Ambient `EARNINGS_DATA_DIR`, injected by the commands so tests stay hermetic
    env_earnings_dir: Option<PathBuf>,
}

impl BacktestConfigBuilder {
    /// Create builder with defaults
    pub fn new() -> Self {
        Self {
            config_files: Vec::new(),
            global: None,
            args: None,
            strategy: None,
            default_min_exit_dte: None,
            read_system_config: true,
            env_earnings_dir: None,
        }
    }

    /// The `EARNINGS_DATA_DIR` of this process; empty counts as unset
    pub fn env_earnings_dir() -> Option<PathBuf> {
        std::env::var_os("EARNINGS_DATA_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    }

    /// Use `dir` when `--earnings-dir` is absent, unless demo earnings apply
    pub fn with_env_earnings_dir(mut self, dir: Option<PathBuf>) -> Self {
        self.env_earnings_dir = dir;
        self
    }

    /// Create builder from backtest args
    pub fn from_args(args: &BacktestArgs) -> Self {
        Self {
            strategy: Some(args.strategy.clone()),
            ..Self::from_common(&args.common)
        }
    }

    /// Create builder from the flags every run command shares
    pub fn from_common(args: &CommonRunArgs) -> Self {
        Self {
            args: Some(args.clone()),
            ..Self::new()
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

    /// Ignore the machine's system.toml, so a run or test depends only on
    /// its explicit inputs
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
    /// Returns `(config, data_source, earnings_source)` separately so the
    /// factory can wire each independently (ADR-0003, SPEC-one-execution-path R5).
    pub fn build(self) -> Result<(BacktestConfig, DataSourceConfig, EarningsSourceConfig)> {
        let (config, data_source, earnings_source) = self.build_raw_config()?;
        config
            .timing_spec()
            .map_err(|e| anyhow::anyhow!("Invalid timing strategy configuration: {e}"))?;
        // Stop before any data loads when a legacy filter cannot be migrated,
        // a rule is not implemented or the structure does not support an
        // option (RS-1.5, RS-1.6, RS-1.8)
        config
            .validate()
            .context("Invalid backtest configuration")?;
        validate_run_input(&config, &data_source, &earnings_source)
            .context("Backtest input validation failed")?;
        Ok((config, data_source, earnings_source))
    }

    /// Build the intermediate `BacktestConfig` (TOML DTO) alongside the
    /// resolved `DataSourceConfig` and `EarningsSourceConfig`.
    pub fn build_raw_config(
        self,
    ) -> Result<(BacktestConfig, DataSourceConfig, EarningsSourceConfig)> {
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
            let legacy_dte_flag_given = args.selection.min_short_dte.is_some()
                || args.selection.max_short_dte.is_some()
                || args.selection.min_long_dte.is_some()
                || args.selection.max_long_dte.is_some()
                || args.selection.min_exit_dte.is_some();
            anyhow::ensure!(
                app_config.expiries.is_empty() || !legacy_dte_flag_given,
                "cannot combine [expiries] with legacy CLI DTE flags \
                 (--min-short-dte/--max-short-dte/--min-long-dte/--max-long-dte/--min-exit-dte); \
                 edit [expiries.<slot>] instead"
            );
            anyhow::ensure!(
                args.selection.target_delta.is_none()
                    || app_config.strategy.selection_type != cs_backtest::SelectionType::ATM,
                "--target-delta has no effect with ATM selection; \
                 pass --selection delta (calendars only) or use --wing-delta for OTM wings"
            );
        }

        // Convert AppConfig to BacktestConfig
        let mut config = app_config.to_backtest_config()?;

        // Handle data source configuration from CLI args
        let data_source = if let Some(ref args) = self.args {
            args.data_source.into_data_source_config(
                app_config.paths.data_dir.clone(),
                args.ib_data_dir.clone(),
            )?
        } else {
            DataSourceConfig::for_data_dir(app_config.paths.data_dir.clone())
        };

        // Parse and set dates from args (required)
        let earnings_source = if let Some(ref args) = self.args {
            config.start_date = Self::parse_date(&args.start)?;
            config.end_date = Self::parse_date(&args.end)?;

            // Build unified EarningsSourceConfig from CLI args.
            // Priority: --earnings-file > --earnings-source > demo default > provider default.
            let earnings_source = if let Some(ref earnings_file) = args.earnings_file {
                EarningsSourceConfig::file(earnings_file.clone())
            } else if let Some(arg) = args.earnings_source {
                arg.into_earnings_source_config(app_config.paths.earnings_dir.clone())
            } else if matches!(data_source, DataSourceConfig::Demo) && args.earnings_dir.is_none() {
                EarningsSourceConfig::Demo
            } else {
                // --earnings-dir (or EARNINGS_DATA_DIR) over [paths] earnings_dir
                let dir = app_config.paths.earnings_dir.clone();
                EarningsSourceConfig::provider(EarningsProvider::default(), dir)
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
            earnings_source
        } else {
            EarningsSourceConfig::provider(
                EarningsProvider::default(),
                app_config.paths.earnings_dir.clone(),
            )
        };

        Ok((config, data_source, earnings_source))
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

    /// Build CliOverrides from the run args and GlobalArgs
    fn build_cli_overrides(&self) -> Result<CliOverrides> {
        use crate::cli_args::CliPaths;

        let mut overrides = CliOverrides::default();

        // Paths: --data-dir (clap reads FINQ_DATA_DIR) and --earnings-dir
        // (else EARNINGS_DATA_DIR) layer over [paths] like any other override
        let data_dir = self.global.as_ref().and_then(|g| g.data_dir.clone());
        let earnings_dir = self.args.as_ref().and_then(|a| {
            let demo_earnings = matches!(a.data_source, DataSourceArg::Demo)
                && a.earnings_file.is_none()
                && a.earnings_source.is_none();
            a.earnings_dir
                .clone()
                .or_else(|| self.env_earnings_dir.clone().filter(|_| !demo_earnings))
        });
        if data_dir.is_some() || earnings_dir.is_some() {
            overrides.paths = Some(CliPaths {
                data_dir,
                earnings_dir,
            });
        }

        let Some(ref args) = self.args else {
            return Ok(overrides);
        };

        // A group with no flag given serializes empty and overrides nothing
        let mut strategy = match &self.strategy {
            Some(strategy) => strategy.to_cli_strategy()?,
            None => Default::default(),
        };
        strategy.target_delta = args.selection.target_delta;
        overrides.strategy = Some(strategy);
        overrides.timing = Some(args.timing.to_cli_timing()?);
        overrides.metrics = Some(args.metrics.to_cli_metrics());
        overrides.pricing = Some(args.to_cli_pricing());
        overrides.selection = Some(args.selection.to_cli_selection());
        overrides.hedging = Some(args.hedging.to_cli_hedging());
        overrides.attribution = Some(args.attribution.to_cli_attribution());
        overrides.strike_match_mode = args.strike_match_mode.map(Into::into);
        overrides.symbols = args.symbols.clone().filter(|s| !s.is_empty());
        // Parsed with the selection flags but top-level config keys (RS-1.3);
        // --min-market-cap is in dollars (cs-domain rules/event.rs)
        overrides.min_market_cap = args.selection.min_market_cap;
        overrides.min_notional = args.selection.min_notional;
        overrides.max_option_bar_age_minutes = args.selection.max_option_bar_age;
        overrides.parallel = args.no_parallel.then_some(false);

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
