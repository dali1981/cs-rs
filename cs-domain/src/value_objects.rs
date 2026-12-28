use chrono::{DateTime, NaiveDate, NaiveTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;

mod enrichment;
pub use enrichment::*;
mod fill;
pub use fill::*;
mod pricing_conditions;
pub use pricing_conditions::*;
mod structure_spec;
pub use structure_spec::*;

#[derive(Error, Debug)]
pub enum ValidationError {
    #[error("Strike must be positive, got {0}")]
    InvalidStrike(Decimal),
    #[error("Expiration mismatch: short {short} must be before long {long}")]
    ExpirationMismatch { short: NaiveDate, long: NaiveDate },
    #[error("Symbol mismatch: {0} != {1}")]
    SymbolMismatch(String, String),
    #[error("Option type mismatch: short leg is a {short}, long leg is a {long}")]
    OptionTypeMismatch { short: String, long: String },
    #[error("Strike mismatch: call strike != put strike")]
    StrikeMismatch { call: Strike, put: Strike },
    #[error("Invalid strike order: {0}")]
    InvalidStrikeOrder(String),
    #[error("Invalid option type: {0}")]
    InvalidOptionType(String),
    #[error("StructuredTrade requires at least one leg")]
    NoLegs,
}

/// Strike price (validated positive)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "Decimal")]
pub struct Strike(Decimal);

impl Strike {
    pub fn new(value: Decimal) -> Result<Self, ValidationError> {
        if value <= Decimal::ZERO {
            return Err(ValidationError::InvalidStrike(value));
        }
        Ok(Self(value))
    }

    pub fn value(&self) -> Decimal {
        self.0
    }

    /// The strike as a positive finite `f64` for model math
    pub fn to_f64(&self) -> Option<f64> {
        f64::try_from(self.0)
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
    }
}

impl TryFrom<Decimal> for Strike {
    type Error = ValidationError;

    fn try_from(value: Decimal) -> Result<Self, Self::Error> {
        Strike::new(value)
    }
}

impl TryFrom<f64> for Strike {
    type Error = ValidationError;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        let decimal =
            Decimal::try_from(value).map_err(|_| ValidationError::InvalidStrike(Decimal::ZERO))?;
        Strike::new(decimal)
    }
}

/// Timing configuration for trade entry/exit
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(try_from = "RawTimingConfig")]
pub struct TimingConfig {
    pub entry_hour: u32,
    pub entry_minute: u32,
    pub exit_hour: u32,
    pub exit_minute: u32,
}

/// Wire shape of [`TimingConfig`], so deserialization goes through `validate`.
#[derive(Deserialize)]
struct RawTimingConfig {
    entry_hour: u32,
    entry_minute: u32,
    exit_hour: u32,
    exit_minute: u32,
}

impl TryFrom<RawTimingConfig> for TimingConfig {
    type Error = String;

    fn try_from(raw: RawTimingConfig) -> Result<Self, Self::Error> {
        let config = Self {
            entry_hour: raw.entry_hour,
            entry_minute: raw.entry_minute,
            exit_hour: raw.exit_hour,
            exit_minute: raw.exit_minute,
        };
        config.validate()?;
        Ok(config)
    }
}

impl Default for TimingConfig {
    fn default() -> Self {
        use crate::MarketTime;
        Self {
            entry_hour: MarketTime::DEFAULT_ENTRY.hour,
            entry_minute: MarketTime::DEFAULT_ENTRY.minute,
            exit_hour: MarketTime::DEFAULT_HEDGE_CHECK.hour,
            exit_minute: MarketTime::DEFAULT_HEDGE_CHECK.minute,
        }
    }
}

impl TimingConfig {
    /// Reject an hour or minute that is not a time of day. `entry_time` and `exit_time`
    /// unwrap, so every boundary that builds a `TimingConfig` from user input calls this first.
    pub fn validate(&self) -> Result<(), String> {
        for (key, hour, minute) in [
            ("entry", self.entry_hour, self.entry_minute),
            ("exit", self.exit_hour, self.exit_minute),
        ] {
            if hour > 23 {
                return Err(format!("{key}_hour must be 0-23 (got {hour})"));
            }
            if minute > 59 {
                return Err(format!("{key}_minute must be 0-59 (got {minute})"));
            }
        }
        Ok(())
    }

