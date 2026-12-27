pub mod policy;

pub use policy::{HedgePolicyError, RehedgePolicy};

use crate::datetime::EASTERN;
use crate::CONTRACT_MULTIPLIER;
use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveTime, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Default short-hedge margin rate (50% Reg-T).
pub const DEFAULT_HEDGE_MARGIN_RATE: f64 = 0.5;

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

/// Hedging strategy configuration
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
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

    /// Determine if rehedge is needed based on strategy
    pub fn should_rehedge(&self, position_delta: f64, spot: f64, gamma: f64) -> bool {
        RehedgePolicy::from_strategy(self.strategy.clone())
            .should_rehedge(position_delta, spot, Some(gamma))
            .unwrap_or(false)
    }

    /// Calculate shares needed to delta-neutralize
    pub fn shares_to_hedge(&self, position_delta: f64) -> i32 {
        self.try_shares_to_hedge(position_delta).unwrap_or(0)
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
/// The contract multiplier (typically 100) is applied separately in HedgeState.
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
    async fn compute_delta(&mut self, spot: f64, timestamp: DateTime<Utc>) -> Result<f64, String>;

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

/// Stateful delta hedge manager
///
/// Tracks both option greeks and stock position to compute net exposure.
/// Call `update()` with each new spot observation; it returns a HedgeAction
/// if rebalancing is needed.
///
/// # Key Features
/// - Incremental delta updates using gamma approximation
/// - Tracks net position delta (options + stock)
/// - Only hedges incremental changes, not full position
/// - Same interface works for real-time and historical backtesting
#[derive(Debug, Clone)]
pub struct HedgeState {
    // Configuration (immutable after creation)
    config: HedgeConfig,

    // Option position greeks (per-share, updated incrementally)
    option_delta: f64,
    option_gamma: f64,

    // Stock hedge position
    stock_shares: i32,

    // Reference point for incremental delta updates
    last_spot: f64,

    // Transaction history
    position: HedgePosition,
}

impl HedgeState {
    /// Create new hedge state from initial option position
    pub fn new(
        config: HedgeConfig,
        initial_delta: f64, // Option delta at entry (per-share)
        initial_gamma: f64, // Option gamma at entry (per-share)
        initial_spot: f64,  // Spot price at entry
    ) -> Self {
        Self {
            config,
            option_delta: initial_delta,
            option_gamma: initial_gamma,
            stock_shares: 0,
            last_spot: initial_spot,
            position: HedgePosition::new(),
        }
    }

    /// Net position delta (options + stock)
    pub fn net_delta(&self) -> f64 {
        let stock_delta = self.stock_shares as f64 / self.config.contract_multiplier as f64;
        self.option_delta + stock_delta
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

    /// Process a new spot price observation
    ///
    /// Returns Some(HedgeAction) if a rebalance was executed, None otherwise.
    ///
    /// # State Transitions
    /// 1. Update option_delta using gamma approximation
    /// 2. Check if net_delta exceeds threshold
    /// 3. If yes, compute shares to trade and execute
    /// 4. Update stock_shares and record transaction
    pub fn update(&mut self, timestamp: DateTime<Utc>, new_spot: f64) -> Option<HedgeAction> {
        // 1. Update option delta using gamma approximation
        let spot_change = new_spot - self.last_spot;
        self.option_delta += self.option_gamma * spot_change;
        self.last_spot = new_spot;

        // 2. Check if rehedge needed based on NET delta
        let net_delta = self.net_delta();
        if !self
            .config
            .should_rehedge(net_delta, new_spot, self.option_gamma)
        {
            return None;
        }

        // 3. Calculate INCREMENTAL shares needed (to neutralize net_delta)
        let shares = self.config.shares_to_hedge(net_delta);
        if shares == 0 {
            return None;
        }

        // 4. Execute hedge and update state
        let delta_before = net_delta;
        self.stock_shares += shares;
        let delta_after = self.net_delta();

        let action = HedgeAction {
            timestamp,
            shares,
            spot_price: new_spot,
            delta_before,
            delta_after,
            cost: self.config.transaction_cost_per_share * Decimal::from(shares.abs()),
        };

        self.position.add_hedge(action.clone());

        Some(action)
    }

    /// Finalize position and compute P&L at exit
    pub fn finalize(mut self, exit_spot: f64) -> Result<HedgePosition, String> {
        // Calculate unrealized P&L
        self.position.unrealized_pnl = self.position.try_calculate_pnl(exit_spot)?;

        // Compute unwind cost for closing the hedge at exit (Issue A fix)
        let unwind_shares = self.position.cumulative_shares.abs();
        let unwind_cost = self.config.transaction_cost_per_share * Decimal::from(unwind_shares);
        self.position.unwind_cost = unwind_cost;
        self.position.total_cost += unwind_cost;

        Ok(self.position)
    }
}

// =============================================================================
// Generic HedgeState with Pluggable Delta Provider
// =============================================================================

/// Generic stateful delta hedge manager with pluggable delta computation
///
/// This is the new version that supports multiple delta computation strategies
/// via the DeltaProvider trait. It replaces the old HedgeState which used
/// gamma approximation exclusively.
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
    ) -> Result<Option<HedgeAction>, String> {
        if !spot.is_finite() {
            return Err(format!("non-finite spot price at {timestamp}: {spot}"));
        }
        // Track spot for RV computation
        if self.track_rv {
            self.spot_history.push((timestamp, spot));
        }

        // 1. Get fresh delta from provider (per-share)
        let option_delta = self.delta_provider.compute_delta(spot, timestamp).await?;
        if !option_delta.is_finite() {
            return Err(format!(
                "non-finite option delta at {timestamp}: {option_delta}"
            ));
        }
        self.last_delta = option_delta;
        self.last_gamma = self.delta_provider.compute_gamma(spot, timestamp);
        if let Some(g) = self.last_gamma {
            if !g.is_finite() {
                return Err(format!("non-finite option gamma at {timestamp}: {g}"));
            }
        }

        // 2. Compute net delta (options + stock hedge)
        let net_delta = self.net_delta();

        // 3. Check if rehedge needed (no silent 0.0 fallback for missing gamma)
        if !self
            .policy
            .should_rehedge(net_delta, spot, self.last_gamma)
            .map_err(|e| e.to_string())?
        {
            return Ok(None);
        }

        // 4. Calculate shares to trade (multiplier applied INSIDE shares_to_hedge)
        let shares = self.config.try_shares_to_hedge(net_delta)?;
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
    EntryIV {
        /// IV interpolation model (not stored in enum for simplicity - will be passed separately)
        /// We mark this field as skipped and use PricingModel from analytics
        #[serde(skip)]
        _marker: (),
    },

    /// Recompute from current market IV surface
    ///
    /// Most accurate method - builds fresh IV surface at each rehedge.
    /// Expensive as it requires market data lookups.
    CurrentMarketIV {
        #[serde(skip)]
        _marker: (),
    },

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
        #[serde(skip)]
        _marker: (),
    },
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

// =============================================================================
// Attribution Configuration
// =============================================================================

/// Snapshot timing configuration for P&L attribution.
///
/// # Market-Data Bar-Close Clock Convention
///
/// Polygon/IB 1-minute equity and option bars are stamped with the bar's
/// **start** minute (`[t, t + 1m)`) and close at `t + 1m`. Because regular
/// trading hours begin at `09:30:00 ET`, the first regular-session 1-minute bar
/// covers `[09:30:00, 09:31:00)` and does not close until `09:31:00 ET`.
/// Querying `09:30:00 ET` therefore precedes every closed regular-session bar
/// and fails (`NotFound`) on every trading day. At `16:00:00 ET` on expiration
/// day, time-to-expiry (`years_to_market_close_expiry`) reaches `0.0`.
///
/// Accordingly, [`SnapshotTimes::OpenClose`] defaults to `09:35:00 ET` /
/// `15:55:00 ET` and [`SnapshotTimes::CloseOnly`] defaults to `15:55:00 ET`.
/// Snapshots are queried at the exact configured timestamps with no silent
/// minute substitution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
#[derive(Default)]
pub enum SnapshotTimes {
    /// Default regular-session open (`09:35:00 ET`) and close (`15:55:00 ET`)
    /// aligned to closed 1-minute bar availability and pre-expiry Greeks.
    #[default]
    OpenClose,
    /// End-of-day only (`15:55:00 ET`, cheaper, less accurate)
    CloseOnly,
    /// Explicit custom `(hour, minute)` clock times in Eastern Time
    Custom {
        open_hour: u32,
        open_minute: u32,
        close_hour: u32,
        close_minute: u32,
    },
}

impl SnapshotTimes {
    /// Default open snapshot hour in Eastern Time (`09:35 ET`).
    pub const DEFAULT_OPEN_HOUR: u32 = 9;
    /// Default open snapshot minute in Eastern Time (`09:35 ET`).
    pub const DEFAULT_OPEN_MINUTE: u32 = 35;
    /// Default close snapshot hour in Eastern Time (`15:55 ET`).
    pub const DEFAULT_CLOSE_HOUR: u32 = 15;
    /// Default close snapshot minute in Eastern Time (`15:55 ET`).
    pub const DEFAULT_CLOSE_MINUTE: u32 = 55;

    /// Resolve the exact `(open_time, close_time)` in Eastern Time.
    ///
    /// Returns `Err` if a [`SnapshotTimes::Custom`] variant specifies an
    /// invalid wall-clock hour or minute.
    pub fn eastern_times(&self) -> Result<(NaiveTime, NaiveTime), String> {
        let (open_h, open_m, close_h, close_m) = match self {
            Self::OpenClose => (
                Self::DEFAULT_OPEN_HOUR,
                Self::DEFAULT_OPEN_MINUTE,
                Self::DEFAULT_CLOSE_HOUR,
                Self::DEFAULT_CLOSE_MINUTE,
            ),
            Self::CloseOnly => (
                Self::DEFAULT_CLOSE_HOUR,
                Self::DEFAULT_CLOSE_MINUTE,
                Self::DEFAULT_CLOSE_HOUR,
                Self::DEFAULT_CLOSE_MINUTE,
            ),
            Self::Custom {
                open_hour,
                open_minute,
                close_hour,
                close_minute,
            } => (*open_hour, *open_minute, *close_hour, *close_minute),
        };

        let open = NaiveTime::from_hms_opt(open_h, open_m, 0).ok_or_else(|| {
            format!("invalid attribution open snapshot time {open_h:02}:{open_m:02} ET")
        })?;
        let close = NaiveTime::from_hms_opt(close_h, close_m, 0).ok_or_else(|| {
            format!("invalid attribution close snapshot time {close_h:02}:{close_m:02} ET")
        })?;

        Ok((open, close))
    }
}

/// Volatility source for Greeks recomputation in attribution
///
/// Similar to DeltaComputation but specifically for P&L attribution analysis.
/// Determines how Greeks are recomputed when collecting daily snapshots.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case", tag = "mode")]
#[derive(Default)]
pub enum VolatilitySource {
    /// Use IV at trade entry (fixed throughout holding period)
    EntryIV,

    /// Use Historical Volatility at trade entry
    EntryHV {
        /// Lookback window in days
        window: u32,
    },

    /// Recompute from current market IV surface (most accurate)
    #[default]
    CurrentMarketIV,

    /// Recompute HV at each snapshot
    CurrentHV {
        /// Lookback window in days
        window: u32,
    },

    /// Use historical average IV over lookback period
    HistoricalAverageIV {
        /// Lookback period in days
        lookback_days: u32,
    },
}

/// Configuration for P&L attribution computation.
///
/// Controls how daily position snapshots are collected and Greeks are
/// recomputed for daily P&L attribution analysis. Snapshots are queried at the
/// exact Eastern Time timestamps resolved by [`SnapshotTimes::eastern_times`]
/// (default `09:35:00 ET` / `15:55:00 ET` for [`SnapshotTimes::OpenClose`],
/// aligned to Polygon/IB 1-minute bar-close availability).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttributionConfig {
    /// Whether to compute attribution (adds overhead)
    pub enabled: bool,

    /// Volatility source for Greeks recomputation
    #[serde(default)]
    pub vol_source: VolatilitySource,

    /// Snapshot times configuration
    #[serde(default)]
    pub snapshot_times: SnapshotTimes,
}

