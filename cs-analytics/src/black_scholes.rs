use thiserror::Error;

use crate::greeks::Greeks;
use crate::YEAR_DAYS;

#[derive(Error, Debug)]
pub enum BSError {
    #[error("Invalid input: {0}")]
    InvalidInput(String),
    #[error("IV solver failed to converge")]
    ConvergenceFailure,
}

/// CDF of N(0, 1), the formula `statrs::distribution::Normal::cdf` uses.
#[inline]
fn standard_normal_cdf(x: f64) -> f64 {
    0.5 * statrs::function::erf::erfc(-x / std::f64::consts::SQRT_2)
}

/// Risk-free rate used wherever a run does not supply one
pub const DEFAULT_RISK_FREE_RATE: f64 = 0.05;

/// Configuration for Black-Scholes calculations
#[derive(Debug, Clone, Copy)]
pub struct BSConfig {
    pub risk_free_rate: f64,
    pub min_iv: f64,
    pub max_iv: f64,
    pub tolerance: f64,
    pub max_iterations: usize,
}

impl BSConfig {
    /// Bounds of the implied-volatility solver
    pub const DEFAULT_MIN_IV: f64 = 0.0001;
    pub const DEFAULT_MAX_IV: f64 = 5.0;
}

impl Default for BSConfig {
    fn default() -> Self {
        Self {
            risk_free_rate: DEFAULT_RISK_FREE_RATE,
            min_iv: Self::DEFAULT_MIN_IV,
            max_iv: Self::DEFAULT_MAX_IV,
            tolerance: 1e-6,
            max_iterations: 100,
        }
    }
}

#[inline]
fn valid_bs_inputs(
    spot: f64,
    strike: f64,
    time_to_expiry: f64,
    volatility: f64,
    risk_free_rate: f64,
) -> bool {
    spot.is_finite()
        && spot > 0.0
        && strike.is_finite()
        && strike > 0.0
        && time_to_expiry.is_finite()
        && time_to_expiry >= 0.0
        && volatility.is_finite()
        && volatility >= 0.0
        && risk_free_rate.is_finite()
}

/// Calculate option price using Black-Scholes formula.
///
/// Returns `None` when inputs are outside the valid domain (`spot <= 0`,
/// `strike <= 0`, `time_to_expiry < 0`, `volatility < 0`, or any non-finite
/// input/output).
#[inline]
pub fn bs_price(
    spot: f64,
    strike: f64,
    time_to_expiry: f64,
    volatility: f64,
    is_call: bool,
    risk_free_rate: f64,
) -> Option<f64> {
    if !valid_bs_inputs(spot, strike, time_to_expiry, volatility, risk_free_rate) {
        return None;
    }
    if time_to_expiry == 0.0 || volatility == 0.0 {
        let intrinsic = if is_call {
            (spot - strike).max(0.0)
        } else {
            (strike - spot).max(0.0)
        };
        return intrinsic.is_finite().then_some(intrinsic);
    }

    let sqrt_t = time_to_expiry.sqrt();
    let d1 = ((spot / strike).ln() + (risk_free_rate + 0.5 * volatility.powi(2)) * time_to_expiry)
        / (volatility * sqrt_t);
    let d2 = d1 - volatility * sqrt_t;

    let discount = (-risk_free_rate * time_to_expiry).exp();

    let price = if is_call {
        spot * standard_normal_cdf(d1) - strike * discount * standard_normal_cdf(d2)
    } else {
        strike * discount * standard_normal_cdf(-d2) - spot * standard_normal_cdf(-d1)
    };
    price.is_finite().then_some(price)
}

