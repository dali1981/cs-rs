// Multi-expiry volatility surface in delta-space

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDate, Utc};

use crate::iv_surface::IVSurface;
use crate::svi::SVIError;
use crate::vol_slice::{delta_to_strike_with_iv, OptionDelta, VolSlice};
use crate::YEAR_DAYS;

/// Multi-expiry volatility surface in delta-space.
///
/// This structure holds volatility slices for multiple expirations,
/// allowing interpolation across both delta (within each slice) and
/// time (across slices in variance-space).
#[derive(Debug, Clone)]
pub struct DeltaVolSurface {
    /// Slices indexed by expiration
    slices: BTreeMap<NaiveDate, VolSlice>,
    /// Reference spot
    spot: f64,
    /// Surface timestamp
    as_of: DateTime<Utc>,
    /// Symbol
    symbol: String,
    /// Risk-free rate
    risk_free_rate: f64,
}

impl DeltaVolSurface {
    /// Create a new empty surface
    pub fn new(spot: f64, as_of: DateTime<Utc>, symbol: String, risk_free_rate: f64) -> Self {
        Self {
            slices: BTreeMap::new(),
            spot,
            as_of,
            symbol,
            risk_free_rate,
        }
    }

    /// Build from IVSurface (strike-space to delta-space conversion)
    pub fn from_iv_surface(surface: &IVSurface, risk_free_rate: f64) -> Self {
        let as_of = surface.as_of_time();
        let positive = |d| {
            f64::try_from(d)
                .ok()
                .filter(|v: &f64| v.is_finite() && *v > 0.0)
        };
        let Some(spot) = positive(surface.spot_price()) else {
            // No spot, no OTM side and no delta: an empty surface
            return Self::new(0.0, as_of, surface.underlying().to_string(), risk_free_rate);
        };

        // One quote per strike and expiry: a call and a put at the same strike would be two points
        // at the same call-delta with different IVs. Keep the out-of-the-money quote (the put below
        // spot, the call at or above it), the liquid one; fall back to the other type if it is all
        // there is.
        type Quotes = (Option<f64>, Option<f64>); // (call iv, put iv)
        let mut by_expiry: BTreeMap<NaiveDate, BTreeMap<u64, (f64, Quotes)>> = BTreeMap::new();

        for point in surface.points() {
            let Some(strike) = positive(point.strike) else {
                continue;
            };
            if point.iv > 0.0 {
                let quotes = &mut by_expiry
                    .entry(point.expiration)
                    .or_default()
                    .entry(strike.to_bits())
                    .or_insert((strike, (None, None)))
                    .1;
                let slot = if point.is_call {
                    &mut quotes.0
                } else {
                    &mut quotes.1
                };
                slot.get_or_insert(point.iv);
            }
        }
        let by_expiry: BTreeMap<NaiveDate, Vec<(f64, f64)>> = by_expiry
            .into_iter()
            .map(|(exp, strikes)| {
                let points = strikes
                    .into_values()
                    .filter_map(|(strike, (call, put))| {
                        let (otm, other) = if strike >= spot {
                            (call, put)
                        } else {
                            (put, call)
                        };
                        otm.or(other).map(|iv| (strike, iv))
                    })
                    .collect();
                (exp, points)
            })
            .collect();

        // Build slices
        let mut slices = BTreeMap::new();
        for (exp, points) in by_expiry {
            let tte = (exp - as_of.date_naive()).num_days() as f64 / YEAR_DAYS;
            if tte > 0.0 {
                let slice = VolSlice::from_points(&points, spot, tte, risk_free_rate, exp);
                slices.insert(exp, slice);
            }
        }

        Self {
            slices,
            spot,
            as_of,
            symbol: surface.underlying().to_string(),
            risk_free_rate,
        }
    }

    /// Add a slice to the surface
    pub fn add_slice(&mut self, slice: VolSlice) {
        self.slices.insert(slice.expiration(), slice);
    }

    pub fn spot(&self) -> f64 {
        self.spot
    }

    pub fn as_of(&self) -> DateTime<Utc> {
        self.as_of
    }

    pub fn symbol(&self) -> &str {
        &self.symbol
    }

    pub fn risk_free_rate(&self) -> f64 {
        self.risk_free_rate
    }

    /// Get available expirations
    pub fn expirations(&self) -> Vec<NaiveDate> {
        self.slices.keys().copied().collect()
    }

    /// Get a specific slice by expiration
    pub fn slice(&self, expiration: NaiveDate) -> Option<&VolSlice> {
        self.slices.get(&expiration)
    }

