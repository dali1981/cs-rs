use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

/// Daily mark-to-market snapshot for a single 1-contract position.
///
/// Sign convention:
/// - `option_mark_value`: signed option liquidation value at close (`> 0` long asset value, `< 0` short liability).
/// - `hedge_cum_pnl`: cumulative stock-hedge P&L through `date`.
/// - `daily_mtm_pnl`: exact mark-to-market P&L change for `date` (including hedge MTM and costs;
///   round-trip option and hedge transaction costs are booked on `exit_date`).
/// - `option_daily_mtm_pnl`: optional option-only daily MTM P&L change for `date` (excluding
///   hedge P&L and hedge costs; option transaction costs are booked on `exit_date`).
/// - `bpr_required`: optional broker buying-power requirement at close.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyMarkSnapshot {
    pub date: NaiveDate,
    pub spot: f64,
    pub option_mark_value: Decimal,
    pub hedge_cum_pnl: Decimal,
    pub daily_mtm_pnl: Decimal,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_daily_mtm_pnl: Option<Decimal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bpr_required: Option<Decimal>,
}

impl DailyMarkSnapshot {
    /// Validate finite positive spot and non-negative optional buying-power requirement.
    pub fn validate(&self) -> Result<(), String> {
        if !self.spot.is_finite() || self.spot <= 0.0 {
            return Err(format!(
                "DailyMarkSnapshot spot must be finite and > 0 on {}, got {}",
                self.date, self.spot
            ));
        }
        if let Some(bpr) = self.bpr_required {
            if bpr < Decimal::ZERO {
                return Err(format!(
                    "DailyMarkSnapshot bpr_required must be >= 0 on {}, got {bpr}",
                    self.date
                ));
            }
        }
        Ok(())
    }
}

/// Position-level Greeks (already scaled by contract multiplier)
/// These represent real P&L exposure, not per-share values
///
/// Example for long ATM straddle with 100 multiplier:
/// - delta: +50 (call) - 50 (put) ≈ 0 (not 0.0)
/// - gamma: +5.0 (combined long gamma)
/// - theta: -20 per day (time decay)
/// - vega: +30 per 1% IV move
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct PositionGreeks {
    pub delta: f64, // Position-level: e.g., +50 for 0.5 delta × 100 shares
    pub gamma: f64, // Position-level: e.g., +5 for 0.05 gamma × 100 shares
    pub theta: f64, // Position-level: e.g., -20 for -0.20 theta × 100 shares
    pub vega: f64,  // Position-level: e.g., +30 for 0.30 vega × 100 shares
}

impl PositionGreeks {
    /// Convert from per-share Greeks to position-level Greeks
    ///
    /// # Arguments
    /// * `delta` / `gamma` / `theta` / `vega` - Per-share Greek values from pricing model
    /// * `multiplier` - Contract multiplier (typically 100 for equity options)
    pub fn from_per_share(delta: f64, gamma: f64, theta: f64, vega: f64, multiplier: i32) -> Self {
        let m = multiplier as f64;
        Self {
            delta: delta * m,
            gamma: gamma * m,
            theta: theta * m,
            vega: vega * m,
        }
    }
}

/// A snapshot of position state at a point in time
/// Greeks are recomputed daily from the IV surface (not carried forward from entry)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PositionSnapshot {
    pub timestamp: DateTime<Utc>,
    pub spot: f64,
    pub iv: f64,                       // IV at snapshot time (for vega attribution)
    pub option_greeks: PositionGreeks, // Recomputed from current spot/IV/DTE
    pub hedge_shares: i32,             // Negative = short
    pub net_delta: f64,                // option_delta + hedge_shares
}

