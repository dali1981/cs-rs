use super::*;
use chrono::NaiveDate;

#[test]
fn non_finite_price_is_an_error() {
    assert!(price_to_decimal(f64::NAN, "x").is_err());
    assert!(price_to_decimal(f64::INFINITY, "x").is_err());
    assert_eq!(price_to_decimal(1.5, "x").unwrap(), Decimal::new(15, 1));
}

#[test]
fn test_spread_pricer_default_pricing_model() {
    let pricer = SpreadPricer::new();
    assert_eq!(pricer.pricing_model(), PricingModel::StickyMoneyness);
}

#[test]
fn test_spread_pricer_with_pricing_model() {
    let pricer = SpreadPricer::new().with_pricing_model(PricingModel::StickyDelta);
    assert_eq!(pricer.pricing_model(), PricingModel::StickyDelta);

    let pricer = SpreadPricer::new().with_pricing_model(PricingModel::StickyMoneyness);
    assert_eq!(pricer.pricing_model(), PricingModel::StickyMoneyness);
}

#[test]
fn test_spread_pricer_builder_chain() {
    let pricer = SpreadPricer::new()
        .with_market_close(MarketTime::DEFAULT_HEDGE_CHECK)
        .with_pricing_model(PricingModel::StickyDelta);

    assert_eq!(pricer.pricing_model(), PricingModel::StickyDelta);
}

#[test]
fn test_spread_pricer_calculate_ttm() {
    let pricer = SpreadPricer::new();

    let from = NaiveDate::from_ymd_opt(2025, 1, 1)
        .unwrap()
        .and_hms_opt(9, 30, 0)
        .unwrap()
        .and_utc();
    let to = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();

    let ttm = pricer.calculate_ttm(from, to);

    // Should be approximately 14 days / 365 ≈ 0.038
    assert!(ttm > 0.03 && ttm < 0.05);
}

#[test]
fn test_spread_pricer_ttm_at_expiration() {
    let pricer = SpreadPricer::new();

    let date = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
    let from = date.and_hms_opt(16, 0, 0).unwrap().and_utc();

    let ttm = pricer.calculate_ttm(from, date);

    // At market close (16:00), there's still a small positive TTM
    // This represents the time until end of trading day
    assert!(ttm > 0.0, "TTM should be positive at market close");
    assert!(
        ttm < 0.001,
        "TTM should be very small at market close (< 0.001 years ≈ 8.76 hours)"
    );
}

#[test]
fn test_validate_not_expired_errors_on_expired_option() {
    let pricer = SpreadPricer::new();
    let expiration = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
    let pricing_time = NaiveDate::from_ymd_opt(2025, 1, 20)
        .unwrap()
        .and_hms_opt(14, 30, 0)
        .unwrap()
        .and_utc();

    // Expiration is 5 days BEFORE pricing time
    let result = pricer.validate_not_expired(expiration, pricing_time);

    assert!(result.is_err());
    match result.unwrap_err() {
        PricingError::OptionExpired { ttm, .. } => {
            assert!(ttm < 0.0, "TTM should be negative for expired option");
        }
        _ => panic!("Expected OptionExpired error"),
    }
}

#[test]
fn test_validate_not_expired_passes_for_valid_option() {
    let pricer = SpreadPricer::new();
    let expiration = NaiveDate::from_ymd_opt(2025, 1, 20).unwrap();
    let pricing_time = NaiveDate::from_ymd_opt(2025, 1, 15)
        .unwrap()
        .and_hms_opt(14, 30, 0)
        .unwrap()
        .and_utc();

    // Expiration is 5 days AFTER pricing time
    let result = pricer.validate_not_expired(expiration, pricing_time);

    assert!(
        result.is_ok(),
        "Expected validation to pass for valid option"
    );
    let ttm = result.unwrap();
    assert!(ttm > 0.0, "TTM should be positive for valid option");
}

