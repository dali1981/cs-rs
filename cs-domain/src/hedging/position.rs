//! Hedge actions, trade details and cumulative position P&L and capital.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;

use super::{realized_vol_over_sessions, HedgeCapitalBasis, RealizedVolatilityMetrics};

use serde::{Deserialize, Serialize};

/// A single hedge transaction
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HedgeAction {
    pub timestamp: DateTime<Utc>,
    pub shares: i32, // Positive = buy, negative = sell
    pub spot_price: f64,
    pub delta_before: f64, // Position delta before hedge
    pub delta_after: f64,  // Position delta after hedge
    pub cost: Decimal,     // Transaction cost
}

/// Enriched hedge trade with attribution metrics
///
/// Contains all fields from HedgeAction plus computed metrics:
/// - Realized volatility up to this trade
/// - Gamma P&L contribution for this rehedge period
/// - Cumulative hedge P&L
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HedgeTradeDetail {
    // Core trade data (from HedgeAction)
    pub timestamp: DateTime<Utc>,
    pub shares: i32,
    pub spot_price: f64,
    pub delta_before: f64,
    pub delta_after: f64,
    pub cost: Decimal,

    // Expanded metrics
    /// Realized volatility from entry to this trade (annualized)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rv_to_date: Option<f64>,
    /// Gamma P&L for this rehedge period
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gamma_pnl: Option<f64>,
    /// Running total hedge P&L at this point
    pub cumulative_hedge_pnl: Decimal,
    /// Total shares held after this trade
    pub cumulative_shares: i32,
}

impl HedgeTradeDetail {
    /// Create from a HedgeAction with additional computed metrics
    pub fn from_action(
        action: &HedgeAction,
        spot_history: &[(DateTime<Utc>, f64)],
        cumulative_pnl: Decimal,
        cumulative_shares: i32,
        prev_spot: Option<f64>,
        gamma: Option<f64>,
    ) -> Self {
        // Compute RV up to this point
        let rv_to_date = Self::compute_rv_to_date(spot_history, action.timestamp);

        // Compute gamma P&L: 0.5 * gamma * (spot_move)^2
        let gamma_pnl = match (prev_spot, gamma) {
            (Some(prev), Some(g)) => {
                let spot_move = action.spot_price - prev;
                Some(0.5 * g * spot_move.powi(2) * 100.0) // per contract (100 multiplier)
            }
            _ => None,
        };

        Self {
            timestamp: action.timestamp,
            shares: action.shares,
            spot_price: action.spot_price,
            delta_before: action.delta_before,
            delta_after: action.delta_after,
            cost: action.cost,
            rv_to_date,
            gamma_pnl,
            cumulative_hedge_pnl: cumulative_pnl,
            cumulative_shares,
        }
    }

    /// Compute realized volatility from spot history up to a given time
    pub fn compute_rv_to_date(
        history: &[(DateTime<Utc>, f64)],
        up_to: DateTime<Utc>,
    ) -> Option<f64> {
        let to_date: Vec<(DateTime<Utc>, f64)> = history
            .iter()
            .filter(|(t, _)| *t <= up_to)
            .copied()
            .collect();
        realized_vol_over_sessions(&to_date)
    }
}

/// Cumulative hedge position state
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HedgePosition {
    pub cumulative_shares: i32,   // Net shares held
    pub hedges: Vec<HedgeAction>, // All hedge transactions
    pub realized_pnl: Decimal,    // P&L from closed hedge portions
    pub unrealized_pnl: Decimal,  // P&L from open hedge position
    pub total_cost: Decimal,      // Sum of transaction costs

    /// Spot observations during hedging (for RV computation)
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub spot_history: Vec<(DateTime<Utc>, f64)>,

    /// Realized volatility metrics (computed at finalize)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub realized_vol_metrics: Option<RealizedVolatilityMetrics>,

    // Capital tracking (Phase 2a + Issue B fix)
    /// Peak long shares held during hedging
    #[serde(default)]
    pub peak_long_shares: i32,
    /// Peak short shares held during hedging (absolute value)
    #[serde(default)]
    pub peak_short_shares: i32,
    /// Average hedge price (for reporting only - use peak spot for capital)
    #[serde(default)]
    pub avg_hedge_price: f64,
    /// Spot price when peak long shares was reached (for capital calculation)
    #[serde(default)]
    pub peak_long_spot: f64,
    /// Spot price when peak short shares was reached (for margin calculation)
    #[serde(default)]
    pub peak_short_spot: f64,

    // Unwind cost tracking (Issue A fix)
    /// Transaction cost for unwinding the hedge at exit
    /// This is computed during finalize() and added to total_cost
    #[serde(default)]
    pub unwind_cost: Decimal,
}

impl HedgePosition {
    pub fn new() -> Self {
        Self::default()
    }

