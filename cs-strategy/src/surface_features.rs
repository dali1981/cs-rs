//! Organic entry-time IV surface feature extraction.

use chrono::{DateTime, NaiveDate, Utc};
use cs_analytics::{DeltaVolSurface, IVSurface, VolSlice};
use cs_domain::value_objects::{SpotPrice, SurfaceFeatureSnapshot};

/// Default risk-free rate for delta-space volatility surface construction.
pub const DEFAULT_RISK_FREE_RATE: f64 = 0.05;

fn finite_positive(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite() && *x > 0.0)
}

pub(crate) fn slice_covers_delta(slice: &VolSlice, target: f64) -> bool {
    if !target.is_finite() {
        return false;
    }
    let pts = slice.smile_points();
    let (mut min_d, mut max_d) = (f64::INFINITY, f64::NEG_INFINITY);
    let mut finite_count = 0usize;
    for &(d, _) in pts {
        if d.is_finite() {
            finite_count += 1;
            min_d = min_d.min(d);
            max_d = max_d.max(d);
        }
    }
    finite_count >= 2 && min_d <= target && target <= max_d
}

/// Extract organic volatility surface diagnostics at trade entry without filtering trades.
///
/// Conventions:
/// - Delta-space smile indexing uses `surface.spot_price()`; both `spot` and
///   `surface.spot_price()` must be finite and strictly positive.
/// - `skew_25d_front = iv_25d_put - iv_25d_call` (25Δ put is call-delta `0.75`).
/// - `butterfly_25d_front = 0.5 * (iv_25d_put + iv_25d_call) - atm_iv_front`.
///
/// Missing slices, sparse smiles that do not bracket the target delta (0.50 for ATM,
/// 0.25/0.75 for wings), or absent back expiries remain `None`.
pub fn extract_surface_features(
    spot: &SpotPrice,
    surface: &IVSurface,
    entry_time: DateTime<Utc>,
    earnings_date: Option<NaiveDate>,
    short_exp: Option<NaiveDate>,
    long_exp: Option<NaiveDate>,
) -> SurfaceFeatureSnapshot {
    let entry_date = entry_time.date_naive();
    let dte_front = short_exp.map(|exp| (exp - entry_date).num_days() as i32);
    let dte_back = long_exp.map(|exp| (exp - entry_date).num_days() as i32);
    let days_to_earnings = earnings_date.map(|ed| (ed - entry_date).num_days() as i32);
    let surface_point_count = surface.points().len();

    let mut snap = SurfaceFeatureSnapshot {
        surface_point_count,
        dte_front,
        dte_back,
        days_to_earnings,
        ..SurfaceFeatureSnapshot::default()
    };

    let spot_f64 = spot.to_f64();
    let Ok(surface_spot_f64) = f64::try_from(surface.spot_price()) else {
        return snap;
    };
    if !spot_f64.is_finite()
        || spot_f64 <= 0.0
        || !surface_spot_f64.is_finite()
        || surface_spot_f64 <= 0.0
        || surface_point_count == 0
    {
        return snap;
    }

    let delta_surface = DeltaVolSurface::from_iv_surface(surface, DEFAULT_RISK_FREE_RATE);

    if let Some(front) = short_exp {
        if let Some(slice) = delta_surface.slice(front) {
            if slice_covers_delta(slice, 0.50) {
                snap.atm_iv_front = finite_positive(slice.get_iv(0.50));
            }
            if slice_covers_delta(slice, 0.25) && slice_covers_delta(slice, 0.75) {
                if let (Some(iv_25d_call), Some(iv_25d_put)) = (
                    finite_positive(slice.get_iv(0.25)),
                    finite_positive(slice.get_iv(0.75)),
                ) {
                    snap.skew_25d_front = Some(iv_25d_put - iv_25d_call);
                    snap.butterfly_25d_front = snap
                        .atm_iv_front
                        .map(|atm| 0.5 * (iv_25d_put + iv_25d_call) - atm);
                }
            }
        }
    }

    if let Some(back) = long_exp {
        if let Some(slice) = delta_surface.slice(back) {
            if slice_covers_delta(slice, 0.50) {
                snap.atm_iv_back = finite_positive(slice.get_iv(0.50));
            }
        }
    }

    if let (Some(front_iv), Some(back_iv)) = (snap.atm_iv_front, snap.atm_iv_back) {
        snap.iv_term_ratio = finite_positive(Some(front_iv / back_iv));
        snap.iv_term_diff = Some(front_iv - back_iv);
    }

    snap
}