#[test]
fn test_validate_not_expired_errors_after_expiration() {
    let pricer = SpreadPricer::new();
    let expiration = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
    // Price the day after expiration
    let pricing_time = NaiveDate::from_ymd_opt(2025, 1, 16)
        .unwrap()
        .and_hms_opt(9, 30, 0)
        .unwrap()
        .and_utc();

    // Pricing after expiration should error
    let result = pricer.validate_not_expired(expiration, pricing_time);

    assert!(
        result.is_err(),
        "Expected validation to fail after expiration"
    );
    match result.unwrap_err() {
        PricingError::OptionExpired { ttm, .. } => {
            assert!(ttm < 0.0, "TTM should be negative for expired option");
        }
        _ => panic!("Expected OptionExpired error"),
    }
}

#[test]
fn test_validate_not_expired_passes_at_market_close() {
    let pricer = SpreadPricer::new();
    let date = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
    let pricing_time = date.and_hms_opt(16, 0, 0).unwrap().and_utc();

    // Pricing at market close should still be valid (TTM is still slightly positive)
    let result = pricer.validate_not_expired(date, pricing_time);

    assert!(
        result.is_ok(),
        "Expected validation to pass at market close"
    );
    let ttm = result.unwrap();
    assert!(ttm > 0.0, "TTM should be positive at market close");
}

// ---- fill policy: density ------------------------------------------------

use crate::iv_surface_builder::build_iv_surface_with_spots;
use cs_domain::{CallPut, OptionBar};

fn pricing_time() -> DateTime<Utc> {
    use chrono::TimeZone;
    Utc.with_ymd_and_hms(2025, 3, 3, 17, 0, 0).unwrap() // 12:00 ET
}

fn call_bar(strike: f64, minutes_before_close: i64) -> OptionBar {
    let exp = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
    let closed = pricing_time() - chrono::Duration::minutes(minutes_before_close);
    let ttm = crate::iv_surface_builder::calculate_ttm(closed, exp, &MarketTime::MARKET_CLOSE);
    OptionBar {
        strike,
        expiration: exp,
        option_type: CallPut::Call,
        close: Some(bs_price(100.0, strike, ttm, 0.40, true, 0.05).expect("valid bs_price inputs")),
        timestamp: Some(closed - chrono::Duration::minutes(1)),
    }
}

/// Classes by density: >=100 dense (3 min), >=50 active (15), >=3 mid (20), else thin (60)
fn fill() -> FillPolicy {
    FillPolicy::Density(DensityFill {
        dense_from: 100,
        active_from: 50,
        mid_from: 3,
        ..DensityFill::default()
    })
}

fn leg(chain: &[OptionBar], strike: f64, with_surface: bool) -> Result<LegPricing, PricingError> {
    let pricer = SpreadPricer::new()
        .with_pricing_model(PricingModel::StickyStrike)
        .with_fill_policy(fill());
    let surface = with_surface
        .then(|| build_iv_surface_with_spots(chain, &|_| Some(100.0), "T"))
        .flatten();
    pricer.price_leg(&LegPriceRequest {
        symbol: "T",
        strike: &Strike::new(rust_decimal::Decimal::try_from(strike).unwrap()).unwrap(),
        expiration: NaiveDate::from_ymd_opt(2025, 4, 18).unwrap(),
        option_type: CallPut::Call,
        chain: chain,
        spot_price: 100.0,
        pricing_time: pricing_time(),
        iv_surface: surface.as_ref(),
        same_day_surface: None,
    })
}

/// Four fresh strikes (density 4: a "mid" chain, prints accepted up to 20 minutes)
fn fresh_chain() -> Vec<OptionBar> {
    [90.0, 95.0, 105.0, 110.0]
        .into_iter()
        .map(|k| call_bar(k, 2))
        .collect()
}

#[test]
fn density_policy_takes_a_fresh_print() {
    let mut chain = fresh_chain();
    chain.push(call_bar(100.0, 10)); // 10 minutes old, inside the mid class's 20
    let priced = leg(&chain, 100.0, true).unwrap();
    assert_eq!(priced.source, PriceSource::Print);
}