/// Calculate implied volatility using Brent's method
pub fn bs_implied_volatility(
    option_price: f64,
    spot: f64,
    strike: f64,
    time_to_expiry: f64,
    is_call: bool,
    config: &BSConfig,
) -> Option<f64> {
    if !(option_price.is_finite()
        && option_price > 0.0
        && spot.is_finite()
        && spot > 0.0
        && strike.is_finite()
        && strike > 0.0
        && time_to_expiry.is_finite()
        && time_to_expiry > 0.0
        && config.risk_free_rate.is_finite()
        && config.min_iv.is_finite()
        && config.min_iv > 0.0
        && config.max_iv.is_finite()
        && config.max_iv > config.min_iv
        && config.tolerance.is_finite()
        && config.tolerance > 0.0)
    {
        return None;
    }

    // Check arbitrage bounds
    let discount = (-config.risk_free_rate * time_to_expiry).exp();
    let (intrinsic, max_price) = if is_call {
        ((spot - strike * discount).max(0.0), spot)
    } else {
        ((strike * discount - spot).max(0.0), strike * discount)
    };

    if option_price < intrinsic || option_price > max_price {
        return None;
    }

    // Objective function for root finding
    let objective = |sigma: f64| -> f64 {
        bs_price(
            spot,
            strike,
            time_to_expiry,
            sigma,
            is_call,
            config.risk_free_rate,
        )
        .unwrap_or(f64::NAN)
            - option_price
    };

    // Brent's method. A bare f64 tolerance stops at roots' fixed 30
    // iterations; SimpleConvergency applies max_iterations (RS-5.5)
    let mut convergency = roots::SimpleConvergency {
        eps: config.tolerance,
        max_iter: config.max_iterations,
    };
    match roots::find_root_brent(config.min_iv, config.max_iv, objective, &mut convergency) {
        Ok(iv) if iv.is_finite() => Some(iv),
        _ => None,
    }
}

/// Calculate Black-Scholes delta
///
/// Returns:
/// - Call: N(d1) ∈ [0, 1]
/// - Put: N(d1) - 1 ∈ [-1, 0]
#[inline]
pub fn bs_delta(
    spot: f64,
    strike: f64,
    time_to_expiry: f64,
    volatility: f64,
    is_call: bool,
    risk_free_rate: f64,
) -> f64 {
    if time_to_expiry <= 0.0 || volatility <= 0.0 {
        // At expiry
        return if is_call {
            if spot > strike {
                1.0
            } else {
                0.0
            }
        } else {
            if spot < strike {
                -1.0
            } else {
                0.0
            }
        };
    }

    let sqrt_t = time_to_expiry.sqrt();
    let d1 = ((spot / strike).ln() + (risk_free_rate + 0.5 * volatility.powi(2)) * time_to_expiry)
        / (volatility * sqrt_t);

    if is_call {
        standard_normal_cdf(d1)
    } else {
        standard_normal_cdf(d1) - 1.0
    }
}

