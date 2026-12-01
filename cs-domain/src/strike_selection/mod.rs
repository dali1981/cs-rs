use crate::datetime::TradingTimestamp;
use crate::value_objects::*;
use chrono::{DateTime, NaiveDate, Utc};
use thiserror::Error;

/// Error type for strike selection
#[derive(Error, Debug)]
pub enum SelectionError {
    #[error("No strikes available")]
    NoStrikes,
    #[error("No expirations available")]
    NoExpirations,
    #[error("Insufficient expirations: need {needed}, have {available}")]
    InsufficientExpirations { needed: usize, available: usize },
    #[error("No IV surface for delta-based selection")]
    NoIVSurface,
    #[error("Volatility fit failed: {0}")]
    VolFit(String),
    #[error("Spread creation failed: {0}")]
    SpreadCreation(#[from] ValidationError),
    #[error("Unsupported strategy: {0}")]
    UnsupportedStrategy(String),
}

// Convert from StrategyError to SelectionError
impl From<StrategyError> for SelectionError {
    fn from(err: StrategyError) -> Self {
        match err {
            StrategyError::NoStrikes => SelectionError::NoStrikes,
            StrategyError::NoExpirations => SelectionError::NoExpirations,
            StrategyError::InsufficientExpirations { needed, available } => {
                SelectionError::InsufficientExpirations { needed, available }
            }
            StrategyError::NoDeltaData | StrategyError::NoLiquidityData => {
                SelectionError::NoIVSurface
            }
            StrategyError::SpreadCreation(e) => SelectionError::SpreadCreation(e),
            StrategyError::UnsupportedStrategy(s) => SelectionError::UnsupportedStrategy(s),
        }
    }
}

/// Backwards-compatibility error type used by SelectionStrategy implementations
#[derive(Error, Debug)]
pub enum StrategyError {
    #[error("No strikes available")]
    NoStrikes,
    #[error("No expirations available")]
    NoExpirations,
    #[error("Insufficient expirations: need {needed}, have {available}")]
    InsufficientExpirations { needed: usize, available: usize },
    #[error("No delta data available")]
    NoDeltaData,
    #[error("No liquidity data available")]
    NoLiquidityData,
    #[error("Spread creation failed: {0}")]
    SpreadCreation(#[from] ValidationError),
    #[error("Unsupported strategy: {0}")]
    UnsupportedStrategy(String),
}

/// What `min_iv_ratio` compares: a short-dated IV over a long-dated IV (RS-1.7)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IvRatioBasis {
    /// ATM IV at 7 DTE over ATM IV at 30 DTE, read off the entry surface
    /// before selection. The same maturities for every event, so one
    /// threshold means the same thing across events and structures.
    #[default]
    #[serde(rename = "atm-7-30")]
    Atm7Over30,
    /// The traded calendar's short-leg IV over its long-leg IV at entry
    /// (`iv_ratio_entry`), checked once the trade is priced. Calendar spreads
    /// only. The legs' maturities vary by event, from (3, 17) to (25, 80) DTE
    /// in the 2025-01-27 week.
    TradedLegs,
}

/// Trade selection criteria
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TradeSelectionCriteria {
    pub min_short_dte: i32,
    pub max_short_dte: i32,
    pub min_long_dte: i32,
    pub max_long_dte: i32,
    /// Minimum calendar days of remaining maturity required at the planned exit date
    /// (`expiry - exit_date >= min_exit_dte`).
    ///
    /// - `0` (default): contract must at least remain unexpired at `exit_time`
    ///   (`expiry >= exit_date` when exiting before market close).
    /// - `>= 1`: skips expiration-day (`0-DTE`) contracts so remaining maturity
    ///   and tradable volatility remain at exit.
    #[serde(default)]
    pub min_exit_dte: i64,
    pub target_delta: Option<f64>,
    pub min_iv_ratio: Option<f64>,
    /// What `min_iv_ratio` is tested against
    #[serde(default)]
    pub min_iv_ratio_basis: IvRatioBasis,
    pub max_bid_ask_spread_pct: Option<f64>,
}

impl Default for TradeSelectionCriteria {
    fn default() -> Self {
        Self {
            min_short_dte: 3,
            max_short_dte: 45,
            min_long_dte: 14,
            max_long_dte: 90,
            min_exit_dte: 0,
            target_delta: None,
            min_iv_ratio: None,
            min_iv_ratio_basis: IvRatioBasis::default(),
            max_bid_ask_spread_pct: None,
        }
    }
}

/// Strike matching mode for calendar/diagonal spreads
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum StrikeMatchMode {
    /// Same strike for both legs (true calendar spread)
    #[default]
    SameStrike,
    /// Same delta for both legs (diagonal spread)
    SameDelta,
}

impl StrikeMatchMode {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_lowercase().replace('-', "_").as_str() {
            "same_strike" | "samestrike" | "calendar" => Some(Self::SameStrike),
            "same_delta" | "samedelta" | "diagonal" => Some(Self::SameDelta),
            _ => None,
        }
    }
}