#[test]
fn density_policy_prices_an_old_print_off_the_surface() {
    let mut chain = fresh_chain();
    chain.push(call_bar(100.0, 40)); // older than the mid class accepts
    let priced = leg(&chain, 100.0, true).unwrap();
    assert_eq!(priced.source, PriceSource::Surface);
    // a flat 40 % surface prices the strike at about the Black-Scholes value
    assert!(priced.price > PerShare::new(rust_decimal::Decimal::ZERO));
}

#[test]
fn density_policy_falls_back_to_the_stale_print_without_a_surface() {
    let mut chain = fresh_chain();
    chain.push(call_bar(100.0, 40));
    assert_eq!(
        leg(&chain, 100.0, false).unwrap().source,
        PriceSource::StalePrint
    );
}

#[test]
fn density_policy_without_print_surface_or_twin_is_an_error() {
    assert!(leg(&fresh_chain(), 100.0, false).is_err());
}

#[test]
fn density_policy_needs_the_close_time_column() {
    let pricer = SpreadPricer::new()
        .with_pricing_model(PricingModel::StickyStrike)
        .with_fill_policy(fill());
    let mut chain = fresh_chain();
    let mut untimed = call_bar(100.0, 2);
    untimed.timestamp = None;
    chain.push(untimed);
    let err = pricer
        .price_leg(&LegPriceRequest {
            symbol: "T",
            strike: &Strike::new(rust_decimal::Decimal::from(100)).unwrap(),
            expiration: NaiveDate::from_ymd_opt(2025, 4, 18).unwrap(),
            option_type: CallPut::Call,
            chain: &chain,
            spot_price: 100.0,
            pricing_time: pricing_time(),
            iv_surface: None,
            same_day_surface: None,
        })
        .unwrap_err();
    assert!(matches!(err, PricingError::InvalidIV(_)), "{err}");
}

/// `others` fresh strikes (printed 2 minutes ago) around 100, plus the target call at 100
/// printed `age` minutes ago. Fresh prints inside the 15-minute density window set the density.
fn chain_of_density(others: usize, age: i64) -> Vec<OptionBar> {
    let mut chain: Vec<OptionBar> = (1..)
        .map(|i| 50.0 + i as f64)
        .filter(|k| *k != 100.0)
        .take(others)
        .map(|k| call_bar(k, 2))
        .collect();
    chain.push(call_bar(100.0, age));
    chain
}

fn source_at(others: usize, age: i64, with_surface: bool) -> PriceSource {
    leg(&chain_of_density(others, age), 100.0, with_surface)
        .unwrap()
        .source
}

/// dense (>= 100 fresh contracts) accepts a print up to 3 minutes old
#[test]
fn density_policy_dense_chain_accepts_three_minutes() {
    assert_eq!(source_at(100, 3, true), PriceSource::Print);
    assert_eq!(source_at(100, 4, true), PriceSource::Surface);
}

/// active (>= 50) accepts 15 minutes; just under the dense line it is active, not dense
#[test]
fn density_policy_active_chain_accepts_fifteen_minutes() {
    assert_eq!(source_at(60, 15, true), PriceSource::Print);
    assert_eq!(source_at(60, 16, true), PriceSource::Surface);
    // 98 others + the target = 99 fresh contracts: active, so an 8-minute print stands
    assert_eq!(source_at(98, 8, true), PriceSource::Print);
    // 99 others + the target = 100: dense, so the same print is too old
    assert_eq!(source_at(99, 8, true), PriceSource::Surface);
}

/// mid (>= 3) accepts 20 minutes
#[test]
fn density_policy_mid_chain_accepts_twenty_minutes() {
    assert_eq!(source_at(4, 20, true), PriceSource::Print);
    assert_eq!(source_at(4, 21, true), PriceSource::Surface);
}

/// thin (< 3 fresh contracts) accepts 60 minutes; past it, with no surface, the stale print
#[test]
fn density_policy_thin_chain_accepts_sixty_minutes() {
    // the target's own print is outside the density window at these ages, so the chain has
    // one fresh contract: thin
    assert_eq!(source_at(1, 60, false), PriceSource::Print);
    assert_eq!(source_at(1, 61, false), PriceSource::StalePrint);
}