    pub fn entry_time(&self) -> NaiveTime {
        NaiveTime::from_hms_opt(self.entry_hour, self.entry_minute, 0).unwrap()
    }

    pub fn exit_time(&self) -> NaiveTime {
        NaiveTime::from_hms_opt(self.exit_hour, self.exit_minute, 0).unwrap()
    }

    /// The entry time on `date`, read as Eastern, in UTC. It used to label
    /// the Eastern wall-clock time as UTC: 10:00 ET became 06:00 EDT (RS-3.7).
    pub fn entry_datetime(&self, date: NaiveDate) -> DateTime<Utc> {
        crate::datetime::eastern_to_utc(date, self.entry_time())
    }

    /// The exit time on `date`, read as Eastern, in UTC
    pub fn exit_datetime(&self, date: NaiveDate) -> DateTime<Utc> {
        crate::datetime::eastern_to_utc(date, self.exit_time())
    }
}

/// Earnings announcement timing
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EarningsTime {
    BeforeMarketOpen,
    AfterMarketClose,
    Unknown,
}

impl EarningsTime {
    /// Parse a provider's timing text. Case, surrounding whitespace, spaces and
    /// hyphens do not matter ("BMO ", "before market", "Pre-Market"). Text that
    /// is not recognised is `Unknown`, which is timed as after-close, so a
    /// non-empty miss is logged rather than passed silently.
    pub fn parse(s: &str) -> Self {
        let key = s.trim().to_lowercase().replace([' ', '-'], "_");
        match key.as_str() {
            "bmo" | "before_market_open" | "before_market" | "beforemarket"
            | "beforemarketopen" | "pre_market" | "premarket" => Self::BeforeMarketOpen,
            "amc" | "after_market_close" | "after_market" | "aftermarket" | "aftermarketclose"
            | "post_market" | "postmarket" => Self::AfterMarketClose,
            "" => Self::Unknown,
            _ => {
                tracing::warn!(text = s, "unrecognised earnings time, treated as Unknown");
                Self::Unknown
            }
        }
    }
}

/// Option type: Call or Put
///
/// Domain enum for option type with canonical string representation.
/// Use `as_str()` for DataFrame column values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CallPut {
    Call,
    Put,
}

impl CallPut {
    /// Canonical string representation for DataFrame columns
    pub fn as_str(&self) -> &'static str {
        match self {
            CallPut::Call => "call",
            CallPut::Put => "put",
        }
    }

    /// Check if this is a call option
    pub fn is_call(&self) -> bool {
        matches!(self, CallPut::Call)
    }

    /// Check if this is a put option
    pub fn is_put(&self) -> bool {
        matches!(self, CallPut::Put)
    }
}

impl std::fmt::Display for CallPut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Spot price with metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpotPrice {
    pub value: Decimal,
    pub timestamp: DateTime<Utc>,
}

impl SpotPrice {
    pub fn new(value: Decimal, timestamp: DateTime<Utc>) -> Self {
        Self { value, timestamp }
    }

    pub fn to_f64(&self) -> f64 {
        self.value.try_into().unwrap_or(0.0)
    }
}

/// Trade failure reasons
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FailureReason {
    NoSpotPrice,
    NoOptionsData,
    DegenerateSpread,
    InsufficientExpirations,
    IVRatioFilter,
    PricingError(String),
    /// A configured hedge could not run; the trade is not reported unhedged
    HedgeFailed(String),
}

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

/// Direction of price move
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum MoveDirection {
    /// Price moved up
    Up,
    /// Price moved down
    Down,
    /// Price moved less than threshold (typically 0.5%)
    #[default]
    Flat,
}

impl MoveDirection {
    /// Determine move direction from percentage change
    ///
    /// # Arguments
    /// * `pct_change` - Percentage change (positive = up, negative = down)
    /// * `flat_threshold` - Threshold below which move is considered flat (default 0.5%)
    pub fn from_pct_change(pct_change: f64, flat_threshold: f64) -> Self {
        if pct_change.abs() < flat_threshold {
            MoveDirection::Flat
        } else if pct_change > 0.0 {
            MoveDirection::Up
        } else {
            MoveDirection::Down
        }
    }
}

