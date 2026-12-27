// Single expiry volatility smile, parameterized by delta

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::black_scholes::bs_delta;
use crate::math_utils::inv_norm_cdf;
use crate::svi::{SVIError, SVIParams};
use crate::svi_fitter::SVIFitter;

/// Validated Black-Scholes option delta with an explicit option-type convention.
///
/// - Calls carry delta in `(0.0, 1.0)`.
/// - Puts carry signed delta in `(-1.0, 0.0)`.
///
/// [`OptionDelta::as_call_delta`] converts either side onto the call-delta axis
/// `(0.0, 1.0)` used to index [`VolSlice`] smiles and invert `N(d1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OptionDelta {
    /// Call delta in `(0.0, 1.0)`
    Call(f64),
    /// Signed put delta in `(-1.0, 0.0)`
    Put(f64),
}

impl OptionDelta {
    /// Construct a validated call delta in `(0.0, 1.0)`.
    pub fn call(delta: f64) -> Option<Self> {
        (delta.is_finite() && delta > 0.0 && delta < 1.0).then_some(Self::Call(delta))
    }

    /// Construct a validated signed put delta in `(-1.0, 0.0)`.
    pub fn put_signed(delta: f64) -> Option<Self> {
        (delta.is_finite() && delta > -1.0 && delta < 0.0).then_some(Self::Put(delta))
    }

    /// Construct a validated put delta from an unsigned magnitude in `(0.0, 1.0)`.
    pub fn put_magnitude(abs_delta: f64) -> Option<Self> {
        (abs_delta.is_finite() && abs_delta > 0.0 && abs_delta < 1.0)
            .then_some(Self::Put(-abs_delta))
    }

    /// Construct from an unsigned delta magnitude in `(0.0, 1.0)` and option side.
    pub fn from_magnitude(abs_delta: f64, is_call: bool) -> Option<Self> {
        if is_call {
            Self::call(abs_delta)
        } else {
            Self::put_magnitude(abs_delta)
        }
    }

    /// Construct from a signed Black-Scholes delta and option side.
    pub fn from_signed(delta: f64, is_call: bool) -> Option<Self> {
        if is_call {
            Self::call(delta)
        } else {
            Self::put_signed(delta)
        }
    }

    /// Equivalent call-delta coordinate `N(d1)` in `(0.0, 1.0)`.
    ///
    /// For calls: `N(d1) = Δ_call`. For puts: `N(d1) = 1 + Δ_put`.
    pub fn as_call_delta(self) -> f64 {
        match self {
            Self::Call(d) => d,
            Self::Put(d) => 1.0 + d,
        }
    }

    /// Signed Black-Scholes delta (`(0, 1)` for calls, `(-1, 0)` for puts).
    pub fn signed_value(self) -> f64 {
        match self {
            Self::Call(d) | Self::Put(d) => d,
        }
    }

    /// Unsigned delta magnitude in `(0.0, 1.0)`.
    pub fn magnitude(self) -> f64 {
        self.signed_value().abs()
    }

    /// Whether this delta refers to a call option.
    pub fn is_call(self) -> bool {
        matches!(self, Self::Call(_))
    }
}

/// Interpolation mode for volatility slices
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterpolationMode {
    /// Linear interpolation in delta-space (M1 default)
    #[default]
    Linear,
    /// SVI parametric fit (M2)
    #[serde(rename = "svi")]
    SVI,
}

impl InterpolationMode {
    pub fn from_string(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "svi" => Self::SVI,
            _ => Self::Linear,
        }
    }
}

/// A single expiry's volatility smile, parameterized by delta.
///
/// This structure represents the IV smile for a single expiration date,
/// indexed by Black-Scholes delta rather than strike price. This is
/// particularly useful for sticky-delta modeling around earnings events.
///
/// Supports multiple interpolation modes:
/// - Linear: Simple linear interpolation between delta points (M1 default)
/// - SVI: Parametric SVI fit for smoother extrapolation (M2 opt-in)
#[derive(Debug, Clone)]
pub struct VolSlice {
    /// Expiration date
    expiration: NaiveDate,
    /// Time to expiry in years
    tte: f64,
    /// Delta → IV mapping, sorted by delta ascending
    /// Uses Vec instead of BTreeMap to avoid OrderedFloat dependency
    smile: Vec<(f64, f64)>,
    /// Reference spot price
    spot: f64,
    /// Risk-free rate used for delta calculations
    risk_free_rate: f64,
    /// Forward price for log-moneyness calculations (SVI)
    forward: f64,
    /// Interpolation mode
    mode: InterpolationMode,
    /// SVI parameters (if fitted)
    svi_params: Option<SVIParams>,
}

