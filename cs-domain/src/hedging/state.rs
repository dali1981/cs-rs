//! Delta provider port, hedge errors and the stateful hedging loop.

use chrono::{DateTime, Utc};
use rust_decimal::Decimal;

use super::{HedgeAction, HedgeConfig, HedgePosition, RealizedVolatilityMetrics, RehedgePolicy};

use async_trait::async_trait;

// =============================================================================
// Delta Provider Trait (Strategy Pattern)
// =============================================================================

/// Strategy for computing position delta at a given point in time
///
/// Implementations provide different methods:
/// - GammaApproximation: δ' = δ + γ × ΔS (fast, incremental)
/// - EntryVolatility: Recompute from Black-Scholes with fixed volatility
/// - CurrentMarketIV: Build IV surface and compute fresh delta
///
/// # Delta Convention
/// All implementations MUST return per-share delta (e.g., 0.5 for ATM call, NOT 50).
/// The contract multiplier (typically 100) is applied separately in `GenericHedgeState`.
/// Error returned by delta providers and hedge state updates, separating
/// fatal repository read failures from missing-data/unavailable conditions.
#[derive(Debug, thiserror::Error)]
pub enum HedgeError {
    #[error("{0}")]
    Repository(#[from] crate::repositories::ReadFailure),
    #[error("{0}")]
    Unavailable(String),
}

#[async_trait]
pub trait DeltaProvider: Send + Sync {
    /// Compute the current per-share position delta
    ///
    /// # Arguments
    /// * `spot` - Current spot price
    /// * `timestamp` - Current time (for DTE calculation)
    ///
    /// # Returns
    /// Per-share position delta (e.g., 0.5 for ATM call, NOT 50)
    async fn compute_delta(
        &mut self,
        spot: f64,
        timestamp: DateTime<Utc>,
    ) -> Result<f64, HedgeError>;

    /// Optional: Compute position gamma (for reporting)
    ///
    /// # Returns
    /// Per-share position gamma if available
    fn compute_gamma(&self, _spot: f64, _timestamp: DateTime<Utc>) -> Option<f64> {
        None
    }

    /// Human-readable name for logging
    fn name(&self) -> &'static str;
}

// =============================================================================
// Generic HedgeState with Pluggable Delta Provider
// =============================================================================

/// Generic stateful delta hedge manager with pluggable delta computation
///
/// Supports multiple delta computation strategies via the `DeltaProvider` trait.
///
/// # Key Features
/// - Pluggable delta computation via DeltaProvider trait
/// - Tracks net position delta (options + stock)
/// - Optional realized volatility tracking
/// - Same interface works for real-time and historical backtesting
///
/// # Type Parameters
/// * `P` - Delta provider implementation (GammaApproximation, EntryVolatility, etc.)
pub struct GenericHedgeState<P: DeltaProvider> {
    // Configuration (immutable after creation)
    config: HedgeConfig,
    policy: RehedgePolicy,
    delta_provider: P,

    // Stock hedge position
    stock_shares: i32,

    // Last known values
    last_delta: f64,
    last_gamma: Option<f64>,

    // Transaction history
    position: HedgePosition,

    // RV tracking (optional)
    spot_history: Vec<(DateTime<Utc>, f64)>,
    track_rv: bool,

    // Attribution tracking (optional)
    attribution_enabled: bool,

    // Entry HV for RV metrics (set when using EntryHV mode)
    entry_hv: Option<f64>,
}

impl<P: DeltaProvider> GenericHedgeState<P> {
    /// Create new hedge state with delta provider
    ///
    /// # Arguments
    /// * `config` - Hedge configuration
    /// * `delta_provider` - Strategy for computing position delta
    /// * `attribution_enabled` - Whether to enable P&L attribution
    pub fn new(config: HedgeConfig, delta_provider: P, attribution_enabled: bool) -> Self {
        let track_rv = config.track_realized_vol;
        let policy = RehedgePolicy::from_strategy(config.strategy.clone());
        Self {
            config,
            policy,
            delta_provider,
            stock_shares: 0,
            last_delta: 0.0,
            last_gamma: None,
            position: HedgePosition::new(),
            // No seed: the first check runs at entry_time and update() records
            // the entry spot. A (Utc::now(), initial_spot) seed stamped every
            // run with the wall clock and added a zero return (RS-3.4).
            spot_history: Vec::new(),
            track_rv,
            attribution_enabled,
            entry_hv: None,
        }
    }