/// Earnings outcome with expected vs actual move comparison
///
/// Tracks pre-earnings expectations vs post-earnings reality
/// to determine whether gamma (realized move) dominated vega (IV crush).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EarningsOutcome {
    /// Stock symbol
    pub symbol: String,
    /// Earnings announcement date
    pub earnings_date: NaiveDate,
    /// Timing of announcement (BMO/AMC)
    pub earnings_time: EarningsTime,

    // === Pre-earnings state (close before) ===
    /// Spot price before earnings
    pub pre_spot: Decimal,
    /// ATM straddle price before earnings
    pub pre_straddle: Decimal,
    /// Expected move as percentage of spot
    pub expected_move_pct: f64,
    /// 30-day IV before earnings
    pub pre_iv_30d: f64,

    // === Post-earnings state (open/close after) ===
    /// Spot price after earnings
    pub post_spot: Decimal,
    /// 30-day IV after earnings (for IV crush calculation)
    pub post_iv_30d: Option<f64>,

    // === Actual move ===
    /// Absolute dollar move
    pub actual_move: Decimal,
    /// Move as percentage of pre_spot
    pub actual_move_pct: f64,
    /// Direction of the move
    pub actual_direction: MoveDirection,

    // === Comparison metrics ===
    /// Move ratio = actual_move_pct / expected_move_pct (>1 = gamma wins)
    pub move_ratio: f64,
    /// IV crush = (pre_iv - post_iv) / pre_iv
    pub iv_crush_pct: Option<f64>,
    /// Did gamma dominate vega? (actual > expected)
    pub gamma_dominated: bool,
}

/// The market just before an earnings event
#[derive(Debug, Clone, Copy)]
pub struct PreEarnings {
    pub spot: Decimal,
    pub straddle: Decimal,
    pub iv_30d: f64,
}

impl EarningsOutcome {
    /// Create a new earnings outcome from pre and post data
    pub fn new(
        symbol: String,
        earnings_date: NaiveDate,
        earnings_time: EarningsTime,
        pre: PreEarnings,
        post_spot: Decimal,
        post_iv_30d: Option<f64>,
    ) -> Self {
        let PreEarnings {
            spot: pre_spot,
            straddle: pre_straddle,
            iv_30d: pre_iv_30d,
        } = pre;
        let pre_spot_f64: f64 = pre_spot.try_into().unwrap_or(0.0);
        let post_spot_f64: f64 = post_spot.try_into().unwrap_or(0.0);
        let pre_straddle_f64: f64 = pre_straddle.try_into().unwrap_or(0.0);

        // Expected move = straddle / spot * 100
        let expected_move_pct = if pre_spot_f64 > 0.0 {
            (pre_straddle_f64 / pre_spot_f64) * 100.0
        } else {
            0.0
        };

        // Actual move
        let actual_move = if post_spot >= pre_spot {
            post_spot - pre_spot
        } else {
            pre_spot - post_spot
        };
        let actual_move_f64: f64 = actual_move.try_into().unwrap_or(0.0);

        let actual_move_pct = if pre_spot_f64 > 0.0 {
            (actual_move_f64 / pre_spot_f64) * 100.0
        } else {
            0.0
        };

        // Direction
        let pct_change = if pre_spot_f64 > 0.0 {
            ((post_spot_f64 - pre_spot_f64) / pre_spot_f64) * 100.0
        } else {
            0.0
        };
        let actual_direction = MoveDirection::from_pct_change(pct_change, 0.5);

        // Move ratio
        let move_ratio = if expected_move_pct > 0.0 {
            actual_move_pct / expected_move_pct
        } else {
            0.0
        };

        // IV crush
        let iv_crush_pct = post_iv_30d.map(|post_iv| {
            if pre_iv_30d > 0.0 {
                (pre_iv_30d - post_iv) / pre_iv_30d
            } else {
                0.0
            }
        });

        // Gamma dominated if actual > expected
        let gamma_dominated = actual_move_pct > expected_move_pct;

        Self {
            symbol,
            earnings_date,
            earnings_time,
            pre_spot,
            pre_straddle,
            expected_move_pct,
            pre_iv_30d,
            post_spot,
            post_iv_30d,
            actual_move,
            actual_move_pct,
            actual_direction,
            move_ratio,
            iv_crush_pct,
            gamma_dominated,
        }
    }
}