/// No call print at all, a fresh put at the strike: the call is parity from the put
#[test]
fn density_policy_uses_parity_when_the_contract_never_printed() {
    let exp = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
    let closed = pricing_time() - chrono::Duration::minutes(2);
    let ttm = crate::iv_surface_builder::calculate_ttm(closed, exp, &MarketTime::MARKET_CLOSE);
    let mut chain = fresh_chain();
    chain.push(OptionBar {
        strike: 100.0,
        expiration: exp,
        option_type: CallPut::Put,
        close: Some(bs_price(100.0, 100.0, ttm, 0.40, false, 0.05).expect("valid bs_price inputs")),
        timestamp: Some(closed - chrono::Duration::minutes(1)),
    });
    let priced = leg(&chain, 100.0, false).unwrap();
    assert_eq!(priced.source, PriceSource::Parity);
    assert_eq!(
        priced.conditions,
        vec![PricingConditionTag::PutCallParityPrice]
    );
    let call = bs_price(100.0, 100.0, ttm, 0.40, true, 0.05).expect("valid bs_price inputs");
    let price: f64 = priced.price.value().try_into().unwrap();
    assert!((price - call).abs() < 0.10, "{price} vs {call}");
}

/// A NaN close is not a print: it is skipped, so the leg is priced off the surface, and
/// without one it is an error, never a price of 0.00 (RS-0.16)
#[test]
fn density_policy_ignores_a_nan_close() {
    let mut chain = fresh_chain();
    let mut bad = call_bar(100.0, 2);
    bad.close = Some(f64::NAN);
    chain.push(bad);
    assert_eq!(
        leg(&chain, 100.0, true).unwrap().source,
        PriceSource::Surface
    );
    assert!(leg(&chain, 100.0, false).is_err());
}

/// `FixedWindow` takes the chain's print whatever its age within the repository's fixed bound;
/// the price is the close, and a NaN close is an error, not 0.00
#[test]
fn legacy_policy_prices_a_print_and_rejects_a_nan_close() {
    let pricer = SpreadPricer::new().with_pricing_model(PricingModel::StickyStrike);
    let price = |chain: &[OptionBar]| {
        pricer.price_leg(&LegPriceRequest {
            symbol: "T",
            strike: &Strike::new(rust_decimal::Decimal::from(100)).unwrap(),
            expiration: NaiveDate::from_ymd_opt(2025, 4, 18).unwrap(),
            option_type: CallPut::Call,
            chain: chain,
            spot_price: 100.0,
            pricing_time: pricing_time(),
            iv_surface: None,
            same_day_surface: None,
        })
    };
    let old = call_bar(100.0, 40);
    let priced = price(&[old.clone()]).unwrap();
    assert_eq!(priced.source, PriceSource::Print);
    let close: f64 = priced.price.value().try_into().unwrap();
    assert!((close - old.close.unwrap()).abs() < 1e-9);

    let mut nan = old;
    nan.close = Some(f64::NAN);
    assert!(price(&[nan]).is_err());
}

#[test]
fn density_count_ignores_nan_and_non_positive_closes() {
    // 98 valid fresh contracts + 1 target (8 min old, also in 15m window -> 99 valid)
    // + 5 invalid-close bars (NaN, 0.0, -1.0) that must NOT push density to >= 100 (dense).
    // Under active (99 < 100), an 8-min print is accepted as PriceSource::Print.
    let mut chain = chain_of_density(98, 8);
    for (i, bad_close) in [
        Some(f64::NAN),
        Some(0.0),
        Some(-1.0),
        None,
        Some(f64::INFINITY),
    ]
    .into_iter()
    .enumerate()
    {
        let mut bad = call_bar(200.0 + i as f64, 2);
        bad.close = bad_close;
        chain.push(bad);
    }
    assert_eq!(leg(&chain, 100.0, true).unwrap().source, PriceSource::Print);
}

