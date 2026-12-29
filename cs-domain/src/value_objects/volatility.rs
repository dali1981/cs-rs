//! ATM IV and HV observations and study configuration.

use rust_decimal::Decimal;

use chrono::NaiveDate;

use serde::{Deserialize, Serialize};

/// ATM (At-The-Money) IV observation for a single trading day
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AtmIvObservation {
    pub symbol: String,
    pub date: NaiveDate,
    pub spot: Decimal,

    // === Rolling TTE fields (existing) ===
    /// ATM IV for nearest expiration (>min_dte to avoid expiry effects)
    pub atm_iv_nearest: Option<f64>,
    /// DTE of nearest expiration used
    pub nearest_dte: Option<i64>,
    /// ATM IV for ~30 DTE options (rolling)
    pub atm_iv_30d: Option<f64>,
    /// ATM IV for ~60 DTE options (rolling)
    pub atm_iv_60d: Option<f64>,
    /// ATM IV for ~90 DTE options (rolling)
    pub atm_iv_90d: Option<f64>,

    // === Constant-Maturity fields (new) ===
    /// Constant-maturity ATM IV at exactly 7 DTE
    #[serde(default)]
    pub cm_iv_7d: Option<f64>,
    /// Constant-maturity ATM IV at exactly 14 DTE
    #[serde(default)]
    pub cm_iv_14d: Option<f64>,
    /// Constant-maturity ATM IV at exactly 21 DTE
    #[serde(default)]
    pub cm_iv_21d: Option<f64>,
    /// Constant-maturity ATM IV at exactly 30 DTE
    #[serde(default)]
    pub cm_iv_30d: Option<f64>,
    /// Constant-maturity ATM IV at exactly 60 DTE
    #[serde(default)]
    pub cm_iv_60d: Option<f64>,
    /// Constant-maturity ATM IV at exactly 90 DTE
    #[serde(default)]
    pub cm_iv_90d: Option<f64>,
    /// Was constant-maturity interpolated (true) or extrapolated (false)?
    #[serde(default)]
    pub cm_interpolated: Option<bool>,
    /// Number of expirations used for interpolation
    #[serde(default)]
    pub cm_num_expirations: Option<usize>,

    // === Term spreads ===
    /// Term spread: IV_30d - IV_60d (positive = backwardation)
    pub term_spread_30_60: Option<f64>,
    /// Term spread: IV_30d - IV_90d (positive = backwardation)
    pub term_spread_30_90: Option<f64>,
    /// Constant-maturity term spread: CM_IV_7d - CM_IV_30d
    #[serde(default)]
    pub cm_spread_7_30: Option<f64>,
    /// Constant-maturity term spread: CM_IV_30d - CM_IV_60d
    #[serde(default)]
    pub cm_spread_30_60: Option<f64>,
    /// Constant-maturity term spread: CM_IV_30d - CM_IV_90d
    #[serde(default)]
    pub cm_spread_30_90: Option<f64>,

    // === Historical Volatility fields ===
    /// 10-day realized volatility
    #[serde(default)]
    pub hv_10d: Option<f64>,
    /// 20-day realized volatility
    #[serde(default)]
    pub hv_20d: Option<f64>,
    /// 30-day realized volatility (default window)
    #[serde(default)]
    pub hv_30d: Option<f64>,
    /// 60-day realized volatility
    #[serde(default)]
    pub hv_60d: Option<f64>,

    // === IV vs HV spreads ===
    /// IV-HV spread at 30d (volatility risk premium)
    #[serde(default)]
    pub iv_hv_spread_30d: Option<f64>,

    // === Expected Move fields (from straddle) ===
    /// ATM straddle price for nearest expiration
    #[serde(default)]
    pub straddle_price_nearest: Option<f64>,
    /// Expected move (%) = Straddle / Spot × 100
    #[serde(default)]
    pub expected_move_pct: Option<f64>,
    /// Expected move using 85% rule = Straddle × 0.85 / Spot × 100
    #[serde(default)]
    pub expected_move_85_pct: Option<f64>,
    /// ATM straddle price for ~30 DTE expiration
    #[serde(default)]
    pub straddle_price_30d: Option<f64>,
    /// Expected move for 30 DTE options (%)
    #[serde(default)]
    pub expected_move_30d_pct: Option<f64>,
}

