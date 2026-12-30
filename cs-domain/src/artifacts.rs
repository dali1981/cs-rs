//! Flat record contracts for persisted run artifacts (Parquet / JSON).

use serde::{Deserialize, Serialize};

/// Version of the matrix row contract written by this build.
pub const MATRIX_SCHEMA_VERSION: u32 = 1;

/// Flat, one-row-per-`(event, vehicle)` schema exported to Parquet and JSON.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct StructuredMatrixRow {
    /// Artifact contract version; `0` when read from a file written before versioning.
    #[serde(default)]
    pub schema_version: u32,

    // Identity & structure
    pub trade_id: String,
    pub signal_name: String,
    pub vehicle_id: String,
    pub structure_kind: String,
    pub direction: String,
    pub option_type: String,
    pub symbol: String,
    pub earnings_date: Option<String>,
    pub earnings_time: Option<String>,
    pub entry_time: String,
    pub exit_time: String,
    pub n_legs: u32,
    pub center_strike: Option<f64>,
    pub lower_strike: Option<f64>,
    pub upper_strike: Option<f64>,
    pub front_expiry: Option<String>,
    pub back_expiry: Option<String>,
    pub wing_width_abs: Option<f64>,
    /// Percentage points of entry spot (e.g. `5.0` = `5%`).
    pub wing_width_pct_spot: Option<f64>,
    pub is_asymmetric_wings: bool,

    // Organic surface features
    pub spot_entry: f64,
    pub spot_exit: f64,
    pub spot_ret_pct: Option<f64>,
    pub dte_front: Option<i32>,
    pub dte_back: Option<i32>,
    pub days_to_earnings: Option<i32>,
    pub atm_iv_front: Option<f64>,
    pub atm_iv_back: Option<f64>,
    pub iv_term_ratio: Option<f64>,
    pub iv_term_diff: Option<f64>,
    pub skew_25d_front: Option<f64>,
    pub butterfly_25d_front: Option<f64>,
    pub surface_point_count: u32,
    pub iv_entry: Option<f64>,
    pub iv_exit: Option<f64>,
    pub iv_change: Option<f64>,

    // Normalized Greeks
    pub net_delta: Option<f64>,
    pub net_gamma: Option<f64>,
    pub net_theta: Option<f64>,
    pub net_vega: Option<f64>,
    pub front_vega: Option<f64>,
    pub back_vega: Option<f64>,
    pub weighted_vega: Option<f64>,
    pub gamma_1pct_delta_drift: Option<f64>,
    pub vega_pct_spot: Option<f64>,
    pub theta_pct_spot: Option<f64>,

    // Execution & provenance
    pub entry_net_cost: f64,
    pub exit_net_cost: f64,
    pub capital_required: Option<f64>,
    pub bpr_peak_option: Option<f64>,
    pub hedge_capital: Option<f64>,
    pub min_capital_floor: Option<f64>,
    pub entry_initial_margin: Option<f64>,
    pub notional_100x: f64,
    pub expected_move_100x: Option<f64>,
    pub hold_trading_days: u32,
    pub ex_ante_stress_loss: Option<f64>,
    pub gross_leg_premium_entry: Option<f64>,
    pub gross_leg_premium_exit: Option<f64>,
    pub theoretical_max_loss: Option<f64>,
    pub has_static_arb_violation: bool,
    pub entry_static_arb_violation: bool,
    pub is_0dte_exit: bool,
    pub entry_print_legs: u32,
    pub entry_parity_legs: u32,
    pub entry_surface_legs: u32,
    pub entry_stale_legs: u32,
    pub exit_print_legs: u32,
    pub exit_parity_legs: u32,
    pub exit_surface_legs: u32,
    pub exit_stale_legs: u32,
    pub all_entry_print: bool,
    pub all_exit_print: bool,
    pub all_print: bool,
    pub any_surface: bool,
    pub entry_pricing_conditions: Option<String>,
    pub exit_pricing_conditions: Option<String>,

    // P&L, costs, hedging & attribution
    pub gross_pnl: f64,
    pub trading_costs: f64,
    pub option_pnl: f64,
    pub hedge_pnl: Option<f64>,
    pub total_pnl: f64,
    /// Option-only P&L divided by option-only capital required (`pnl / capital_required_val * 100`).
    pub option_ret_on_capital_pct: Option<f64>,
    /// Total P&L (including hedge when present) divided by total capital required via
    /// `HasAccounting::return_basis_value_with(ReturnBasis::CapitalRequired, hedge_basis, margin_rate)`.
    pub ret_on_capital_pct: Option<f64>,
    /// Option-only return on theoretical max loss (excludes hedge P&L and hedge capital).
    pub ret_on_max_loss_pct: Option<f64>,
    pub rehedge_count: u32,
    pub realized_vol: Option<f64>,
    pub delta_pnl: Option<f64>,
    pub gamma_pnl: Option<f64>,
    pub theta_pnl: Option<f64>,
    pub vega_pnl: Option<f64>,
    pub unexplained_pnl: Option<f64>,
    pub has_daily_attr: bool,
    pub degraded_enrichments: Option<String>,
    pub success: bool,
}

/// Flat record describing a dropped `(event, vehicle)` opportunity.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MatrixDropRow {
    pub vehicle_id: String,
    pub symbol: String,
    pub earnings_date: String,
    pub earnings_time: String,
    pub reason: String,
    pub details: Option<String>,
    pub phase: String,
}

/// Flat tidy daily mark-to-market row joined to matrix rows by `trade_id`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DailyMarkRow {
    pub trade_id: String,
    pub vehicle_id: String,
    pub symbol: String,
    pub date: String,
    pub spot: f64,
    pub option_mark_value: f64,
    pub hedge_cum_pnl: f64,
    pub daily_mtm_pnl: f64,
    pub option_daily_mtm_pnl: Option<f64>,
    pub bpr_required: Option<f64>,
}
