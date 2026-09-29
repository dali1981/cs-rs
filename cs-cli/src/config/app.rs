//! Layered configuration loading for cs-cli
//!
//! Configuration priority (highest to lowest):
//! 1. CLI arguments
//! 2. Strategy config file (--conf)
//! 3. System config (~/.config/cs/system.toml)
//! 4. Code defaults

use anyhow::Result;
use figment::{
    providers::{Format, Serialized, Toml},
    Figment,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::cli_args::CliOverrides;
use cs_analytics::{InterpolationMode, PricingModel};
use cs_backtest::{SelectionType, SpreadType};
use cs_domain::{
    AttributionConfig, MarginConfig, ReturnBasis, SnapshotTimes, StrikeMatchMode, VolatilitySource,
};

/// Full layered configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub paths: PathsConfig,
    pub timing: TimingConfig,
    pub selection: SelectionConfig,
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
    pub parallel: bool,
    pub max_entry_iv: Option<f64>,
    pub min_notional: Option<f64>,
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
#[serde(default)]
pub struct PathsConfig {
    pub data_dir: PathBuf,
    pub earnings_dir: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SelectionConfig {
    pub min_short_dte: i32,
    pub max_short_dte: i32,
    pub min_long_dte: i32,
    pub max_long_dte: i32,
    pub min_iv_ratio: Option<f64>,
    /// What min_iv_ratio compares: "atm-7-30" (default) or "traded-legs"
    pub min_iv_ratio_basis: cs_domain::IvRatioBasis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StrategyConfig {
    #[serde(default, alias = "spread")]
    pub spread_type: SpreadType,
    #[serde(default, alias = "selection")]
    pub selection_type: SelectionType,
    /// Calendar spreads: "call" or "put" (unset = call)
    pub option_type: Option<finq_core::OptionType>,
    pub target_delta: f64,
    pub delta_range: (f64, f64),
    pub delta_scan_steps: usize,
    pub wing_width: f64,
    pub straddle_entry_days: usize,
    pub straddle_exit_days: usize,
    pub min_straddle_dte: i32,
    pub min_entry_price: Option<f64>,
    pub max_entry_price: Option<f64>,
    pub post_earnings_holding_days: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PricingConfig {
    #[serde(default)]
    pub model: PricingModel,
    #[serde(default)]
    pub vol_model: InterpolationMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct MetricsConfig {
    pub return_basis: ReturnBasis,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct HedgingConfig {
    pub enabled: bool,
    pub strategy: String, // "time", "delta", "gamma"
    pub interval_hours: u64,
    pub delta_threshold: f64,
    pub max_rehedges: Option<usize>,
    pub cost_per_share: f64,
    pub delta_mode: String, // "gamma", "entry-hv", "entry-iv", "current-hv", "current-iv", "historical-iv"
    pub hv_window: u32,     // HV lookback window in days
    pub track_realized_vol: bool,
    /// Margin rate for short hedge positions (Issue D fix)
    /// Default is 0.5 (50%). Typical broker requirements range from 25-50%.
    pub margin_rate: Option<f64>,
}

// Default implementations
impl Default for AppConfig {
    fn default() -> Self {
        Self {
            paths: PathsConfig::default(),
            timing: TimingConfig::default(),
            selection: SelectionConfig::default(),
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
            min_notional: None,
            trading_costs: cs_domain::TradingCostConfig::default(),
            rules: cs_domain::FileRulesConfig::default(),
            entry_checks: cs_backtest::EntryChecks::default(),
        }
    }
}

impl Default for PathsConfig {
    fn default() -> Self {
        Self {
            data_dir: dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("polygon/data"),
            earnings_dir: dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("trading_project/nasdaq_earnings/data"),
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
            min_straddle_dte: 7,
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
            max_rehedges: None,
            cost_per_share: 0.01,
            delta_mode: "gamma".to_string(),
            hv_window: 20,
            track_realized_vol: false,
            margin_rate: None, // Will use default 0.5 (50%)
        }
    }
}

/// Load configuration with full layering
pub fn load_config(conf_files: &[PathBuf], mut cli_overrides: CliOverrides) -> Result<AppConfig> {
    let system_config = dirs::config_dir()
        .map(|p| p.join("cs/system.toml"))
        .unwrap_or_else(|| PathBuf::from("~/.config/cs/system.toml"));

    // Extract and store attribution CLI overrides before removing them from figment merge
    let cli_attribution = cli_overrides.attribution.take();

    let mut figment = Figment::new()
        // 1. Code defaults (lowest priority)
        .merge(Serialized::defaults(AppConfig::default()));

    // 2. System config (if exists)
    if system_config.exists() {
        figment = figment.merge(Toml::file(&system_config));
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

/// Parse volatility source from CLI string. The HV sources use `hv_window`
/// (`--hv-window`, `[hedging] hv_window`); they hard-coded 20 days (RS-2.2).
fn parse_volatility_source(s: &str, hv_window: u32) -> Result<VolatilitySource> {
    match s.to_lowercase().as_str() {
        "entry_iv" | "entry-iv" => Ok(VolatilitySource::EntryIV),
        "entry_hv" | "entry-hv" => Ok(VolatilitySource::EntryHV { window: hv_window }),
        "current_market_iv" | "current-market-iv" | "current_iv" | "current-iv" => {
            Ok(VolatilitySource::CurrentMarketIV)
        }
        "current_hv" | "current-hv" => Ok(VolatilitySource::CurrentHV { window: hv_window }),
        "historical_average_iv" | "historical-average-iv" => {
            Ok(VolatilitySource::HistoricalAverageIV { lookback_days: 30 })
        }
        _ => Err(anyhow::anyhow!(
            "Invalid volatility source: '{}'. Expected one of: entry_iv, entry_hv, current_market_iv, current_hv, historical_average_iv",
            s
        )),
    }
}

/// Parse snapshot times from CLI string
fn parse_snapshot_times(s: &str) -> Result<SnapshotTimes> {
    match s.to_lowercase().as_str() {
        "open_close" | "open-close" => Ok(SnapshotTimes::OpenClose),
        "close_only" | "close-only" => Ok(SnapshotTimes::CloseOnly),
        "custom" => {
            // Custom would need additional parameters, use default for now
            Ok(SnapshotTimes::Custom {
                open_hour: 9,
                open_minute: 30,
                close_hour: 16,
                close_minute: 0,
            })
        }
        _ => Err(anyhow::anyhow!(
            "Invalid snapshot times: '{}'. Expected one of: open_close, close_only, custom",
            s
        )),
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
    pub fn to_backtest_config(&self) -> cs_backtest::BacktestConfig {
        use chrono::NaiveDate;

        cs_backtest::BacktestConfig {
            // data_source will be set by BacktestConfigBuilder based on CLI args
            data_source: cs_backtest::DataSourceConfig::default(),
            data_dir: Some(self.paths.data_dir.clone()),
            // earnings_source will be set by BacktestConfigBuilder from CLI args
            earnings_source: cs_backtest::EarningsSourceConfig::default(),
            start_date: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2020, 12, 31).unwrap(),
            timing: cs_domain::TimingConfig {
                entry_hour: self.timing.entry_hour,
                entry_minute: self.timing.entry_minute,
                exit_hour: self.timing.exit_hour,
                exit_minute: self.timing.exit_minute,
            },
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
            target_delta: self.strategy.target_delta,
            delta_range: self.strategy.delta_range,
            delta_scan_steps: self.strategy.delta_scan_steps,
            vol_model: self.pricing.vol_model,
            strike_match_mode: self.strike_match_mode,
            max_entry_iv: self.max_entry_iv,
            wing_width: self.strategy.wing_width,
            straddle_entry_days: self.strategy.straddle_entry_days,
            straddle_exit_days: self.strategy.straddle_exit_days,
            min_notional: self.min_notional,
            min_straddle_dte: self.strategy.min_straddle_dte,
            min_entry_price: self.strategy.min_entry_price,
            entry_checks: self.entry_checks.clone(),
            max_entry_price: self.strategy.max_entry_price,
            post_earnings_holding_days: self.strategy.post_earnings_holding_days,
            hedge_config: self.hedging_to_domain_config(),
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
        }
    }

    /// Convert hedging config to domain HedgeConfig
    fn hedging_to_domain_config(&self) -> cs_domain::HedgeConfig {
        use chrono::Duration;
        use cs_domain::{HedgeConfig, HedgeStrategy};
        use rust_decimal::Decimal;

        if !self.hedging.enabled {
            return HedgeConfig::default();
        }

        let strategy = match self.hedging.strategy.to_lowercase().as_str() {
            "time" => HedgeStrategy::TimeBased {
                interval: Duration::hours(self.hedging.interval_hours as i64),
            },
            "delta" => HedgeStrategy::DeltaThreshold {
                threshold: self.hedging.delta_threshold,
            },
            "gamma" => HedgeStrategy::GammaDollar {
                threshold: self.hedging.delta_threshold * 100.0,
            },
            _ => HedgeStrategy::None,
        };

        // Parse delta computation mode
        let delta_computation = match self.hedging.delta_mode.to_lowercase().as_str() {
            "gamma" | "gamma-approximation" => cs_domain::DeltaComputation::GammaApproximation,
            "entry-hv" => cs_domain::DeltaComputation::EntryHV {
                window: self.hedging.hv_window,
            },
            "entry-iv" => cs_domain::DeltaComputation::EntryIV { _marker: () },
            "current-hv" => cs_domain::DeltaComputation::CurrentHV {
                window: self.hedging.hv_window,
            },
            "current-iv" | "current-market-iv" => {
                cs_domain::DeltaComputation::CurrentMarketIV { _marker: () }
            }
            "historical-iv" | "historical-average-iv" => {
                cs_domain::DeltaComputation::HistoricalAverageIV {
                    lookback_days: self.hedging.hv_window,
                    _marker: (),
                }
            }
            _ => {
                tracing::warn!(
                    "Unknown delta mode '{}', using GammaApproximation",
                    self.hedging.delta_mode
                );
                cs_domain::DeltaComputation::GammaApproximation
            }
        };

        HedgeConfig {
            strategy,
            max_rehedges: self.hedging.max_rehedges,
            min_hedge_size: 1,
            transaction_cost_per_share: Decimal::try_from(self.hedging.cost_per_share)
                .unwrap_or(Decimal::ZERO),
            contract_multiplier: 100,
            delta_computation,
            // Auto-enable RV tracking when attribution is enabled (attribution needs vol data)
            track_realized_vol: self.hedging.track_realized_vol || self.attribution.enabled,
            margin_rate: self.hedging.margin_rate.unwrap_or(0.5),
        }
    }
}

/// Build HedgeConfig from CLI arguments (shared by backtest and campaign commands)
///
/// Returns None if hedging is not enabled.
#[allow(dead_code)]
pub fn build_hedge_config_from_args(
    enabled: bool,
    strategy: &str,
    interval_hours: u64,
    delta_threshold: f64,
    max_rehedges: Option<usize>,
    cost_per_share: f64,
    delta_mode: &str,
    hv_window: u32,
    track_realized_vol: bool,
    attribution_enabled: bool,
    margin_rate: Option<f64>,
) -> Option<cs_domain::HedgeConfig> {
    use chrono::Duration;
    use cs_domain::{HedgeConfig, HedgeStrategy};
    use rust_decimal::Decimal;

    if !enabled {
        return None;
    }

    let hedge_strategy = match strategy.to_lowercase().as_str() {
        "time" => HedgeStrategy::TimeBased {
            interval: Duration::hours(interval_hours as i64),
        },
        "delta" => HedgeStrategy::DeltaThreshold {
            threshold: delta_threshold,
        },
        "gamma" => HedgeStrategy::GammaDollar {
            threshold: delta_threshold * 100.0,
        },
        _ => HedgeStrategy::TimeBased {
            interval: Duration::hours(interval_hours as i64),
        },
    };

    // Parse delta computation mode
    let delta_computation = match delta_mode.to_lowercase().as_str() {
        "gamma" | "gamma-approximation" => cs_domain::DeltaComputation::GammaApproximation,
        "entry-hv" => cs_domain::DeltaComputation::EntryHV { window: hv_window },
        "entry-iv" => cs_domain::DeltaComputation::EntryIV { _marker: () },
        "current-hv" => cs_domain::DeltaComputation::CurrentHV { window: hv_window },
        "current-iv" | "current-market-iv" => {
            cs_domain::DeltaComputation::CurrentMarketIV { _marker: () }
        }
        "historical-iv" | "historical-average-iv" => {
            cs_domain::DeltaComputation::HistoricalAverageIV {
                lookback_days: hv_window,
                _marker: (),
            }
        }
        _ => {
            tracing::warn!(
                "Unknown delta mode '{}', using GammaApproximation",
                delta_mode
            );
            cs_domain::DeltaComputation::GammaApproximation
        }
    };

    Some(HedgeConfig {
        strategy: hedge_strategy,
        max_rehedges,
        min_hedge_size: 1,
        transaction_cost_per_share: Decimal::try_from(cost_per_share).unwrap_or(Decimal::ZERO),
        contract_multiplier: 100,
        delta_computation,
        track_realized_vol: track_realized_vol || attribution_enabled,
        margin_rate: margin_rate.unwrap_or(0.5),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
