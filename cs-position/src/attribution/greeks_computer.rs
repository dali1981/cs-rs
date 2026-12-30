//! Greeks computation for P&L attribution
//!
//! Provides utilities to recompute position-level Greeks from IV surfaces
//! or flat volatility values for attribution snapshots.

use chrono::{DateTime, Utc};
use rust_decimal::prelude::ToPrimitive;

use cs_analytics::{bs_greeks, Greeks, IVSurface, PricingIVProvider};
use cs_domain::{CallPut, CompositeTrade, PositionGreeks};

/// Single-pass position IV and Greeks evaluated for an attribution snapshot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapshotGreeks {
    pub iv: f64,
    pub greeks: PositionGreeks,
}

/// Computes position-level Greeks for attribution
///
/// Provides two computation modes:
/// 1. Flat volatility - uses single vol for all legs (fast)
/// 2. IV surface - single-pass per-leg IV lookup from surface with no fallback
pub struct GreeksComputer<'a, T: CompositeTrade> {
    trade: &'a T,
    contract_multiplier: i32,
    risk_free_rate: f64,
}

impl<'a, T: CompositeTrade> GreeksComputer<'a, T> {
    pub fn new(trade: &'a T, contract_multiplier: i32, risk_free_rate: f64) -> Self {
        Self {
            trade,
            contract_multiplier,
            risk_free_rate,
        }
    }

    /// Compute position Greeks from a single volatility value
    ///
    /// Used for EntryHV, EntryIV, CurrentHV modes where we have one vol for all legs.
    ///
    /// # Arguments
    /// * `spot` - Current spot price
    /// * `volatility` - Volatility to use for all legs
    /// * `at_time` - Current time (for DTE calculation)
    ///
    /// # Returns
    /// Position-level Greeks (scaled by multiplier)
    pub fn compute_with_flat_vol(
        &self,
        spot: f64,
        volatility: f64,
        at_time: DateTime<Utc>,
    ) -> Option<PositionGreeks> {
        if !volatility.is_finite() || volatility <= 0.0 {
            return None;
        }
        let mut total = Greeks::default();

        for (leg, position) in self.trade.legs() {
            let tte =
                cs_domain::TradingTimestamp::years_to_market_close_expiry(at_time, leg.expiration);
            if tte <= 0.0 {
                continue; // expired: past 16:00 ET on expiry day
            }

            let is_call = leg.option_type == CallPut::Call;
            let strike = leg.strike.value().to_f64()?;

            let leg_greeks =
                bs_greeks(spot, strike, tte, volatility, is_call, self.risk_free_rate)?;

            // Apply position sign (long = +1, short = -1)
            let sign = position.sign();
            total.delta += leg_greeks.delta * sign;
            total.gamma += leg_greeks.gamma * sign;
            total.theta += leg_greeks.theta * sign;
            total.vega += leg_greeks.vega * sign;
        }

        // Scale to position level
        Some(PositionGreeks::from_per_share(
            total.delta,
            total.gamma,
            total.theta,
            total.vega,
            self.contract_multiplier,
        ))
    }