/// Criteria for selecting expirations
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExpirationCriteria {
    pub min_short_dte: i32,
    pub max_short_dte: i32,
    pub min_long_dte: i32,
    pub max_long_dte: i32,
    /// Minimum calendar days of remaining maturity required at the planned exit date
    /// (`expiry - exit_date >= min_exit_dte`).
    ///
    /// Default `0` permits `expiry == exit_date` when exiting before market close;
    /// values `>= 1` skip `0-DTE` expiration-day contracts.
    pub min_exit_dte: i64,
}

impl ExpirationCriteria {
    pub fn new(
        min_short_dte: i32,
        max_short_dte: i32,
        min_long_dte: i32,
        max_long_dte: i32,
    ) -> Self {
        Self {
            min_short_dte,
            max_short_dte,
            min_long_dte,
            max_long_dte,
            min_exit_dte: 0,
        }
    }

    /// Set the minimum calendar days of remaining maturity required at exit.
    pub fn with_min_exit_dte(mut self, min_exit_dte: i64) -> Self {
        self.min_exit_dte = min_exit_dte;
        self
    }

    /// Earliest expiration date that is strictly unexpired at `exit_time`
    /// (`ttm > 0` before 16:00 ET close) and satisfies
    /// `expiry - exit_date >= min_exit_dte`.
    pub fn min_expiration_for_exit(&self, exit_time: DateTime<Utc>) -> NaiveDate {
        let exit_date = exit_time.date_naive();
        let earliest_alive =
            if TradingTimestamp::years_to_market_close_expiry(exit_time, exit_date) > 0.0 {
                exit_date
            } else {
                exit_date + chrono::Duration::days(1)
            };
        let horizon_date = exit_date + chrono::Duration::days(self.min_exit_dte.max(0));
        earliest_alive.max(horizon_date)
    }

    /// Return criteria tightened against `exit_time` (relative to `reference_date`)
    /// so every selected leg satisfies `expiry >= min_expiration_for_exit(exit_time)`.
    pub fn tightened_for_exit(&self, reference_date: NaiveDate, exit_time: DateTime<Utc>) -> Self {
        let min_expiry = self.min_expiration_for_exit(exit_time);
        let required_dte = (min_expiry - reference_date).num_days() as i32;
        Self {
            min_short_dte: self.min_short_dte.max(required_dte),
            min_long_dte: self.min_long_dte.max(required_dte),
            ..*self
        }
    }
}

impl From<&TradeSelectionCriteria> for ExpirationCriteria {
    fn from(criteria: &TradeSelectionCriteria) -> Self {
        Self {
            min_short_dte: criteria.min_short_dte,
            max_short_dte: criteria.max_short_dte,
            min_long_dte: criteria.min_long_dte,
            max_long_dte: criteria.max_long_dte,
            min_exit_dte: criteria.min_exit_dte,
        }
    }
}

/// Strike selection result for multi-leg strategies
#[derive(Debug, Clone)]
pub struct MultiLegStrikeSelection {
    pub center_strikes: Vec<Strike>,
    pub near_strikes: Option<Vec<Strike>>,
    pub far_strikes: Option<Vec<Strike>>,
    pub expiration: NaiveDate,
}

/// Option strategy type (the trade structure)
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum OptionStrategy {
    #[default]
    CalendarSpread,
    IronButterfly,
    Straddle,
    CalendarStraddle,
    Strangle,
    Butterfly,
    Condor,
    IronCondor,
}

/// Select short and long expirations for calendar/diagonal spreads
pub fn select_expirations(
    expirations: &[NaiveDate],
    reference_date: NaiveDate,
    min_short_dte: i32,
    max_short_dte: i32,
    min_long_dte: i32,
    max_long_dte: i32,
) -> Result<(NaiveDate, NaiveDate), StrategyError> {
    if expirations.len() < 2 {
        return Err(StrategyError::InsufficientExpirations {
            needed: 2,
            available: expirations.len(),
        });
    }

    let mut sorted: Vec<_> = expirations.iter().collect();
    sorted.sort();

    let short_exp = sorted
        .iter()
        .find(|&&exp| {
            let dte = (*exp - reference_date).num_days();
            dte >= min_short_dte as i64 && dte <= max_short_dte as i64
        })
        .ok_or(StrategyError::NoExpirations)?;

    let long_exp = sorted
        .iter()
        .find(|&&exp| {
            if exp <= short_exp {
                return false;
            }
            let dte = (*exp - reference_date).num_days();
            dte >= min_long_dte as i64 && dte <= max_long_dte as i64
        })
        .ok_or(StrategyError::InsufficientExpirations {
            needed: 2,
            available: 1,
        })?;

    Ok((**short_exp, **long_exp))
}

