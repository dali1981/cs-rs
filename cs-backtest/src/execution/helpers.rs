//! Helper functions for trade execution
//!
//! Extracts common patterns across different trade implementations to reduce boilerplate.

use super::types::ExecutionError;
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

/// Calculate P&L attribution using CompositePricing leg data
pub(crate) fn calculate_pnl_attribution(
    entry_pricing: &CompositePricing,
    exit_pricing: &CompositePricing,
    entry_spot: f64,
    exit_spot: f64,
    entry_time: chrono::DateTime<chrono::Utc>,
    exit_time: chrono::DateTime<chrono::Utc>,
    total_pnl: Decimal,
) -> (
    Option<Decimal>,
    Option<Decimal>,
    Option<Decimal>,
    Option<Decimal>,
    Option<Decimal>,
) {
    let spot_change = exit_spot - entry_spot;
    let days_held = (exit_time - entry_time).num_hours() as f64 / 24.0;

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
    let unexplained = total_pnl.to_f64().unwrap_or(0.0) - explained;

    (
        Some(Decimal::try_from(delta_pnl).unwrap_or_default()),
        Some(Decimal::try_from(gamma_pnl).unwrap_or_default()),
        Some(Decimal::try_from(theta_pnl).unwrap_or_default()),
        Some(Decimal::try_from(vega_pnl).unwrap_or_default()),
        Some(Decimal::try_from(unexplained).unwrap_or_default()),
    )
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
        let (delta, gamma, theta, vega, unexplained) = calculate_pnl_attribution(
            &pricing,
            &pricing,
            100.0,
            102.0,
            entry,
            entry + chrono::Duration::hours(24),
            Decimal::from(36),
        );
        // (0.5 - 0.3) * 2.0 * 100 and (-0.10 + 0.04) * 1 day * 100
        assert_eq!(delta, Some(Decimal::from(40)));
        assert_eq!(gamma, Some(Decimal::ZERO));
        assert_eq!(theta, Some(Decimal::from(-6)));
        assert_eq!(vega, Some(Decimal::ZERO));
        assert_eq!(unexplained, Some(Decimal::from(2)));
    }

    #[test]
    fn hedge_failure_is_its_own_failure_reason() {
        let reason = error_to_failure_reason(&ExecutionError::HedgeFailed("no spot".into()));
        assert_eq!(reason, FailureReason::HedgeFailed("no spot".into()));
    }
}