impl VolSlice {
    /// Build from market data points (strike, iv) pairs
    /// Converts strike-space quotes to delta-space by computing Black-Scholes delta.
    pub fn from_points(
        points: &[(f64, f64)], // (strike, iv) pairs
        spot: f64,
        tte: f64,
        risk_free_rate: f64,
        expiration: NaiveDate,
    ) -> Self {
        let valid_inputs = spot.is_finite()
            && spot > 0.0
            && tte.is_finite()
            && tte > 0.0
            && risk_free_rate.is_finite();
        let mut smile: Vec<(f64, f64)> = if valid_inputs {
            points
                .iter()
                .filter_map(|&(strike, iv)| {
                    if !(iv.is_finite() && iv > 0.0 && strike.is_finite() && strike > 0.0) {
                        return None;
                    }
                    // Compute call delta for this strike/iv
                    let delta = bs_delta(spot, strike, tte, iv, true, risk_free_rate);
                    (delta.is_finite() && delta > 0.0 && delta < 1.0).then_some((delta, iv))
                })
                .collect()
        } else {
            Vec::new()
        };

        // Sort by delta
        smile.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        // Forward price: F = S * e^(r*T)
        let forward = spot * (risk_free_rate * tte).exp();

        Self {
            expiration,
            tte,
            smile,
            spot,
            risk_free_rate,
            forward,
            mode: InterpolationMode::Linear,
            svi_params: None,
        }
    }

    /// Create from pre-computed delta-iv pairs
    pub fn from_delta_iv_pairs(
        pairs: Vec<(f64, f64)>,
        spot: f64,
        tte: f64,
        risk_free_rate: f64,
        expiration: NaiveDate,
    ) -> Self {
        let mut smile = pairs;
        smile.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        // Forward price: F = S * e^(r*T)
        let forward = spot * (risk_free_rate * tte).exp();

        Self {
            expiration,
            tte,
            smile,
            spot,
            risk_free_rate,
            forward,
            mode: InterpolationMode::Linear,
            svi_params: None,
        }
    }

    /// Set interpolation mode
    pub fn with_mode(mut self, mode: InterpolationMode) -> Self {
        self.mode = mode;
        self
    }

    /// Get the current interpolation mode
    pub fn mode(&self) -> InterpolationMode {
        self.mode
    }

    /// Get SVI parameters if fitted
    pub fn svi_params(&self) -> Option<&SVIParams> {
        self.svi_params.as_ref()
    }

    /// Fit SVI parameters to the smile data
    ///
    /// Converts (delta, iv) pairs to (log_moneyness, total_variance) and fits SVI.
    /// After fitting, the slice will use SVI interpolation.
    pub fn fit_svi(&mut self) -> Result<(), SVIError> {
        if self.smile.len() < 5 {
            return Err(SVIError::InsufficientData(self.smile.len()));
        }
        if !(self.forward.is_finite()
            && self.forward > 0.0
            && self.tte.is_finite()
            && self.tte > 0.0)
        {
            return Err(SVIError::InvalidParams(format!(
                "forward ({}) and tte ({}) must be finite and positive",
                self.forward, self.tte
            )));
        }

        // Convert each raw (delta, iv) directly to (log_moneyness, total_variance)
        // using the point's own IV rather than re-interpolating.
        let data: Vec<(f64, f64)> = self
            .smile
            .iter()
            .filter_map(|&(delta, iv)| {
                let opt_delta = OptionDelta::call(delta)?;
                let strike = delta_to_strike_with_iv(
                    opt_delta,
                    iv,
                    self.spot,
                    self.tte,
                    self.risk_free_rate,
                )?;
                let k = (strike / self.forward).ln();
                let w = iv * iv * self.tte;
                (k.is_finite() && w.is_finite() && w > 0.0).then_some((k, w))
            })
            .collect();

        if data.len() < 5 {
            return Err(SVIError::InsufficientData(data.len()));
        }

        let fitter = SVIFitter::new();
        self.svi_params = Some(fitter.fit(&data)?);
        self.mode = InterpolationMode::SVI;

        Ok(())
    }

    pub fn expiration(&self) -> NaiveDate {
        self.expiration
    }

    pub fn tte(&self) -> f64 {
        self.tte
    }

    pub fn spot(&self) -> f64 {
        self.spot
    }

    pub fn risk_free_rate(&self) -> f64 {
        self.risk_free_rate
    }

    /// Get the raw smile data (delta, iv) pairs
    pub fn smile_points(&self) -> &[(f64, f64)] {
        &self.smile
    }

