//! Layered configuration loading for cs-cli
//!
//! Configuration priority (highest to lowest):
//! 1. CLI arguments
//! 2. Strategy config file (--conf)
//! 3. System config (~/.config/cs/system.toml, or the platform config directory;
//!    two different copies are an error, and the file used is logged)
//! 4. Code defaults

use anyhow::Result;
use figment::{
    providers::{Format, Serialized, Toml},
    Figment,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::cli_args::CliOverrides;
use cs_analytics::{InterpolationMode, PricingModel};
use cs_backtest::{SelectionType, SpreadType};
use cs_domain::{
    AttributionConfig, MarginConfig, ReturnBasis, SnapshotTimes, StrikeMatchMode, VolatilitySource,
};

/// Full layered configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppConfig {
    pub paths: PathsConfig,
    pub timing: TimingConfig,
    pub selection: SelectionConfig,
    /// Structure-agnostic named expiry rules (replaces legacy `[selection]` DTE bounds when set).
    #[serde(default)]
    pub expiries: BTreeMap<String, cs_domain::ExpiryRule>,
    pub strategy: StrategyConfig,
    pub pricing: PricingConfig,
    pub metrics: MetricsConfig,
    #[serde(default)]
    pub margin: MarginConfig,
    pub hedging: HedgingConfig,
    pub attribution: AttributionConfig,
    #[serde(default)]
    pub strike_match_mode: StrikeMatchMode,
    pub symbols: Option<Vec<String>>,
    pub min_market_cap: Option<u64>,
    /// Run the trades of a batch concurrently (interleaved async tasks on one thread, not
    /// several threads) instead of one after another.
    pub parallel: bool,
    /// Skip an event whose front-month at-the-money IV is above this (1.5 = 150%): a strategy
    /// filter, "do not trade when volatility is already extreme". Off when absent (ADR-0007).
    pub max_entry_iv: Option<f64>,
    /// Drop a priced trade when any leg's IV is above this (2.0 = 200%): a data-quality guard,
    /// "this leg's IV is probably a bad fit". When absent it takes the value of `max_entry_iv`,
    /// so a config that only sets `max_entry_iv` behaves as before (ADR-0007).
    pub max_leg_iv: Option<f64>,
    pub min_notional: Option<f64>,
    /// Oldest option bar used as a current price, minutes from the bar's
    /// close to the entry or exit time (RS-6.2)
    pub max_option_bar_age_minutes: u32,
    /// Trading costs configuration (slippage + commission)
    #[serde(default)]
    pub trading_costs: cs_domain::TradingCostConfig,
    /// Entry rules configuration
    #[serde(default)]
    pub rules: cs_domain::FileRulesConfig,
    /// Thresholds a priced trade must clear before it is simulated
    #[serde(default)]
    pub entry_checks: cs_backtest::EntryChecks,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PathsConfig {
    pub data_dir: PathBuf,
    pub earnings_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "RawTimingConfig")]
pub struct TimingConfig {
    pub entry_hour: u32,
    pub entry_minute: u32,
    pub exit_hour: u32,
    pub exit_minute: u32,
    // Generic timing specification fields
    pub timing_strategy: Option<String>,
    pub entry_days_before: Option<u16>,
    pub exit_days_before: Option<u16>,
    pub entry_offset: Option<i16>,
    pub holding_days: Option<u16>,
    pub exit_days_after: Option<u16>,
}

/// Wire shape of [`TimingConfig`], so an impossible time fails on load.
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawTimingConfig {
    entry_hour: u32,
    entry_minute: u32,
    exit_hour: u32,
    exit_minute: u32,
    // Generic timing specification fields
    timing_strategy: Option<String>,
    entry_days_before: Option<u16>,
    exit_days_before: Option<u16>,
    entry_offset: Option<i16>,
    holding_days: Option<u16>,
    exit_days_after: Option<u16>,
}

impl Default for RawTimingConfig {
    fn default() -> Self {
        let TimingConfig {
            entry_hour,
            entry_minute,
            exit_hour,
            exit_minute,
            timing_strategy,
            entry_days_before,
            exit_days_before,
            entry_offset,
            holding_days,
            exit_days_after,
        } = TimingConfig::default();
        Self {
            entry_hour,
            entry_minute,
            exit_hour,
            exit_minute,
            timing_strategy,
            entry_days_before,
            exit_days_before,
            entry_offset,
            holding_days,
            exit_days_after,
        }
    }
}

impl TryFrom<RawTimingConfig> for TimingConfig {
    type Error = String;