    /// Net position delta (options + stock) - ALWAYS per-share
    pub fn net_delta(&self) -> f64 {
        // stock_shares is actual shares, convert to per-share delta
        let stock_delta = self.stock_shares as f64 / self.config.contract_multiplier as f64;
        self.last_delta + stock_delta
    }

    /// Current stock position
    pub fn stock_shares(&self) -> i32 {
        self.stock_shares
    }

    /// Number of rehedges executed
    pub fn rehedge_count(&self) -> usize {
        self.position.rehedge_count()
    }

    /// Check if max rehedges reached
    pub fn at_max_rehedges(&self) -> bool {
        if let Some(max) = self.config.max_rehedges {
            self.rehedge_count() >= max
        } else {
            false
        }
    }

    /// Check if attribution is enabled
    pub fn attribution_enabled(&self) -> bool {
        self.attribution_enabled
    }

    /// Get hedge actions for attribution timeline
    ///
    /// Returns reference to all hedge actions executed so far
    pub fn hedge_actions(&self) -> &[HedgeAction] {
        &self.position.hedges
    }

    /// Set entry HV for RV metrics computation
    ///
    /// Call this when using EntryHV delta mode to ensure entry_hv is
    /// included in the realized volatility metrics at finalize.
    pub fn set_entry_hv(&mut self, hv: f64) {
        self.entry_hv = Some(hv);
    }

    /// Process a new spot price observation
    ///
    /// Returns Some(HedgeAction) if a rebalance was executed.
    ///
    /// # State Transitions
    /// 1. Get fresh delta from provider (per-share)
    /// 2. Compute net delta (options + stock)
    /// 3. Check if rehedge needed
    /// 4. If yes, compute shares to trade and execute
    pub async fn update(
        &mut self,
        timestamp: DateTime<Utc>,
        spot: f64,
    ) -> Result<Option<HedgeAction>, HedgeError> {
        if !spot.is_finite() {
            return Err(HedgeError::Unavailable(format!(
                "non-finite spot price at {timestamp}: {spot}"
            )));
        }
        // Track spot for RV computation
        if self.track_rv {
            self.spot_history.push((timestamp, spot));
        }

        // 1. Get fresh delta from provider (per-share)
        let option_delta = self.delta_provider.compute_delta(spot, timestamp).await?;
        if !option_delta.is_finite() {
            return Err(HedgeError::Unavailable(format!(
                "non-finite option delta at {timestamp}: {option_delta}"
            )));
        }
        self.last_delta = option_delta;
        self.last_gamma = self.delta_provider.compute_gamma(spot, timestamp);
        if let Some(g) = self.last_gamma {
            if !g.is_finite() {
                return Err(HedgeError::Unavailable(format!(
                    "non-finite option gamma at {timestamp}: {g}"
                )));
            }
        }

        // 2. Compute net delta (options + stock hedge)
        let net_delta = self.net_delta();

        // 3. Check if rehedge needed (no silent 0.0 fallback for missing gamma)
        if !self
            .policy
            .should_rehedge(net_delta, spot, self.last_gamma)
            .map_err(|e| HedgeError::Unavailable(e.to_string()))?
        {
            return Ok(None);
        }

        // 4. Calculate shares to trade (multiplier applied INSIDE shares_to_hedge)
        let shares = self
            .config
            .try_shares_to_hedge(net_delta)
            .map_err(HedgeError::Unavailable)?;
        if shares == 0 {
            return Ok(None);
        }

        // 5. Execute hedge
        let delta_before = net_delta;
        self.stock_shares += shares;
        let delta_after = self.net_delta();

        let action = HedgeAction {
            timestamp,
            shares,
            spot_price: spot,
            delta_before,
            delta_after,
            cost: self.config.transaction_cost_per_share * Decimal::from(shares.abs()),
        };

        self.position.add_hedge(action.clone());

        Ok(Some(action))
    }