    /// Interpolate IV at a target delta
    ///
    /// Uses the configured interpolation mode (Linear or SVI).
    ///
    /// # Arguments
    /// * `target_delta` - The call delta to interpolate at (0 to 1)
    ///
    /// # Returns
    /// The interpolated IV, or None if the slice is empty
    pub fn get_iv(&self, target_delta: f64) -> Option<f64> {
        match self.mode {
            InterpolationMode::Linear => self.linear_interp(target_delta),
            InterpolationMode::SVI => self.svi_interp(target_delta),
        }
    }

    /// Linear interpolation in delta-space (M1)
    fn linear_interp(&self, target_delta: f64) -> Option<f64> {
        if !target_delta.is_finite() || self.smile.is_empty() {
            return None;
        }

        // Find bracketing points
        let mut lower: Option<(f64, f64)> = None;
        let mut upper: Option<(f64, f64)> = None;

        for &(delta, iv) in &self.smile {
            if delta <= target_delta {
                lower = Some((delta, iv));
            } else if upper.is_none() {
                upper = Some((delta, iv));
                break;
            }
        }

        match (lower, upper) {
            (Some((d1, iv1)), Some((d2, iv2))) => {
                let denom = d2 - d1;
                if denom.abs() < 1e-12 {
                    return Some(iv1);
                }
                // Linear interpolation
                let weight = (target_delta - d1) / denom;
                Some(iv1 + weight * (iv2 - iv1))
            }
            (Some((_, iv)), None) => Some(iv), // Extrapolate flat (use highest delta point)
            (None, Some((_, iv))) => Some(iv), // Extrapolate flat (use lowest delta point)
            (None, None) => None,
        }
    }

    /// Evaluate SVI implied volatility at log-moneyness `k`, returning `None`
    /// when total variance or inputs are non-finite or non-positive.
    fn svi_iv_at_log_moneyness(&self, params: &SVIParams, k: f64) -> Option<f64> {
        if !(k.is_finite() && self.tte.is_finite() && self.tte > 0.0) {
            return None;
        }
        let w = params.total_variance(k);
        if !(w.is_finite() && w > 0.0) {
            return None;
        }
        let iv = (w / self.tte).sqrt();
        (iv.is_finite() && iv > 0.0).then_some(iv)
    }

    /// Solve `g(k) = -k + 0.5 * w(k) - N^-1(call_delta) * sqrt(w(k)) = 0`
    /// so that the SVI strike and IV satisfy `bs_delta(S, K, T, iv(k)) = call_delta`.
    fn svi_log_moneyness_for_call_delta(&self, params: &SVIParams, call_delta: f64) -> Option<f64> {
        if !(call_delta.is_finite()
            && call_delta > 0.0
            && call_delta < 1.0
            && self.tte.is_finite()
            && self.tte > 0.0
            && self.forward.is_finite()
            && self.forward > 0.0)
        {
            return None;
        }
        let z = inv_norm_cdf(call_delta);
        if !z.is_finite() {
            return None;
        }

        let eval_g = |k: f64| -> Option<f64> {
            let w = params.total_variance(k);
            if !(w.is_finite() && w > 0.0) {
                return None;
            }
            let val = -k + 0.5 * w - z * w.sqrt();
            val.is_finite().then_some(val)
        };

        let w0 = params.total_variance(0.0);
        let (k0, g0) = if w0.is_finite() && w0 > 0.0 {
            let guess = -z * w0.sqrt() + 0.5 * w0;
            match eval_g(guess) {
                Some(g) => (guess, g),
                None => (params.m, eval_g(params.m)?),
            }
        } else {
            (params.m, eval_g(params.m)?)
        };

        if g0.abs() < 1e-12 {
            let strike = self.forward * k0.exp();
            return (strike.is_finite() && strike > 0.0).then_some(k0);
        }

        // Bracket outward from k0 while keeping the nearest valid bracket edge.
        let (mut lo, mut hi) = if g0 > 0.0 {
            let mut prev = k0;
            let mut step = 0.05;
            let mut offset = step;
            let mut found = None;
            while offset <= 10.0 {
                let cand = k0 + offset;
                let g = eval_g(cand)?;
                if g <= 0.0 {
                    found = Some((prev, cand));
                    break;
                }
                prev = cand;
                step *= 1.5;
                offset += step;
            }
            found?
        } else {
            let mut prev = k0;
            let mut step = 0.05;
            let mut offset = step;
            let mut found = None;
            while offset <= 10.0 {
                let cand = k0 - offset;
                let g = eval_g(cand)?;
                if g >= 0.0 {
                    found = Some((cand, prev));
                    break;
                }
                prev = cand;
                step *= 1.5;
                offset += step;
            }
            found?
        };

        let k_star = if eval_g(lo).is_some_and(|g| g.abs() < 1e-12) {
            lo
        } else if eval_g(hi).is_some_and(|g| g.abs() < 1e-12) {
            hi
        } else {
            if lo > hi {
                std::mem::swap(&mut lo, &mut hi);
            }
            let mut convergency = roots::SimpleConvergency {
                eps: 1e-10,
                max_iter: 100,
            };
            roots::find_root_brent(lo, hi, |k| eval_g(k).unwrap_or(f64::NAN), &mut convergency)
                .ok()?
        };

        if !k_star.is_finite() || !eval_g(k_star).is_some_and(|g| g.abs() < 1e-6) {
            return None;
        }
        self.svi_iv_at_log_moneyness(params, k_star)?;
        let strike = self.forward * k_star.exp();
        (strike.is_finite() && strike > 0.0).then_some(k_star)
    }

