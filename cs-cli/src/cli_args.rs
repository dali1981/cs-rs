//! CLI argument overrides for figment merging
//!
//! All fields are Option<T> with skip_serializing_if to ensure
//! only explicitly-provided CLI args override config file values.

use serde::Serialize;
use std::path::PathBuf;

/// CLI overrides - only serializes fields that were actually provided
#[derive(Debug, Clone, Serialize, Default)]
#[serde(default)]
pub struct CliOverrides {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paths: Option<CliPaths>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing: Option<CliTiming>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection: Option<CliSelection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strategy: Option<CliStrategy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pricing: Option<CliPricing>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hedging: Option<CliHedging>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribution: Option<CliAttribution>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metrics: Option<CliMetrics>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike_match_mode: Option<cs_domain::StrikeMatchMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub symbols: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_market_cap: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallel: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_notional: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_option_bar_age_minutes: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(default)]
pub struct CliPaths {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_dir: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub earnings_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(default)]
pub struct CliTiming {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_hour: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_minute: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_hour: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_minute: Option<u32>,
    // Generic timing specification fields
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timing_strategy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_days_before: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_days_before: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_offset: Option<i16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holding_days: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_days_after: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(default)]
pub struct CliSelection {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_short_dte: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_short_dte: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_long_dte: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_long_dte: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_exit_dte: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_iv_ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_iv_ratio_basis: Option<cs_domain::IvRatioBasis>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(default)]
pub struct CliStrategy {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spread_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selection_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub option_type: Option<finq_core::OptionType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_delta: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_range: Option<(f64, f64)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_scan_steps: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wing_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub straddle_entry_days: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub straddle_exit_days: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_straddle_dte: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_entry_price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_entry_price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub post_earnings_holding_days: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(default)]
pub struct CliPricing {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<cs_analytics::PricingModel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vol_model: Option<cs_analytics::InterpolationMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<cs_domain::FillPolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing_quote_policy: Option<cs_domain::MissingQuotePolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deep_itm_policy: Option<cs_domain::DeepItmPolicy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar_arb_policy: Option<cs_domain::CalendarArbPolicy>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(default)]
pub struct CliHedging {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strategy: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval_hours: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_threshold: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_rehedges: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_per_share: Option<f64>,
    /// Delta computation mode: gamma, entry-hv, entry-iv, current-hv, current-iv, historical-iv
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta_mode: Option<String>,
    /// HV window for HV-based delta modes (default: 20 days)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hv_window: Option<u32>,
    /// Enable realized volatility tracking
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_realized_vol: Option<bool>,
    /// How stock-hedge capital is measured for return metrics (ADR-0008)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capital_basis: Option<cs_domain::HedgeCapitalBasis>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(default)]
pub struct CliAttribution {
    /// Enable P&L attribution (requires hedging to be enabled)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Volatility source for Greeks recomputation: current_market_iv, current_hv, entry_iv, entry_hv, historical_average_iv
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vol_source: Option<String>,
    /// Snapshot times: open_close or close_only
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot_times: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(default)]
pub struct CliMetrics {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub return_basis: Option<cs_domain::ReturnBasis>,
}