#[cfg(test)]
mod tests {
    use super::*;
    use cs_analytics::IVPoint;
    use rust_decimal::Decimal;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn build_surface<F>(
        as_of: DateTime<Utc>,
        expiries: &[NaiveDate],
        strikes: &[i64],
        iv_fn: F,
    ) -> IVSurface
    where
        F: Fn(NaiveDate, f64) -> f64,
    {
        let mut points = Vec::new();
        for &exp in expiries {
            for &k in strikes {
                let iv = iv_fn(exp, k as f64);
                for is_call in [true, false] {
                    points.push(IVPoint {
                        strike: Decimal::new(k, 0),
                        expiration: exp,
                        iv,
                        timestamp: as_of,
                        underlying_price: Decimal::from(100),
                        is_call,
                        contract_ticker: format!("TEST{exp}{k}{is_call}"),
                    });
                }
            }
        }
        IVSurface::new(points, "TEST".to_string(), as_of, Decimal::from(100))
    }

    #[test]
    fn flat_surface_has_zero_skew_and_butterfly() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let front = ymd(2025, 3, 12); // 30 DTE
        let back = ymd(2025, 4, 11); // 60 DTE
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let strikes = [80, 85, 90, 95, 100, 105, 110, 115, 120];
        let surface = build_surface(entry, &[front, back], &strikes, |exp, _| {
            if exp == front {
                0.40
            } else {
                0.30
            }
        });

        let snap = extract_surface_features(
            &spot,
            &surface,
            entry,
            Some(ymd(2025, 2, 11)),
            Some(front),
            Some(back),
        );

