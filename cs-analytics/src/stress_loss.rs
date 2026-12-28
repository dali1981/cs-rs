//! Ex-ante Black-Scholes 2D scenario stress-loss estimator for single-lot option structures.

use crate::black_scholes::bs_price;
use crate::YEAR_DAYS;

const SPOT_SHOCK_SIGMAS: [f64; 7] = [-3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0];
const PARALLEL_IV_SHOCKS: [f64; 3] = [-0.35, 0.0, 0.35];
/// Non-parallel term-structure twist shocks `(front_rel, back_rel)` applied when legs span multiple DTEs.
const TWIST_IV_SHOCKS: [(f64, f64); 2] = [(0.35, -0.15), (-0.25, 0.25)];
const MIN_SCENARIO_IV: f64 = 0.05;
const TRADING_DAYS_PER_YEAR: f64 = 252.0;

/// Why a stress loss could not be computed.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum StressLossError {
    #[error("{0}")]
    InvalidInput(String),
    #[error("{0}")]
    Pricing(String),
    #[error("{0}")]
    Degenerate(String),
}

/// Entry-time description of one option leg for stress repricing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StressLegInput {
    pub is_call: bool,
    pub strike: f64,
    pub dte_days_at_entry: f64,
    pub entry_iv: f64,
    /// Signed leg quantity in contracts (`+1` long, `-1` short).
    pub signed_qty: i32,
    /// Per-share option entry price (`>= 0`).
    pub entry_price: f64,
}

fn shocked_iv(entry_iv: f64, iv_rel: f64) -> f64 {
    if iv_rel == 0.0 {
        return entry_iv;
    }
    let raw = entry_iv * (1.0 + iv_rel);
    if iv_rel < 0.0 {
        raw.max(entry_iv.min(MIN_SCENARIO_IV))
    } else {
        raw
    }
}

