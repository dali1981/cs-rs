/// Calculate realized volatility from price returns
///
/// Uses log returns and sample standard deviation, annualized.
///
/// # Arguments
/// * `prices` - Daily close prices (chronological order)
/// * `window` - Rolling window size (e.g., 20, 30, 60 days)
/// * `annualization_factor` - Trading days per year (typically 252)
///
/// # Returns
/// Annualized realized volatility as decimal (0.20 = 20%); `None` for a window below 2 or too few prices
pub fn realized_volatility(
    prices: &[f64],
    window: usize,
    annualization_factor: f64,
) -> Option<f64> {
    // a sample standard deviation needs at least two returns
    if window < 2
        || prices.len() < window + 1
        || !annualization_factor.is_finite()
        || annualization_factor <= 0.0
    {
        return None;
    }

    let recent_prices = &prices[prices.len() - (window + 1)..];
    if recent_prices.iter().any(|p| !p.is_finite() || *p <= 0.0) {
        return None;
    }

    // Calculate log returns over the active window
    let recent_returns: Vec<f64> = recent_prices
        .windows(2)
        .map(|w| (w[1] / w[0]).ln())
        .collect();
    if recent_returns.iter().any(|r| !r.is_finite()) {
        return None;
    }

    // Calculate standard deviation
    let mean = recent_returns.iter().sum::<f64>() / window as f64;
    let variance = recent_returns
        .iter()
        .map(|r| (r - mean).powi(2))
        .sum::<f64>()
        / (window - 1) as f64;

    let vol = variance.sqrt() * annualization_factor.sqrt();
    vol.is_finite().then_some(vol)
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    /// A sample standard deviation needs two returns: window 1 divided 0 by 0 (NaN) and window 0
    /// underflowed `window - 1`
    #[test]
    fn a_window_below_two_has_no_volatility() {
        let prices = [100.0, 101.0, 99.0, 102.0, 103.0];
        assert_eq!(realized_volatility(&prices, 0, 252.0), None);
        assert_eq!(realized_volatility(&prices, 1, 252.0), None);
        assert!(realized_volatility(&prices, 2, 252.0).is_some_and(f64::is_finite));
    }

    #[test]
    fn test_realized_volatility_insufficient_data() {
        let prices = vec![100.0, 101.0];
        let vol = realized_volatility(&prices, 10, 252.0);
        assert!(vol.is_none());
    }

    #[test]
    fn test_realized_volatility_stable_prices() {
        let prices = vec![100.0; 30];
        let vol = realized_volatility(&prices, 20, 252.0);

        assert!(vol.is_some());
        // Volatility should be very close to zero for constant prices
        assert_relative_eq!(vol.unwrap(), 0.0, epsilon = 1e-10);
    }

    #[test]
    fn test_realized_volatility_calculation() {
        // Simple test with known values
        let prices = vec![100.0, 101.0, 102.0, 101.5, 103.0, 102.5];
        let vol = realized_volatility(&prices, 5, 252.0);

        assert!(vol.is_some());
        let vol_value = vol.unwrap();

        // Volatility should be positive
        assert!(vol_value > 0.0);

        // For these moderate moves, should be reasonable (not too high/low)
        assert!(vol_value < 1.0); // Less than 100% annualized
    }

    #[test]
    fn test_realized_volatility_exact_window() {
        let prices = vec![100.0, 101.0, 102.0, 103.0, 104.0];
        let vol = realized_volatility(&prices, 4, 252.0);

        assert!(vol.is_some());
    }

    #[test]
    fn test_realized_volatility_annualization() {
        let prices: Vec<f64> = (0..100).map(|i| 100.0 + (i as f64 * 0.1)).collect();

        let vol_daily = realized_volatility(&prices, 20, 252.0);
        let vol_weekly = realized_volatility(&prices, 20, 52.0);

        assert!(vol_daily.is_some());
        assert!(vol_weekly.is_some());

        // Higher annualization factor should give higher volatility
        assert!(vol_daily.unwrap() > vol_weekly.unwrap());
    }

    #[test]
    fn prc07_realized_volatility_rejects_non_positive_and_non_finite_inputs() {
        for bad in [0.0, -10.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let prices = [100.0, 101.0, bad, 102.0];
            assert_eq!(
                realized_volatility(&prices, 3, 252.0),
                None,
                "expected None for price={bad}"
            );
        }
        let valid = [100.0, 101.0, 99.0, 102.0];
        for bad_ann in [0.0, -252.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                realized_volatility(&valid, 3, bad_ann),
                None,
                "expected None for annualization={bad_ann}"
            );
        }
    }
}