    /// SVI interpolation via self-consistent parametric delta inversion (M2)
    fn svi_interp(&self, target_delta: f64) -> Option<f64> {
        let params = self.svi_params.as_ref()?;
        let k = self.svi_log_moneyness_for_call_delta(params, target_delta)?;
        self.svi_iv_at_log_moneyness(params, k)
    }

    /// Get total variance at a delta (for time interpolation)
    ///
    /// Total variance = σ² × τ, which is additive in time and
    /// preferred for interpolation in the term structure.
    pub fn get_total_variance(&self, delta: f64) -> Option<f64> {
        self.get_iv(delta).map(|iv| iv * iv * self.tte)
    }

    /// Map option delta back to strike.
    ///
    /// Indexes the call-delta smile using `delta.as_call_delta()` (so a -0.25
    /// put reads the 0.75 call-delta wing) and honors `self.mode`.
    pub fn delta_to_strike(&self, delta: OptionDelta) -> Option<f64> {
        match self.mode {
            InterpolationMode::Linear => {
                let iv = self.linear_interp(delta.as_call_delta())?;
                delta_to_strike_with_iv(delta, iv, self.spot, self.tte, self.risk_free_rate)
            }
            InterpolationMode::SVI => {
                let params = self.svi_params.as_ref()?;
                let k = self.svi_log_moneyness_for_call_delta(params, delta.as_call_delta())?;
                let strike = self.forward * k.exp();
                (strike.is_finite() && strike > 0.0).then_some(strike)
            }
        }
    }

    /// Get IV at a specific strike (honors `self.mode`).
    ///
    /// Used by strike-space selection model to compare IVs at the same strike.
    pub fn get_iv_at_strike(&self, target_strike: f64) -> Option<f64> {
        if !target_strike.is_finite() || target_strike <= 0.0 {
            return None;
        }
        match self.mode {
            InterpolationMode::Linear => self.linear_iv_at_strike(target_strike),
            InterpolationMode::SVI => {
                let params = self.svi_params.as_ref()?;
                if !(self.forward.is_finite() && self.forward > 0.0) {
                    return None;
                }
                let k = (target_strike / self.forward).ln();
                self.svi_iv_at_log_moneyness(params, k)
            }
        }
    }

    fn linear_iv_at_strike(&self, target_strike: f64) -> Option<f64> {
        if self.smile.is_empty() {
            return None;
        }

        // Convert delta-space smile to strike-space
        // For each (delta, iv) point, compute corresponding strike
        let mut strike_iv_pairs: Vec<(f64, f64)> = self
            .smile
            .iter()
            .filter_map(|&(delta, iv)| {
                // Compute strike for this call delta using this IV
                let strike = delta_to_strike_with_iv(
                    OptionDelta::call(delta)?,
                    iv,
                    self.spot,
                    self.tte,
                    self.risk_free_rate,
                )?;
                Some((strike, iv))
            })
            .collect();

        if strike_iv_pairs.is_empty() {
            return None;
        }

        // Sort by strike
        strike_iv_pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        // Find bracketing points
        let mut lower: Option<(f64, f64)> = None;
        let mut upper: Option<(f64, f64)> = None;

        for &(strike, iv) in &strike_iv_pairs {
            if strike <= target_strike {
                lower = Some((strike, iv));
            } else if upper.is_none() {
                upper = Some((strike, iv));
                break;
            }
        }

        // Interpolate in strike-space
        match (lower, upper) {
            (Some((k1, iv1)), Some((k2, iv2))) => {
                let denom = k2 - k1;
                if denom.abs() < 1e-12 {
                    return Some(iv1);
                }
                // Linear interpolation
                let weight = (target_strike - k1) / denom;
                Some(iv1 + weight * (iv2 - iv1))
            }
            (Some((_, iv)), None) => Some(iv), // Extrapolate flat (use highest strike)
            (None, Some((_, iv))) => Some(iv), // Extrapolate flat (use lowest strike)
            (None, None) => None,
        }
    }
}

