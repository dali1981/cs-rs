//! Common utilities shared across delta providers
//!
//! This module extracts duplicated leg-by-leg computation logic
//! to avoid repetition across multiple delta provider implementations.

use chrono::{DateTime, NaiveDate, Utc};
use cs_analytics::bs_delta;
use cs_domain::trade::CompositeTrade;
use cs_domain::CallPut;
use rust_decimal::Decimal;
use std::collections::HashMap;

/// A leg's identity for per-leg volatility: strike, expiration, is call
pub type LegKey = (Decimal, NaiveDate, bool);

pub fn leg_key(leg: &cs_domain::entities::OptionLeg) -> LegKey {
    (
        leg.strike.value(),
        leg.expiration,
        leg.option_type == CallPut::Call,
    )
}

/// The legs still alive at `timestamp` (before 16:00 ET on expiry day);
/// an expired leg contributes no delta and needs no volatility
pub fn live_legs<T: CompositeTrade>(
    trade: &T,
    timestamp: DateTime<Utc>,
) -> Vec<&cs_domain::entities::OptionLeg> {
    trade
        .legs()
        .iter()
        .map(|(leg, _)| *leg)
        .filter(|leg| {
            cs_domain::TradingTimestamp::years_to_market_close_expiry(timestamp, leg.expiration)
                > 0.0
        })
        .collect()
}

/// Position delta from per-leg volatilities that cover every live leg
pub fn compute_position_delta_from_leg_vols<T: CompositeTrade>(
    trade: &T,
    spot: f64,
    timestamp: DateTime<Utc>,
    leg_vols: &HashMap<LegKey, f64>,
    risk_free_rate: f64,
) -> Result<f64, String> {
    compute_position_delta_with_vol_lookup(
        trade,
        spot,
        timestamp,
        |leg, _spot| leg_vols[&leg_key(leg)],
        risk_free_rate,
    )
}

/// Compute position delta from all legs using a uniform volatility
///
/// This helper is used by delta providers that compute delta using a single
/// volatility value for all legs (e.g., entry HV, current HV, entry IV).
///
/// # Arguments
/// * `trade` - Composite trade with all option legs
/// * `spot` - Current spot price
/// * `timestamp` - Current time (used to compute time-to-expiration)
/// * `volatility` - Volatility to use for all legs (in decimal form, e.g., 0.30 = 30%)
/// * `risk_free_rate` - Risk-free rate for Black-Scholes
///
/// # Returns
/// Per-share position delta (no multiplier applied)
pub fn compute_position_delta_uniform_vol<T: CompositeTrade>(
    trade: &T,
    spot: f64,
    timestamp: DateTime<Utc>,
    volatility: f64,
    risk_free_rate: f64,
) -> Result<f64, String> {
    trade
        .legs()
        .iter()
        .map(|(leg, position)| {
            let tte = cs_domain::TradingTimestamp::years_to_market_close_expiry(
                timestamp,
                leg.expiration,
            );
            if tte <= 0.0 {
                return Ok(0.0); // expired: past 16:00 ET on expiry day
            }

            let is_call = leg.option_type == CallPut::Call;
            let strike = leg
                .strike
                .to_f64()
                .ok_or_else(|| format!("unrepresentable strike: {}", leg.strike.value()))?;

            // Per-share delta from Black-Scholes
            let leg_delta = bs_delta(spot, strike, tte, volatility, is_call, risk_free_rate);

            // Apply position sign (long = +1, short = -1)
            // NO multiplier here - we return per-share delta
            Ok(leg_delta * position.sign())
        })
        .sum()
}

/// Compute position delta from all legs using per-leg volatility lookup
///
/// This helper is used by delta providers that compute delta using volatility
/// that varies by leg (e.g., current market IV surface, historical average IV).
///
/// # Arguments
/// * `trade` - Composite trade with all option legs
/// * `spot` - Current spot price
/// * `timestamp` - Current time (used to compute time-to-expiration)
/// * `mut vol_lookup` - Callback to get volatility for each leg
///   - Takes `(&OptionLeg, f64)` and returns volatility in decimal form
///   - The f64 parameter is spot price (for convenience in IV surface lookups)
/// * `risk_free_rate` - Risk-free rate for Black-Scholes
///
/// # Returns
/// Per-share position delta (no multiplier applied)
pub fn compute_position_delta_with_vol_lookup<T: CompositeTrade>(
    trade: &T,
    spot: f64,
    timestamp: DateTime<Utc>,
    mut vol_lookup: impl FnMut(&cs_domain::entities::OptionLeg, f64) -> f64,
    risk_free_rate: f64,
) -> Result<f64, String> {
    trade
        .legs()
        .iter()
        .map(|(leg, position)| {
            let tte = cs_domain::TradingTimestamp::years_to_market_close_expiry(
                timestamp,
                leg.expiration,
            );
            if tte <= 0.0 {
                return Ok(0.0); // expired: past 16:00 ET on expiry day
            }

            let is_call = leg.option_type == CallPut::Call;
            let strike = leg
                .strike
                .to_f64()
                .ok_or_else(|| format!("unrepresentable strike: {}", leg.strike.value()))?;

            // Get volatility specific to this leg
            let leg_iv = vol_lookup(leg, spot);

            // Per-share delta from Black-Scholes
            let leg_delta = bs_delta(spot, strike, tte, leg_iv, is_call, risk_free_rate);

            // Apply position sign (long = +1, short = -1)
            // NO multiplier here - we return per-share delta
            Ok(leg_delta * position.sign())
        })
        .sum()
}