/// Calculate all Greeks efficiently in one pass.
///
/// Returns `None` when inputs are outside the valid domain (`spot <= 0`,
/// `strike <= 0`, `time_to_expiry < 0`, `volatility < 0`, or any non-finite
/// input/output).
pub fn bs_greeks(
    spot: f64,
    strike: f64,
    time_to_expiry: f64,
    volatility: f64,
    is_call: bool,
    risk_free_rate: f64,
) -> Option<Greeks> {
    if !valid_bs_inputs(spot, strike, time_to_expiry, volatility, risk_free_rate) {
        return None;
    }
    if time_to_expiry == 0.0 || volatility == 0.0 {
        return Some(Greeks::at_expiry(spot, strike, is_call));
    }

    let sqrt_t = time_to_expiry.sqrt();
    let d1 = ((spot / strike).ln() + (risk_free_rate + 0.5 * volatility.powi(2)) * time_to_expiry)
        / (volatility * sqrt_t);
    let d2 = d1 - volatility * sqrt_t;

    let n_d1 = standard_normal_cdf(d1);
    let n_d2 = standard_normal_cdf(d2);
    let n_prime_d1 = (-0.5 * d1.powi(2)).exp() / (2.0 * std::f64::consts::PI).sqrt();
    let discount = (-risk_free_rate * time_to_expiry).exp();

    let delta = if is_call { n_d1 } else { n_d1 - 1.0 };
    let gamma = n_prime_d1 / (spot * volatility * sqrt_t);
    let vega = spot * n_prime_d1 * sqrt_t * 0.01; // Per 1% vol change

    let theta = if is_call {
        (-spot * n_prime_d1 * volatility / (2.0 * sqrt_t)
            - risk_free_rate * strike * discount * n_d2)
            / YEAR_DAYS
    } else {
        (-spot * n_prime_d1 * volatility / (2.0 * sqrt_t)
            + risk_free_rate * strike * discount * standard_normal_cdf(-d2))
            / YEAR_DAYS
    };

    let rho = if is_call {
        strike * time_to_expiry * discount * n_d2 * 0.01
    } else {
        -strike * time_to_expiry * discount * standard_normal_cdf(-d2) * 0.01
    };

    let greeks = Greeks {
        delta,
        gamma,
        theta,
        vega,
        rho,
    };
    (greeks.delta.is_finite()
        && greeks.gamma.is_finite()
        && greeks.theta.is_finite()
        && greeks.vega.is_finite()
        && greeks.rho.is_finite())
    .then_some(greeks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_normal_cdf_matches_statrs() {
        use statrs::distribution::{ContinuousCDF, Normal};
        let normal = Normal::new(0.0, 1.0).unwrap();
        for x in [-6.0, -2.0, -1.0, 0.0, 1.0, 2.0, 6.0] {
            assert_eq!(standard_normal_cdf(x), normal.cdf(x), "x = {x}");
        }
    }
    use approx::assert_relative_eq;

    #[test]
    fn iv_solver_uses_configured_cap() {
        // ATM call priced at 45% vol, 30 days
        let config = BSConfig::default();
        let price = bs_price(
            100.0,
            100.0,
            30.0 / 365.0,
            0.45,
            true,
            config.risk_free_rate,
        )
        .expect("valid bs_price inputs");
        let solve = |max_iterations| {
            let config = BSConfig {
                max_iterations,
                ..BSConfig::default()
            };
            bs_implied_volatility(price, 100.0, 100.0, 30.0 / 365.0, true, &config)
        };

        assert_eq!(solve(1), None);
        assert!((solve(100).unwrap() - 0.45).abs() < 1e-6);
    }

    #[test]
    fn test_bs_price_call_atm() {
        let price = bs_price(100.0, 100.0, 1.0, 0.2, true, 0.05).expect("valid bs_price inputs");
        // Known value from BS formula
        assert_relative_eq!(price, 10.45, epsilon = 0.01);
    }

    #[test]
    fn test_bs_price_put_atm() {
        let price = bs_price(100.0, 100.0, 1.0, 0.2, false, 0.05).expect("valid bs_price inputs");
        // Put-call parity check
        let call_price =
            bs_price(100.0, 100.0, 1.0, 0.2, true, 0.05).expect("valid bs_price inputs");
        let discount = (-0.05 * 1.0_f64).exp();
        assert_relative_eq!(call_price - price, 100.0 - 100.0 * discount, epsilon = 0.01);
    }

    #[test]
    fn test_bs_price_at_expiry() {
        // Call ITM
        let price = bs_price(110.0, 100.0, 0.0, 0.2, true, 0.05).expect("valid bs_price inputs");
        assert_relative_eq!(price, 10.0, epsilon = 1e-10);

        // Call OTM
        let price = bs_price(90.0, 100.0, 0.0, 0.2, true, 0.05).expect("valid bs_price inputs");
        assert_relative_eq!(price, 0.0, epsilon = 1e-10);

        // Put ITM
        let price = bs_price(90.0, 100.0, 0.0, 0.2, false, 0.05).expect("valid bs_price inputs");
        assert_relative_eq!(price, 10.0, epsilon = 1e-10);
    }

    #[test]
    fn test_bs_implied_volatility_roundtrip() {
        let spot = 100.0;
        let strike = 100.0;
        let ttm = 0.25;
        let vol = 0.30;
        let is_call = true;
        let config = BSConfig::default();

        let price = bs_price(spot, strike, ttm, vol, is_call, config.risk_free_rate)
            .expect("valid bs_price inputs");
        let iv = bs_implied_volatility(price, spot, strike, ttm, is_call, &config);

        assert!(iv.is_some());
        assert_relative_eq!(iv.unwrap(), vol, epsilon = 1e-4);
    }

    #[test]
    fn test_bs_implied_volatility_bounds() {
        let config = BSConfig::default();

        // Price below intrinsic
        let iv = bs_implied_volatility(0.5, 100.0, 95.0, 1.0, true, &config);
        assert!(iv.is_none());

        // Price above max
        let iv = bs_implied_volatility(105.0, 100.0, 100.0, 1.0, true, &config);
        assert!(iv.is_none());
    }

    #[test]
    fn test_bs_greeks_call_atm() {
        let greeks = bs_greeks(100.0, 100.0, 1.0, 0.2, true, 0.05).expect("valid bs_greeks inputs");

        // ATM call delta should be around 0.5-0.6 (slightly above 0.5 due to drift)
        assert!(greeks.delta > 0.5 && greeks.delta < 0.65);

        // Gamma should be positive
        assert!(greeks.gamma > 0.0);

        // Vega should be positive
        assert!(greeks.vega > 0.0);

        // Theta should be negative
        assert!(greeks.theta < 0.0);
    }

    #[test]
    fn test_bs_greeks_put_atm() {
        let greeks =
            bs_greeks(100.0, 100.0, 1.0, 0.2, false, 0.05).expect("valid bs_greeks inputs");

        // ATM put delta should be around -0.4 to -0.5
        assert!(greeks.delta < 0.0 && greeks.delta > -0.6);

        // Gamma should be positive (same as call)
        assert!(greeks.gamma > 0.0);
    }

    #[test]
    fn test_bs_greeks_at_expiry() {
        // ITM call at expiry
        let greeks = bs_greeks(110.0, 100.0, 0.0, 0.2, true, 0.05).expect("valid bs_greeks inputs");
        assert_relative_eq!(greeks.delta, 1.0, epsilon = 1e-10);
        assert_relative_eq!(greeks.gamma, 0.0, epsilon = 1e-10);

        // OTM call at expiry
        let greeks = bs_greeks(90.0, 100.0, 0.0, 0.2, true, 0.05).expect("valid bs_greeks inputs");
        assert_relative_eq!(greeks.delta, 0.0, epsilon = 1e-10);
    }

    #[test]
    fn test_bs_delta_call_atm() {
        // ATM call delta should be around 0.5-0.6
        let delta = bs_delta(100.0, 100.0, 1.0, 0.2, true, 0.05);
        assert!(delta > 0.5 && delta < 0.65);
    }

    #[test]
    fn test_bs_delta_put_atm() {
        // ATM put delta should be around -0.4 to -0.5
        let delta = bs_delta(100.0, 100.0, 1.0, 0.2, false, 0.05);
        assert!(delta > -0.5 && delta < -0.35);
    }

    #[test]
    fn test_bs_delta_call_put_parity() {
        // call_delta - put_delta = 1
        let call_delta = bs_delta(100.0, 100.0, 1.0, 0.2, true, 0.05);
        let put_delta = bs_delta(100.0, 100.0, 1.0, 0.2, false, 0.05);
        assert_relative_eq!(call_delta - put_delta, 1.0, epsilon = 1e-6);
    }

    #[test]
    fn test_bs_delta_at_expiry() {
        // ITM call at expiry has delta 1
        let delta = bs_delta(110.0, 100.0, 0.0, 0.2, true, 0.05);
        assert_relative_eq!(delta, 1.0, epsilon = 1e-10);

        // OTM call at expiry has delta 0
        let delta = bs_delta(90.0, 100.0, 0.0, 0.2, true, 0.05);
        assert_relative_eq!(delta, 0.0, epsilon = 1e-10);

        // ITM put at expiry has delta -1
        let delta = bs_delta(90.0, 100.0, 0.0, 0.2, false, 0.05);
        assert_relative_eq!(delta, -1.0, epsilon = 1e-10);
    }

    #[test]
    fn test_bs_greeks_put_call_parity() {
        let spot = 100.0;
        let strike = 100.0;
        let ttm = 1.0;
        let vol = 0.2;
        let r = 0.05;

        let call_greeks =
            bs_greeks(spot, strike, ttm, vol, true, r).expect("valid bs_greeks inputs");
        let put_greeks =
            bs_greeks(spot, strike, ttm, vol, false, r).expect("valid bs_greeks inputs");

        // Delta: call_delta - put_delta = 1
        assert_relative_eq!(call_greeks.delta - put_greeks.delta, 1.0, epsilon = 1e-6);

        // Gamma should be the same
        assert_relative_eq!(call_greeks.gamma, put_greeks.gamma, epsilon = 1e-6);

        // Vega should be the same
        assert_relative_eq!(call_greeks.vega, put_greeks.vega, epsilon = 1e-6);
    }

    #[test]
    fn prc07_bs_price_and_greeks_reject_invalid_domain() {
        for (spot, strike, tte, vol, r) in [
            (-10.0, 100.0, 0.25, 0.20, 0.05),
            (0.0, 100.0, 0.25, 0.20, 0.05),
            (100.0, 0.0, 0.25, 0.20, 0.05),
            (-10.0, -20.0, 0.0, 0.20, 0.05),
            (100.0, 100.0, -0.1, 0.20, 0.05),
            (100.0, 100.0, 0.25, -0.20, 0.05),
            (f64::NAN, 100.0, 0.25, 0.20, 0.05),
            (100.0, 100.0, 0.25, f64::INFINITY, 0.05),
        ] {
            assert_eq!(bs_price(spot, strike, tte, vol, true, r), None);
            assert_eq!(bs_greeks(spot, strike, tte, vol, true, r), None);
        }
        let cfg = BSConfig::default();
        assert_eq!(
            bs_implied_volatility(f64::NAN, 100.0, 100.0, 0.25, true, &cfg),
            None
        );
    }
}