    /// Record a new hedge action
    pub fn add_hedge(&mut self, action: HedgeAction) {
        self.cumulative_shares += action.shares;
        self.total_cost += action.cost;

        // Track peak shares and spot at peak (Phase 2a + Issue B fix)
        // Using spot at peak is more robust than average price for capital
        if self.cumulative_shares > self.peak_long_shares {
            self.peak_long_shares = self.cumulative_shares;
            self.peak_long_spot = action.spot_price;
        }
        if self.cumulative_shares < 0 && self.cumulative_shares.abs() > self.peak_short_shares {
            self.peak_short_shares = self.cumulative_shares.abs();
            self.peak_short_spot = action.spot_price;
        }

        self.hedges.push(action);
    }

    /// Calculate hedge P&L at exit, rejecting non-finite spot inputs.
    pub fn try_calculate_pnl(&self, exit_spot: f64) -> Result<Decimal, String> {
        if !exit_spot.is_finite() {
            return Err(format!("non-finite hedge exit spot ({exit_spot})"));
        }
        let mut total = Decimal::ZERO;
        for h in &self.hedges {
            if !h.spot_price.is_finite() {
                return Err(format!("non-finite hedge action spot ({})", h.spot_price));
            }
            let pnl_per_share = exit_spot - h.spot_price;
            let leg_pnl = Decimal::try_from(h.shares as f64 * pnl_per_share)
                .map_err(|e| format!("hedge P&L out of Decimal range: {e}"))?;
            total += leg_pnl;
        }
        Ok(total)
    }

    /// Number of rehedges performed
    pub fn rehedge_count(&self) -> usize {
        self.hedges.len()
    }

    /// Average hedge price (for reporting and capital calculation)
    ///
    /// Uses absolute value of shares for weighting to avoid sign issues.
    /// Previously used signed shares which caused avg to explode or flip sign
    /// when net position approached zero (Issue B fix).
    pub fn average_hedge_price(&self) -> Option<f64> {
        if self.hedges.is_empty() {
            return None;
        }
        // Use abs(shares) for weighting - prevents division by near-zero
        // and nonsensical averages when buys and sells offset
        let total_value: f64 = self
            .hedges
            .iter()
            .map(|h| h.shares.abs() as f64 * h.spot_price)
            .sum();
        let total_abs_shares: i32 = self.hedges.iter().map(|h| h.shares.abs()).sum();
        if total_abs_shares == 0 {
            None
        } else {
            let avg = total_value / total_abs_shares as f64;
            avg.is_finite().then_some(avg)
        }
    }

    /// Compute average hedge price and store it (Phase 2a)
    pub fn compute_avg_hedge_price(&mut self) {
        if let Some(avg) = self.average_hedge_price() {
            self.avg_hedge_price = avg;
        }
    }

    /// Capital required for peak long hedge shares (full notional at peak spot).
    /// Returns `None` if `peak_long_spot` is non-finite.
    pub fn long_hedge_capital(&self) -> Option<Decimal> {
        if self.peak_long_shares == 0 {
            return Some(Decimal::ZERO);
        }
        Decimal::try_from(self.peak_long_spot)
            .ok()
            .map(|p| Decimal::from(self.peak_long_shares) * p)
    }

    /// Margin required for peak short hedge shares (notional at peak spot × `margin_rate`).
    /// Returns `None` if `peak_short_spot` or `margin_rate` is non-finite.
    pub fn short_hedge_margin(&self, margin_rate: f64) -> Option<Decimal> {
        let rate = Decimal::try_from(margin_rate).ok()?;
        if self.peak_short_shares == 0 {
            return Some(Decimal::ZERO);
        }
        Decimal::try_from(self.peak_short_spot)
            .ok()
            .map(|p| Decimal::from(self.peak_short_shares) * p * rate)
    }

    /// Single source of truth for hedge capital under ADR-0008.
    ///
    /// - `PeakMargin`: `max(long_hedge_capital, short_hedge_margin(margin_rate))`.
    /// - `AveragePrice`: `max(peak_long_shares, peak_short_shares) × avg_hedge_price × 0.5`.
    pub fn capital_required(&self, basis: HedgeCapitalBasis, margin_rate: f64) -> Option<Decimal> {
        match basis {
            HedgeCapitalBasis::PeakMargin => Some(
                self.long_hedge_capital()?
                    .max(self.short_hedge_margin(margin_rate)?),
            ),
            HedgeCapitalBasis::AveragePrice => {
                let peak_shares = self.peak_long_shares.max(self.peak_short_shares);
                if peak_shares == 0 {
                    return Some(Decimal::ZERO);
                }
                let avg_price = Decimal::try_from(self.avg_hedge_price).ok()?;
                Some(Decimal::from(peak_shares) * avg_price * Decimal::new(50, 2))
            }
        }
    }