    fn try_from(raw: RawTimingConfig) -> Result<Self, Self::Error> {
        cs_domain::TimingConfig {
            entry_hour: raw.entry_hour,
            entry_minute: raw.entry_minute,
            exit_hour: raw.exit_hour,
            exit_minute: raw.exit_minute,
        }
        .validate()
        .map_err(|reason| format!("[timing] {reason}"))?;
        Ok(Self {
            entry_hour: raw.entry_hour,
            entry_minute: raw.entry_minute,
            exit_hour: raw.exit_hour,
            exit_minute: raw.exit_minute,
            timing_strategy: raw.timing_strategy,
            entry_days_before: raw.entry_days_before,
            exit_days_before: raw.exit_days_before,
            entry_offset: raw.entry_offset,
            holding_days: raw.holding_days,
            exit_days_after: raw.exit_days_after,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SelectionConfig {
    pub min_short_dte: i32,
    pub max_short_dte: i32,
    pub min_long_dte: i32,
    pub max_long_dte: i32,
    /// Minimum remaining calendar days to expiry at exit (0 = expiry >= exit_date)
    pub min_exit_dte: i64,
    pub min_iv_ratio: Option<f64>,
    /// What min_iv_ratio compares: "atm-7-30" (default) or "traded-legs"
    pub min_iv_ratio_basis: cs_domain::IvRatioBasis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StrategyConfig {
    #[serde(default, alias = "spread")]
    pub spread_type: SpreadType,
    #[serde(default, alias = "selection")]
    pub selection_type: SelectionType,
    /// Calendar spreads: "call" or "put" (unset = call)
    pub option_type: Option<cs_domain::CallPut>,
    pub target_delta: f64,
    pub delta_range: (f64, f64),
    pub delta_scan_steps: usize,
    pub wing_width: f64,
    pub straddle_entry_days: usize,
    pub straddle_exit_days: usize,
    pub min_entry_price: Option<f64>,
    pub max_entry_price: Option<f64>,
    pub post_earnings_holding_days: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PricingConfig {
    #[serde(default)]
    pub model: PricingModel,
    #[serde(default)]
    pub vol_model: InterpolationMode,
    /// `{ kind = "legacy" }` (default) or `{ kind = "density", ... }`: see docs/execution_price_policy.md
    #[serde(default)]
    pub fill: cs_domain::FillPolicy,
    /// Policy when same-type surface quotes are absent (default: "error")
    #[serde(default)]
    pub missing_quote_policy: cs_domain::MissingQuotePolicy,
    /// Policy for deep-ITM delta-1 options outside core IV surface builder (default: "off")
    #[serde(default)]
    pub deep_itm_policy: cs_domain::DeepItmPolicy,
    /// Policy for static calendar no-arbitrage violations (default: "allow")
    #[serde(default)]
    pub calendar_arb_policy: cs_domain::CalendarArbPolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetricsConfig {
    pub return_basis: ReturnBasis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HedgingConfig {
    pub enabled: bool,
    pub strategy: String, // "time", "delta", "gamma"
    pub interval_hours: u64,
    pub delta_threshold: f64,
    /// What `strategy = "gamma"` watches (ADR-0006):
    /// "delta_drift" (default): hedge when |gamma| x spot x 0.01 > delta_threshold, i.e. the delta
    ///   moves by more than delta_threshold over a 1% move; right at any share price.
    /// "dollar_gamma": hedge when |gamma| x spot^2 x 0.01 > gamma_dollar_threshold, a fixed dollar
    ///   exposure whatever the share price.
    pub gamma_trigger: String,
    /// Used only by gamma_trigger = "dollar_gamma"; 10.0 is the old default at a $100 stock
    pub gamma_dollar_threshold: f64,
    pub max_rehedges: Option<usize>,
    pub cost_per_share: f64,
    pub delta_mode: String, // "gamma", "entry-hv", "entry-iv", "current-hv", "current-iv", "historical-iv"
    pub hv_window: u32,     // HV lookback window in days
    pub track_realized_vol: bool,
    /// Margin rate for short hedge positions (Issue D fix)
    /// Default is 0.5 (50%). Typical broker requirements range from 25-50%.
    pub margin_rate: Option<f64>,
    /// How stock-hedge capital is measured for return metrics (ADR-0008)
    pub capital_basis: cs_domain::HedgeCapitalBasis,
}

// Default implementations
impl Default for AppConfig {
    fn default() -> Self {
        Self {
            paths: PathsConfig::default(),
            timing: TimingConfig::default(),
            selection: SelectionConfig::default(),
            expiries: BTreeMap::new(),
            strategy: StrategyConfig::default(),
            pricing: PricingConfig::default(),
            metrics: MetricsConfig::default(),
            margin: MarginConfig::default(),
            hedging: HedgingConfig::default(),
            attribution: AttributionConfig::default(),
            strike_match_mode: StrikeMatchMode::default(),
            symbols: None,
            min_market_cap: None,
            parallel: true,
            max_entry_iv: None,
            max_leg_iv: None,
            min_notional: None,
            max_option_bar_age_minutes: cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
            trading_costs: cs_domain::TradingCostConfig::default(),
            rules: cs_domain::FileRulesConfig::default(),
            entry_checks: cs_backtest::EntryChecks::default(),
        }
    }
}

impl Default for PathsConfig {
    fn default() -> Self {
        Self {
            // Home defaults only: the env variables arrive as CLI overrides
            data_dir: cs_app::default_data_dir_path(),
            earnings_dir: cs_app::default_earnings_dir_path(),
        }
    }
}

impl Default for TimingConfig {
    fn default() -> Self {
        use cs_domain::MarketTime;
        Self {
            entry_hour: MarketTime::DEFAULT_ENTRY.hour,
            entry_minute: MarketTime::DEFAULT_ENTRY.minute,
            exit_hour: MarketTime::DEFAULT_HEDGE_CHECK.hour,
            exit_minute: MarketTime::DEFAULT_HEDGE_CHECK.minute,
            timing_strategy: None,
            entry_days_before: None,
            exit_days_before: None,
            entry_offset: None,
            holding_days: None,
            exit_days_after: None,
        }
    }
}

impl Default for SelectionConfig {
    fn default() -> Self {
        Self {
            min_short_dte: 3,
            max_short_dte: 45,
            min_long_dte: 14,
            max_long_dte: 90,
            min_exit_dte: 0,
            min_iv_ratio: None,
            min_iv_ratio_basis: cs_domain::IvRatioBasis::default(),
        }
    }
}

impl Default for StrategyConfig {
    fn default() -> Self {
        Self {
            spread_type: SpreadType::default(),
            selection_type: SelectionType::default(),
            option_type: None,
            target_delta: 0.50,
            delta_range: (0.25, 0.75),
            delta_scan_steps: 5,
            wing_width: 10.0,
            straddle_entry_days: 5,
            straddle_exit_days: 1,
            min_entry_price: None,
            max_entry_price: None,
            post_earnings_holding_days: 5,
        }
    }
}

impl Default for PricingConfig {
    fn default() -> Self {
        Self {
            model: PricingModel::default(),
            vol_model: InterpolationMode::default(),
            fill: cs_domain::FillPolicy::default(),
            missing_quote_policy: cs_domain::MissingQuotePolicy::default(),
            deep_itm_policy: cs_domain::DeepItmPolicy::default(),
            calendar_arb_policy: cs_domain::CalendarArbPolicy::default(),
        }
    }
}

impl Default for MetricsConfig {
    fn default() -> Self {
        Self {
            return_basis: ReturnBasis::default(),
        }
    }
}

impl Default for HedgingConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            strategy: "delta".to_string(),
            interval_hours: 24,
            delta_threshold: 0.10,
            gamma_trigger: "delta_drift".to_string(),
            gamma_dollar_threshold: 10.0,
            max_rehedges: None,
            cost_per_share: 0.01,
            delta_mode: "gamma".to_string(),
            hv_window: 20,
            track_realized_vol: false,
            margin_rate: None, // Will use default 0.5 (50%)
            capital_basis: cs_domain::HedgeCapitalBasis::default(),
        }
    }
}

/// Load configuration with full layering over an explicit base [`AppConfig`].
pub fn load_config_with_base(
    base: AppConfig,
    conf_files: &[PathBuf],
    cli_overrides: CliOverrides,
) -> Result<AppConfig> {
    let system_config = match dirs::home_dir() {
        Some(home) => find_system_config(&home, dirs::config_dir().as_deref())?,
        None => None,
    };
    load_config_with_system_and_base(base, system_config.as_deref(), conf_files, cli_overrides)
}

/// Load [`AppConfig`] for a command without run flags: system.toml (unless
/// `--no-system-config`), then `--conf` files, then `--data-dir` and `overrides`
#[cfg(feature = "experimental-cli")]
pub fn load_app_config(
    global: &crate::args::GlobalArgs,
    conf_files: &[PathBuf],
    mut overrides: CliOverrides,
) -> Result<AppConfig> {
    if let Some(data_dir) = global.data_dir.clone() {
        overrides
            .paths
            .get_or_insert_with(Default::default)
            .data_dir = Some(data_dir);
    }
    if global.no_system_config {
        load_config_with_system(None, conf_files, overrides)
    } else {
        load_config_with_base(AppConfig::default(), conf_files, overrides)
    }
}

/// Load configuration over an explicit system config (None = no system
/// config), so tests do not depend on the machine's files
#[cfg(any(test, feature = "experimental-cli"))]
pub fn load_config_with_system(
    system_config: Option<&Path>,
    conf_files: &[PathBuf],
    cli_overrides: CliOverrides,
) -> Result<AppConfig> {
    load_config_with_system_and_base(
        AppConfig::default(),
        system_config,
        conf_files,
        cli_overrides,
    )
}

/// Load configuration over an explicit base [`AppConfig`] and system config.
pub fn load_config_with_system_and_base(
    base: AppConfig,
    system_config: Option<&Path>,
    conf_files: &[PathBuf],
    mut cli_overrides: CliOverrides,
) -> Result<AppConfig> {
    match system_config {
        Some(path) => tracing::info!("System config: {}", path.display()),
        None => tracing::info!("System config: none (~/.config/cs/system.toml not found)"),
    }

    // Extract and store attribution CLI overrides before removing them from figment merge
    let cli_attribution = cli_overrides.attribution.take();

    let mut figment = Figment::new()
        // 1. Code defaults (lowest priority)
        .merge(Serialized::defaults(base));

    // 2. System config (if exists)
    if let Some(system_config) = system_config {
        figment = figment.merge(Toml::file(system_config));
    }

    // 3. Strategy config files (in order, each merges on top)
    for conf_path in conf_files {
        figment = figment.merge(Toml::file(conf_path));
    }

    // 4. CLI overrides (highest priority) - without attribution to avoid deserialization issues
    figment = figment.merge(Serialized::defaults(cli_overrides));

    // Extract and post-process
    let mut config: AppConfig = figment.extract()?;

    // Debug: Log extracted values
    tracing::debug!(
        "Figment extracted: min_market_cap={:?}, max_entry_iv={:?}, rules.market={:?}",
        config.min_market_cap,
        config.max_entry_iv,
        config.rules.market.as_ref().map(|m| m.len())
    );

    // 5. Apply attribution CLI overrides manually (converting strings to enums)
    if let Some(cli_attr) = cli_attribution {
        if let Some(enabled) = cli_attr.enabled {
            config.attribution.enabled = enabled;
        }
        if let Some(vol_source_str) = cli_attr.vol_source {
            config.attribution.vol_source =
                parse_volatility_source(&vol_source_str, config.hedging.hv_window)?;
        }
        if let Some(snapshot_times_str) = cli_attr.snapshot_times {
            config.attribution.snapshot_times = parse_snapshot_times(&snapshot_times_str)?;
        }
    }

    // Expand tilde in paths
    config.paths.data_dir = expand_tilde(&config.paths.data_dir);
    config.paths.earnings_dir = expand_tilde(&config.paths.earnings_dir);

    Ok(config)
}

/// The system config: `~/.config/cs/system.toml`, the documented path, or the
/// platform config directory (`~/Library/Application Support/cs/` on macOS).
///
/// Only the platform directory used to be read, so on macOS the documented
/// file was dead and no log said which file applied (RS-2.9). Two files
/// with different contents are an error: keep one.
fn find_system_config(home: &Path, config_dir: Option<&Path>) -> Result<Option<PathBuf>> {
    let documented = home.join(".config/cs/system.toml");
    let platform = config_dir.map(|dir| dir.join("cs/system.toml"));

    let mut found: Vec<PathBuf> = Vec::new();
    for candidate in std::iter::once(documented).chain(platform) {
        if candidate.is_file() && !found.contains(&candidate) {
            found.push(candidate);
        }
    }

    if let [first, second] = found.as_slice() {
        if std::fs::read(first)? != std::fs::read(second)? {
            anyhow::bail!(
                "two different system configs: {} and {}; keep one ({} is the documented path)",
                first.display(),
                second.display(),
                first.display()
            );
        }
    }
    Ok(found.into_iter().next())
}

/// An HV or historical-IV lookback needs two returns for a standard deviation
fn check_hv_window(hv_window: u32) -> Result<u32> {
    anyhow::ensure!(
        hv_window >= 2,
        "hv_window must be at least 2 days (got {hv_window})"
    );
    Ok(hv_window)
}

/// Parse volatility source from CLI string. The HV sources use `hv_window`
/// (`--hv-window`, `[hedging] hv_window`); they hard-coded 20 days (RS-2.2).
fn parse_volatility_source(s: &str, hv_window: u32) -> Result<VolatilitySource> {
    match s.to_lowercase().as_str() {
        "entry_iv" | "entry-iv" => Ok(VolatilitySource::EntryIV),
        "entry_hv" | "entry-hv" => Ok(VolatilitySource::EntryHV {
            window: check_hv_window(hv_window)?,
        }),
        "current_market_iv" | "current-market-iv" | "current_iv" | "current-iv" => {
            Ok(VolatilitySource::CurrentMarketIV)
        }
        "current_hv" | "current-hv" => Ok(VolatilitySource::CurrentHV {
            window: check_hv_window(hv_window)?,
        }),
        "historical_average_iv" | "historical-average-iv" => Err(anyhow::anyhow!(
            "HistoricalAverageIV is not supported for attribution; \
             expected one of: entry_iv, entry_hv, current_market_iv, current_hv"
        )),
        _ => Err(anyhow::anyhow!(
            "Invalid volatility source: '{}'. Expected one of: entry_iv, entry_hv, current_market_iv, current_hv",
            s
        )),
    }
}

/// Parse an explicit `HH:MM` Eastern Time clock pair.
fn parse_hh_mm(token: &str) -> Result<(u32, u32)> {
    let (h, m) = token
        .trim()
        .split_once(':')
        .ok_or_else(|| anyhow::anyhow!("expected HH:MM, got '{token}'"))?;
    let hour: u32 = h
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid hour in '{token}'"))?;
    let minute: u32 = m
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid minute in '{token}'"))?;
    Ok((hour, minute))
}

/// Parse snapshot times from CLI string (`open_close`, `close_only`, or `HH:MM,HH:MM` ET).
fn parse_snapshot_times(s: &str) -> Result<SnapshotTimes> {
    match s.to_lowercase().as_str() {
        "open_close" | "open-close" => Ok(SnapshotTimes::OpenClose),
        "close_only" | "close-only" => Ok(SnapshotTimes::CloseOnly),
        // The bare word carries no hours; explicit HH:MM,HH:MM or TOML is required
        "custom" => anyhow::bail!(
            "snapshot times 'custom' cannot be given as a flag (it has no hours); \
             use open_close, close_only, HH:MM,HH:MM (ET), or set [attribution] snapshot_times in the config file"
        ),
        other => {
            if let Some((open_s, close_s)) = other.split_once(',') {
                let (open_hour, open_minute) = parse_hh_mm(open_s)?;
                let (close_hour, close_minute) = parse_hh_mm(close_s)?;
                let times = SnapshotTimes::Custom {
                    open_hour,
                    open_minute,
                    close_hour,
                    close_minute,
                };
                times
                    .eastern_times()
                    .map_err(|e| anyhow::anyhow!("Invalid snapshot times '{s}': {e}"))?;
                return Ok(times);
            }
            Err(anyhow::anyhow!(
                "Invalid snapshot times: '{}'. Expected one of: open_close, close_only, or HH:MM,HH:MM (ET)",
                s
            ))
        }
    }
}

fn expand_tilde(path: &PathBuf) -> PathBuf {
    if path.starts_with("~") {
        if let Some(home) = dirs::home_dir() {
            let path_str = path.to_string_lossy();
            let without_tilde = path_str.strip_prefix("~").unwrap_or(&path_str);
            let without_tilde = without_tilde.strip_prefix("/").unwrap_or(without_tilde);
            return home.join(without_tilde);
        }
    }
    path.clone()
}

impl AppConfig {
    /// Convert to BacktestConfig for use by backtest use case
    pub fn to_backtest_config(&self) -> Result<cs_backtest::BacktestConfig> {
        use chrono::NaiveDate;

        for (key, value) in [
            ("max_entry_iv", self.max_entry_iv),
            ("max_leg_iv", self.max_leg_iv),
        ] {
            if let Some(value) = value {
                anyhow::ensure!(
                    value.is_finite() && value > 0.0,
                    "{key} must be a finite number above 0 (got {value})"
                );
            }
        }
        anyhow::ensure!(
            self.hedging.cost_per_share.is_finite() && self.hedging.cost_per_share >= 0.0,
            "[hedging] cost_per_share must be a finite number, 0 or more (got {})",
            self.hedging.cost_per_share
        );
        self.trading_costs
            .validate()
            .map_err(|reason| anyhow::anyhow!(reason))?;
        let timing = cs_domain::TimingConfig {
            entry_hour: self.timing.entry_hour,
            entry_minute: self.timing.entry_minute,
            exit_hour: self.timing.exit_hour,
            exit_minute: self.timing.exit_minute,
        };
        timing
            .validate()
            .map_err(|reason| anyhow::anyhow!("[timing] {reason}"))?;

        Ok(cs_backtest::BacktestConfig {
            start_date: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2020, 12, 31).unwrap(),
            timing,
            // Generic timing fields
            timing_strategy: self.timing.timing_strategy.clone(),
            entry_days_before: self.timing.entry_days_before,
            exit_days_before: self.timing.exit_days_before,
            entry_offset: self.timing.entry_offset,
            holding_days: self.timing.holding_days,
            exit_days_after: self.timing.exit_days_after,
            selection: cs_domain::TradeSelectionCriteria {
                min_short_dte: self.selection.min_short_dte,
                max_short_dte: self.selection.max_short_dte,
                min_long_dte: self.selection.min_long_dte,
                max_long_dte: self.selection.max_long_dte,
                min_exit_dte: self.selection.min_exit_dte,
                target_delta: Some(self.strategy.target_delta),
                min_iv_ratio: self.selection.min_iv_ratio,
                min_iv_ratio_basis: self.selection.min_iv_ratio_basis,
                max_bid_ask_spread_pct: None,
            },
            spread: self.strategy.spread_type,
            selection_strategy: self.strategy.selection_type,
            option_type: self.strategy.option_type,
            symbols: self.symbols.clone(),
            min_market_cap: self.min_market_cap,
            parallel: self.parallel,
            pricing_model: self.pricing.model,
            fill_policy: self.pricing.fill,
            condition_pricing: cs_domain::ConditionPricingConfig {
                missing_quote_policy: self.pricing.missing_quote_policy,
                deep_itm_policy: self.pricing.deep_itm_policy,
                calendar_arb_policy: self.pricing.calendar_arb_policy,
            },
            target_delta: self.strategy.target_delta,
            delta_range: self.strategy.delta_range,
            delta_scan_steps: self.strategy.delta_scan_steps,
            vol_model: self.pricing.vol_model,
            strike_match_mode: self.strike_match_mode,
            max_entry_iv: self.max_entry_iv,
            max_leg_iv: self.max_leg_iv,
            wing_width: self.strategy.wing_width,
            straddle_entry_days: self.strategy.straddle_entry_days,
            straddle_exit_days: self.strategy.straddle_exit_days,
            min_notional: self.min_notional,
            max_option_bar_age_minutes: self.max_option_bar_age_minutes,
            expiries: (!self.expiries.is_empty())
                .then(|| cs_domain::ExpirySchedule::new(self.expiries.clone())),
            min_entry_price: self.strategy.min_entry_price,
            entry_checks: self.entry_checks.clone(),
            max_entry_price: self.strategy.max_entry_price,
            post_earnings_holding_days: self.strategy.post_earnings_holding_days,
            hedge_config: self.hedging_to_domain_config()?,
            attribution_config: if self.attribution.enabled {
                Some(self.attribution.clone())
            } else {
                None
            },
            trading_costs: self.trading_costs.clone(),
            // Rules from TOML (CLI override applied in BacktestConfigBuilder)
            rules: self.rules.clone(),
            return_basis: self.metrics.return_basis,
            margin: self.margin.clone(),
            capture_daily_marks: false,
        })
    }

    /// Convert hedging config to domain HedgeConfig. An unknown strategy or
    /// delta mode is an error: a typo used to turn hedging off (RS-2.4) or
    /// hedge with the gamma approximation (RS-2.5).
    fn hedging_to_domain_config(&self) -> Result<cs_domain::HedgeConfig> {
        use cs_domain::HedgeConfig;
        use rust_decimal::Decimal;

        if let Some(margin_rate) = self.hedging.margin_rate {
            anyhow::ensure!(
                margin_rate.is_finite() && margin_rate > 0.0,
                "[hedging] margin_rate must be a finite number above 0 (got {margin_rate})"
            );
        }
        let strategy = parse_hedge_strategy(&self.hedging)?;
        let delta_computation = parse_delta_mode(&self.hedging.delta_mode, self.hedging.hv_window)?;
        if !self.hedging.enabled {
            return Ok(HedgeConfig {
                capital_basis: self.hedging.capital_basis,
                margin_rate: self
                    .hedging
                    .margin_rate
                    .unwrap_or(cs_domain::DEFAULT_HEDGE_MARGIN_RATE),
                ..HedgeConfig::default()
            });
        }

        let hedge_config = HedgeConfig {
            strategy,
            max_rehedges: self.hedging.max_rehedges,
            min_hedge_size: 1,
            transaction_cost_per_share: Decimal::try_from(self.hedging.cost_per_share)
                .unwrap_or(Decimal::ZERO),
            contract_multiplier: 100,
            delta_computation,
            // Auto-enable RV tracking when attribution is enabled (attribution needs vol data)
            track_realized_vol: self.hedging.track_realized_vol || self.attribution.enabled,
            margin_rate: self
                .hedging
                .margin_rate
                .unwrap_or(cs_domain::DEFAULT_HEDGE_MARGIN_RATE),
            capital_basis: self.hedging.capital_basis,
        };
        cs_domain::RehedgePolicy::for_config(&hedge_config).map_err(anyhow::Error::msg)?;
        Ok(hedge_config)
    }
}

/// `[hedging] strategy` / `--hedge-strategy`
fn parse_hedge_strategy(hedging: &HedgingConfig) -> Result<cs_domain::HedgeStrategy> {
    use chrono::Duration;
    use cs_domain::HedgeStrategy;

    match hedging.strategy.to_lowercase().as_str() {
        "time" => {
            // 0 never advances: the rehedge schedule would not end
            anyhow::ensure!(
                hedging.interval_hours >= 1,
                "[hedging] interval_hours must be at least 1 (got {})",
                hedging.interval_hours
            );
            Ok(HedgeStrategy::TimeBased {
                interval: Duration::hours(hedging.interval_hours as i64),
            })
        }
        "delta" => Ok(HedgeStrategy::DeltaThreshold {
            threshold: hedging.delta_threshold,
        }),
        "gamma" => match hedging
            .gamma_trigger
            .to_lowercase()
            .replace('-', "_")
            .as_str()
        {
            "delta_drift" => Ok(HedgeStrategy::GammaDrift {
                threshold: hedging.delta_threshold,
            }),
            "dollar_gamma" => {
                anyhow::ensure!(
                    hedging.gamma_dollar_threshold.is_finite()
                        && hedging.gamma_dollar_threshold > 0.0,
                    "[hedging] gamma_dollar_threshold must be a finite number above 0 (got {})",
                    hedging.gamma_dollar_threshold
                );
                Ok(HedgeStrategy::GammaDollar {
                    threshold: hedging.gamma_dollar_threshold,
                })
            }
            other => anyhow::bail!(
                "unknown [hedging] gamma_trigger '{other}': use delta_drift or dollar_gamma"
            ),
        },
        other => anyhow::bail!("unknown hedging strategy '{other}': use time, delta or gamma"),
    }
}

/// `[hedging] delta_mode` / `--hedge-delta-mode`; `hv_window` sizes the HV
/// modes and the historical-IV lookback
fn parse_delta_mode(mode: &str, hv_window: u32) -> Result<cs_domain::DeltaComputation> {
    use cs_domain::DeltaComputation;

    match mode.to_lowercase().replace('_', "-").as_str() {
        "gamma" | "gamma-approximation" => Ok(DeltaComputation::GammaApproximation),
        "entry-hv" => Ok(DeltaComputation::EntryHV {
            window: check_hv_window(hv_window)?,
        }),
        "entry-iv" => Ok(DeltaComputation::EntryIV { _marker: () }),
        "current-hv" => Ok(DeltaComputation::CurrentHV {
            window: check_hv_window(hv_window)?,
        }),
        "current-iv" | "current-market-iv" => Ok(DeltaComputation::CurrentMarketIV { _marker: () }),
        "historical-iv" | "historical-average-iv" => Ok(DeltaComputation::HistoricalAverageIV {
            lookback_days: hv_window,
            _marker: (),
        }),
        other => anyhow::bail!(
            "unknown hedging delta mode '{other}': use gamma, entry-hv, entry-iv, \
             current-hv, current-iv or historical-iv"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_impossible_entry_hour_is_an_error_not_a_panic() {
        let mut config = AppConfig::default();
        config.timing.entry_hour = 25;
        let err = config.to_backtest_config().unwrap_err().to_string();
        assert!(err.contains("entry_hour"), "{err}");
    }

    #[test]
    fn non_finite_or_negative_numbers_are_config_errors_naming_the_key() {
        let build = |edit: fn(&mut AppConfig)| {
            let mut config = AppConfig::default();
            edit(&mut config);
            config.to_backtest_config()
        };
        for bad in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
            let mut config = AppConfig::default();
            config.max_entry_iv = Some(bad);
            let err = config.to_backtest_config().unwrap_err().to_string();
            assert!(err.contains("max_entry_iv"), "{bad}: {err}");
            let mut config = AppConfig::default();
            config.max_leg_iv = Some(bad);
            let err = config.to_backtest_config().unwrap_err().to_string();
            assert!(err.contains("max_leg_iv"), "{bad}: {err}");
        }
        for bad in [f64::NAN, f64::NEG_INFINITY, -0.01] {
            let mut config = AppConfig::default();
            config.hedging.cost_per_share = bad;
            let err = config.to_backtest_config().unwrap_err().to_string();
            assert!(err.contains("cost_per_share"), "{bad}: {err}");
        }
        build(|c| c.max_entry_iv = Some(1.5)).unwrap();
        build(|c| c.hedging.cost_per_share = 0.0).unwrap();
    }

    /// `custom` returned a hard-coded 09:30/16:00 without saying so
    #[test]
    fn custom_snapshot_times_are_not_accepted_from_the_flag() {
        assert!(parse_snapshot_times("open_close").is_ok());
        assert!(parse_snapshot_times("close-only").is_ok());
        let err = parse_snapshot_times("custom").unwrap_err().to_string();
        assert!(err.contains("custom"), "{err}");
        assert!(err.contains("open_close"), "{err}");
    }

    #[test]
    fn explicit_hhmm_snapshot_times_are_parsed_and_validated() {
        assert_eq!(
            parse_snapshot_times("09:35,15:55").unwrap(),
            SnapshotTimes::Custom {
                open_hour: 9,
                open_minute: 35,
                close_hour: 15,
                close_minute: 55,
            }
        );
        assert!(parse_snapshot_times("25:00,15:55").is_err());
        assert!(parse_snapshot_times("09:35,15:99").is_err());
    }

    /// The error message sends users to the config file, so it must carry the hours
    #[test]
    fn custom_snapshot_times_can_be_set_in_the_config_file() {
        use figment::providers::{Format, Toml};
        let config: AttributionConfig = figment::Figment::from(Toml::string(
            "enabled = true\nsnapshot_times = { custom = { open_hour = 9, open_minute = 45, close_hour = 15, close_minute = 30 } }",
        ))
        .extract()
        .unwrap();
        assert_eq!(
            config.snapshot_times,
            SnapshotTimes::Custom {
                open_hour: 9,
                open_minute: 45,
                close_hour: 15,
                close_minute: 30
            }
        );
    }

    /// ADR-0006: `strategy = "gamma"` picks its trigger from `gamma_trigger`
    #[test]
    fn the_gamma_trigger_is_an_explicit_choice_with_delta_drift_as_default() {
        use cs_domain::HedgeStrategy;
        let strategy = |edit: &dyn Fn(&mut HedgingConfig)| {
            let mut hedging = HedgingConfig::default();
            hedging.strategy = "gamma".into();
            edit(&mut hedging);
            parse_hedge_strategy(&hedging)
        };
        assert!(matches!(
            strategy(&|_| {}).unwrap(),
            HedgeStrategy::GammaDrift { threshold } if threshold == 0.10
        ));
        assert!(matches!(
            strategy(&|h| h.gamma_trigger = "dollar_gamma".into()).unwrap(),
            HedgeStrategy::GammaDollar { threshold } if threshold == 10.0
        ));
        assert!(matches!(
            strategy(&|h| {
                h.gamma_trigger = "dollar-gamma".into();
                h.gamma_dollar_threshold = 25.0;
            })
            .unwrap(),
            HedgeStrategy::GammaDollar { threshold } if threshold == 25.0
        ));
        let err = strategy(&|h| h.gamma_trigger = "gama".into())
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("gamma_trigger") && err.contains("'gama'"),
            "{err}"
        );
        for bad in [0.0, -1.0, f64::NAN] {
            let err = strategy(&|h| {
                h.gamma_trigger = "dollar_gamma".into();
                h.gamma_dollar_threshold = bad;
            })
            .unwrap_err()
            .to_string();
            assert!(err.contains("gamma_dollar_threshold"), "{bad}: {err}");
        }
    }

    #[test]
    fn a_zero_hedge_interval_is_an_error() {
        let mut config = AppConfig::default();
        config.hedging.enabled = true;
        config.hedging.strategy = "time".into();
        config.hedging.interval_hours = 0;

        let err = config.to_backtest_config().unwrap_err().to_string();
        assert!(err.contains("interval_hours"), "{err}");
        config.hedging.interval_hours = 1;
        config.to_backtest_config().unwrap();
    }

    #[test]
    fn an_hv_window_below_two_is_an_error_where_an_hv_mode_uses_it() {
        for window in [0, 1] {
            let err = parse_volatility_source("entry_hv", window)
                .unwrap_err()
                .to_string();
            assert!(err.contains("hv_window"), "{err}");
            let err = parse_delta_mode("current-hv", window)
                .unwrap_err()
                .to_string();
            assert!(err.contains("hv_window"), "{err}");
        }
        // modes that do not use the window are not affected by it
        parse_volatility_source("current_market_iv", 0).unwrap();
        parse_delta_mode("gamma", 0).unwrap();
        parse_delta_mode("entry-hv", 2).unwrap();
    }

    #[test]
    fn unknown_hedge_strategy_is_an_error() {
        let mut config = AppConfig::default();
        config.hedging.enabled = true;
        config.hedging.strategy = "tme".into();

        let err = config.to_backtest_config().unwrap_err().to_string();
        assert!(err.contains("'tme'"), "{err}");
        assert!(err.contains("time, delta or gamma"), "{err}");
    }

    #[test]
    fn delta_modes_parse_strictly_with_aliases() {
        use cs_domain::DeltaComputation as D;
        assert_eq!(
            parse_delta_mode("entry_hv", 30).unwrap(),
            D::EntryHV { window: 30 }
        );
        assert_eq!(
            parse_delta_mode("entry-hv", 30).unwrap(),
            D::EntryHV { window: 30 }
        );
        assert!(matches!(
            parse_delta_mode("current-market-iv", 20).unwrap(),
            D::CurrentMarketIV { .. }
        ));
        assert!(matches!(
            parse_delta_mode("historical_iv", 20).unwrap(),
            D::HistoricalAverageIV {
                lookback_days: 20,
                ..
            }
        ));
        assert!(parse_delta_mode("gama", 20).is_err());
    }

    fn scratch_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let pid = std::process::id();
        let dir = std::env::temp_dir().join(format!("rs29_{name}_{pid}_{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_system_config(dir: &Path, contents: &str) -> PathBuf {
        let path = dir.join("cs/system.toml");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn load_config_rejects_two_system_configs() {
        let home = scratch_dir("two_configs");
        let library = home.join("Library/Application Support");
        write_system_config(&home.join(".config"), "[timing]\nentry_hour = 10\n");
        write_system_config(&library, "[timing]\nentry_hour = 9\n");

        let err = find_system_config(&home, Some(&library)).unwrap_err();
        assert!(
            err.to_string().contains("two different system configs"),
            "{err}"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn system_config_prefers_the_documented_path() {
        let home = scratch_dir("documented_path");
        let library = home.join("Library/Application Support");
        assert_eq!(find_system_config(&home, Some(&library)).unwrap(), None);

        let platform = write_system_config(&library, "[timing]\nentry_hour = 9\n");
        assert_eq!(
            find_system_config(&home, Some(&library)).unwrap(),
            Some(platform)
        );

        let documented = write_system_config(&home.join(".config"), "[timing]\nentry_hour = 9\n");
        // Identical copies are not a conflict; the documented one is used
        assert_eq!(
            find_system_config(&home, Some(&library)).unwrap(),
            Some(documented)
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn hv_attribution_sources_use_the_hv_window() {
        assert_eq!(
            parse_volatility_source("entry_hv", 30).unwrap(),
            VolatilitySource::EntryHV { window: 30 }
        );
        assert_eq!(
            parse_volatility_source("current-hv", 10).unwrap(),
            VolatilitySource::CurrentHV { window: 10 }
        );
    }

    /// configs/reference.toml is documentation that must stay loadable: it goes through the
    /// real loader and the config-to-run conversion, with no system config in the way
    #[test]
    fn the_reference_config_loads() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../configs/reference.toml");
        let config = load_config_with_system(None, &[path], CliOverrides::default()).unwrap();

        assert_eq!(config.max_entry_iv, Some(1.5));
        assert_eq!(config.max_leg_iv, Some(2.0));
        assert_eq!(config.pricing.fill, cs_domain::FillPolicy::FixedWindow);
        assert_eq!(config.hedging.strategy, "gamma");
        assert_eq!(config.hedging.gamma_trigger, "delta_drift");
        assert_eq!(
            config.hedging.capital_basis,
            cs_domain::HedgeCapitalBasis::PeakMargin
        );
        assert_eq!(config.metrics.return_basis, ReturnBasis::CapitalRequired);
        config.to_backtest_config().unwrap();
    }

    #[test]
    fn hedge_capital_basis_parses_and_margin_rate_validates() {
        use figment::providers::{Format, Toml};
        let config: AppConfig = figment::Figment::from(figment::providers::Serialized::defaults(
            AppConfig::default(),
        ))
        .merge(Toml::string(
            "[hedging]\nenabled = true\ncapital_basis = \"average_price\"\nmargin_rate = 0.25\n",
        ))
        .extract()
        .unwrap();
        let bt = config.to_backtest_config().unwrap();
        assert_eq!(
            bt.hedge_config.capital_basis,
            cs_domain::HedgeCapitalBasis::AveragePrice
        );
        assert_eq!(bt.hedge_config.margin_rate, 0.25);

        for bad in [0.0, -0.5, f64::NAN, f64::INFINITY] {
            let mut cfg = AppConfig::default();
            cfg.hedging.margin_rate = Some(bad);
            let err = cfg.to_backtest_config().unwrap_err().to_string();
            assert!(err.contains("margin_rate"), "{bad}: {err}");
        }

        for bad in [-0.01, f64::NAN, f64::INFINITY] {
            let mut cfg = AppConfig::default();
            cfg.trading_costs = cs_domain::TradingCostConfig::HalfSpread { spread_pct: bad };
            let err = cfg.to_backtest_config().unwrap_err().to_string();
            assert!(err.contains("spread_pct"), "{bad}: {err}");
        }
    }

    #[test]
    fn gamma_strategy_rejects_non_gamma_delta_mode() {
        for mode in ["entry-iv", "current-hv"] {
            let mut cfg = AppConfig::default();
            cfg.hedging.enabled = true;
            cfg.hedging.strategy = "gamma".into();
            cfg.hedging.delta_mode = mode.into();
            let err = cfg
                .to_backtest_config()
                .expect_err("gamma strategy must reject non-gamma delta_mode")
                .to_string();
            assert!(err.to_lowercase().contains("gamma"), "{mode}: {err}");
        }

        let mut ok = AppConfig::default();
        ok.hedging.enabled = true;
        ok.hedging.strategy = "gamma".into();
        ok.hedging.delta_mode = "gamma".into();
        ok.to_backtest_config().unwrap();

        let mut disabled = AppConfig::default();
        disabled.hedging.enabled = false;
        disabled.hedging.strategy = "gamma".into();
        disabled.hedging.delta_mode = "entry-iv".into();
        disabled.to_backtest_config().unwrap();
    }

    #[test]
    fn historical_average_iv_attribution_source_is_rejected() {
        let err = parse_volatility_source("historical_average_iv", 20)
            .expect_err("HistoricalAverageIV is unsupported for attribution")
            .to_string();
        assert!(
            err.to_lowercase().contains("historicalaverageiv")
                || err.to_lowercase().contains("unsupported")
                || err.to_lowercase().contains("not supported"),
            "{err}"
        );
    }

    #[test]
    fn to_backtest_config_serializes_zero_infrastructure_fields() {
        let bt = AppConfig::default().to_backtest_config().unwrap();
        let value = serde_json::to_value(&bt).unwrap();
        assert!(
            value.get("data_dir").is_none(),
            "BacktestConfig must not serialize data_dir: {value}"
        );
        assert!(
            value.get("data_source").is_none(),
            "BacktestConfig must not serialize data_source: {value}"
        );
        assert!(
            value.get("earnings_source").is_none(),
            "BacktestConfig must not serialize earnings_source: {value}"
        );
    }

    #[test]
    fn timing_toml_deserialize_rejects_out_of_range_hour_and_minute() {
        let load = |text: &str| {
            figment::Figment::from(Toml::string(text))
                .extract::<AppConfig>()
                .map_err(|e| e.to_string())
        };
        for (key, bad) in [("entry_hour", 24), ("exit_minute", 60)] {
            let err = load(&format!("[timing]\n{key} = {bad}\n")).unwrap_err();
            assert!(err.contains(key), "{err}");
        }
        let partial = load("[timing]\nentry_hour = 11\n").unwrap();
        assert_eq!(partial.timing.entry_hour, 11);
        assert_eq!(partial.timing.exit_hour, TimingConfig::default().exit_hour);
        let err = load("[timing]\nentry_huor = 11\n").unwrap_err();
        assert!(err.contains("entry_huor"), "{err}");
    }
}