/// Summary statistics for earnings analysis
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EarningsSummaryStats {
    /// Total earnings events analyzed
    pub total_events: usize,
    /// Number where actual > expected (gamma won)
    pub gamma_dominated_count: usize,
    /// Number where actual < expected (vega won)
    pub vega_dominated_count: usize,
    /// Average of actual/expected ratios
    pub avg_move_ratio: f64,
    /// Average IV crush percentage
    pub avg_iv_crush_pct: f64,
    /// Average expected move percentage
    pub avg_expected_move_pct: f64,
    /// Average actual move percentage
    pub avg_actual_move_pct: f64,
    /// Number of upward moves
    pub up_moves: usize,
    /// Number of downward moves
    pub down_moves: usize,
}

impl EarningsSummaryStats {
    /// Compute summary statistics from a list of earnings outcomes
    pub fn from_outcomes(outcomes: &[EarningsOutcome]) -> Self {
        if outcomes.is_empty() {
            return Self {
                total_events: 0,
                gamma_dominated_count: 0,
                vega_dominated_count: 0,
                avg_move_ratio: 0.0,
                avg_iv_crush_pct: 0.0,
                avg_expected_move_pct: 0.0,
                avg_actual_move_pct: 0.0,
                up_moves: 0,
                down_moves: 0,
            };
        }

        let total = outcomes.len();
        let gamma_count = outcomes.iter().filter(|o| o.gamma_dominated).count();
        let vega_count = total - gamma_count;

        let avg_move_ratio = outcomes.iter().map(|o| o.move_ratio).sum::<f64>() / total as f64;
        let avg_expected = outcomes.iter().map(|o| o.expected_move_pct).sum::<f64>() / total as f64;
        let avg_actual = outcomes.iter().map(|o| o.actual_move_pct).sum::<f64>() / total as f64;

        let iv_crushes: Vec<f64> = outcomes.iter().filter_map(|o| o.iv_crush_pct).collect();
        let avg_crush = if iv_crushes.is_empty() {
            0.0
        } else {
            iv_crushes.iter().sum::<f64>() / iv_crushes.len() as f64
        };

        let up_moves = outcomes
            .iter()
            .filter(|o| o.actual_direction == MoveDirection::Up)
            .count();
        let down_moves = outcomes
            .iter()
            .filter(|o| o.actual_direction == MoveDirection::Down)
            .count();

        Self {
            total_events: total,
            gamma_dominated_count: gamma_count,
            vega_dominated_count: vega_count,
            avg_move_ratio,
            avg_iv_crush_pct: avg_crush,
            avg_expected_move_pct: avg_expected,
            avg_actual_move_pct: avg_actual,
            up_moves,
            down_moves,
        }
    }
}

/// Direction of a multi-leg trade (long or short)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum TradeDirection {
    Long,
    #[default]
    Short,
}

/// Strict: an unknown direction is an error. `From<&str>` mapped any
/// string but "long" to `Short` (RS-2.14).
impl std::str::FromStr for TradeDirection {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "long" => Ok(TradeDirection::Long),
            "short" => Ok(TradeDirection::Short),
            other => Err(format!(
                "unknown trade direction '{other}': use long or short"
            )),
        }
    }
}

impl std::fmt::Display for TradeDirection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TradeDirection::Long => write!(f, "long"),
            TradeDirection::Short => write!(f, "short"),
        }
    }
}

/// Wing selection mode for iron butterfly positioning
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WingSelectionMode {
    /// Delta-based selection: e.g., 0.25 for 25-delta OTM wings
    Delta { wing_delta: f64 },
    /// Moneyness-based selection: e.g., 0.10 for 10% OTM wings
    Moneyness { wing_percent: f64 },
}

