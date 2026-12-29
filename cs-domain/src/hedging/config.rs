//! Hedging strategy, delta computation mode, capital basis and hedge configuration.

use chrono::Duration;
use rust_decimal::Decimal;

use crate::CONTRACT_MULTIPLIER;

use serde::{Deserialize, Serialize};
/// Default short-hedge margin rate (50% Reg-T).
pub const DEFAULT_HEDGE_MARGIN_RATE: f64 = 0.5;

/// Hedging strategy configuration
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum HedgeStrategy {
    /// Rehedge at fixed time intervals
    TimeBased { interval: Duration },
    /// Rehedge when absolute delta exceeds threshold
    DeltaThreshold {
        threshold: f64, // e.g., 0.10 = rehedge when |delta| > 0.10
    },
    /// Rehedge when the delta would move by more than `threshold` over a 1% spot move:
    /// |gamma × spot × 0.01| > threshold. Same unit as `DeltaThreshold`, correct at any share
    /// price (ADR-0006).
    GammaDrift { threshold: f64 },
    /// Rehedge based on dollar gamma exposure: a fixed dollar amount whatever the share price
    GammaDollar {
        threshold: f64, // Rehedge when |gamma × spot² × 0.01| > threshold
    },
    /// No hedging (baseline)
    #[default]
    None,
}

/// How stock-hedge capital is measured for return on capital (ADR-0008).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HedgeCapitalBasis {
    /// Peak shares × spot at the peak: long at full notional, short × `margin_rate`.
    #[default]
    #[serde(alias = "peak-margin")]
    PeakMargin,
    /// Peak shares × average hedge price × 0.5 for both sides.
    #[serde(alias = "average-price")]
    AveragePrice,
}

impl HedgeCapitalBasis {
    pub fn label(&self) -> &'static str {
        match self {
            HedgeCapitalBasis::PeakMargin => "peak_margin",
            HedgeCapitalBasis::AveragePrice => "average_price",
        }
    }
}

/// Configuration for delta hedging
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HedgeConfig {
    pub strategy: HedgeStrategy,
    pub max_rehedges: Option<usize>, // Limit number of rehedges
    pub min_hedge_size: i32,         // Minimum shares to trade
    pub transaction_cost_per_share: Decimal, // Cost per share traded
    pub contract_multiplier: i32,    // Usually 100 for options

    /// How to compute delta for rehedge decisions (default: GammaApproximation)
    #[serde(default)]
    pub delta_computation: DeltaComputation,

    /// Whether to compute and report realized volatility metrics
    #[serde(default)]
    pub track_realized_vol: bool,

    /// Margin rate for short hedge positions (Issue D fix)
    /// Default is 0.5 (50%). Typical broker requirements range from 25-50%.
    #[serde(default = "default_margin_rate")]
    pub margin_rate: f64,

    /// How stock-hedge capital is computed for return metrics (ADR-0008)
    #[serde(default)]
    pub capital_basis: HedgeCapitalBasis,
}

fn default_margin_rate() -> f64 {
    DEFAULT_HEDGE_MARGIN_RATE
}

impl Default for HedgeConfig {
    fn default() -> Self {
        Self {
            strategy: HedgeStrategy::None,
            max_rehedges: None,
            min_hedge_size: 1,
            transaction_cost_per_share: Decimal::ZERO,
            contract_multiplier: CONTRACT_MULTIPLIER,
            delta_computation: DeltaComputation::default(),
            track_realized_vol: false,
            margin_rate: default_margin_rate(),
            capital_basis: HedgeCapitalBasis::default(),
        }
    }
}

impl HedgeConfig {
    /// Check if hedging is enabled
    pub fn is_enabled(&self) -> bool {
        !matches!(self.strategy, HedgeStrategy::None)
    }

    /// Calculate shares needed to delta-neutralize, rejecting non-finite delta.
    pub fn try_shares_to_hedge(&self, position_delta: f64) -> Result<i32, String> {
        if !position_delta.is_finite() {
            return Err(format!(
                "non-finite position delta for hedging ({position_delta})"
            ));
        }
        let raw_shares = (-position_delta * self.contract_multiplier as f64).round() as i32;

        // Apply minimum size filter
        if raw_shares.abs() < self.min_hedge_size {
            Ok(0)
        } else {
            Ok(raw_shares)
        }
    }
}

// =============================================================================
// Delta Computation Modes
// =============================================================================

/// How to compute delta for hedging decisions
///
/// This determines the method used to calculate the position delta when deciding
/// whether to rehedge and how many shares to trade.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case", tag = "mode")]
#[derive(Default)]
pub enum DeltaComputation {
    /// Use gamma × ΔS approximation (fast, current behavior)
    ///
    /// Delta evolves incrementally: δ' = δ + γ × (S' - S)
    /// This is the fastest method but assumes constant gamma.
    #[default]
    GammaApproximation,

    /// Recompute from IV at trade entry
    ///
    /// Uses Black-Scholes with entry IV, current spot, and remaining DTE.
    /// More accurate than gamma approximation but still uses stale IV.
    EntryIV,

