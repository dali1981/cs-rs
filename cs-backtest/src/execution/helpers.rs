//! Helper functions for trade execution
//!
//! Extracts common patterns across different trade implementations to reduce boilerplate.

use super::types::{ExecutionError, SimulationOutput};
use crate::composite_pricer::CompositePricing;
use cs_domain::{FailureReason, CONTRACT_MULTIPLIER};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use std::future::Future;

/// Run a batch of async operations, either in parallel or sequentially.
///
/// This abstracts the common pattern of:
/// ```ignore
/// if parallel {
///     futures::future::join_all(items.iter().map(f)).await
/// } else {
///     for item in items { f(item).await }
/// }
/// ```
///
/// # Arguments
/// * `items` - Slice of items to process
/// * `parallel` - If true, run all futures concurrently; if false, run sequentially
/// * `f` - Closure that produces a future for each item
///
/// # Returns
/// Vector of results in the same order as input items
pub async fn run_batch<'a, T: 'a, F, Fut, R>(items: &'a [T], parallel: bool, f: F) -> Vec<R>
where
    F: Fn(&'a T) -> Fut,
    Fut: Future<Output = R> + Send,
    R: Send,
{
    if parallel {
        let futures: Vec<_> = items.iter().map(&f).collect();
        futures::future::join_all(futures).await
    } else {
        let mut results = Vec::with_capacity(items.len());
        for item in items {
            results.push(f(item).await);
        }
        results
    }
}

/// Map ExecutionError to a domain FailureReason
///
/// This mapping is consistent across all trade types and is used in to_failed_result()
/// implementations to convert execution errors into user-friendly failure reasons.
pub fn error_to_failure_reason(error: &ExecutionError) -> FailureReason {
    match error {
        ExecutionError::NoSpotPrice => FailureReason::NoSpotPrice,
        ExecutionError::Repository(_) => FailureReason::NoOptionsData,
        ExecutionError::Pricing(_) => FailureReason::PricingError(error.to_string()),
        ExecutionError::InvalidSpread(_) => FailureReason::DegenerateSpread,
        ExecutionError::HedgeFailed(reason) => FailureReason::HedgeFailed(reason.clone()),
    }
}

fn finite_decimal(symbol: &str, name: &str, val: f64) -> Result<Decimal, String> {
    if !val.is_finite() {
        return Err(format!(
            "{symbol}: non-finite P&L attribution component {name} ({val})"
        ));
    }
    Decimal::try_from(val)
        .map_err(|e| format!("{symbol}: P&L attribution {name} ({val}) out of Decimal range: {e}"))
}

/// Calculate P&L attribution using CompositePricing leg data
pub(crate) fn calculate_pnl_attribution(
    symbol: &str,
    entry_pricing: &CompositePricing,
    exit_pricing: &CompositePricing,
    output: &SimulationOutput,
    total_pnl: Decimal,
) -> Result<(Decimal, Decimal, Decimal, Decimal, Decimal), String> {
    if !output.entry_spot.is_finite() || !output.exit_spot.is_finite() {
        return Err(format!(
            "{symbol}: non-finite spot for P&L attribution (entry={}, exit={})",
            output.entry_spot, output.exit_spot
        ));
    }
    let spot_change = output.exit_spot - output.entry_spot;
    let days_held = (output.exit_time - output.entry_time).num_hours() as f64 / 24.0;

    // Calculate P&L for each leg using position sign from CompositePricing
    let mut delta_sum = 0.0;
    let mut gamma_sum = 0.0;
    let mut theta_sum = 0.0;
    let mut vega_sum = 0.0;

    for ((entry_leg, position), (exit_leg, _)) in
        entry_pricing.legs.iter().zip(exit_pricing.legs.iter())
    {
        let sign = position.sign();
        let leg_pnl = cs_analytics::calculate_option_leg_pnl(
            entry_leg.greeks.as_ref(),
            entry_leg.iv,
            exit_leg.iv,
            spot_change,
            days_held,
            sign,
        );
        delta_sum += leg_pnl.delta;
        gamma_sum += leg_pnl.gamma;
        theta_sum += leg_pnl.theta;
        vega_sum += leg_pnl.vega;
    }

    // Scale to position level
    let multiplier = CONTRACT_MULTIPLIER as f64;
    let delta_pnl = delta_sum * multiplier;
    let gamma_pnl = gamma_sum * multiplier;
    let theta_pnl = theta_sum * multiplier;
    let vega_pnl = vega_sum * multiplier;

    let explained = delta_pnl + gamma_pnl + theta_pnl + vega_pnl;
    let total_f64 = total_pnl
        .to_f64()
        .ok_or_else(|| format!("{symbol}: total_pnl cannot be represented as f64"))?;
    let unexplained = total_f64 - explained;

    Ok((
        finite_decimal(symbol, "delta_pnl", delta_pnl)?,
        finite_decimal(symbol, "gamma_pnl", gamma_pnl)?,
        finite_decimal(symbol, "theta_pnl", theta_pnl)?,
        finite_decimal(symbol, "vega_pnl", vega_pnl)?,
        finite_decimal(symbol, "unexplained_pnl", unexplained)?,
    ))
}

/// Convert `calculate_pnl_attribution` result to the 5 optional fields on trade results,
/// logging a warning when non-finite inputs prevent attribution.
pub(crate) fn optional_pnl_attribution(
    symbol: &str,
    entry_pricing: &CompositePricing,
    exit_pricing: &CompositePricing,
    output: &SimulationOutput,
    total_pnl: Decimal,
) -> (
    Option<Decimal>,
    Option<Decimal>,
    Option<Decimal>,
    Option<Decimal>,
    Option<Decimal>,
) {
    match calculate_pnl_attribution(symbol, entry_pricing, exit_pricing, output, total_pnl) {
        Ok((d, g, t, v, u)) => (Some(d), Some(g), Some(t), Some(v), Some(u)),
        Err(err) => {
            tracing::warn!("{err}");
            (None, None, None, None, None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A long and a short leg, 2.0 up in spot over one day: the short leg's delta and theta
    /// count against the position, and what the Greeks leave over is the unexplained part
    #[test]
    fn leg_attribution_signs_follow_the_position() {
        use crate::spread_pricer::LegPricing;
        use cs_analytics::Greeks;
        use cs_domain::{LegPosition, PriceSource};

        let leg = |delta: f64, theta: f64| LegPricing {
            price: Decimal::ONE,
            iv: Some(0.30),
            greeks: Some(Greeks {
                delta,
                gamma: 0.0,
                theta,
                vega: 0.0,
                rho: 0.0,
            }),
            expiration: chrono::NaiveDate::from_ymd_opt(2025, 2, 21).unwrap(),
            source: PriceSource::Print,
        };
        let pricing = CompositePricing::from_legs(vec![
            (leg(0.5, -0.10), LegPosition::Long),
            (leg(0.3, -0.04), LegPosition::Short),
        ]);
        let entry = chrono::Utc::now();
        let output = SimulationOutput::new(
            entry,
            entry + chrono::Duration::hours(24),
            100.0,
            102.0,
            None,
            entry,
        );
        let (delta, gamma, theta, vega, unexplained) =
            calculate_pnl_attribution("TEST", &pricing, &pricing, &output, Decimal::from(36))
                .unwrap();
        // (0.5 - 0.3) * 2.0 * 100 and (-0.10 + 0.04) * 1 day * 100
        assert_eq!(delta, Decimal::from(40));
        assert_eq!(gamma, Decimal::ZERO);
        assert_eq!(theta, Decimal::from(-6));
        assert_eq!(vega, Decimal::ZERO);
        assert_eq!(unexplained, Decimal::from(2));
    }

    #[test]
    fn nan_greek_returns_error_naming_trade_not_unexplained_zero() {
        use crate::spread_pricer::LegPricing;
        use cs_analytics::Greeks;
        use cs_domain::{LegPosition, PriceSource};

        let leg = |delta: f64| LegPricing {
            price: Decimal::ONE,
            iv: Some(0.30),
            greeks: Some(Greeks {
                delta,
                gamma: 0.0,
                theta: 0.0,
                vega: 0.0,
                rho: 0.0,
            }),
            expiration: chrono::NaiveDate::from_ymd_opt(2025, 2, 21).unwrap(),
            source: PriceSource::Print,
        };
        let pricing = CompositePricing::from_legs(vec![(leg(f64::NAN), LegPosition::Long)]);
        let entry = chrono::Utc::now();
        let output = SimulationOutput::new(
            entry,
            entry + chrono::Duration::hours(24),
            100.0,
            102.0,
            None,
            entry,
        );
        let err = calculate_pnl_attribution("NVDA", &pricing, &pricing, &output, Decimal::from(10))
            .unwrap_err();
        assert!(err.contains("NVDA"), "{err}");
        assert!(err.contains("delta"), "{err}");

        let (d, _, _, _, u) =
            optional_pnl_attribution("NVDA", &pricing, &pricing, &output, Decimal::from(10));
        assert_eq!(d, None);
        assert_eq!(u, None);
    }

    #[test]
    fn hedge_failure_is_its_own_failure_reason() {
        let reason = error_to_failure_reason(&ExecutionError::HedgeFailed("no spot".into()));
        assert_eq!(reason, FailureReason::HedgeFailed("no spot".into()));
    }
}