        assert!((snap.atm_iv_front.unwrap() - 0.40).abs() < 1e-6);
        assert!((snap.atm_iv_back.unwrap() - 0.30).abs() < 1e-6);
        assert!((snap.iv_term_ratio.unwrap() - (0.40 / 0.30)).abs() < 1e-6);
        assert!((snap.iv_term_diff.unwrap() - 0.10).abs() < 1e-6);
        assert!(snap.skew_25d_front.unwrap().abs() < 1e-6);
        assert!(snap.butterfly_25d_front.unwrap().abs() < 1e-6);
        assert_eq!(snap.surface_point_count, 36);
        assert_eq!(snap.dte_front, Some(30));
        assert_eq!(snap.dte_back, Some(60));
        assert_eq!(snap.days_to_earnings, Some(1));
    }

    #[test]
    fn skewed_convex_smile_and_missing_back_expiry() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let front = ymd(2025, 3, 12);
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let strikes = [80, 85, 90, 95, 100, 105, 110, 115, 120];
        let surface = build_surface(entry, &[front], &strikes, |_, k| {
            let lm = (k / 100.0).ln();
            0.30 - 0.30 * lm + 1.5 * lm * lm
        });

        let snap = extract_surface_features(&spot, &surface, entry, None, Some(front), None);

        assert!(snap.atm_iv_front.is_some());
        assert!(snap.skew_25d_front.unwrap() > 0.01);
        assert!(snap.butterfly_25d_front.unwrap() > 0.001);
        assert_eq!(snap.atm_iv_back, None);
        assert_eq!(snap.iv_term_ratio, None);
        assert_eq!(snap.iv_term_diff, None);
        assert_eq!(snap.dte_back, None);
        assert_eq!(snap.days_to_earnings, None);
    }

    #[test]
    fn sparse_single_strike_slice_leaves_atm_and_25d_metrics_none() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let front = ymd(2025, 3, 12);
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let surface = build_surface(entry, &[front], &[100], |_, _| 0.35);

        let snap = extract_surface_features(&spot, &surface, entry, None, Some(front), None);
        assert_eq!(snap.atm_iv_front, None);
        assert_eq!(snap.skew_25d_front, None);
        assert_eq!(snap.butterfly_25d_front, None);
    }

    #[test]
    fn far_otm_single_strike_returns_none_atm_iv() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let front = ymd(2025, 3, 12);
        let spot = SpotPrice::new(Decimal::from(100), entry);
        let surface = build_surface(entry, &[front], &[130], |_, _| 0.42);

        let snap = extract_surface_features(&spot, &surface, entry, None, Some(front), None);
        assert_eq!(snap.atm_iv_front, None);
        assert_eq!(snap.skew_25d_front, None);
        assert_eq!(snap.butterfly_25d_front, None);
    }

    #[test]
    fn spot_mismatch_and_invalid_surface_spot() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let front = ymd(2025, 3, 12);
        let back = ymd(2025, 4, 11);
        let strikes = [80, 85, 90, 95, 100, 105, 110, 115, 120];
        let surface = build_surface(entry, &[front, back], &strikes, |exp, k| {
            let lm = (k / 100.0).ln();
            let base = if exp == front { 0.40 } else { 0.30 };
            base - 0.25 * lm + 1.2 * lm * lm
        });

        // Positive spot != surface.spot_price() indexes consistently by surface.spot_price() (100).
        let aligned = extract_surface_features(
            &SpotPrice::new(Decimal::from(100), entry),
            &surface,
            entry,
            None,
            Some(front),
            Some(back),
        );
        let mismatched = extract_surface_features(
            &SpotPrice::new(Decimal::from(150), entry),
            &surface,
            entry,
            None,
            Some(front),
            Some(back),
        );
        assert_eq!(mismatched.atm_iv_front, aligned.atm_iv_front);
        assert_eq!(mismatched.atm_iv_back, aligned.atm_iv_back);
        assert_eq!(mismatched.skew_25d_front, aligned.skew_25d_front);
        assert_eq!(mismatched.butterfly_25d_front, aligned.butterfly_25d_front);

        // Zero caller spot returns None IV metrics.
        let zero_spot = extract_surface_features(
            &SpotPrice::new(Decimal::ZERO, entry),
            &surface,
            entry,
            None,
            Some(front),
            Some(back),
        );
        assert_eq!(zero_spot.atm_iv_front, None);
        assert_eq!(zero_spot.atm_iv_back, None);
        assert_eq!(zero_spot.iv_term_ratio, None);

        // Zero or negative surface.spot_price() returns None IV metrics while preserving metadata.
        for bad_spot in [Decimal::ZERO, Decimal::from(-100)] {
            let bad_surface = IVSurface::new(
                surface.points().to_vec(),
                "TEST".to_string(),
                entry,
                bad_spot,
            );
            let snap = extract_surface_features(
                &SpotPrice::new(Decimal::from(100), entry),
                &bad_surface,
                entry,
                None,
                Some(front),
                Some(back),
            );
            assert_eq!(snap.surface_point_count, surface.points().len());
            assert_eq!(snap.dte_front, Some(30));
            assert_eq!(snap.dte_back, Some(60));
            assert_eq!(snap.atm_iv_front, None);
            assert_eq!(snap.atm_iv_back, None);
            assert_eq!(snap.skew_25d_front, None);
            assert_eq!(snap.butterfly_25d_front, None);
            assert_eq!(snap.iv_term_ratio, None);
            assert_eq!(snap.iv_term_diff, None);
        }
    }

    #[test]
    fn empty_surface_and_invalid_iv_points_return_none() {
        let entry = ymd(2025, 2, 10).and_hms_opt(20, 55, 0).unwrap().and_utc();
        let front = ymd(2025, 3, 12);
        let spot = SpotPrice::new(Decimal::from(100), entry);

        let empty = IVSurface::new(Vec::new(), "TEST".to_string(), entry, Decimal::from(100));
        let empty_snap = extract_surface_features(&spot, &empty, entry, None, Some(front), None);
        assert_eq!(empty_snap.surface_point_count, 0);
        assert_eq!(empty_snap.dte_front, Some(30));
        assert_eq!(empty_snap.atm_iv_front, None);
        assert_eq!(empty_snap.skew_25d_front, None);
        assert_eq!(empty_snap.butterfly_25d_front, None);

        let invalid_ivs = [f64::NAN, f64::INFINITY, 0.0, -0.25];
        let mut points = Vec::new();
        for (i, &iv) in invalid_ivs.iter().enumerate() {
            let k = Decimal::from(85 + (i as i64) * 10);
            for is_call in [true, false] {
                points.push(IVPoint {
                    strike: k,
                    expiration: front,
                    iv,
                    timestamp: entry,
                    underlying_price: Decimal::from(100),
                    is_call,
                    contract_ticker: format!("BAD{k}{is_call}"),
                });
            }
        }
        let bad_surface = IVSurface::new(points, "TEST".to_string(), entry, Decimal::from(100));
        let bad_snap =
            extract_surface_features(&spot, &bad_surface, entry, None, Some(front), None);
        assert_eq!(bad_snap.surface_point_count, 8);
        assert_eq!(bad_snap.atm_iv_front, None);
        assert_eq!(bad_snap.skew_25d_front, None);
        assert_eq!(bad_snap.butterfly_25d_front, None);
    }
}