    /// Finalize and compute P&L
    pub fn finalize(
        mut self,
        exit_spot: f64,
        entry_iv: Option<f64>,
        exit_iv: Option<f64>,
    ) -> Result<HedgePosition, String> {
        self.position.unrealized_pnl = self.position.try_calculate_pnl(exit_spot)?;

        // Compute unwind cost for closing the hedge at exit (Issue A fix)
        // The unwind trade requires selling/buying back all remaining shares
        let unwind_shares = self.position.cumulative_shares.abs();
        let unwind_cost = self.config.transaction_cost_per_share * Decimal::from(unwind_shares);
        self.position.unwind_cost = unwind_cost;
        self.position.total_cost += unwind_cost;

        // Compute average hedge price for capital metrics
        self.position.compute_avg_hedge_price();

        // Compute RV metrics if tracking was enabled
        if self.track_rv && !self.spot_history.is_empty() {
            self.position.realized_vol_metrics =
                Some(RealizedVolatilityMetrics::from_spot_history(
                    &self.spot_history,
                    self.entry_hv, // Use stored entry_hv from set_entry_hv()
                    entry_iv,
                    exit_iv,
                ));
            self.position.spot_history = self.spot_history;
        }

        Ok(self.position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::datetime::eastern_to_utc;
    use crate::hedging::{HedgeCapitalBasis, HedgeStrategy};
    use chrono::{NaiveDate, NaiveTime};

    /// A position whose delta never moves
    struct FlatDelta;

    #[async_trait]
    impl DeltaProvider for FlatDelta {
        async fn compute_delta(&mut self, _: f64, _: DateTime<Utc>) -> Result<f64, HedgeError> {
            Ok(0.0)
        }

        fn name(&self) -> &'static str {
            "flat"
        }
    }

    #[tokio::test]
    async fn spot_history_has_no_wall_clock_entry() {
        let config = HedgeConfig {
            strategy: HedgeStrategy::DeltaThreshold { threshold: 0.10 },
            track_realized_vol: true,
            ..HedgeConfig::default()
        };
        let mut state = GenericHedgeState::new(config, FlatDelta, false);
        let entry = NaiveDate::from_ymd_opt(2025, 7, 15)
            .unwrap()
            .and_hms_opt(14, 0, 0)
            .unwrap()
            .and_utc();
        state.update(entry, 210.0).await.unwrap();

        let position = state.finalize(211.0, None, None).unwrap();
        assert_eq!(position.spot_history, vec![(entry, 210.0)]);
    }

    #[tokio::test]
    async fn non_finite_hedge_inputs_return_error_or_none() {
        let mut pos = HedgePosition {
            peak_long_shares: 100,
            peak_long_spot: f64::NAN,
            avg_hedge_price: f64::NAN,
            ..HedgePosition::default()
        };
        assert_eq!(
            pos.capital_required(HedgeCapitalBasis::PeakMargin, 0.5),
            None
        );
        assert_eq!(
            pos.capital_required(HedgeCapitalBasis::AveragePrice, 0.5),
            None
        );
        pos.peak_long_spot = 100.0;
        assert_eq!(
            pos.capital_required(HedgeCapitalBasis::PeakMargin, f64::NAN),
            None
        );

        let err = pos.try_calculate_pnl(f64::NAN).unwrap_err();
        assert!(err.contains("non-finite"), "{err}");

        let cfg = HedgeConfig::default();
        assert!(cfg.try_shares_to_hedge(f64::NAN).is_err());

        let mut state = GenericHedgeState::new(cfg, FlatDelta, false);
        let t = eastern_to_utc(
            NaiveDate::from_ymd_opt(2025, 7, 15).unwrap(),
            NaiveTime::from_hms_opt(14, 0, 0).unwrap(),
        );
        assert!(state.update(t, f64::NAN).await.is_err());
    }

    #[tokio::test]
    async fn gamma_trigger_errors_when_provider_returns_no_gamma() {
        let entry = eastern_to_utc(
            NaiveDate::from_ymd_opt(2025, 7, 15).unwrap(),
            NaiveTime::from_hms_opt(10, 0, 0).unwrap(),
        );
        for strategy in [
            HedgeStrategy::GammaDrift { threshold: 0.10 },
            HedgeStrategy::GammaDollar { threshold: 10.0 },
        ] {
            let config = HedgeConfig {
                strategy: strategy.clone(),
                ..HedgeConfig::default()
            };
            let mut state = GenericHedgeState::new(config, FlatDelta, false);
            let err = state
                .update(entry, 100.0)
                .await
                .expect_err("gamma trigger must error when provider returns None gamma");
            assert!(
                err.to_string().to_lowercase().contains("gamma"),
                "{strategy:?}: {err}"
            );
        }
    }

    #[test]
    fn empty_composite_trade_symbol_is_none() {
        struct EmptyTrade;
        impl crate::trade::CompositeTrade for EmptyTrade {
            fn legs(&self) -> Vec<(&crate::entities::OptionLeg, crate::trade::LegPosition)> {
                Vec::new()
            }
        }
        assert_eq!(crate::trade::CompositeTrade::symbol(&EmptyTrade), None);
    }
}