impl Default for AttributionConfig {
    fn default() -> Self {
        Self {
            enabled: false, // Opt-in
            vol_source: VolatilitySource::CurrentMarketIV,
            snapshot_times: SnapshotTimes::OpenClose,
        }
    }
}

impl AttributionConfig {
    /// Validate attribution settings before a run begins.
    ///
    /// Rejects invalid snapshot times, unimplemented volatility sources, and
    /// historical-volatility lookback windows shorter than 2 days.
    pub fn validate(&self) -> Result<(), String> {
        if !self.enabled {
            return Ok(());
        }
        self.snapshot_times.eastern_times()?;
        match &self.vol_source {
            VolatilitySource::EntryIV | VolatilitySource::CurrentMarketIV => Ok(()),
            VolatilitySource::EntryHV { window } | VolatilitySource::CurrentHV { window } => {
                if *window < 2 {
                    Err(format!(
                        "attribution hv_window must be at least 2 days (got {window})"
                    ))
                } else {
                    Ok(())
                }
            }
            VolatilitySource::HistoricalAverageIV { lookback_days } => Err(format!(
                "HistoricalAverageIV is not supported for attribution (lookback: {lookback_days}); \
                 use entry_iv, entry_hv, current_market_iv, or current_hv"
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trigger(strategy: HedgeStrategy, spot: f64, gamma: f64) -> bool {
        HedgeConfig {
            strategy,
            ..HedgeConfig::default()
        }
        .should_rehedge(0.0, spot, gamma)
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

    use crate::datetime::eastern_to_utc;
    use crate::timing::TradingCalendar;
    use chrono::NaiveDate;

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

    /// A position whose delta never moves
    struct FlatDelta;

    #[async_trait]
    impl DeltaProvider for FlatDelta {
        async fn compute_delta(&mut self, _: f64, _: DateTime<Utc>) -> Result<f64, String> {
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

    #[test]
    fn rv_needs_two_spots() {
        let at = eastern_to_utc(
            NaiveDate::from_ymd_opt(2025, 7, 1).unwrap(),
            NaiveTime::from_hms_opt(10, 0, 0).unwrap(),
        );
        assert_eq!(realized_vol_over_sessions(&[(at, 100.0)]), None);
    }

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

    #[test]
    fn snapshot_times_resolve_explicit_bar_aligned_clock() {
        let (open, close) = SnapshotTimes::OpenClose.eastern_times().unwrap();
        assert_eq!(open, NaiveTime::from_hms_opt(9, 35, 0).unwrap());
        assert_eq!(close, NaiveTime::from_hms_opt(15, 55, 0).unwrap());

        let (close_open, close_close) = SnapshotTimes::CloseOnly.eastern_times().unwrap();
        assert_eq!(close_open, NaiveTime::from_hms_opt(15, 55, 0).unwrap());
        assert_eq!(close_close, NaiveTime::from_hms_opt(15, 55, 0).unwrap());

        let custom = SnapshotTimes::Custom {
            open_hour: 9,
            open_minute: 45,
            close_hour: 15,
            close_minute: 30,
        };
        assert_eq!(
            custom.eastern_times().unwrap(),
            (
                NaiveTime::from_hms_opt(9, 45, 0).unwrap(),
                NaiveTime::from_hms_opt(15, 30, 0).unwrap(),
            )
        );

        let invalid = SnapshotTimes::Custom {
            open_hour: 25,
            open_minute: 0,
            close_hour: 15,
            close_minute: 55,
        };
        assert!(invalid.eastern_times().is_err());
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
            assert!(err.to_lowercase().contains("gamma"), "{strategy:?}: {err}");
        }
    }
}
