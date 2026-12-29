//! Leg-by-leg entry/exit Greek P&L attribution for priced composite trades.

use crate::settlement::SimulationOutput;
use cs_domain::CONTRACT_MULTIPLIER;
use cs_pricing::CompositePricing;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

/// Decomposes a closed composite trade's gross P&L into delta, gamma, theta, vega, and unexplained components.
pub struct LegAttributionCalculator;

impl LegAttributionCalculator {
    fn finite_decimal(symbol: &str, name: &str, val: f64) -> Result<Decimal, String> {
        if !val.is_finite() {
            return Err(format!(
                "{symbol}: non-finite P&L attribution component {name} ({val})"
            ));
        }
        Decimal::try_from(val).map_err(|e| {
            format!("{symbol}: P&L attribution {name} ({val}) out of Decimal range: {e}")
        })
    }

    pub fn attribute(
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
        if entry_pricing.legs.is_empty()
            || entry_pricing
                .legs
                .iter()
                .any(|(leg, _)| leg.greeks.is_none())
        {
            return Err(format!(
                "{symbol}: missing entry leg Greeks for P&L attribution"
            ));
        }
        let spot_change = output.exit_spot - output.entry_spot;
        let days_held = (output.exit_time - output.entry_time).num_hours() as f64 / 24.0;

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
            Self::finite_decimal(symbol, "delta_pnl", delta_pnl)?,
            Self::finite_decimal(symbol, "gamma_pnl", gamma_pnl)?,
            Self::finite_decimal(symbol, "theta_pnl", theta_pnl)?,
            Self::finite_decimal(symbol, "vega_pnl", vega_pnl)?,
            Self::finite_decimal(symbol, "unexplained_pnl", unexplained)?,
        ))
    }

    pub fn attribute_optional(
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
        match Self::attribute(symbol, entry_pricing, exit_pricing, output, total_pnl) {
            Ok((d, g, t, v, u)) => (Some(d), Some(g), Some(t), Some(v), Some(u)),
            Err(err) => {
                tracing::warn!("{err}");
                (None, None, None, None, None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cs_domain::PerShare;

    #[test]
    fn leg_attribution_signs_follow_the_position() {
        use cs_analytics::Greeks;
        use cs_domain::{LegPosition, PriceSource};
        use cs_pricing::LegPricing;

        let leg = |delta: f64, theta: f64| LegPricing {
            price: PerShare::new(Decimal::ONE),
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
            conditions: Vec::new(),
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
        let (delta, gamma, theta, vega, unexplained) = LegAttributionCalculator::attribute(
            "TEST",
            &pricing,
            &pricing,
            &output,
            Decimal::from(36),
        )
        .unwrap();
        assert_eq!(delta, Decimal::from(40));
        assert_eq!(gamma, Decimal::ZERO);
        assert_eq!(theta, Decimal::from(-6));
        assert_eq!(vega, Decimal::ZERO);
        assert_eq!(unexplained, Decimal::from(2));
    }

    #[test]
    fn nan_greek_returns_error_naming_trade_not_unexplained_zero() {
        use cs_analytics::Greeks;
        use cs_domain::{LegPosition, PriceSource};
        use cs_pricing::LegPricing;

        let leg = |delta: f64| LegPricing {
            price: PerShare::new(Decimal::ONE),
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
            conditions: Vec::new(),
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
        let err = LegAttributionCalculator::attribute(
            "NVDA",
            &pricing,
            &pricing,
            &output,
            Decimal::from(10),
        )
        .unwrap_err();
        assert!(err.contains("NVDA"), "{err}");
        assert!(err.contains("delta"), "{err}");

        let (d, _, _, _, u) = LegAttributionCalculator::attribute_optional(
            "NVDA",
            &pricing,
            &pricing,
            &output,
            Decimal::from(10),
        );
        assert_eq!(d, None);
        assert_eq!(u, None);
    }

    #[test]
    fn missing_entry_leg_greeks_returns_error_not_partial_attribution() {
        use cs_analytics::Greeks;
        use cs_domain::{LegPosition, PriceSource};
        use cs_pricing::LegPricing;

        let leg = |greeks: Option<Greeks>| LegPricing {
            price: PerShare::new(Decimal::ONE),
            iv: Some(0.30),
            greeks,
            expiration: chrono::NaiveDate::from_ymd_opt(2025, 2, 21).unwrap(),
            source: PriceSource::Print,
            conditions: Vec::new(),
        };
        let pricing = CompositePricing::from_legs(vec![
            (
                leg(Some(Greeks {
                    delta: 0.5,
                    gamma: 0.02,
                    theta: -0.05,
                    vega: 0.1,
                    rho: 0.0,
                })),
                LegPosition::Long,
            ),
            (leg(None), LegPosition::Short),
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
        assert!(LegAttributionCalculator::attribute(
            "TEST",
            &pricing,
            &pricing,
            &output,
            Decimal::from(10),
        )
        .is_err());
        assert_eq!(
            LegAttributionCalculator::attribute_optional(
                "TEST",
                &pricing,
                &pricing,
                &output,
                Decimal::from(10),
            ),
            (None, None, None, None, None)
        );
    }
}