impl WingSelectionMode {
    /// Parse wing mode from CLI argument (e.g., "delta:0.25" or "moneyness:0.10")
    pub fn from_cli_arg(arg: &str) -> Result<Self, String> {
        let parts: Vec<&str> = arg.split(':').collect();
        match parts.as_slice() {
            ["delta", val] => {
                let wing_delta = val
                    .parse::<f64>()
                    .map_err(|_| format!("Invalid delta value: {}", val))?;
                if !(0.0..=1.0).contains(&wing_delta) {
                    return Err(format!(
                        "Delta must be between 0.0 and 1.0, got {}",
                        wing_delta
                    ));
                }
                Ok(WingSelectionMode::Delta { wing_delta })
            }
            ["moneyness", val] => {
                let wing_percent = val
                    .parse::<f64>()
                    .map_err(|_| format!("Invalid moneyness value: {}", val))?;
                if !(0.0..=1.0).contains(&wing_percent) {
                    return Err(format!(
                        "Moneyness percent must be between 0.0 and 1.0, got {}",
                        wing_percent
                    ));
                }
                Ok(WingSelectionMode::Moneyness { wing_percent })
            }
            _ => Err(format!(
                "Invalid wing mode format: '{}'. Use 'delta:0.25' or 'moneyness:0.10'",
                arg
            )),
        }
    }

    /// Create a delta-based config with defaults
    pub fn default_delta() -> Self {
        WingSelectionMode::Delta { wing_delta: 0.25 }
    }
}

impl Default for WingSelectionMode {
    fn default() -> Self {
        Self::default_delta()
    }
}

impl std::fmt::Display for WingSelectionMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WingSelectionMode::Delta { wing_delta } => write!(f, "delta:{}", wing_delta),
            WingSelectionMode::Moneyness { wing_percent } => {
                write!(f, "moneyness:{}", wing_percent)
            }
        }
    }
}

/// Configuration for iron butterfly wing positioning
#[derive(Debug, Clone)]
pub struct IronButterflyConfig {
    /// How to select wing strikes
    pub wing_mode: WingSelectionMode,
    /// Whether wings should be symmetric (equal width on both sides)
    pub symmetric: bool,
}

impl IronButterflyConfig {
    /// Create a new iron butterfly configuration
    pub fn new(wing_mode: WingSelectionMode, symmetric: bool) -> Self {
        Self {
            wing_mode,
            symmetric,
        }
    }

    /// Create default configuration (25-delta symmetric)
    pub fn default_delta() -> Self {
        Self {
            wing_mode: WingSelectionMode::default_delta(),
            symmetric: true,
        }
    }

    /// Create configuration from CLI argument
    pub fn from_cli_arg(arg: &str) -> Result<Self, String> {
        let wing_mode = WingSelectionMode::from_cli_arg(arg)?;
        Ok(Self {
            wing_mode,
            symmetric: true, // Always symmetric for now
        })
    }

    /// Parse wing mode from optional CLI argument, using default if not provided
    pub fn from_cli_arg_optional(arg: Option<&str>) -> Result<Self, String> {
        match arg {
            Some(s) => Self::from_cli_arg(s),
            None => Ok(Self::default_delta()),
        }
    }
}

impl Default for IronButterflyConfig {
    fn default() -> Self {
        Self::default_delta()
    }
}

impl std::fmt::Display for IronButterflyConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.wing_mode)
    }
}

/// A single option contract's market data snapshot.
///
/// Canonical domain type returned by `OptionsDataRepository` methods.
/// Repository implementations convert their internal storage format (DataFrames,
/// provider DTOs) to this type before returning. No polars types leak through this boundary.
#[derive(Debug, Clone)]
pub struct OptionBar {
    /// Underlying strike price
    pub strike: f64,
    /// Expiration date
    pub expiration: NaiveDate,
    /// Call or Put
    pub option_type: CallPut,
    /// Last/close price (None if the contract had no trade data)
    pub close: Option<f64>,
    /// Timestamp of this bar snapshot (for minute-aligned chains)
    pub timestamp: Option<DateTime<Utc>>,
}