    /// Build enriched trade details with RV and gamma P&L per trade
    ///
    /// # Arguments
    /// * `gamma` - Position gamma at entry (for gamma P&L calculation)
    /// * `entry_spot` - Entry spot price (for cumulative P&L)
    /// * `exit_spot` - Exit spot price (for unwind trade)
    /// * `exit_time` - Exit timestamp (for unwind trade)
    ///
    /// # Returns
    /// Vec of HedgeTradeDetail with computed metrics for each trade, including final unwind
    pub fn build_trade_details(
        &self,
        gamma: Option<f64>,
        entry_spot: f64,
        exit_spot: f64,
        exit_time: DateTime<Utc>,
    ) -> Result<Vec<HedgeTradeDetail>, String> {
        let mut details = Vec::with_capacity(self.hedges.len() + 1); // +1 for unwind
        let mut cumulative_shares = 0i32;
        let mut prev_spot = Some(entry_spot);

        for action in &self.hedges {
            cumulative_shares += action.shares;
            if !action.spot_price.is_finite() {
                return Err(format!(
                    "non-finite hedge action spot ({})",
                    action.spot_price
                ));
            }

            // Compute cumulative P&L up to and including this trade
            // For each prior trade: (current_spot - trade_spot) * shares
            let mut cumulative_pnl = Decimal::ZERO;
            for h in self.hedges.iter().take(details.len() + 1) {
                let pnl_per_share = action.spot_price - h.spot_price;
                cumulative_pnl += Decimal::try_from(h.shares as f64 * pnl_per_share)
                    .map_err(|e| format!("hedge trade detail P&L out of Decimal range: {e}"))?;
            }

            let detail = HedgeTradeDetail::from_action(
                action,
                &self.spot_history,
                cumulative_pnl,
                cumulative_shares,
                prev_spot,
                gamma,
            );

            prev_spot = Some(action.spot_price);
            details.push(detail);
        }

        // Add explicit unwind trade at exit if there are shares to close
        if cumulative_shares != 0 {
            let final_pnl = self.try_calculate_pnl(exit_spot)?;
            let rv_to_date = HedgeTradeDetail::compute_rv_to_date(&self.spot_history, exit_time);

            // Gamma P&L for the final period
            let gamma_pnl = match (prev_spot, gamma) {
                (Some(prev), Some(g)) => {
                    let spot_move = exit_spot - prev;
                    Some(0.5 * g * spot_move.powi(2) * 100.0)
                }
                _ => None,
            };

            let unwind_trade = HedgeTradeDetail {
                timestamp: exit_time,
                shares: -cumulative_shares, // Sell all remaining shares
                spot_price: exit_spot,
                delta_before: 0.0,      // Delta at exit (option position closing)
                delta_after: 0.0,       // Zero after unwind
                cost: self.unwind_cost, // Transaction cost for unwinding (computed in finalize)
                rv_to_date,
                gamma_pnl,
                cumulative_hedge_pnl: final_pnl,
                cumulative_shares: 0, // Position fully closed
            };
            details.push(unwind_trade);
        }

        Ok(details)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datetime::eastern_to_utc;
    use chrono::Duration;
    use chrono::{NaiveDate, NaiveTime};

    #[test]
    fn hedge_capital_differs_between_peak_margin_and_average_price_on_spot_move() {
        use rust_decimal_macros::dec;
        let t0 = eastern_to_utc(
            NaiveDate::from_ymd_opt(2025, 7, 1).unwrap(),
            NaiveTime::from_hms_opt(10, 0, 0).unwrap(),
        );
        let mut pos = HedgePosition::new();
        pos.add_hedge(HedgeAction {
            timestamp: t0,
            shares: 50,
            spot_price: 100.0,
            delta_before: -0.5,
            delta_after: 0.0,
            cost: Decimal::ZERO,
        });
        pos.add_hedge(HedgeAction {
            timestamp: t0 + Duration::hours(1),
            shares: 50,
            spot_price: 120.0,
            delta_before: -0.5,
            delta_after: 0.0,
            cost: Decimal::ZERO,
        });
        pos.compute_avg_hedge_price();

        // PeakMargin: 100 * 120 = 12_000
        assert_eq!(
            pos.capital_required(HedgeCapitalBasis::PeakMargin, 0.5),
            Some(dec!(12000))
        );
        // AveragePrice: 100 * 110 * 0.5 = 5_500
        assert_eq!(
            pos.capital_required(HedgeCapitalBasis::AveragePrice, 0.5),
            Some(dec!(5500))
        );

        // Short hedge with spot move: -50 @ 100, -50 @ 80 => peak_short_shares = 100, peak_short_spot = 80, avg = 90
        let mut short_pos = HedgePosition::new();
        short_pos.add_hedge(HedgeAction {
            timestamp: t0,
            shares: -50,
            spot_price: 100.0,
            delta_before: 0.5,
            delta_after: 0.0,
            cost: Decimal::ZERO,
        });
        short_pos.add_hedge(HedgeAction {
            timestamp: t0 + Duration::hours(1),
            shares: -50,
            spot_price: 80.0,
            delta_before: 0.5,
            delta_after: 0.0,
            cost: Decimal::ZERO,
        });
        short_pos.compute_avg_hedge_price();

        // PeakMargin: 100 * 80 * 0.5 = 4_000
        assert_eq!(
            short_pos.capital_required(HedgeCapitalBasis::PeakMargin, 0.5),
            Some(dec!(4000))
        );
        // AveragePrice: 100 * 90 * 0.5 = 4_500
        assert_eq!(
            short_pos.capital_required(HedgeCapitalBasis::AveragePrice, 0.5),
            Some(dec!(4500))
        );
    }
}
