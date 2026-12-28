//! D2: every surface uses one time rule (16:00 ET on the expiry) and linear total variance.

use chrono::{DateTime, NaiveDate, Utc};
use cs_analytics::vol_slice::VolSlice;
use cs_analytics::{
    DeltaVolSurface, IVPoint, IVSurface, PricingIVProvider, StickyDeltaPricing,
    StickyMoneynessPricing,
};
use rust_decimal::Decimal;

fn date(month: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, month, day).unwrap()
}

fn at(rfc3339: &str) -> DateTime<Utc> {
    rfc3339.parse().unwrap()
}

/// Calls at three strikes per `(expiry, iv)`, spot 100
fn surface(as_of: DateTime<Utc>, expiries: &[(NaiveDate, f64)]) -> IVSurface {
    let points = expiries
        .iter()
        .flat_map(|&(expiration, iv)| {
            [995, 1000, 1005].map(|strike| IVPoint {
                strike: Decimal::new(strike, 1),
                expiration,
                iv,
                timestamp: as_of,
                underlying_price: Decimal::new(100, 0),
                is_call: true,
                contract_ticker: "TEST".into(),
            })
        })
        .collect();
    IVSurface::new(points, "TEST".into(), as_of, Decimal::new(100, 0))
}

/// The four lookups at the money, in the order strike, moneyness, sticky delta, delta surface
fn lookups(surface: &IVSurface, expiry: NaiveDate) -> [Option<f64>; 4] {
    let atm = Decimal::new(100, 0);
    [
        surface.get_iv(atm, expiry, true),
        StickyMoneynessPricing.get_iv(surface, atm, expiry, true),
        StickyDeltaPricing::default().get_iv(surface, atm, expiry, true),
        DeltaVolSurface::from_iv_surface(surface, 0.05).get_iv(0.5, expiry),
    ]
}

fn assert_all(got: [Option<f64>; 4], want: f64) {
    for (i, iv) in got.into_iter().enumerate() {
        let iv = iv.unwrap_or_else(|| panic!("lookup {i} is None"));
        assert!((iv - want).abs() < 1e-9, "lookup {i}: {iv} vs {want}");
    }
}

#[test]
fn every_surface_interpolates_total_variance_across_expiries() {
    // 16:00 EDT, so the three expiries are exactly 30, 45 and 60 days away
    let as_of = at("2025-06-02T20:00:00Z");
    let s = surface(as_of, &[(date(7, 2), 0.20), (date(8, 1), 0.40)]);
    let w = |iv: f64, days: f64| iv * iv * days;
    let want = ((w(0.20, 30.0) + (w(0.40, 60.0) - w(0.20, 30.0)) * 0.5) / 45.0).sqrt();
    assert_all(lookups(&s, date(7, 17)), want);
}

#[test]
fn expiry_day_before_the_close_still_has_an_iv() {
    let s = surface(at("2025-07-18T14:00:00Z"), &[(date(7, 18), 0.30)]);
    assert_all(lookups(&s, date(7, 18)), 0.30);
    assert!(DeltaVolSurface::from_iv_surface(&s, 0.05)
        .tte(date(7, 18))
        .is_some());
}

#[test]
fn at_or_after_the_close_there_is_no_iv() {
    for (as_of, expiry) in [
        ("2025-07-18T20:00:00Z", date(7, 18)),
        ("2025-07-18T20:01:00Z", date(7, 18)),
        ("2025-07-18T14:00:00Z", date(7, 17)),
    ] {
        // with a point on the expiry, and with only a later one (flat extrapolation)
        for expiries in [vec![(expiry, 0.30)], vec![(date(8, 15), 0.30)]] {
            let s = surface(at(as_of), &expiries);
            assert_eq!(lookups(&s, expiry), [None; 4], "{as_of} {expiries:?}");
        }
    }
}

#[test]
fn one_usable_expiry_extrapolates_flat() {
    let as_of = at("2025-06-02T20:00:00Z");
    let single = surface(as_of, &[(date(7, 2), 0.25)]);
    assert_all(lookups(&single, date(8, 1)), 0.25);

    // the later expiry has no call wing
    let mut points = single.points().to_vec();
    points.push(IVPoint {
        expiration: date(8, 1),
        is_call: false,
        ..points[0].clone()
    });
    let s = IVSurface::new(points, "TEST".into(), as_of, Decimal::new(100, 0));
    let atm = Decimal::new(100, 0);
    for iv in [
        s.get_iv(atm, date(7, 17), true),
        StickyMoneynessPricing.get_iv(&s, atm, date(7, 17), true),
        StickyDeltaPricing::default().get_iv(&s, atm, date(7, 17), true),
    ] {
        assert!((iv.unwrap() - 0.25).abs() < 1e-9, "{iv:?}");
    }

    let mut delta = DeltaVolSurface::from_iv_surface(&single, 0.05);
    delta.add_slice(VolSlice::from_delta_iv_pairs(
        Vec::new(),
        100.0,
        60.0 / 365.0,
        0.05,
        date(8, 1),
    ));
    assert!((delta.get_iv(0.5, date(7, 17)).unwrap() - 0.25).abs() < 1e-9);
}