    /// Fit SVI to the slice at `expiration`; later reads of that slice use
    /// the fit. Fails when there is no slice there or too few points.
    pub fn fit_svi(&mut self, expiration: NaiveDate) -> Result<(), SVIError> {
        self.slices
            .get_mut(&expiration)
            .ok_or(SVIError::InsufficientData(0))?
            .fit_svi()
    }

    /// Time to expiry in years for a given date
    pub fn tte(&self, expiration: NaiveDate) -> Option<f64> {
        let days = (expiration - self.as_of.date_naive()).num_days();
        if days > 0 {
            Some(days as f64 / YEAR_DAYS)
        } else {
            None
        }
    }

    /// Get IV at target delta and expiration.
    ///
    /// Uses linear interpolation within a slice (by delta) and
    /// linear interpolation in variance-time across expiries.
    pub fn get_iv(&self, delta: f64, expiration: NaiveDate) -> Option<f64> {
        // Exact match
        if let Some(slice) = self.slices.get(&expiration) {
            return slice.get_iv(delta);
        }

        // Find bracketing expiries
        let mut lower: Option<(&NaiveDate, &VolSlice)> = None;
        let mut upper: Option<(&NaiveDate, &VolSlice)> = None;

        for (exp, slice) in &self.slices {
            if *exp <= expiration {
                lower = Some((exp, slice));
            } else if upper.is_none() {
                upper = Some((exp, slice));
                break;
            }
        }

        match (lower, upper) {
            (Some((_, s1)), Some((_, s2))) => {
                // Interpolate in variance-time space
                let var1 = s1.get_total_variance(delta)?;
                let var2 = s2.get_total_variance(delta)?;

                let t1 = s1.tte();
                let t2 = s2.tte();
                let t_target = self.tte(expiration)?;

                // Linear interpolation in variance
                let denom = t2 - t1;
                if denom.abs() < 1e-10 {
                    return Some(s1.get_iv(delta)?);
                }
                let var_target = var1 + (var2 - var1) * (t_target - t1) / denom;

                // Back out IV
                if t_target > 0.0 && var_target >= 0.0 {
                    Some((var_target / t_target).sqrt())
                } else {
                    None
                }
            }
            (Some((_, s)), None) => s.get_iv(delta),
            (None, Some((_, s))) => s.get_iv(delta),
            (None, None) => None,
        }
    }

    /// Get total variance at delta and expiration
    pub fn get_total_variance(&self, delta: f64, expiration: NaiveDate) -> Option<f64> {
        let iv = self.get_iv(delta, expiration)?;
        let tte = self.tte(expiration)?;
        Some(iv * iv * tte)
    }

    /// Get term structure at fixed delta
    ///
    /// Returns (expiration, IV) pairs for all slices.
    pub fn term_structure(&self, delta: f64) -> Vec<(NaiveDate, f64)> {
        self.slices
            .iter()
            .filter_map(|(exp, slice)| slice.get_iv(delta).map(|iv| (*exp, iv)))
            .collect()
    }

    /// Get smile at fixed expiration
    ///
    /// Returns (delta, IV) pairs for the slice.
    pub fn smile(&self, expiration: NaiveDate) -> Option<Vec<(f64, f64)>> {
        let slice = self.slices.get(&expiration)?;
        Some(slice.smile_points().to_vec())
    }

    /// Map option delta to strike at given expiration.
    pub fn delta_to_strike(&self, delta: OptionDelta, expiration: NaiveDate) -> Option<f64> {
        if let Some(slice) = self.slices.get(&expiration) {
            return slice.delta_to_strike(delta);
        }

        // Interpolated expiry: get IV on the call-delta axis, then invert `delta`
        let iv = self.get_iv(delta.as_call_delta(), expiration)?;
        let tte = self.tte(expiration)?;

        if tte <= 0.0 {
            return None;
        }

        delta_to_strike_with_iv(delta, iv, self.spot, tte, self.risk_free_rate)
    }