    /// Recompute from current market IV surface
    ///
    /// Most accurate method - builds fresh IV surface at each rehedge.
    /// Expensive as it requires market data lookups.
    CurrentMarketIV,

    /// Use Historical Volatility at trade entry for delta computation
    ///
    /// HV is computed from underlying price history, not options market.
    EntryHV {
        /// Lookback window in days (e.g., 20 for 20-day HV)
        window: u32,
    },

    /// Recompute HV at each rehedge from recent underlying prices
    ///
    /// Tracks actual underlying volatility evolution.
    CurrentHV {
        /// Lookback window in days
        window: u32,
    },

    /// Use historical average IV over lookback period
    ///
    /// Smooths out IV noise by averaging recent market IV values.
    HistoricalAverageIV {
        /// Lookback period in days
        lookback_days: u32,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hedging::RehedgePolicy;

    #[test]
    fn hedge_strategy_serde_is_snake_case_without_legacy_aliases() {
        use serde_json::json;
        for (strategy, expected) in [
            (HedgeStrategy::None, json!("none")),
            (
                HedgeStrategy::DeltaThreshold { threshold: 0.10 },
                json!({"delta_threshold": {"threshold": 0.1}}),
            ),
            (
                HedgeStrategy::GammaDrift { threshold: 0.10 },
                json!({"gamma_drift": {"threshold": 0.1}}),
            ),
            (
                HedgeStrategy::GammaDollar { threshold: 10.0 },
                json!({"gamma_dollar": {"threshold": 10.0}}),
            ),
        ] {
            assert_eq!(serde_json::to_value(&strategy).unwrap(), expected);
            let back: HedgeStrategy = serde_json::from_value(expected).unwrap();
            assert_eq!(back, strategy);
        }

        let timed = HedgeStrategy::TimeBased {
            interval: Duration::seconds(3600),
        };
        let value = serde_json::to_value(&timed).unwrap();
        assert!(value.get("time_based").is_some(), "{value}");
        assert_eq!(
            serde_json::from_value::<HedgeStrategy>(value).unwrap(),
            timed
        );

        for legacy in [json!("None"), json!({"DeltaThreshold": {"threshold": 0.1}})] {
            assert!(serde_json::from_value::<HedgeStrategy>(legacy).is_err());
        }
    }

    #[test]
    fn delta_computation_serde_round_trips_without_placeholders() {
        use serde_json::json;
        for (mode, expected) in [
            (
                DeltaComputation::GammaApproximation,
                json!({"mode": "gamma_approximation"}),
            ),
            (DeltaComputation::EntryIV, json!({"mode": "entry_i_v"})),
            (
                DeltaComputation::CurrentMarketIV,
                json!({"mode": "current_market_i_v"}),
            ),
            (
                DeltaComputation::EntryHV { window: 20 },
                json!({"mode": "entry_h_v", "window": 20}),
            ),
            (
                DeltaComputation::CurrentHV { window: 20 },
                json!({"mode": "current_h_v", "window": 20}),
            ),
            (
                DeltaComputation::HistoricalAverageIV { lookback_days: 30 },
                json!({"mode": "historical_average_i_v", "lookback_days": 30}),
            ),
        ] {
            assert_eq!(serde_json::to_value(&mode).unwrap(), expected);
            assert_eq!(
                serde_json::from_value::<DeltaComputation>(expected).unwrap(),
                mode
            );
        }
    }

    fn trigger(strategy: HedgeStrategy, spot: f64, gamma: f64) -> bool {
        RehedgePolicy::from_strategy(strategy)
            .should_rehedge(0.0, spot, Some(gamma))
            .unwrap_or(false)
    }

    /// ADR-0006: `GammaDrift` fires when the delta moves by more than the threshold over a 1%
    /// move (|gamma| x spot x 0.01), so the same gamma-per-dollar means the same thing at any
    /// price; `GammaDollar` fires on a fixed dollar exposure (|gamma| x spot^2 x 0.01).
    #[test]
    fn gamma_drift_scales_with_the_share_price_and_dollar_gamma_does_not() {
        let drift = HedgeStrategy::GammaDrift { threshold: 0.10 };
        let dollar = HedgeStrategy::GammaDollar { threshold: 10.0 };
        // gamma 0.12: 0.12 x 100 x 0.01 = 0.12 delta over 1% at $100
        assert!(trigger(drift.clone(), 100.0, 0.12));
        assert!(!trigger(drift.clone(), 100.0, 0.08));
        // at $20 a 1% move is 20 cents: the same gamma moves delta by 0.024
        assert!(!trigger(drift.clone(), 20.0, 0.12));
        // at $500 it is 5 dollars: 0.6
        assert!(trigger(drift, 500.0, 0.12));
        // dollar gamma: 12 > 10 at $100; 0.48 at $20; 300 at $500
        assert!(trigger(dollar.clone(), 100.0, 0.12));
        assert!(!trigger(dollar.clone(), 100.0, 0.08));
        assert!(!trigger(dollar.clone(), 20.0, 0.12));
        assert!(trigger(dollar, 500.0, 0.08));
    }
}
