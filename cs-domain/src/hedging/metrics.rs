//! Session-annualized realized volatility.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};

use crate::datetime::EASTERN;

use serde::{Deserialize, Serialize};

/// Realised volatility of a spot path, annualised by the sessions it spans:
/// sqrt(sum of squared log returns / sessions × 252).
///
/// The samples are the rehedge checks, several a session, so the standard
/// deviation of their returns scaled by sqrt(252) read the vol per check,
/// not per session: about 12% for a 40%-vol stock checked hourly (RS-5.3).
/// Sessions are the distinct ET dates sampled. `None` below two samples.
pub fn realized_vol_over_sessions(spots: &[(DateTime<Utc>, f64)]) -> Option<f64> {
    if spots.len() < 2 {
        return None;
    }
    let sum_sq: f64 = spots
        .windows(2)
        .map(|w| (w[1].1 / w[0].1).ln().powi(2))
        .sum();
    let sessions = spots
        .iter()
        .map(|(time, _)| time.with_timezone(&EASTERN).date_naive())
        .collect::<BTreeSet<_>>()
        .len();
    Some((sum_sq / sessions as f64 * 252.0).sqrt())
}

// =============================================================================
// Realized Volatility Metrics
// =============================================================================

/// Realized volatility metrics computed during hedging
///
/// Provides comprehensive volatility analysis comparing implied vs realized volatility
/// over the hedging period.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RealizedVolatilityMetrics {
    /// Entry HV (Historical Volatility at trade entry)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_hv: Option<f64>,

    /// Realized volatility during holding period
    ///
    /// Computed from actual spot price moves during hedging.
    /// This is the "actual" volatility that occurred.
    pub realized_vol: f64,

    /// IV at entry (for comparison)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entry_iv: Option<f64>,

    /// IV at exit
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exit_iv: Option<f64>,

    /// Volatility of volatility (optional advanced metric)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vol_of_vol: Option<f64>,

    /// Number of observations used for computation
    pub num_observations: usize,

    /// IV premium/discount at entry: (entry_iv - entry_hv) / entry_hv × 100
    ///
    /// Positive = IV was rich (premium), Negative = IV was cheap (discount)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iv_premium_at_entry: Option<f64>,

    /// Realized vs Entry IV: (realized_vol - entry_iv) / entry_iv × 100
    ///
    /// Positive = actual moves exceeded implied, Negative = actual moves less than implied
    #[serde(skip_serializing_if = "Option::is_none")]
    pub realized_vs_implied: Option<f64>,
}

impl RealizedVolatilityMetrics {
    /// Create metrics from spot observations
    ///
    /// Uses the realized_volatility function from cs-analytics to compute
    /// the actual volatility from the spot history.
    pub fn from_spot_history(
        spots: &[(DateTime<Utc>, f64)],
        entry_hv: Option<f64>,
        entry_iv: Option<f64>,
        exit_iv: Option<f64>,
    ) -> Self {
        // Realised vol over the full period, per session (0 below two spots)
        let realized_vol = realized_vol_over_sessions(spots).unwrap_or(0.0);

        let iv_premium_at_entry = match (entry_iv, entry_hv) {
            (Some(iv), Some(hv)) if hv > 0.0 => Some((iv - hv) / hv * 100.0),
            _ => None,
        };

        let realized_vs_implied = match entry_iv {
            Some(iv) if iv > 0.0 => Some((realized_vol - iv) / iv * 100.0),
            _ => None,
        };

        Self {
            entry_hv,
            realized_vol,
            entry_iv,
            exit_iv,
            vol_of_vol: None, // Can be computed if needed
            num_observations: spots.len(),
            iv_premium_at_entry,
            realized_vs_implied,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datetime::eastern_to_utc;
    use crate::hedging::HedgeTradeDetail;
    use crate::timing::TradingCalendar;
    use chrono::{NaiveDate, NaiveTime};

    /// 20 sessions of 7 hourly spots, 10:00 to 16:00 ET, whose log returns
    /// (overnight included) alternate by ±40% / sqrt(252 × 7): the per-step
    /// variance of a 40%-vol path checked hourly.
    fn hourly_path() -> Vec<(DateTime<Utc>, f64)> {
        let step = 0.40 / (252.0f64 * 7.0).sqrt();
        let mut date = NaiveDate::from_ymd_opt(2025, 7, 1).unwrap();
        let mut log_spot = 100f64.ln();
        let mut path = Vec::new();
        for _ in 0..20 {
            for hour in 10..=16 {
                let time = eastern_to_utc(date, NaiveTime::from_hms_opt(hour, 0, 0).unwrap());
                path.push((time, log_spot.exp()));
                log_spot += if path.len() % 2 == 0 { step } else { -step };
            }
            date = TradingCalendar::next_trading_day(date);
        }
        path
    }

    #[test]
    fn rv_from_hourly_samples_recovers_input_vol() {
        let path = hourly_path();
        let rv = realized_vol_over_sessions(&path).unwrap();
        // 139 returns over 20 sessions: 0.40 × sqrt(139 / 140)
        assert!(
            (rv - 0.40 * (139.0f64 / 140.0).sqrt()).abs() < 1e-12,
            "got {rv}"
        );
        assert!((0.32..=0.48).contains(&rv));

        let metrics = RealizedVolatilityMetrics::from_spot_history(&path, None, Some(0.40), None);
        assert_eq!(metrics.realized_vol, rv);
        assert_eq!(metrics.num_observations, 140);

        let last = path.last().unwrap().0;
        assert_eq!(HedgeTradeDetail::compute_rv_to_date(&path, last), Some(rv));
    }

    #[test]
    fn rv_needs_two_spots() {
        let at = eastern_to_utc(
            NaiveDate::from_ymd_opt(2025, 7, 1).unwrap(),
            NaiveTime::from_hms_opt(10, 0, 0).unwrap(),
        );
        assert_eq!(realized_vol_over_sessions(&[(at, 100.0)]), None);
    }
}