/// A single equity price bar.
///
/// Canonical domain type returned by `EquityDataRepository::get_bars`.
/// Contains only the fields needed by backtest consumers; close price and timestamp.
#[derive(Debug, Clone)]
pub struct EquityBar {
    /// Close price for this bar
    pub close: f64,
    /// Timestamp of this bar
    pub timestamp: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MarketTime;
    use chrono::Timelike;

    #[test]
    fn test_strike_valid() {
        let strike = Strike::new(Decimal::new(100, 0));
        assert!(strike.is_ok());
        assert_eq!(strike.unwrap().value(), Decimal::new(100, 0));
    }

    #[test]
    fn test_strike_invalid_zero() {
        let strike = Strike::new(Decimal::ZERO);
        assert!(strike.is_err());
    }

    #[test]
    fn test_strike_invalid_negative() {
        let strike = Strike::new(Decimal::new(-100, 0));
        assert!(strike.is_err());
    }

    #[test]
    fn test_strike_to_f64() {
        let strike = Strike::new(Decimal::new(1055, 1)).unwrap(); // 105.5
        assert_eq!(strike.to_f64(), Some(105.5));
    }

    #[test]
    fn test_strike_ordering() {
        let s1 = Strike::new(Decimal::new(100, 0)).unwrap();
        let s2 = Strike::new(Decimal::new(105, 0)).unwrap();
        assert!(s1 < s2);
    }

    #[test]
    fn test_timing_config_default() {
        let config = TimingConfig::default();
        assert_eq!(config.entry_hour, MarketTime::DEFAULT_ENTRY.hour);
        assert_eq!(config.entry_minute, MarketTime::DEFAULT_ENTRY.minute);
        assert_eq!(config.exit_hour, MarketTime::DEFAULT_HEDGE_CHECK.hour);
        assert_eq!(config.exit_minute, MarketTime::DEFAULT_HEDGE_CHECK.minute);
    }

    #[test]
    fn test_timing_config_entry_time() {
        let config = TimingConfig::default();
        let time = config.entry_time();
        assert_eq!(time, MarketTime::DEFAULT_ENTRY.to_naive_time());
    }

    #[test]
    fn test_timing_config_entry_datetime() {
        let config = TimingConfig::default();
        let date = NaiveDate::from_ymd_opt(2025, 6, 20).unwrap();
        let dt = config.entry_datetime(date);

        // 10:00 EDT (UTC-4) = 14:00 UTC
        assert_eq!(dt.date_naive(), date);
        assert_eq!(dt.time().hour(), 14);
        assert_eq!(dt.time().minute(), 0);
    }

    #[test]
    fn test_earnings_time_from_str() {
        assert_eq!(EarningsTime::parse("bmo"), EarningsTime::BeforeMarketOpen);
        assert_eq!(EarningsTime::parse("BMO"), EarningsTime::BeforeMarketOpen);
        assert_eq!(
            EarningsTime::parse("before_market_open"),
            EarningsTime::BeforeMarketOpen
        );
        assert_eq!(EarningsTime::parse("amc"), EarningsTime::AfterMarketClose);
        assert_eq!(EarningsTime::parse("AMC"), EarningsTime::AfterMarketClose);
        assert_eq!(
            EarningsTime::parse("after_market_close"),
            EarningsTime::AfterMarketClose
        );
        assert_eq!(
            EarningsTime::parse("AfterMarketClose"),
            EarningsTime::AfterMarketClose
        );
        assert_eq!(
            EarningsTime::parse("BeforeMarketOpen"),
            EarningsTime::BeforeMarketOpen
        );
        assert_eq!(EarningsTime::parse("unknown"), EarningsTime::Unknown);
    }