    /// Compute forward variance between two expiries at a given delta
    ///
    /// Forward variance = Var(T2) - Var(T1) which must be >= 0 for no calendar arbitrage.
    pub fn forward_variance(
        &self,
        delta: f64,
        near_expiry: NaiveDate,
        far_expiry: NaiveDate,
    ) -> Option<f64> {
        let var_near = self.get_total_variance(delta, near_expiry)?;
        let var_far = self.get_total_variance(delta, far_expiry)?;
        Some(var_far - var_near)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;
    use rust_decimal::Decimal;

    fn create_test_surface() -> DeltaVolSurface {
        let now = Utc::now();
        let base_date = now.date_naive();
        let spot = 100.0;
        let rfr = 0.05;

        let mut surface = DeltaVolSurface::new(spot, now, "TEST".to_string(), rfr);

        // Add 30-day slice
        let exp1 = base_date + chrono::Duration::days(30);
        let tte1 = 30.0 / 365.0;
        let slice1 = VolSlice::from_delta_iv_pairs(
            vec![(0.25, 0.35), (0.50, 0.30), (0.75, 0.28)],
            spot,
            tte1,
            rfr,
            exp1,
        );
        surface.add_slice(slice1);

        // Add 60-day slice (lower IV - normal term structure)
        let exp2 = base_date + chrono::Duration::days(60);
        let tte2 = 60.0 / 365.0;
        let slice2 = VolSlice::from_delta_iv_pairs(
            vec![(0.25, 0.32), (0.50, 0.28), (0.75, 0.26)],
            spot,
            tte2,
            rfr,
            exp2,
        );
        surface.add_slice(slice2);

        surface
    }

    #[test]
    fn test_delta_surface_from_iv_surface() {
        let now = Utc::now();
        let base_date = now.date_naive();

        let points = vec![
            crate::iv_surface::IVPoint {
                strike: Decimal::new(95, 0),
                expiration: base_date + chrono::Duration::days(30),
                iv: 0.30,
                timestamp: now,
                underlying_price: Decimal::new(100, 0),
                is_call: true,
                contract_ticker: "TEST250130C95".to_string(),
            },
            crate::iv_surface::IVPoint {
                strike: Decimal::new(100, 0),
                expiration: base_date + chrono::Duration::days(30),
                iv: 0.25,
                timestamp: now,
                underlying_price: Decimal::new(100, 0),
                is_call: true,
                contract_ticker: "TEST250130C100".to_string(),
            },
        ];

        let iv_surface = IVSurface::new(points, "TEST".to_string(), now, Decimal::new(100, 0));

        let delta_surface = DeltaVolSurface::from_iv_surface(&iv_surface, 0.05);

        assert_eq!(delta_surface.symbol(), "TEST");
        assert_eq!(delta_surface.expirations().len(), 1);
    }

    /// A call and a put at one strike both entered one call-delta smile (ADR-free review 2.1):
    /// two points at the same delta with different IVs. The out-of-the-money quote is kept.
    #[test]
    fn from_iv_surface_keeps_one_quote_per_strike_the_out_of_the_money_one() {
        use rust_decimal::Decimal;
        let now = chrono::Utc::now();
        let exp = now.date_naive() + chrono::Duration::days(30);
        let point = |strike: i64, iv: f64, is_call: bool| crate::iv_surface::IVPoint {
            strike: Decimal::new(strike, 0),
            expiration: exp,
            iv,
            timestamp: now,
            underlying_price: Decimal::new(100, 0),
            is_call,
            contract_ticker: format!("T{strike}{}", if is_call { "C" } else { "P" }),
        };
        let surface = IVSurface::new(
            vec![
                point(90, 0.50, true),  // in-the-money call at 90: dropped for the put
                point(90, 0.32, false), // out-of-the-money put at 90: kept
                point(100, 0.25, true), // at the money: the call is kept
                point(100, 0.27, false),
                point(110, 0.28, true), // out-of-the-money call at 110: kept
                point(110, 0.40, false),
            ],
            "TEST".to_string(),
            now,
            Decimal::new(100, 0),
        );

        let delta_surface = DeltaVolSurface::from_iv_surface(&surface, 0.05);
        let slice = delta_surface.slice(exp).unwrap();
        let mut ivs: Vec<f64> = slice.smile_points().iter().map(|p| p.1).collect();
        ivs.sort_by(f64::total_cmp);
        assert_eq!(ivs, vec![0.25, 0.28, 0.32]);
    }

    #[test]
    fn test_delta_surface_get_iv_exact() {
        let surface = create_test_surface();
        let expirations = surface.expirations();
        let exp1 = expirations[0];

        // Get IV at exact expiry and exact delta
        let iv = surface.get_iv(0.50, exp1);
        assert!(iv.is_some());
        assert_relative_eq!(iv.unwrap(), 0.30, epsilon = 1e-6);
    }

    #[test]
    fn test_delta_surface_get_iv_interpolated_time() {
        let surface = create_test_surface();

        // Get IV at 45 days (between exp1 and exp2)
        let base_date = surface.as_of().date_naive();
        let mid_exp = base_date + chrono::Duration::days(45);

        let iv = surface.get_iv(0.50, mid_exp);
        assert!(iv.is_some());

        // Should be between 30-day IV (0.30) and 60-day IV (0.28)
        let iv = iv.unwrap();
        assert!(
            iv > 0.28 && iv < 0.30,
            "IV {} should be between 0.28 and 0.30",
            iv
        );
    }

    #[test]
    fn test_delta_surface_term_structure() {
        let surface = create_test_surface();

        let ts = surface.term_structure(0.50);
        assert_eq!(ts.len(), 2);

        // First expiry should have higher IV (30-day)
        assert_relative_eq!(ts[0].1, 0.30, epsilon = 1e-6);
        // Second expiry should have lower IV (60-day)
        assert_relative_eq!(ts[1].1, 0.28, epsilon = 1e-6);
    }

    #[test]
    fn test_delta_surface_smile() {
        let surface = create_test_surface();
        let expirations = surface.expirations();

        let smile = surface.smile(expirations[0]);
        assert!(smile.is_some());
        assert_eq!(smile.unwrap().len(), 3);
    }

    #[test]
    fn test_delta_surface_delta_to_strike() {
        let surface = create_test_surface();
        let expirations = surface.expirations();
        let exp = expirations[0];

        let strike =
            surface.delta_to_strike(OptionDelta::call(0.50).expect("valid call delta 0.50"), exp);
        assert!(strike.is_some());

        // 50 delta strike should be near spot
        let strike = strike.unwrap();
        assert!(
            (strike - 100.0).abs() < 10.0,
            "50 delta strike {} should be near spot 100.0",
            strike
        );
    }

    #[test]
    fn test_delta_surface_forward_variance() {
        let surface = create_test_surface();
        let expirations = surface.expirations();
        let exp1 = expirations[0]; // 30 days
        let exp2 = expirations[1]; // 60 days

        let fwd_var = surface.forward_variance(0.50, exp1, exp2);
        assert!(fwd_var.is_some());

        // Forward variance should be positive (no calendar arbitrage in test data)
        assert!(
            fwd_var.unwrap() >= 0.0,
            "Forward variance should be non-negative"
        );
    }

    #[test]
    fn test_delta_surface_tte() {
        let surface = create_test_surface();
        let expirations = surface.expirations();

        let tte = surface.tte(expirations[0]);
        assert!(tte.is_some());
        assert_relative_eq!(tte.unwrap(), 30.0 / 365.0, epsilon = 1e-6);
    }

    #[test]
    fn prc01_delta_surface_put_delta_resolves_and_reads_put_wing() {
        let surface = create_test_surface();
        let exp = surface.expirations()[0];
        let k_25 = surface
            .delta_to_strike(
                OptionDelta::put_magnitude(0.25).expect("valid put magnitude 0.25"),
                exp,
            )
            .expect("0.25 put delta strike");
        let k_50 = surface
            .delta_to_strike(
                OptionDelta::put_magnitude(0.50).expect("valid put magnitude 0.50"),
                exp,
            )
            .expect("0.50 put delta strike");
        assert!(k_25 < k_50 && k_25 < surface.spot());
        // Put wing (0.75 call delta) has IV 0.28 in create_test_surface
        let d_25 = crate::bs_delta(
            surface.spot(),
            k_25,
            surface.tte(exp).expect("valid test expiry TTE"),
            0.28,
            false,
            surface.risk_free_rate(),
        );
        assert_relative_eq!(d_25, -0.25, epsilon = 1e-6);
    }

    #[test]
    fn surface_without_a_positive_spot_has_no_slices() {
        let now = Utc::now();
        let point = crate::iv_surface::IVPoint {
            strike: rust_decimal::Decimal::new(100, 0),
            expiration: now.date_naive() + chrono::Duration::days(30),
            iv: 0.30,
            timestamp: now,
            underlying_price: rust_decimal::Decimal::new(100, 0),
            is_call: true,
            contract_ticker: "TEST".to_string(),
        };
        for spot in [
            rust_decimal::Decimal::ZERO,
            rust_decimal::Decimal::new(-100, 0),
        ] {
            let surface = IVSurface::new(vec![point.clone()], "TEST".to_string(), now, spot);
            assert!(DeltaVolSurface::from_iv_surface(&surface, 0.05)
                .expirations()
                .is_empty());
        }
    }
}
