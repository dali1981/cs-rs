use crate::Greeks;

/// Leg-level P&L components (returns f64 for easy summing)
#[derive(Debug, Clone, Default)]
pub struct LegPnL {
    pub delta: f64,
    pub gamma: f64,
    pub theta: f64,
    pub vega: f64,
}

/// Calculate P&L attribution for a single option leg
///
/// This is the fundamental building block for all multi-leg strategies.
/// Each leg's P&L is calculated independently and then summed.
///
/// # Arguments
/// * `entry_greeks` - Greeks at entry time
/// * `entry_iv` - Implied volatility at entry (as decimal, e.g., 0.30 = 30%)
/// * `exit_iv` - Implied volatility at exit (as decimal, e.g., 0.35 = 35%)
/// * `spot_change` - Change in underlying price (exit_spot - entry_spot)
/// * `days_held` - Number of days position was held
/// * `position_sign` - +1.0 for long positions, -1.0 for short positions
///
/// # Returns
/// LegPnL with delta, gamma, theta, vega components in f64 (for easy summing)
///
/// # Formula
/// - Delta P&L = position_sign × delta × spot_change
/// - Gamma P&L = position_sign × 0.5 × gamma × spot_change²
/// - Theta P&L = position_sign × theta × days_held
/// - Vega P&L = position_sign × vega × (exit_iv - entry_iv) × 100
///
/// The factor of 100 in vega is because:
/// - Vega is quoted as P&L per 1% IV change
/// - IV is stored as decimal (0.30 not 30)
/// - So IV change of 0.05 = 5% needs × 100
pub fn calculate_option_leg_pnl(
    entry_greeks: Option<&Greeks>,
    entry_iv: Option<f64>,
    exit_iv: Option<f64>,
    spot_change: f64,
    days_held: f64,
    position_sign: f64,
) -> LegPnL {
    match entry_greeks {
        Some(greeks) => {
            let delta_pnl = position_sign * greeks.delta * spot_change;
            let gamma_pnl = position_sign * 0.5 * greeks.gamma * spot_change.powi(2);
            let theta_pnl = position_sign * greeks.theta * days_held;

            let vega_pnl = match (entry_iv, exit_iv) {
                (Some(iv_entry), Some(iv_exit)) => {
                    let iv_change = iv_exit - iv_entry;
                    position_sign * greeks.vega * iv_change * 100.0
                }
                _ => 0.0,
            };

            LegPnL {
                delta: delta_pnl,
                gamma: gamma_pnl,
                theta: theta_pnl,
                vega: vega_pnl,
            }
        }
        None => LegPnL::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn greeks() -> Greeks {
        Greeks {
            delta: 0.5,
            gamma: 0.04,
            theta: -0.1,
            vega: 0.2,
            rho: 0.0,
        }
    }

    fn assert_leg(leg: LegPnL, expected: [f64; 4]) {
        let actual = [leg.delta, leg.gamma, leg.theta, leg.vega];
        for (a, e) in actual.iter().zip(expected) {
            assert!((a - e).abs() < 1e-9, "{actual:?} != {expected:?}");
        }
    }

    #[test]
    fn long_leg_applies_each_greek() {
        let leg = calculate_option_leg_pnl(Some(&greeks()), Some(0.30), Some(0.35), 2.0, 3.0, 1.0);
        assert_leg(leg, [1.0, 0.08, -0.3, 1.0]);
    }

    #[test]
    fn short_leg_flips_every_sign_on_iv_crush() {
        let leg = calculate_option_leg_pnl(Some(&greeks()), Some(0.40), Some(0.30), 2.0, 3.0, -1.0);
        assert_leg(leg, [-1.0, -0.08, 0.3, 2.0]);
    }

    #[test]
    fn missing_iv_zeroes_vega_and_missing_greeks_zeroes_leg() {
        let no_iv = calculate_option_leg_pnl(Some(&greeks()), None, Some(0.35), 2.0, 3.0, 1.0);
        assert_leg(no_iv, [1.0, 0.08, -0.3, 0.0]);
        let no_greeks = calculate_option_leg_pnl(None, Some(0.30), Some(0.35), 2.0, 3.0, 1.0);
        assert_leg(no_greeks, [0.0; 4]);
    }
}