    #[test]
    fn timing_config_validate_names_the_bad_field() {
        assert!(TimingConfig::default().validate().is_ok());
        for (field, config) in [
            (
                "entry_hour",
                TimingConfig {
                    entry_hour: 25,
                    ..TimingConfig::default()
                },
            ),
            (
                "entry_minute",
                TimingConfig {
                    entry_minute: 60,
                    ..TimingConfig::default()
                },
            ),
            (
                "exit_hour",
                TimingConfig {
                    exit_hour: 24,
                    ..TimingConfig::default()
                },
            ),
            (
                "exit_minute",
                TimingConfig {
                    exit_minute: 99,
                    ..TimingConfig::default()
                },
            ),
        ] {
            let err = config.validate().unwrap_err();
            assert!(err.contains(field), "{err}");
        }
    }

    #[test]
    fn earnings_time_from_str_ignores_whitespace_and_separators() {
        for s in [
            "BMO ",
            " bmo",
            "before market",
            "Pre-Market",
            "BEFORE_MARKET",
        ] {
            assert_eq!(
                EarningsTime::parse(s),
                EarningsTime::BeforeMarketOpen,
                "{s}"
            );
        }
        for s in ["AMC\n", "after market", "Post-Market", "AfterMarket"] {
            assert_eq!(
                EarningsTime::parse(s),
                EarningsTime::AfterMarketClose,
                "{s}"
            );
        }
    }

    #[test]
    fn test_spot_price_new() {
        let now = Utc::now();
        let spot = SpotPrice::new(Decimal::new(10050, 2), now); // 100.50
        assert_eq!(spot.value, Decimal::new(10050, 2));
        assert_eq!(spot.timestamp, now);
    }

    #[test]
    fn test_spot_price_to_f64() {
        let now = Utc::now();
        let spot = SpotPrice::new(Decimal::new(10050, 2), now); // 100.50
        assert_eq!(spot.to_f64(), 100.50);
    }

    #[test]
    fn test_failure_reason_equality() {
        assert_eq!(FailureReason::NoSpotPrice, FailureReason::NoSpotPrice);
        assert_ne!(FailureReason::NoSpotPrice, FailureReason::NoOptionsData);

        let err1 = FailureReason::PricingError("test".to_string());
        let err2 = FailureReason::PricingError("test".to_string());
        assert_eq!(err1, err2);
    }

    #[test]
    fn test_trade_direction_default() {
        assert_eq!(TradeDirection::default(), TradeDirection::Short);
    }

    #[test]
    fn test_trade_direction_from_str() {
        assert_eq!("long".parse::<TradeDirection>(), Ok(TradeDirection::Long));
        assert_eq!("Long".parse::<TradeDirection>(), Ok(TradeDirection::Long));
        assert_eq!("LONG".parse::<TradeDirection>(), Ok(TradeDirection::Long));
        assert_eq!("short".parse::<TradeDirection>(), Ok(TradeDirection::Short));
        assert_eq!("Short".parse::<TradeDirection>(), Ok(TradeDirection::Short));
        assert!("invalid".parse::<TradeDirection>().is_err());
    }

    #[test]
    fn test_trade_direction_display() {
        assert_eq!(TradeDirection::Long.to_string(), "long");
        assert_eq!(TradeDirection::Short.to_string(), "short");
    }

    #[test]
    fn test_wing_selection_mode_default_delta() {
        let mode = WingSelectionMode::default();
        match mode {
            WingSelectionMode::Delta { wing_delta } => {
                assert_eq!(wing_delta, 0.25);
            }
            _ => panic!("Expected Delta mode"),
        }
    }

    #[test]
    fn test_wing_selection_mode_from_cli_delta() {
        let mode = WingSelectionMode::from_cli_arg("delta:0.25").unwrap();
        match mode {
            WingSelectionMode::Delta { wing_delta } => {
                assert_eq!(wing_delta, 0.25);
            }
            _ => panic!("Expected Delta mode"),
        }
    }

    #[test]
    fn test_wing_selection_mode_from_cli_moneyness() {
        let mode = WingSelectionMode::from_cli_arg("moneyness:0.10").unwrap();
        match mode {
            WingSelectionMode::Moneyness { wing_percent } => {
                assert_eq!(wing_percent, 0.10);
            }
            _ => panic!("Expected Moneyness mode"),
        }
    }