/// Compute worst-case 1-lot dollar loss across a 2D spot × IV Black-Scholes repricing grid.
///
/// Baseline and scenario values are both repriced under Black-Scholes for apples-to-apples
/// stress deltas (`bs_entry_value - worst_bs_value`), avoiding distortion from market-vs-model basis.
///
/// Grid:
/// - Spot shocks: `S * exp(k * atm_iv_front * sqrt(hold_trading_days / 252))` for `k in {-3..+3}`
/// - Parallel IV shocks: `{-35%, 0%, +35%}` (with `MIN_SCENARIO_IV = 0.05` floor applied only when
///   `iv_rel < 0.0` via `entry_iv.min(0.05)`, leaving `iv_rel == 0.0` unfloored)
/// - Multi-expiry structures (distinct `dte_days_at_entry`) additionally evaluate term-structure
///   twist shocks `(front +35%, back -15%)` and `(front -25%, back +25%)` linearly interpolated in DTE.
/// - Remaining time: `max(dte_days_at_entry - hold_calendar_days, 0) / 365.0`.
///
/// Capped at `theoretical_max_loss` when supplied for defined-risk structures.
pub fn compute_bs_stress_loss(
    spot: f64,
    atm_iv_front: f64,
    hold_trading_days: u32,
    hold_calendar_days: f64,
    risk_free_rate: f64,
    contract_multiplier: f64,
    legs: &[StressLegInput],
    theoretical_max_loss: Option<f64>,
) -> Result<f64, StressLossError> {
    if !spot.is_finite() || spot <= 0.0 {
        return Err(StressLossError::InvalidInput(format!(
            "spot must be finite and > 0, got {spot}"
        )));
    }
    if !atm_iv_front.is_finite() || atm_iv_front <= 0.0 {
        return Err(StressLossError::InvalidInput(format!(
            "atm_iv_front must be finite and > 0, got {atm_iv_front}"
        )));
    }
    if hold_trading_days == 0 {
        return Err(StressLossError::InvalidInput(
            "hold_trading_days must be >= 1".to_string(),
        ));
    }
    if !hold_calendar_days.is_finite() || hold_calendar_days < 0.0 {
        return Err(StressLossError::InvalidInput(format!(
            "hold_calendar_days must be finite and >= 0, got {hold_calendar_days}"
        )));
    }
    if !risk_free_rate.is_finite() {
        return Err(StressLossError::InvalidInput(format!(
            "risk_free_rate must be finite, got {risk_free_rate}"
        )));
    }
    if !contract_multiplier.is_finite() || contract_multiplier <= 0.0 {
        return Err(StressLossError::InvalidInput(format!(
            "contract_multiplier must be finite and > 0, got {contract_multiplier}"
        )));
    }
    if legs.is_empty() {
        return Err(StressLossError::InvalidInput(
            "legs must be non-empty".to_string(),
        ));
    }
    if let Some(max_loss) = theoretical_max_loss {
        if !max_loss.is_finite() || max_loss <= 0.0 {
            return Err(StressLossError::InvalidInput(format!(
                "theoretical_max_loss must be finite and > 0 when provided, got {max_loss}"
            )));
        }
    }

    let mut min_dte = f64::INFINITY;
    let mut max_dte = f64::NEG_INFINITY;
    let mut bs_entry_value = 0.0;
    for (idx, leg) in legs.iter().enumerate() {
        if leg.signed_qty == 0 {
            return Err(StressLossError::InvalidInput(format!(
                "leg {idx} signed_qty must be non-zero"
            )));
        }
        if !leg.strike.is_finite() || leg.strike <= 0.0 {
            return Err(StressLossError::InvalidInput(format!(
                "leg {idx} strike must be finite and > 0, got {}",
                leg.strike
            )));
        }
        if !leg.dte_days_at_entry.is_finite() || leg.dte_days_at_entry < 0.0 {
            return Err(StressLossError::InvalidInput(format!(
                "leg {idx} dte_days_at_entry must be finite and >= 0, got {}",
                leg.dte_days_at_entry
            )));
        }
        if !leg.entry_iv.is_finite() || leg.entry_iv <= 0.0 {
            return Err(StressLossError::InvalidInput(format!(
                "leg {idx} entry_iv must be finite and > 0, got {}",
                leg.entry_iv
            )));
        }
        if !leg.entry_price.is_finite() || leg.entry_price < 0.0 {
            return Err(StressLossError::InvalidInput(format!(
                "leg {idx} entry_price must be finite and >= 0, got {}",
                leg.entry_price
            )));
        }
        min_dte = min_dte.min(leg.dte_days_at_entry);
        max_dte = max_dte.max(leg.dte_days_at_entry);
        let t_entry = leg.dte_days_at_entry / YEAR_DAYS;
        let model_entry_price = bs_price(
            spot,
            leg.strike,
            t_entry,
            leg.entry_iv,
            leg.is_call,
            risk_free_rate,
        )
        .ok_or_else(|| {
            StressLossError::Pricing(format!("leg {idx} Black-Scholes entry pricing failed"))
        })?;
        bs_entry_value += f64::from(leg.signed_qty) * model_entry_price * contract_multiplier;
    }

    let dte_span = max_dte - min_dte;
    let is_multi_expiry = dte_span > 1e-6;
    let mut iv_scenarios: Vec<(f64, f64)> = PARALLEL_IV_SHOCKS.iter().map(|&r| (r, r)).collect();
    if is_multi_expiry {
        iv_scenarios.extend_from_slice(&TWIST_IV_SHOCKS);
    }

    let hold_years_trading = f64::from(hold_trading_days) / TRADING_DAYS_PER_YEAR;
    let move_sigma = atm_iv_front * hold_years_trading.sqrt();

    let mut worst_value = f64::INFINITY;
    for &k in &SPOT_SHOCK_SIGMAS {
        let s_scen = spot * (k * move_sigma).exp();
        for &(front_rel, back_rel) in &iv_scenarios {
            let mut scen_value = 0.0;
            for leg in legs {
                let iv_rel = if is_multi_expiry {
                    let alpha = ((leg.dte_days_at_entry - min_dte) / dte_span).clamp(0.0, 1.0);
                    front_rel * (1.0 - alpha) + back_rel * alpha
                } else {
                    front_rel
                };
                let iv_scen = shocked_iv(leg.entry_iv, iv_rel);
                let t_rem = (leg.dte_days_at_entry - hold_calendar_days).max(0.0) / YEAR_DAYS;
                let price = bs_price(
                    s_scen,
                    leg.strike,
                    t_rem,
                    iv_scen,
                    leg.is_call,
                    risk_free_rate,
                )
                .ok_or_else(|| {
                    StressLossError::Pricing("scenario Black-Scholes pricing failed".to_string())
                })?;
                scen_value += f64::from(leg.signed_qty) * price * contract_multiplier;
            }
            if scen_value < worst_value {
                worst_value = scen_value;
            }
        }
    }

    if !worst_value.is_finite() {
        return Err(StressLossError::Degenerate(
            "scenario repricing produced non-finite value".to_string(),
        ));
    }

    let mut loss = (bs_entry_value - worst_value).max(0.0);
    if let Some(max_loss) = theoretical_max_loss {
        loss = loss.min(max_loss);
    }

    if !loss.is_finite() || loss <= 0.0 {
        return Err(StressLossError::Degenerate(format!(
            "computed stress loss must be finite and > 0, got {loss}"
        )));
    }
    Ok(loss)
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    const MULT: f64 = 100.0;

    fn leg(
        is_call: bool,
        strike: f64,
        dte: f64,
        iv: f64,
        signed_qty: i32,
        r: f64,
        spot: f64,
    ) -> StressLegInput {
        let price =
            bs_price(spot, strike, dte / YEAR_DAYS, iv, is_call, r).expect("valid bs_price inputs");
        StressLegInput {
            is_call,
            strike,
            dte_days_at_entry: dte,
            entry_iv: iv,
            signed_qty,
            entry_price: price,
        }
    }

    #[test]
    fn long_and_short_straddle_stress_loss_behave_economically() {
        let spot = 100.0;
        let iv = 0.40;
        let r = 0.05;
        let dte = 14.0;
        let long_straddle = [
            leg(true, 100.0, dte, iv, 1, r, spot),
            leg(false, 100.0, dte, iv, 1, r, spot),
        ];
        let short_straddle = [
            leg(true, 100.0, dte, iv, -1, r, spot),
            leg(false, 100.0, dte, iv, -1, r, spot),
        ];
        let long_debit = (long_straddle[0].entry_price + long_straddle[1].entry_price) * MULT;

        let long_loss =
            compute_bs_stress_loss(spot, iv, 3, 5.0, r, MULT, &long_straddle, Some(long_debit))
                .unwrap();
        let short_loss =
            compute_bs_stress_loss(spot, iv, 3, 5.0, r, MULT, &short_straddle, None).unwrap();

        assert!(long_loss > 0.0 && long_loss <= long_debit);
        assert!(short_loss > long_debit);
        assert!(short_loss > long_loss);
    }

    #[test]
    fn bs_baseline_invariant_to_market_vs_model_entry_price_basis() {
        let spot = 100.0;
        let iv = 0.35;
        let r = 0.05;
        let legs_model = [leg(true, 100.0, 14.0, iv, 1, r, spot)];
        let mut legs_shifted = legs_model;
        legs_shifted[0].entry_price += 1.25;

        let loss_model =
            compute_bs_stress_loss(spot, iv, 3, 5.0, r, MULT, &legs_model, None).unwrap();
        let loss_shifted =
            compute_bs_stress_loss(spot, iv, 3, 5.0, r, MULT, &legs_shifted, None).unwrap();
        assert_relative_eq!(loss_model, loss_shifted, epsilon = 1e-12);
    }

    #[test]
    fn iron_butterfly_and_vertical_spread_cap_at_theoretical_max_loss() {
        let spot = 100.0;
        let iv = 0.35;
        let r = 0.05;
        let dte = 10.0;
        let wings = [
            leg(true, 100.0, dte, iv, -1, r, spot),
            leg(false, 100.0, dte, iv, -1, r, spot),
            leg(true, 105.0, dte, iv, 1, r, spot),
            leg(false, 95.0, dte, iv, 1, r, spot),
        ];
        let credit = -wings
            .iter()
            .map(|l| f64::from(l.signed_qty) * l.entry_price * MULT)
            .sum::<f64>();
        let max_loss = 500.0 - credit;
        let loss =
            compute_bs_stress_loss(spot, iv, 5, 7.0, r, MULT, &wings, Some(max_loss)).unwrap();
        assert!(loss > 0.0 && loss <= max_loss + 1e-12);

        // Short vertical call spread with tiny cap forces theoretical_max_loss cap to bind
        let vertical = [
            leg(true, 100.0, dte, iv, -1, r, spot),
            leg(true, 105.0, dte, iv, 1, r, spot),
        ];
        let uncapped = compute_bs_stress_loss(spot, iv, 5, 10.0, r, MULT, &vertical, None).unwrap();
        let tight_cap = uncapped * 0.5;
        let capped =
            compute_bs_stress_loss(spot, iv, 5, 10.0, r, MULT, &vertical, Some(tight_cap)).unwrap();
        assert_relative_eq!(capped, tight_cap, epsilon = 1e-12);
    }

    #[test]
    fn expiry_intrinsic_and_low_iv_floor_behavior() {
        let spot = 100.0;
        let r = 0.05;
        // Long ATM call held to exact expiry (t_rem == 0 => pure intrinsic repricing)
        let call = [leg(true, 100.0, 5.0, 0.30, 1, r, spot)];
        let loss_exp = compute_bs_stress_loss(spot, 0.30, 5, 5.0, r, MULT, &call, None).unwrap();
        assert_relative_eq!(loss_exp, call[0].entry_price * MULT, epsilon = 1e-12);

        // Entry IV below 0.05: zero shock keeps 0.03 unfloored, negative shock never jumps UP to 0.05
        assert_relative_eq!(shocked_iv(0.03, 0.0), 0.03, epsilon = 1e-15);
        assert_relative_eq!(shocked_iv(0.03, -0.35), 0.03, epsilon = 1e-15);
        assert_relative_eq!(shocked_iv(0.40, -0.95), 0.05, epsilon = 1e-15);

        let low_iv_call = [leg(true, 100.0, 30.0, 0.03, 1, r, spot)];
        let low_iv_loss =
            compute_bs_stress_loss(spot, 0.03, 2, 2.0, r, MULT, &low_iv_call, None).unwrap();
        assert!(low_iv_loss > 0.0 && low_iv_loss.is_finite());
    }

    #[test]
    fn calendar_spread_twist_shock_exceeds_parallel_only_and_validation_errors() {
        let spot = 100.0;
        let r = 0.0;
        // Long calendar: short front (high gamma/theta, lower vega), long back (high positive vega).
        // Front IV +35% / back IV -15% twist hurts strictly more than any parallel shock.
        let calendar = [
            leg(true, 100.0, 14.0, 0.45, -1, r, spot),
            leg(true, 100.0, 60.0, 0.35, 1, r, spot),
        ];
        let bs_entry = calendar
            .iter()
            .map(|l| {
                f64::from(l.signed_qty)
                    * bs_price(
                        spot,
                        l.strike,
                        l.dte_days_at_entry / YEAR_DAYS,
                        l.entry_iv,
                        l.is_call,
                        r,
                    )
                    .expect("valid bs_price inputs")
                    * MULT
            })
            .sum::<f64>();
        let hold_cal = 2.0;
        let move_sigma = 0.45 * (2.0_f64 / TRADING_DAYS_PER_YEAR).sqrt();
        let mut worst_parallel = f64::INFINITY;
        for &k in &SPOT_SHOCK_SIGMAS {
            let s = spot * (k * move_sigma).exp();
            for &rel in &PARALLEL_IV_SHOCKS {
                let v: f64 = calendar
                    .iter()
                    .map(|l| {
                        let iv = shocked_iv(l.entry_iv, rel);
                        let t = (l.dte_days_at_entry - hold_cal).max(0.0) / YEAR_DAYS;
                        f64::from(l.signed_qty)
                            * bs_price(s, l.strike, t, iv, l.is_call, r)
                                .expect("valid bs_price inputs")
                            * MULT
                    })
                    .sum();
                worst_parallel = worst_parallel.min(v);
            }
        }
        let parallel_only_loss = (bs_entry - worst_parallel).max(0.0);
        let twist_loss =
            compute_bs_stress_loss(spot, 0.45, 2, hold_cal, r, MULT, &calendar, None).unwrap();
        assert!(twist_loss > parallel_only_loss);

        for bad in [0.0, -100.0, f64::NAN] {
            assert!(matches!(
                compute_bs_stress_loss(spot, 0.3, 3, 5.0, r, bad, &calendar, None),
                Err(StressLossError::InvalidInput(_))
            ));
        }
        assert!(compute_bs_stress_loss(0.0, 0.3, 3, 5.0, r, MULT, &calendar, None).is_err());
        assert!(compute_bs_stress_loss(spot, -0.1, 3, 5.0, r, MULT, &calendar, None).is_err());
        assert!(compute_bs_stress_loss(spot, 0.3, 0, 5.0, r, MULT, &calendar, None).is_err());
        assert!(compute_bs_stress_loss(spot, 0.3, 3, -1.0, r, MULT, &calendar, None).is_err());
        assert!(compute_bs_stress_loss(spot, 0.3, 3, 5.0, r, MULT, &[], None).is_err());
    }
}