#[test]
fn print_with_unsolvable_iv_returns_no_greeks() {
    let exp = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
    let closed = pricing_time() - chrono::Duration::minutes(2);
    // Deep-ITM call (spot 100, strike 80) trading at 0.50 (far below intrinsic ~20): IV solve fails.
    let bar = OptionBar {
        strike: 80.0,
        expiration: exp,
        option_type: CallPut::Call,
        close: Some(0.50),
        timestamp: Some(closed - chrono::Duration::minutes(1)),
    };
    let chain = [bar];
    let strike = Strike::new(rust_decimal::Decimal::from(80)).unwrap();

    for (label, pricer) in [
        (
            "fixed_window",
            SpreadPricer::new().with_pricing_model(PricingModel::StickyStrike),
        ),
        (
            "density",
            SpreadPricer::new()
                .with_pricing_model(PricingModel::StickyStrike)
                .with_fill_policy(fill()),
        ),
    ] {
        let priced = pricer
            .price_leg(&LegPriceRequest {
                symbol: "T",
                strike: &strike,
                expiration: exp,
                option_type: CallPut::Call,
                chain: &chain,
                spot_price: 100.0,
                pricing_time: pricing_time(),
                iv_surface: None,
                same_day_surface: None,
            })
            .unwrap();
        assert_eq!(priced.price, PerShare::new(Decimal::new(50, 2)), "{label}");
        assert_eq!(priced.source, PriceSource::Print, "{label}");
        assert!(priced.iv.is_none(), "{label}: expected None iv");
        assert!(priced.greeks.is_none(), "{label}: expected None greeks");
    }
}

fn put_bar(strike: f64, minutes_before_close: i64, price_override: Option<f64>) -> OptionBar {
    let exp = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
    let closed = pricing_time() - chrono::Duration::minutes(minutes_before_close);
    let ttm = crate::iv_surface_builder::calculate_ttm(closed, exp, &MarketTime::MARKET_CLOSE);
    OptionBar {
        strike,
        expiration: exp,
        option_type: CallPut::Put,
        close: price_override.or_else(|| {
            Some(bs_price(100.0, strike, ttm, 0.40, false, 0.05).expect("valid bs_price inputs"))
        }),
        timestamp: Some(closed - chrono::Duration::minutes(1)),
    }
}

#[test]
fn parity_rejects_stale_opposite_type_print_in_density_and_fixed_window() {
    let exp = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
    let strike = Strike::new(Decimal::from(100)).unwrap();

    // Density (mid chain, max print age = 20m, no surface): 40m old put bar must be rejected.
    let mut density_chain = fresh_chain();
    density_chain.push(put_bar(100.0, 40, None));
    assert!(leg(&density_chain, 100.0, false).is_err());

    // FixedWindow (default max_bar_age_minutes = 15): 40m old put bar rejected; 5m accepted and tagged.
    let fw = SpreadPricer::new().with_pricing_model(PricingModel::StickyStrike);
    let stale_fw = fw.price_leg(&LegPriceRequest {
        symbol: "T",
        strike: &strike,
        expiration: exp,
        option_type: CallPut::Call,
        chain: &[put_bar(100.0, 40, None)],
        spot_price: 100.0,
        pricing_time: pricing_time(),
        iv_surface: None,
        same_day_surface: None,
    });
    assert!(stale_fw.is_err());

    let fresh_fw = fw
        .price_leg(&LegPriceRequest {
            symbol: "T",
            strike: &strike,
            expiration: exp,
            option_type: CallPut::Call,
            chain: &[put_bar(100.0, 5, None)],
            spot_price: 100.0,
            pricing_time: pricing_time(),
            iv_surface: None,
            same_day_surface: None,
        })
        .unwrap();
    assert_eq!(fresh_fw.source, PriceSource::Parity);
    assert_eq!(
        fresh_fw.conditions,
        vec![PricingConditionTag::PutCallParityPrice]
    );

    let custom_fw = SpreadPricer::new()
        .with_pricing_model(PricingModel::StickyStrike)
        .with_max_bar_age_minutes(30);
    let ok_25m = custom_fw
        .price_leg(&LegPriceRequest {
            symbol: "T",
            strike: &strike,
            expiration: exp,
            option_type: CallPut::Call,
            chain: &[put_bar(100.0, 25, None)],
            spot_price: 100.0,
            pricing_time: pricing_time(),
            iv_surface: None,
            same_day_surface: None,
        })
        .unwrap();
    assert_eq!(ok_25m.source, PriceSource::Parity);
    assert_eq!(
        ok_25m.conditions,
        vec![PricingConditionTag::PutCallParityPrice]
    );
    assert!(custom_fw
        .price_leg(&LegPriceRequest {
            symbol: "T",
            strike: &strike,
            expiration: exp,
            option_type: CallPut::Call,
            chain: &[put_bar(100.0, 35, None)],
            spot_price: 100.0,
            pricing_time: pricing_time(),
            iv_surface: None,
            same_day_surface: None
        })
        .is_err());
}

