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
        .with_market_close(MarketTime::new(15, 45))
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
use crate::option_bar_adapter::to_dataframe;
use cs_domain::{CallPut, OptionBar};

fn pricing_time() -> DateTime<Utc> {
    use chrono::TimeZone;
    Utc.with_ymd_and_hms(2025, 3, 3, 17, 0, 0).unwrap() // 12:00 ET
}

fn call_bar(strike: f64, minutes_before_close: i64) -> OptionBar {
    let exp = NaiveDate::from_ymd_opt(2025, 4, 18).unwrap();
    let closed = pricing_time() - chrono::Duration::minutes(minutes_before_close);
    let ttm = crate::iv_surface_builder::calculate_ttm(closed, exp, &MarketTime::new(16, 0));
    OptionBar {
        strike,
        expiration: exp,
        option_type: CallPut::Call,
        close: Some(bs_price(100.0, strike, ttm, 0.40, true, 0.05)),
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
    let pricer = SpreadPricer::new().with_fill_policy(fill());
    let surface = with_surface
        .then(|| build_iv_surface_with_spots(chain, &|_| Some(100.0), "T"))
        .flatten();
    let provider = PricingModel::StickyStrike.to_provider();
    pricer.price_leg(
        "T",
        &Strike::new(rust_decimal::Decimal::try_from(strike).unwrap()).unwrap(),
        NaiveDate::from_ymd_opt(2025, 4, 18).unwrap(),
        OptionType::Call,
        &to_dataframe(chain),
        100.0,
        pricing_time(),
        surface.as_ref(),
        provider.as_ref(),
    )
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
    assert!(priced.price > rust_decimal::Decimal::ZERO);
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
    let pricer = SpreadPricer::new().with_fill_policy(fill());
    let mut df = to_dataframe(&fresh_chain());
    let _ = df.drop_in_place("closed_ns");
    let provider = PricingModel::StickyStrike.to_provider();
    let err = pricer
        .price_leg(
            "T",
            &Strike::new(rust_decimal::Decimal::from(100)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 4, 18).unwrap(),
            OptionType::Call,
            &df,
            100.0,
            pricing_time(),
            None,
            provider.as_ref(),
        )
        .unwrap_err();
    assert!(matches!(err, PricingError::MissingColumn(_)), "{err}");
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
    let ttm = crate::iv_surface_builder::calculate_ttm(closed, exp, &MarketTime::new(16, 0));
    let mut chain = fresh_chain();
    chain.push(OptionBar {
        strike: 100.0,
        expiration: exp,
        option_type: CallPut::Put,
        close: Some(bs_price(100.0, 100.0, ttm, 0.40, false, 0.05)),
        timestamp: Some(closed - chrono::Duration::minutes(1)),
    });
    let priced = leg(&chain, 100.0, false).unwrap();
    assert_eq!(priced.source, PriceSource::Parity);
    let call = bs_price(100.0, 100.0, ttm, 0.40, true, 0.05);
    let price: f64 = priced.price.try_into().unwrap();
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
    let pricer = SpreadPricer::new();
    let provider = PricingModel::StickyStrike.to_provider();
    let price = |chain: &[OptionBar]| {
        pricer.price_leg(
            "T",
            &Strike::new(rust_decimal::Decimal::from(100)).unwrap(),
            NaiveDate::from_ymd_opt(2025, 4, 18).unwrap(),
            OptionType::Call,
            &to_dataframe(chain),
            100.0,
            pricing_time(),
            None,
            provider.as_ref(),
        )
    };
    let old = call_bar(100.0, 40);
    let priced = price(&[old.clone()]).unwrap();
    assert_eq!(priced.source, PriceSource::Print);
    let close: f64 = priced.price.try_into().unwrap();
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