impl PositionSnapshot {
    /// Create snapshot with freshly computed Greeks
    /// Greeks should be recomputed from the IV surface at this timestamp
    ///
    /// # Arguments
    /// * `timestamp` - Time of snapshot
    /// * `spot` - Spot price at this time
    /// * `iv` - Implied volatility at this time
    /// * `option_greeks` - Position-level Greeks (already scaled by multiplier)
    /// * `hedge_shares` - Current hedge position (negative for short)
    pub fn new(
        timestamp: DateTime<Utc>,
        spot: f64,
        iv: f64,
        option_greeks: PositionGreeks,
        hedge_shares: i32,
    ) -> Self {
        let net_delta = option_greeks.delta + hedge_shares as f64;
        Self {
            timestamp,
            spot,
            iv,
            option_greeks,
            hedge_shares,
            net_delta,
        }
    }

    /// Intraday delta approximation using gamma (between full recomputations)
    /// Only used for hedge trigger checks, NOT for P&L attribution
    ///
    /// This is a cheap approximation for checking if rehedge is needed.
    /// For actual P&L attribution, Greeks must be recomputed from IV surface.
    pub fn with_gamma_adjusted_delta(&self, new_spot: f64) -> Self {
        let spot_change = new_spot - self.spot;
        let new_option_delta = self.option_greeks.delta + self.option_greeks.gamma * spot_change;

        Self {
            option_greeks: PositionGreeks {
                delta: new_option_delta,
                ..self.option_greeks
            },
            net_delta: new_option_delta + self.hedge_shares as f64,
            spot: new_spot,
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_daily_mark_snapshot_validate_and_serde() {
        use rust_decimal_macros::dec;
        let snap = DailyMarkSnapshot {
            date: chrono::NaiveDate::from_ymd_opt(2025, 8, 1).unwrap(),
            spot: 150.0,
            option_mark_value: dec!(-450.00),
            hedge_cum_pnl: dec!(25.00),
            daily_mtm_pnl: dec!(10.00),
            option_daily_mtm_pnl: Some(dec!(-15.00)),
            bpr_required: Some(dec!(1200.00)),
        };
        assert!(snap.validate().is_ok());
        let json = serde_json::to_string(&snap).unwrap();
        let parsed: DailyMarkSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, snap);

        let mut bad_spot = snap.clone();
        bad_spot.spot = 0.0;
        assert!(bad_spot.validate().is_err());
        bad_spot.spot = f64::NAN;
        assert!(bad_spot.validate().is_err());

        let mut bad_bpr = snap;
        bad_bpr.bpr_required = Some(dec!(-1));
        assert!(bad_bpr.validate().is_err());
    }

    #[test]
    fn test_position_greeks_from_per_share() {
        let position = PositionGreeks::from_per_share(0.5, 0.03, -0.15, 0.25, 100);

        assert_eq!(position.delta, 50.0);
        assert_eq!(position.gamma, 3.0);
        assert_eq!(position.theta, -15.0);
        assert_eq!(position.vega, 25.0);
    }

    #[test]
    fn test_position_snapshot_net_delta() {
        let greeks = PositionGreeks {
            delta: 50.0,
            gamma: 5.0,
            theta: -20.0,
            vega: 30.0,
        };

        let snapshot = PositionSnapshot::new(
            Utc::now(),
            100.0,
            0.30,
            greeks,
            -30, // Short 30 shares
        );

        // Net delta = 50 (options) - 30 (hedge) = 20
        assert_eq!(snapshot.net_delta, 20.0);
    }

    #[test]
    fn test_position_snapshot_gamma_adjustment() {
        let greeks = PositionGreeks {
            delta: 50.0,
            gamma: 5.0,
            theta: -20.0,
            vega: 30.0,
        };

        let snapshot = PositionSnapshot::new(Utc::now(), 100.0, 0.30, greeks, 0);

        // Spot moves from 100 to 102 (+2)
        let adjusted = snapshot.with_gamma_adjusted_delta(102.0);

        // New delta ≈ 50 + (5 × 2) = 60
        assert!((adjusted.option_greeks.delta - 60.0).abs() < 0.01);
        assert_eq!(adjusted.spot, 102.0);
    }
}