/// Find the strike closest to the given spot price
pub fn find_closest_strike(strikes: &[Strike], target: f64) -> Result<Strike, StrategyError> {
    strikes
        .iter()
        .min_by(|a, b| {
            let a_diff = (f64::from(**a) - target).abs();
            let b_diff = (f64::from(**b) - target).abs();
            a_diff
                .partial_cmp(&b_diff)
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .copied()
        .ok_or(StrategyError::NoStrikes)
}

#[cfg(test)]
mod iv_ratio_basis_tests {
    use super::*;

    #[test]
    fn min_iv_ratio_basis_reads_from_toml() {
        let selection: TradeSelectionCriteria = toml::from_str(
            r#"
min_short_dte = 3
max_short_dte = 45
min_long_dte = 14
max_long_dte = 90
min_iv_ratio = 1.3
min_iv_ratio_basis = "traded-legs"
"#,
        )
        .unwrap();
        assert_eq!(selection.min_iv_ratio_basis, IvRatioBasis::TradedLegs);

        let selection: TradeSelectionCriteria = toml::from_str(
            r#"
min_short_dte = 3
max_short_dte = 45
min_long_dte = 14
max_long_dte = 90
min_iv_ratio_basis = "atm-7-30"
"#,
        )
        .unwrap();
        assert_eq!(selection.min_iv_ratio_basis, IvRatioBasis::Atm7Over30);
        assert_eq!(selection.min_exit_dte, 0);
    }

    #[test]
    fn min_exit_dte_reads_from_toml_and_defaults_to_zero() {
        let default_sel: TradeSelectionCriteria = toml::from_str(
            r#"
min_short_dte = 3
max_short_dte = 45
min_long_dte = 14
max_long_dte = 90
"#,
        )
        .unwrap();
        assert_eq!(default_sel.min_exit_dte, 0);
        assert_eq!(ExpirationCriteria::from(&default_sel).min_exit_dte, 0);

        let configured: TradeSelectionCriteria = toml::from_str(
            r#"
min_short_dte = 3
max_short_dte = 45
min_long_dte = 14
max_long_dte = 90
min_exit_dte = 2
"#,
        )
        .unwrap();
        assert_eq!(configured.min_exit_dte, 2);
        assert_eq!(ExpirationCriteria::from(&configured).min_exit_dte, 2);
    }

    #[test]
    fn expiration_criteria_tightens_for_exit_horizon() {
        let ymd = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let ref_date = ymd(2025, 7, 7);
        // 15:55 EDT (19:55 UTC) on Mon Jul 14 — 5 min before 16:00 EDT close
        let exit_before_close = ymd(2025, 7, 14).and_hms_opt(19, 55, 0).unwrap().and_utc();
        // 16:00 EDT (20:00 UTC) on Mon Jul 14 — at market close (0-DTE already expired)
        let exit_at_close = ymd(2025, 7, 14).and_hms_opt(20, 0, 0).unwrap().and_utc();

        let base = ExpirationCriteria::new(3, 45, 14, 90);

        // min_exit_dte = 0 before close -> permits expiry == exit_date (7 DTE from Jul 7)
        assert_eq!(
            base.min_expiration_for_exit(exit_before_close),
            ymd(2025, 7, 14)
        );
        assert_eq!(
            base.tightened_for_exit(ref_date, exit_before_close)
                .min_short_dte,
            7
        );

        // min_exit_dte = 0 at close -> skips expired Jul 14, requires Jul 15 (8 DTE)
        assert_eq!(
            base.min_expiration_for_exit(exit_at_close),
            ymd(2025, 7, 15)
        );
        assert_eq!(
            base.tightened_for_exit(ref_date, exit_at_close)
                .min_short_dte,
            8
        );

        // min_exit_dte = 1 before close -> skips 0-DTE Jul 14, requires Jul 15 (8 DTE)
        let dte1 = base.with_min_exit_dte(1);
        assert_eq!(
            dte1.min_expiration_for_exit(exit_before_close),
            ymd(2025, 7, 15)
        );
        assert_eq!(
            dte1.tightened_for_exit(ref_date, exit_before_close)
                .min_short_dte,
            8
        );

        // min_exit_dte = 2 before close -> requires Jul 16 (9 DTE)
        let dte2 = base.with_min_exit_dte(2);
        assert_eq!(
            dte2.min_expiration_for_exit(exit_before_close),
            ymd(2025, 7, 16)
        );
        assert_eq!(
            dte2.tightened_for_exit(ref_date, exit_before_close)
                .min_short_dte,
            9
        );
    }
}