    /// Evaluate average IV and position Greeks from an IV surface in a single pass.
    ///
    /// Queries each live leg (`tte > 0.0`) once. Returns `None` if no live legs
    /// exist, if any live leg lacks a finite strictly positive surface IV, or if
    /// Black-Scholes inputs are invalid for any live leg. Never substitutes a
    /// default volatility or averages a partial subset of legs.
    pub fn evaluate_with_surface(
        &self,
        spot: f64,
        surface: &IVSurface,
        provider: &dyn PricingIVProvider,
        at_time: DateTime<Utc>,
    ) -> Option<SnapshotGreeks> {
        let mut total = Greeks::default();
        let mut iv_sum = 0.0;
        let mut live_count = 0usize;

        for (leg, position) in self.trade.legs() {
            let tte =
                cs_domain::TradingTimestamp::years_to_market_close_expiry(at_time, leg.expiration);
            if tte <= 0.0 {
                continue; // expired: past 16:00 ET on expiry day
            }

            let is_call = leg.option_type == CallPut::Call;
            let strike = leg.strike.value();
            let strike_f64 = strike.to_f64()?;

            let iv = provider
                .get_iv(surface, strike, leg.expiration, is_call)
                .filter(|v| v.is_finite() && *v > 0.0)?;

            let leg_greeks = bs_greeks(spot, strike_f64, tte, iv, is_call, self.risk_free_rate)?;

            let sign = position.sign();
            total.delta += leg_greeks.delta * sign;
            total.gamma += leg_greeks.gamma * sign;
            total.theta += leg_greeks.theta * sign;
            total.vega += leg_greeks.vega * sign;
            iv_sum += iv;
            live_count += 1;
        }

        if live_count == 0 {
            return None;
        }

        Some(SnapshotGreeks {
            iv: iv_sum / live_count as f64,
            greeks: PositionGreeks::from_per_share(
                total.delta,
                total.gamma,
                total.theta,
                total.vega,
                self.contract_multiplier,
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use cs_domain::{CallPut, LegPosition, OptionLeg, Strike};
    use rust_decimal::Decimal;

    // Mock trade for testing
    struct MockTrade {
        legs: Vec<(OptionLeg, LegPosition)>,
    }

    impl CompositeTrade for MockTrade {
        fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
            self.legs.iter().map(|(leg, pos)| (leg, *pos)).collect()
        }
    }

    #[test]
    fn test_compute_with_flat_vol_single_leg() {
        // Single ATM call
        let expiration = Utc::now().date_naive() + chrono::Duration::days(30);
        let leg = OptionLeg {
            symbol: "SPY".to_string(),
            expiration,
            strike: Strike::new(Decimal::new(500, 0)).unwrap(),
            option_type: CallPut::Call,
        };

        let trade = MockTrade {
            legs: vec![(leg, LegPosition::Long)],
        };

        let computer = GreeksComputer::new(&trade, 100, 0.05);
        let greeks = computer
            .compute_with_flat_vol(500.0, 0.25, Utc::now())
            .expect("valid flat-vol Greeks");

        // For ATM call with 30 DTE, delta should be ~0.5 × 100 = 50
        assert!(greeks.delta > 40.0 && greeks.delta < 60.0);
        // Gamma should be positive
        assert!(greeks.gamma > 0.0);
        // Theta should be negative (time decay)
        assert!(greeks.theta < 0.0);
        // Vega should be positive
        assert!(greeks.vega > 0.0);
    }

    #[test]
    fn test_compute_with_flat_vol_straddle() {
        // ATM straddle, 30 days out, priced at 10:00 EDT
        let at = Utc.with_ymd_and_hms(2025, 6, 2, 14, 0, 0).unwrap();
        let expiration = at.date_naive() + chrono::Duration::days(30);
        let call = OptionLeg {
            symbol: "SPY".to_string(),
            expiration,
            strike: Strike::new(Decimal::new(500, 0)).unwrap(),
            option_type: CallPut::Call,
        };
        let put = OptionLeg {
            symbol: "SPY".to_string(),
            expiration,
            strike: Strike::new(Decimal::new(500, 0)).unwrap(),
            option_type: CallPut::Put,
        };

        let trade = MockTrade {
            legs: vec![(call, LegPosition::Long), (put, LegPosition::Long)],
        };

        let computer = GreeksComputer::new(&trade, 100, 0.05);
        let greeks = computer
            .compute_with_flat_vol(500.0, 0.25, at)
            .expect("valid flat-vol Greeks");

        // ATM-spot straddle is not delta-neutral: the r drift puts d1 above zero, so
        // net delta = 100 * (2 N(d1) - 1) = +7.45 at vol 0.25, r 0.05 and
        // T = 30.25 days / 365 to 16:00 ET on expiry, the pricer's clock.
        assert!((greeks.delta - 7.45).abs() < 0.01, "delta {}", greeks.delta);
        // Gamma should be positive (long gamma)
        assert!(greeks.gamma > 0.0);
        // Theta should be negative (time decay)
        assert!(greeks.theta < 0.0);
        // Vega should be positive (long vega)
        assert!(greeks.vega > 0.0);
    }

    #[test]
    fn test_compute_with_flat_vol_short_position() {
        // Short ATM call
        let expiration = Utc::now().date_naive() + chrono::Duration::days(30);
        let leg = OptionLeg {
            symbol: "SPY".to_string(),
            expiration,
            strike: Strike::new(Decimal::new(500, 0)).unwrap(),
            option_type: CallPut::Call,
        };

        let trade = MockTrade {
            legs: vec![(leg, LegPosition::Short)],
        };

        let computer = GreeksComputer::new(&trade, 100, 0.05);
        let greeks = computer
            .compute_with_flat_vol(500.0, 0.25, Utc::now())
            .expect("valid flat-vol Greeks");

        // Short call should have negative delta
        assert!(greeks.delta < -40.0 && greeks.delta > -60.0);
        // Short gamma
        assert!(greeks.gamma < 0.0);
        // Positive theta (benefit from time decay)
        assert!(greeks.theta > 0.0);
        // Negative vega
        assert!(greeks.vega < 0.0);
    }

    #[test]
    fn compute_with_flat_vol_returns_none_on_invalid_spot() {
        let expiration = Utc::now().date_naive() + chrono::Duration::days(30);
        let leg = OptionLeg {
            symbol: "SPY".to_string(),
            expiration,
            strike: Strike::new(Decimal::new(500, 0)).expect("valid test strike"),
            option_type: CallPut::Call,
        };
        let trade = MockTrade {
            legs: vec![(leg, LegPosition::Long)],
        };
        let computer = GreeksComputer::new(&trade, 100, 0.05);
        assert!(computer
            .compute_with_flat_vol(0.0, 0.25, Utc::now())
            .is_none());
        assert!(computer
            .compute_with_flat_vol(-100.0, 0.25, Utc::now())
            .is_none());
    }

    #[test]
    fn surface_greeks_do_not_fall_back_to_30_pct_when_leg_iv_missing() {
        use cs_analytics::{IVPoint, IVSurface, StickyStrikePricing};

        let at = Utc.with_ymd_and_hms(2025, 6, 2, 14, 0, 0).unwrap();
        let expiration = at.date_naive() + chrono::Duration::days(30);
        let call = OptionLeg {
            symbol: "SPY".to_string(),
            expiration,
            strike: Strike::new(Decimal::new(500, 0)).unwrap(),
            option_type: CallPut::Call,
        };
        let put = OptionLeg {
            symbol: "SPY".to_string(),
            expiration,
            strike: Strike::new(Decimal::new(500, 0)).unwrap(),
            option_type: CallPut::Put,
        };
        let trade = MockTrade {
            legs: vec![(call, LegPosition::Long), (put, LegPosition::Long)],
        };
        // Surface contains only the call IV; put IV is absent.
        let partial_surface = IVSurface::new(
            vec![IVPoint {
                strike: Decimal::new(500, 0),
                expiration,
                iv: 0.45,
                timestamp: at,
                underlying_price: Decimal::new(500, 0),
                is_call: true,
                contract_ticker: "SPY_C500".to_string(),
            }],
            "SPY".to_string(),
            at,
            Decimal::new(500, 0),
        );
        let provider = StickyStrikePricing;
        let computer = GreeksComputer::new(&trade, 100, 0.05);
        assert!(
            computer
                .evaluate_with_surface(500.0, &partial_surface, &provider, at)
                .is_none(),
            "missing leg IV must not fall back to 0.30"
        );
        let empty_surface = IVSurface::new(Vec::new(), "SPY".to_string(), at, Decimal::new(500, 0));
        assert!(
            computer
                .evaluate_with_surface(500.0, &empty_surface, &provider, at)
                .is_none(),
            "empty surface must return None"
        );
    }
}