impl AtmIvObservation {
    pub fn new(symbol: String, date: NaiveDate, spot: Decimal) -> Self {
        Self {
            symbol,
            date,
            spot,
            atm_iv_nearest: None,
            nearest_dte: None,
            atm_iv_30d: None,
            atm_iv_60d: None,
            atm_iv_90d: None,
            cm_iv_7d: None,
            cm_iv_14d: None,
            cm_iv_21d: None,
            cm_iv_30d: None,
            cm_iv_60d: None,
            cm_iv_90d: None,
            cm_interpolated: None,
            cm_num_expirations: None,
            term_spread_30_60: None,
            term_spread_30_90: None,
            cm_spread_7_30: None,
            cm_spread_30_60: None,
            cm_spread_30_90: None,
            hv_10d: None,
            hv_20d: None,
            hv_30d: None,
            hv_60d: None,
            iv_hv_spread_30d: None,
            straddle_price_nearest: None,
            expected_move_pct: None,
            expected_move_85_pct: None,
            straddle_price_30d: None,
            expected_move_30d_pct: None,
        }
    }

    /// Calculate term spreads from IV values
    pub fn calculate_spreads(&mut self) {
        // Rolling spreads
        if let (Some(iv_30), Some(iv_60)) = (self.atm_iv_30d, self.atm_iv_60d) {
            self.term_spread_30_60 = Some(iv_30 - iv_60);
        }
        if let (Some(iv_30), Some(iv_90)) = (self.atm_iv_30d, self.atm_iv_90d) {
            self.term_spread_30_90 = Some(iv_30 - iv_90);
        }

        // Constant-maturity spreads
        if let (Some(iv_7), Some(iv_30)) = (self.cm_iv_7d, self.cm_iv_30d) {
            self.cm_spread_7_30 = Some(iv_7 - iv_30);
        }
        if let (Some(iv_30), Some(iv_60)) = (self.cm_iv_30d, self.cm_iv_60d) {
            self.cm_spread_30_60 = Some(iv_30 - iv_60);
        }
        if let (Some(iv_30), Some(iv_90)) = (self.cm_iv_30d, self.cm_iv_90d) {
            self.cm_spread_30_90 = Some(iv_30 - iv_90);
        }
    }
}

/// ATM strike selection method
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AtmMethod {
    /// Strike closest to spot (default)
    #[default]
    Closest,
    /// Strike immediately below spot
    BelowSpot,
    /// Strike immediately above spot
    AboveSpot,
}

/// Interpolation method for term structure IVs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum IvInterpolationMethod {
    /// Rolling TTE: Use closest expiration within tolerance (existing behavior)
    #[default]
    Rolling,
    /// Constant Maturity: Interpolate in variance space to exact target DTEs
    ConstantMaturity,
}

/// Configuration for ATM IV computation and earnings detection
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AtmIvConfig {
    /// Target maturities in days (default: [7, 14, 21, 30, 60, 90])
    pub maturity_targets: Vec<u32>,
    /// Tolerance window for maturity matching (default: 7 days)
    /// Only used in Rolling mode
    pub maturity_tolerance: u32,
    /// ATM strike selection method
    pub atm_strike_method: AtmMethod,
    /// Minimum valid IV (default: 0.01)
    pub iv_min_bound: f64,
    /// Maximum valid IV (default: 5.0)
    pub iv_max_bound: f64,
    /// IV spike threshold for detection (default: 0.20 = 20%)
    pub spike_threshold: f64,
    /// Lookback window for spike detection (default: 5 days)
    pub spike_lookback_days: usize,
    /// IV crush threshold for detection (default: 0.15 = 15%)
    pub crush_threshold: f64,
    /// Backwardation threshold (default: 0.05 = 5%)
    pub backwardation_threshold: f64,
    /// Interpolation method (default: Rolling for backward compatibility)
    #[serde(default)]
    pub interpolation_method: IvInterpolationMethod,
    /// Minimum DTE for expiration inclusion (default: 3)
    /// Used in ConstantMaturity mode to avoid expiry effects
    #[serde(default = "default_min_dte")]
    pub min_dte: i64,
}

fn default_min_dte() -> i64 {
    3
}

impl Default for AtmIvConfig {
    fn default() -> Self {
        Self {
            maturity_targets: vec![7, 14, 21, 30, 60, 90],
            maturity_tolerance: 7,
            atm_strike_method: AtmMethod::default(),
            iv_min_bound: 0.01,
            iv_max_bound: 5.0,
            spike_threshold: 0.20,
            spike_lookback_days: 5,
            crush_threshold: 0.15,
            backwardation_threshold: 0.05,
            interpolation_method: IvInterpolationMethod::default(),
            min_dte: 3,
        }
    }
}

/// Configuration for Historical Volatility computation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HvConfig {
    /// Rolling window sizes in days (default: [10, 20, 30, 60])
    pub windows: Vec<usize>,
    /// Annualization factor (default: 252.0 trading days per year)
    pub annualization_factor: f64,
    /// Minimum data points required before computing HV (default: 20)
    pub min_data_points: usize,
}

impl Default for HvConfig {
    fn default() -> Self {
        Self {
            windows: vec![10, 20, 30, 60],
            annualization_factor: 252.0,
            min_data_points: 20,
        }
    }
}