    #[test]
    fn test_wing_selection_mode_from_cli_invalid_format() {
        assert!(WingSelectionMode::from_cli_arg("invalid").is_err());
        assert!(WingSelectionMode::from_cli_arg("delta:invalid").is_err());
        assert!(WingSelectionMode::from_cli_arg("delta:1.5").is_err());
    }

    #[test]
    fn test_wing_selection_mode_display() {
        let delta_mode = WingSelectionMode::Delta { wing_delta: 0.25 };
        assert_eq!(delta_mode.to_string(), "delta:0.25");

        let moneyness_mode = WingSelectionMode::Moneyness { wing_percent: 0.10 };
        assert_eq!(moneyness_mode.to_string(), "moneyness:0.1");
    }

    #[test]
    fn test_iron_butterfly_config_default() {
        let config = IronButterflyConfig::default();
        assert_eq!(config.symmetric, true);
        match config.wing_mode {
            WingSelectionMode::Delta { wing_delta } => {
                assert_eq!(wing_delta, 0.25);
            }
            _ => panic!("Expected Delta mode"),
        }
    }

    #[test]
    fn test_iron_butterfly_config_from_cli_arg() {
        let config = IronButterflyConfig::from_cli_arg("delta:0.15").unwrap();
        assert_eq!(config.symmetric, true);
        match config.wing_mode {
            WingSelectionMode::Delta { wing_delta } => {
                assert_eq!(wing_delta, 0.15);
            }
            _ => panic!("Expected Delta mode"),
        }
    }

    #[test]
    fn test_iron_butterfly_config_from_cli_arg_optional() {
        let config = IronButterflyConfig::from_cli_arg_optional(None).unwrap();
        assert_eq!(config.symmetric, true);
        match config.wing_mode {
            WingSelectionMode::Delta { wing_delta } => {
                assert_eq!(wing_delta, 0.25);
            }
            _ => panic!("Expected Delta mode"),
        }

        let config = IronButterflyConfig::from_cli_arg_optional(Some("moneyness:0.10")).unwrap();
        match config.wing_mode {
            WingSelectionMode::Moneyness { wing_percent } => {
                assert_eq!(wing_percent, 0.10);
            }
            _ => panic!("Expected Moneyness mode"),
        }
    }

    #[test]
    fn test_call_put_serde_display_debug() {
        assert_eq!(serde_json::to_string(&CallPut::Call).unwrap(), "\"call\"");
        assert_eq!(serde_json::to_string(&CallPut::Put).unwrap(), "\"put\"");
        assert_eq!(
            serde_json::from_str::<CallPut>("\"call\"").unwrap(),
            CallPut::Call
        );
        assert_eq!(
            serde_json::from_str::<CallPut>("\"put\"").unwrap(),
            CallPut::Put
        );

        assert_eq!(CallPut::Call.to_string(), "call");
        assert_eq!(CallPut::Put.to_string(), "put");

        assert_eq!(format!("{:?}", CallPut::Call), "Call");
        assert_eq!(format!("{:?}", CallPut::Put), "Put");
    }

    #[test]
    fn strike_deserialize_rejects_zero_and_negative() {
        for bad in ["0", "-10.5"] {
            let err = serde_json::from_str::<Strike>(bad).unwrap_err().to_string();
            assert!(err.contains("Strike") && err.contains(bad), "{err}");
        }
        let strike: Strike = serde_json::from_str("\"100.5\"").unwrap();
        assert_eq!(serde_json::to_string(&strike).unwrap(), "\"100.5\"");
    }

    #[test]
    fn timing_config_deserialize_rejects_out_of_range_fields() {
        let valid = serde_json::to_value(TimingConfig::default()).unwrap();
        for (key, bad) in [
            ("entry_hour", 24),
            ("entry_minute", 60),
            ("exit_hour", 24),
            ("exit_minute", 60),
        ] {
            let mut json = valid.clone();
            json[key] = bad.into();
            let err = serde_json::from_value::<TimingConfig>(json)
                .unwrap_err()
                .to_string();
            assert!(err.contains(key), "{err}");
        }
        let back: TimingConfig = serde_json::from_value(valid.clone()).unwrap();
        assert_eq!(serde_json::to_value(back).unwrap(), valid);
    }
}