#[test]
fn parity_rejects_untimed_and_future_opposite_type_bars() {
    let exp = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
    let strike = Strike::new(Decimal::from(100)).unwrap();

    let mut untimed = put_bar(100.0, 2, None);
    untimed.timestamp = None;

    let mut future = put_bar(100.0, 2, None);
    // Bar stamped at pricing_time closes 1 minute AFTER pricing_time.
    future.timestamp = Some(pricing_time());

    for bad_bar in [untimed, future] {
        let fw = SpreadPricer::new().with_pricing_model(PricingModel::StickyStrike);
        assert!(fw
            .price_leg(&LegPriceRequest {
                symbol: "T",
                strike: &strike,
                expiration: exp,
                option_type: CallPut::Call,
                chain: std::slice::from_ref(&bad_bar),
                spot_price: 100.0,
                pricing_time: pricing_time(),
                iv_surface: None,
                same_day_surface: None
            })
            .is_err());

        let mut density_chain = fresh_chain();
        density_chain.push(bad_bar);
        assert!(leg(&density_chain, 100.0, false).is_err());
    }
}

#[test]
fn parity_selects_latest_valid_opposite_type_bar() {
    let exp = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
    let strike = Strike::new(Decimal::from(100)).unwrap();

    let stale_wrong = put_bar(100.0, 40, Some(9.0));
    let nan_bar = put_bar(100.0, 1, Some(f64::NAN));
    let fresh_valid = put_bar(100.0, 2, Some(6.0));
    let chain = [stale_wrong, nan_bar, fresh_valid];

    let priced = SpreadPricer::new()
        .with_pricing_model(PricingModel::StickyStrike)
        .price_leg(&LegPriceRequest {
            symbol: "T",
            strike: &strike,
            expiration: exp,
            option_type: CallPut::Call,
            chain: &chain,
            spot_price: 100.0,
            pricing_time: pricing_time(),
            iv_surface: None,
            same_day_surface: None,
        })
        .unwrap();
    assert_eq!(priced.source, PriceSource::Parity);

    let ttm =
        crate::iv_surface_builder::calculate_ttm(pricing_time(), exp, &MarketTime::MARKET_CLOSE);
    let expected = 6.0 + 100.0 - 100.0 * (-0.05 * ttm).exp();
    let actual: f64 = priced.price.value().try_into().unwrap();
    assert!((actual - expected).abs() < 1e-6, "{actual} vs {expected}");
}

#[test]
fn prc07_fixed_window_rejects_zero_and_negative_prints() {
    let exp = NaiveDate::from_ymd_opt(2025, 4, 18).expect("valid test timestamp");
    let strike = Strike::new(Decimal::from(100)).expect("valid test strike");
    let pricer = SpreadPricer::new().with_pricing_model(PricingModel::StickyStrike);

    for bad_close in [0.0, -1.0] {
        let mut bar = call_bar(100.0, 2);
        bar.close = Some(bad_close);
        let res = pricer.price_leg(&LegPriceRequest {
            symbol: "T",
            strike: &strike,
            expiration: exp,
            option_type: CallPut::Call,
            chain: &[bar],
            spot_price: 100.0,
            pricing_time: pricing_time(),
            iv_surface: None,
            same_day_surface: None,
        });
        assert!(
            matches!(res, Err(PricingError::InvalidPrice(_))),
            "expected InvalidPrice for close={bad_close}, got {res:?}"
        );
    }
}