/// Convert option delta to strike using Black-Scholes inversion.
///
/// For calls: `N(d1) = Δ_call`.
/// For puts: `N(d1) = 1 + Δ_put = delta.as_call_delta()`.
/// `d1 = [ln(S/K) + (r + σ²/2)T] / (σ√T)`
/// `K = S * exp(-(d1 * σ√T - (r + σ²/2)T))`
pub fn delta_to_strike_with_iv(
    delta: OptionDelta,
    iv: f64,
    spot: f64,
    tte: f64,
    risk_free_rate: f64,
) -> Option<f64> {
    // Written so that NaN fails too: `iv <= 0.0` is false for a NaN IV,
    // which then reached strike selection and panicked (RS-5.4)
    if !(iv.is_finite()
        && iv > 0.0
        && tte.is_finite()
        && tte > 0.0
        && spot.is_finite()
        && spot > 0.0
        && risk_free_rate.is_finite())
    {
        return None;
    }

    let d1 = inv_norm_cdf(delta.as_call_delta());
    if !d1.is_finite() {
        return None;
    }

    let sqrt_t = tte.sqrt();
    let exponent = -(d1 * iv * sqrt_t - (risk_free_rate + 0.5 * iv * iv) * tte);

    let strike = spot * exponent.exp();
    (strike.is_finite() && strike > 0.0).then_some(strike)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_to_strike_rejects_nan_iv() {
        assert_eq!(
            delta_to_strike_with_iv(
                OptionDelta::call(0.5).expect("valid call delta 0.5"),
                f64::NAN,
                100.0,
                0.1,
                0.05
            ),
            None
        );
        assert_eq!(
            delta_to_strike_with_iv(
                OptionDelta::call(0.5).expect("valid call delta 0.5"),
                f64::INFINITY,
                100.0,
                0.1,
                0.05
            ),
            None
        );
        assert_eq!(OptionDelta::call(f64::NAN), None);
        assert_eq!(OptionDelta::call(0.0), None);
        assert_eq!(OptionDelta::call(1.0), None);
        assert_eq!(OptionDelta::put_magnitude(0.0), None);
        assert_eq!(OptionDelta::put_magnitude(1.0), None);
        assert_eq!(OptionDelta::put_signed(0.25), None);
        assert_eq!(OptionDelta::put_signed(-1.0), None);
        assert!(delta_to_strike_with_iv(
            OptionDelta::call(0.5).expect("valid call delta 0.5"),
            0.40,
            100.0,
            0.1,
            0.05
        )
        .is_some());
    }
    use approx::assert_relative_eq;

    fn create_test_slice() -> VolSlice {
        // Create a simple smile with 5 points
        let spot = 100.0;
        let tte = 30.0 / 365.0;
        let rfr = 0.05;
        let expiration = NaiveDate::from_ymd_opt(2025, 7, 20).unwrap();

        // Typical smile: higher IV for OTM puts (low delta), lower for ATM
        let points = vec![
            (90.0, 0.35),  // OTM put → low call delta
            (95.0, 0.30),  // Slightly OTM put
            (100.0, 0.25), // ATM
            (105.0, 0.28), // Slightly OTM call
            (110.0, 0.32), // OTM call → high call delta
        ];

        VolSlice::from_points(&points, spot, tte, rfr, expiration)
    }

    #[test]
    fn test_vol_slice_from_points() {
        let slice = create_test_slice();

        // Should have 5 points
        assert_eq!(slice.smile_points().len(), 5);

        // Points should be sorted by delta
        let points = slice.smile_points();
        for i in 1..points.len() {
            assert!(
                points[i].0 >= points[i - 1].0,
                "Smile should be sorted by delta"
            );
        }
    }

    #[test]
    fn test_vol_slice_get_iv_exact() {
        let slice = create_test_slice();

        // Get IV at one of the existing deltas
        let points = slice.smile_points();
        let (delta, expected_iv) = points[2]; // Middle point

        let iv = slice.get_iv(delta);
        assert!(iv.is_some());
        assert_relative_eq!(iv.unwrap(), expected_iv, epsilon = 1e-10);
    }

    #[test]
    fn test_vol_slice_get_iv_interpolated() {
        let spot = 100.0;
        let tte = 30.0 / 365.0;
        let rfr = 0.05;
        let expiration = NaiveDate::from_ymd_opt(2025, 7, 20).unwrap();

        // Create simple two-point smile for predictable interpolation
        let pairs = vec![(0.25, 0.30), (0.75, 0.20)];
        let slice = VolSlice::from_delta_iv_pairs(pairs, spot, tte, rfr, expiration);

        // Interpolate at midpoint
        let iv = slice.get_iv(0.50);
        assert!(iv.is_some());
        assert_relative_eq!(iv.unwrap(), 0.25, epsilon = 1e-10);
    }

    #[test]
    fn test_vol_slice_get_iv_extrapolate_flat() {
        let spot = 100.0;
        let tte = 30.0 / 365.0;
        let rfr = 0.05;
        let expiration = NaiveDate::from_ymd_opt(2025, 7, 20).unwrap();

        let pairs = vec![(0.25, 0.30), (0.75, 0.20)];
        let slice = VolSlice::from_delta_iv_pairs(pairs, spot, tte, rfr, expiration);

        // Below range: should extrapolate flat using lowest point
        let iv_low = slice.get_iv(0.10);
        assert!(iv_low.is_some());
        assert_relative_eq!(iv_low.unwrap(), 0.30, epsilon = 1e-10);

        // Above range: should extrapolate flat using highest point
        let iv_high = slice.get_iv(0.90);
        assert!(iv_high.is_some());
        assert_relative_eq!(iv_high.unwrap(), 0.20, epsilon = 1e-10);
    }

    #[test]
    fn test_vol_slice_total_variance() {
        let spot = 100.0;
        let tte = 0.25; // 3 months
        let rfr = 0.05;
        let expiration = NaiveDate::from_ymd_opt(2025, 7, 20).unwrap();

        let pairs = vec![(0.50, 0.20)];
        let slice = VolSlice::from_delta_iv_pairs(pairs, spot, tte, rfr, expiration);

        let var = slice.get_total_variance(0.50);
        assert!(var.is_some());
        // IV = 0.20, tte = 0.25, so total var = 0.20^2 * 0.25 = 0.01
        assert_relative_eq!(var.unwrap(), 0.01, epsilon = 1e-10);
    }

    #[test]
    fn test_vol_slice_delta_to_strike_roundtrip() {
        let spot = 100.0;
        let tte = 30.0 / 365.0;
        let rfr = 0.05;
        let expiration = NaiveDate::from_ymd_opt(2025, 7, 20).unwrap();

        // ATM point
        let pairs = vec![(0.50, 0.25)];
        let slice = VolSlice::from_delta_iv_pairs(pairs, spot, tte, rfr, expiration);

        // Convert delta to strike
        let strike = slice.delta_to_strike(OptionDelta::call(0.50).expect("valid call delta 0.50"));
        assert!(strike.is_some());

        let strike = strike.unwrap();
        // For 50 delta, strike should be close to spot (slightly adjusted for drift)
        assert!(
            (strike - spot).abs() < 5.0,
            "50 delta strike {} should be near spot {}",
            strike,
            spot
        );
    }

    #[test]
    fn test_vol_slice_empty() {
        let expiration = NaiveDate::from_ymd_opt(2025, 7, 20).unwrap();
        let slice = VolSlice::from_points(&[], 100.0, 0.1, 0.05, expiration);

        assert!(slice.get_iv(0.50).is_none());
        assert!(slice.get_total_variance(0.50).is_none());
        assert!(slice
            .delta_to_strike(OptionDelta::call(0.50).expect("valid call delta 0.50"))
            .is_none());
    }

    #[test]
    fn test_delta_to_strike_with_iv() {
        let spot = 100.0;
        let tte = 0.25;
        let rfr = 0.05;
        let iv = 0.20;

        // Test call delta to strike
        let strike = delta_to_strike_with_iv(
            OptionDelta::call(0.50).expect("valid call delta 0.50"),
            iv,
            spot,
            tte,
            rfr,
        );
        assert!(strike.is_some());
        let strike = strike.unwrap();

        // Verify by computing delta of resulting strike
        let computed_delta = bs_delta(spot, strike, tte, iv, true, rfr);
        assert_relative_eq!(computed_delta, 0.50, epsilon = 0.01);
    }

    #[test]
    fn test_delta_to_strike_with_iv_put() {
        let spot = 100.0;
        let tte = 0.25;
        let rfr = 0.05;
        let iv = 0.20;

        // -0.25 delta put
        let strike = delta_to_strike_with_iv(
            OptionDelta::put_signed(-0.25).expect("valid signed put delta -0.25"),
            iv,
            spot,
            tte,
            rfr,
        );
        assert!(strike.is_some());
        let strike = strike.unwrap();

        // Put strike should be below spot for OTM put
        assert!(
            strike < spot,
            "OTM put strike {} should be below spot {}",
            strike,
            spot
        );

        // Verify by computing delta of resulting strike
        let computed_delta = bs_delta(spot, strike, tte, iv, false, rfr);
        assert_relative_eq!(computed_delta, -0.25, epsilon = 0.02);
    }

    #[test]
    fn test_vol_slice_get_iv_at_strike_exact() {
        let spot = 100.0;
        let tte = 30.0 / 365.0;
        let rfr = 0.05;
        let expiration = NaiveDate::from_ymd_opt(2025, 7, 20).unwrap();

        // Create smile with known delta-IV pairs
        let pairs = vec![
            (0.25, 0.35), // Low delta (OTM put) → high IV
            (0.50, 0.25), // ATM → medium IV
            (0.75, 0.30), // High delta (ITM call) → slightly higher IV
        ];
        let slice = VolSlice::from_delta_iv_pairs(pairs, spot, tte, rfr, expiration);

        // Get strike for 50 delta
        let strike_50d = slice
            .delta_to_strike(OptionDelta::call(0.50).expect("valid call delta 0.50"))
            .expect("valid test delta_to_strike");

        // Get IV at that strike - should match original IV
        let iv_at_strike = slice.get_iv_at_strike(strike_50d);
        assert!(iv_at_strike.is_some());
        assert_relative_eq!(iv_at_strike.unwrap(), 0.25, epsilon = 0.01);
    }

    #[test]
    fn test_vol_slice_get_iv_at_strike_interpolated() {
        let spot = 100.0;
        let tte = 30.0 / 365.0;
        let rfr = 0.05;
        let expiration = NaiveDate::from_ymd_opt(2025, 7, 20).unwrap();

        // Create smile with known delta-IV pairs
        let pairs = vec![(0.25, 0.35), (0.75, 0.25)];
        let slice = VolSlice::from_delta_iv_pairs(pairs, spot, tte, rfr, expiration);

        // Get strikes for the delta points
        let strike_25d = slice
            .delta_to_strike(OptionDelta::call(0.25).expect("valid call delta 0.25"))
            .expect("valid test delta_to_strike");
        let strike_75d = slice
            .delta_to_strike(OptionDelta::call(0.75).expect("valid call delta 0.75"))
            .expect("valid test delta_to_strike");

        // Get IV at a strike between them
        let mid_strike = (strike_25d + strike_75d) / 2.0;
        let iv_at_mid = slice.get_iv_at_strike(mid_strike);
        assert!(iv_at_mid.is_some());

        // Should be between 0.25 and 0.35
        let iv = iv_at_mid.unwrap();
        assert!(
            iv >= 0.24 && iv <= 0.36,
            "IV {} should be in range [0.24, 0.36]",
            iv
        );
    }

    #[test]
    fn test_vol_slice_get_iv_at_strike_extrapolate() {
        let spot = 100.0;
        let tte = 30.0 / 365.0;
        let rfr = 0.05;
        let expiration = NaiveDate::from_ymd_opt(2025, 7, 20).unwrap();

        let pairs = vec![
            (0.40, 0.30), // Lower delta (OTM call) → higher strike
            (0.60, 0.25), // Higher delta (ITM call) → lower strike
        ];
        let slice = VolSlice::from_delta_iv_pairs(pairs, spot, tte, rfr, expiration);

        // Get strike range
        let strike_40d = slice
            .delta_to_strike(OptionDelta::call(0.40).expect("valid call delta 0.40"))
            .expect("valid test delta_to_strike"); // Higher strike
        let strike_60d = slice
            .delta_to_strike(OptionDelta::call(0.60).expect("valid call delta 0.60"))
            .expect("valid test delta_to_strike"); // Lower strike

        // Note: For calls, delta 0.60 gives LOWER strike than delta 0.40
        let min_strike = strike_60d.min(strike_40d);
        let max_strike = strike_60d.max(strike_40d);

        // Below range: should use lowest strike's IV (flat extrapolation)
        // Lowest strike is from delta 0.60 → IV 0.25
        let very_low_strike = min_strike - 20.0;
        let iv_low = slice.get_iv_at_strike(very_low_strike);
        assert!(iv_low.is_some());
        assert_relative_eq!(iv_low.unwrap(), 0.25, epsilon = 0.01);

        // Above range: should use highest strike's IV (flat extrapolation)
        // Highest strike is from delta 0.40 → IV 0.30
        let very_high_strike = max_strike + 20.0;
        let iv_high = slice.get_iv_at_strike(very_high_strike);
        assert!(iv_high.is_some());
        assert_relative_eq!(iv_high.unwrap(), 0.30, epsilon = 0.01);
    }

    #[test]
    fn test_vol_slice_get_iv_at_strike_empty() {
        let expiration = NaiveDate::from_ymd_opt(2025, 7, 20).unwrap();
        let slice = VolSlice::from_points(&[], 100.0, 0.1, 0.05, expiration);

        assert!(slice.get_iv_at_strike(100.0).is_none());
    }

    #[test]
    fn prc01_put_delta_to_strike_resolves_and_reads_put_wing_iv() {
        let spot = 100.0;
        let tte = 30.0 / 365.0;
        let rfr = 0.05;
        let exp = NaiveDate::from_ymd_opt(2025, 7, 20).expect("valid test timestamp");
        // Skewed smile indexed by call delta: 0.25 call delta (OTM call) = 0.22,
        // 0.50 call delta (ATM) = 0.30, 0.75 call delta (OTM 25d put) = 0.45.
        let slice = VolSlice::from_delta_iv_pairs(
            vec![(0.25, 0.22), (0.50, 0.30), (0.75, 0.45)],
            spot,
            tte,
            rfr,
            exp,
        );

        let put_25 = OptionDelta::put_magnitude(0.25).expect("valid put magnitude 0.25");
        let put_50 = OptionDelta::put_magnitude(0.50).expect("valid put magnitude 0.50");
        let k_25 = slice.delta_to_strike(put_25).expect("0.25 put strike");
        let k_50 = slice.delta_to_strike(put_50).expect("0.50 put strike");
        assert!(k_25 < k_50 && k_25 < spot);

        let d_25 = bs_delta(spot, k_25, tte, 0.45, false, rfr);
        assert_relative_eq!(d_25, -0.25, epsilon = 1e-6);
        let d_50 = bs_delta(spot, k_50, tte, 0.30, false, rfr);
        assert_relative_eq!(d_50, -0.50, epsilon = 1e-6);

        assert_eq!(
            slice.delta_to_strike(
                OptionDelta::put_signed(-0.25).expect("valid signed put delta -0.25")
            ),
            Some(k_25)
        );
    }

    #[test]
    fn prc02_svi_get_iv_at_strike_uses_svi_curve_not_linear_chord() {
        let spot = 100.0_f64;
        let tte = 30.0 / 365.0;
        let rfr = 0.05_f64;
        let forward = spot * (rfr * tte).exp();
        let exp = NaiveDate::from_ymd_opt(2025, 7, 20).expect("valid test timestamp");
        let true_svi = SVIParams::new(0.004, 0.06, -0.35, 0.0, 0.06);
        let points: Vec<(f64, f64)> = [70.0_f64, 80.0, 90.0, 110.0, 120.0, 130.0]
            .into_iter()
            .map(|k| (k, true_svi.iv((k / forward).ln(), tte)))
            .collect();

        let linear = VolSlice::from_points(&points, spot, tte, rfr, exp);
        let mut svi = linear.clone();
        svi.fit_svi().expect("SVI fit should succeed");

        let iv_lin = linear
            .get_iv_at_strike(100.0)
            .expect("valid test IV at strike");
        let iv_svi = svi
            .get_iv_at_strike(100.0)
            .expect("valid test IV at strike");
        assert!(
            (iv_svi - iv_lin).abs() > 1e-3,
            "SVI get_iv_at_strike should differ from linear chord: svi={iv_svi}, lin={iv_lin}"
        );

        let unfitted = linear.with_mode(InterpolationMode::SVI);
        assert!(unfitted.get_iv(0.50).is_none());
        assert!(unfitted.get_iv_at_strike(100.0).is_none());
    }

    #[test]
    fn prc02_svi_delta_and_strike_reads_are_self_consistent() {
        let spot = 100.0_f64;
        let tte = 30.0 / 365.0;
        let rfr = 0.05_f64;
        let forward = spot * (rfr * tte).exp();
        let exp = NaiveDate::from_ymd_opt(2025, 7, 20).expect("valid test timestamp");
        let true_svi = SVIParams::new(0.004, 0.06, -0.35, 0.0, 0.06);
        let points: Vec<(f64, f64)> = [70.0_f64, 80.0, 90.0, 110.0, 120.0, 130.0]
            .into_iter()
            .map(|k| (k, true_svi.iv((k / forward).ln(), tte)))
            .collect();

        let mut svi = VolSlice::from_points(&points, spot, tte, rfr, exp);
        svi.fit_svi().expect("SVI fit should succeed");

        for d in [
            OptionDelta::call(0.25).expect("valid call delta 0.25"),
            OptionDelta::call(0.50).expect("valid call delta 0.50"),
            OptionDelta::put_magnitude(0.25).expect("valid put magnitude 0.25"),
            OptionDelta::put_magnitude(0.50).expect("valid put magnitude 0.50"),
        ] {
            let k = svi.delta_to_strike(d).expect("SVI delta_to_strike");
            let iv_d = svi.get_iv(d.as_call_delta()).expect("SVI get_iv");
            let iv_k = svi.get_iv_at_strike(k).expect("SVI get_iv_at_strike");
            assert_relative_eq!(iv_d, iv_k, epsilon = 1e-6);
            let realized = bs_delta(spot, k, tte, iv_k, d.is_call(), rfr);
            assert_relative_eq!(realized, d.signed_value(), epsilon = 1e-6);
        }
    }
}
