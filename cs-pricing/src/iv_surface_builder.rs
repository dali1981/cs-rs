// IVSurface construction from option chain data
//
// Accepts domain `OptionBar` slices — no polars dependency on function signatures.
// This lives in cs-backtest (not cs-analytics) because it depends on equity repo
// for per-minute spot price lookups. cs-analytics remains pure computational.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use tracing::{debug, trace, warn};

use crate::iv_validation::{validate_iv_for_surface, IVValidator};
use cs_analytics::{bs_implied_volatility, BSConfig, IVPoint, IVSurface};
use cs_domain::repositories::{EquityDataRepository, ReadFailure, RepositoryError};
use cs_domain::{CallPut, MarketTime, OptionBar, TradingDate, TradingTimestamp};

/// Why a chain bar yields no [`IVPoint`].
enum BarSkipReason {
    InvalidPrice,
    MissingTimestamp,
    NoSpot,
    DecimalConversion(String),
    Expired(f64),
    IvCalcFailed { spot: f64, ttm: f64 },
    IvValidation(f64),
}

/// The one bar-to-point pipeline. `observe` gives the time, spot and decimal spot the bar is
/// solved at; it runs only for a bar with a usable close and strike.
fn bar_to_iv_point(
    bar: &OptionBar,
    symbol: &str,
    bs_config: &BSConfig,
    observe: impl FnOnce() -> Result<(DateTime<Utc>, f64, Decimal), BarSkipReason>,
) -> Result<IVPoint, BarSkipReason> {
    let close = bar
        .close
        .filter(|&c| c > 0.0)
        .ok_or(BarSkipReason::InvalidPrice)?;
    if bar.strike <= 0.0 {
        return Err(BarSkipReason::InvalidPrice);
    }

    let (timestamp, spot, spot_decimal) = observe()?;

    let ttm = calculate_ttm(timestamp, bar.expiration, &MarketTime::MARKET_CLOSE);
    if ttm <= 0.0 {
        return Err(BarSkipReason::Expired(ttm));
    }

    let is_call = matches!(bar.option_type, CallPut::Call);
    let iv = bs_implied_volatility(close, spot, bar.strike, ttm, is_call, bs_config)
        .ok_or(BarSkipReason::IvCalcFailed { spot, ttm })?;
    if !validate_iv_for_surface(iv) {
        return Err(BarSkipReason::IvValidation(iv));
    }

    let strike = Decimal::try_from(bar.strike)
        .map_err(|e| BarSkipReason::DecimalConversion(format!("strike {} - {}", bar.strike, e)))?;

    Ok(IVPoint {
        strike,
        expiration: bar.expiration,
        iv,
        timestamp,
        underlying_price: spot_decimal,
        is_call,
        contract_ticker: format!(
            "{}{}{}{}",
            symbol,
            bar.expiration.format("%y%m%d"),
            if is_call { "C" } else { "P" },
            bar.strike as i64
        ),
    })
}

/// Build an IV surface from an option chain slice.
///
/// Uses a single spot price for all options (no per-option spot lookup).
/// For more accurate surfaces, prefer `build_iv_surface_minute_aligned`.
pub fn build_iv_surface(
    chain: &[OptionBar],
    spot_price: f64,
    pricing_time: DateTime<Utc>,
    symbol: &str,
) -> Option<IVSurface> {
    let bs_config = BSConfig::default();
    let spot_decimal = Decimal::try_from(spot_price).ok()?;
    let points: Vec<IVPoint> = chain
        .iter()
        .filter_map(|bar| {
            bar_to_iv_point(bar, symbol, &bs_config, || {
                Ok((pricing_time, spot_price, spot_decimal))
            })
            .ok()
        })
        .collect();

    if points.is_empty() {
        return None;
    }

    Some(IVSurface::new(
        points,
        symbol.to_string(),
        pricing_time,
        spot_decimal,
    ))
}

/// Build an IV surface with per-option spot price lookup (minute-aligned).
///
/// For each option bar, looks up the spot price at that option's specific timestamp,
/// ensuring correct IV computation. This is the preferred method for accurate surfaces.
///
/// `NotFound` omits only that timestamp's points; any other `RepositoryError`
/// returns `Err(ReadFailure)` naming the symbol, timestamp, and cause (R6).
///
/// The `chain` slice must include bars with `timestamp` set.
///
/// Each [`IVPoint`] is solved at the spot matched to its own bar. The surface's
/// `as_of_time()` and `spot_price()` are those of the latest accepted bar, so the
/// two always describe the same instant.
pub async fn build_iv_surface_minute_aligned<R: EquityDataRepository + ?Sized>(
    chain: &[OptionBar],
    equity_repo: &R,
    symbol: &str,
) -> Result<Option<IVSurface>, ReadFailure> {
    let mut spots: std::collections::HashMap<DateTime<Utc>, Option<f64>> =
        std::collections::HashMap::new();
    for ts in chain.iter().filter_map(|bar| bar.timestamp) {
        if spots.contains_key(&ts) {
            continue;
        }
        match equity_repo.get_spot_price(symbol, ts).await {
            Ok(sp) => {
                spots.insert(ts, sp.try_to_f64());
            }
            Err(RepositoryError::NotFound(e)) => {
                debug!("No spot price at {} for {} - {}", ts, symbol, e);
                spots.insert(ts, None);
            }
            Err(err) => return Err(ReadFailure::new(symbol, ts, err)),
        }
    }
    Ok(build_iv_surface_with_spots(
        chain,
        &|ts| spots.get(&ts).copied().flatten(),
        symbol,
    ))
}

/// The surface of [`build_iv_surface_minute_aligned`] with the spot at each
/// option's timestamp given by `spot_at`, so a caller that holds the day's
/// equity bars does not look every timestamp up in a repository.
///
/// As there, `as_of_time()` and `spot_price()` intentionally record the latest
/// accepted option print's timestamp and its matched equity spot.
pub fn build_iv_surface_with_spots(
    chain: &[OptionBar],
    spot_at: &dyn Fn(DateTime<Utc>) -> Option<f64>,
    symbol: &str,
) -> Option<IVSurface> {
    let bs_config = BSConfig::default();

    let total_options = chain.len();
    debug!(
        "Building IV surface for {} with {} options in chain",
        symbol, total_options
    );

    let mut points = Vec::new();
    let mut latest_timestamp: Option<DateTime<Utc>> = None;
    let mut latest_spot: Option<Decimal> = None;

    // Track failure reasons
    let mut skipped_invalid_prices = 0;
    let mut skipped_missing_timestamp = 0;
    let mut skipped_no_spot = 0;
    let mut skipped_decimal_conversion = 0;
    let mut skipped_expired = 0;
    let mut skipped_iv_calc_failed = 0;
    let mut skipped_iv_validation = 0;

    for bar in chain {
        let point = bar_to_iv_point(bar, symbol, &bs_config, || {
            let timestamp = bar.timestamp.ok_or(BarSkipReason::MissingTimestamp)?;
            // Spot at this option's trade timestamp
            let spot = spot_at(timestamp).ok_or(BarSkipReason::NoSpot)?;
            let spot_decimal = Decimal::try_from(spot)
                .map_err(|e| BarSkipReason::DecimalConversion(format!("spot {spot} - {e}")))?;
            // Track latest timestamp and its spot for surface-level metadata
            if latest_timestamp.is_none_or(|latest| timestamp > latest) {
                latest_timestamp = Some(timestamp);
                latest_spot = Some(spot_decimal);
            }
            Ok((timestamp, spot, spot_decimal))
        });

        match point {
            Ok(point) => points.push(point),
            Err(BarSkipReason::InvalidPrice) => {
                skipped_invalid_prices += 1;
                trace!("Bar: invalid close price or strike");
            }
            Err(BarSkipReason::MissingTimestamp) => skipped_missing_timestamp += 1,
            Err(BarSkipReason::NoSpot) => skipped_no_spot += 1,
            Err(BarSkipReason::DecimalConversion(what)) => {
                skipped_decimal_conversion += 1;
                debug!("Decimal conversion failed for {}", what);
            }
            Err(BarSkipReason::Expired(ttm)) => {
                skipped_expired += 1;
                trace!("Bar: expired (ttm={})", ttm);
            }
            Err(BarSkipReason::IvCalcFailed { spot, ttm }) => {
                skipped_iv_calc_failed += 1;
                if skipped_iv_calc_failed <= 3 {
                    debug!(
                        "IV calculation failed (spot={}, strike={}, close={:?}, ttm={}, option_type={:?})",
                        spot, bar.strike, bar.close, ttm, bar.option_type
                    );
                }
            }
            Err(BarSkipReason::IvValidation(iv)) => {
                skipped_iv_validation += 1;
                if skipped_iv_validation <= 3 {
                    debug!(
                        "IV {} failed validation (bounds: {}-{})",
                        iv,
                        IVValidator::DEFAULT_MIN_IV,
                        IVValidator::DEFAULT_MAX_IV
                    );
                }
            }
        }
    }

    debug!(
        "IV surface for {}: processed {}, collected {} valid points. \
         Skipped: {} invalid prices, {} missing timestamp, {} no spot, \
         {} decimal conv, {} expired, {} IV calc failed, {} IV validation",
        symbol,
        total_options,
        points.len(),
        skipped_invalid_prices,
        skipped_missing_timestamp,
        skipped_no_spot,
        skipped_decimal_conversion,
        skipped_expired,
        skipped_iv_calc_failed,
        skipped_iv_validation
    );

    if points.is_empty() {
        warn!(
            "No valid IV points for {} (all {} options skipped). \
             Breakdown: invalid_prices={}, missing_timestamp={}, no_spot={}, \
             decimal_conv={}, expired={}, iv_calc_failed={}, iv_validation={}",
            symbol,
            total_options,
            skipped_invalid_prices,
            skipped_missing_timestamp,
            skipped_no_spot,
            skipped_decimal_conversion,
            skipped_expired,
            skipped_iv_calc_failed,
            skipped_iv_validation
        );
        return None;
    }

    let surface_spot = latest_spot?;
    let surface_time = latest_timestamp?;

    Some(IVSurface::new(
        points,
        symbol.to_string(),
        surface_time,
        surface_spot,
    ))
}

pub fn calculate_ttm(from: DateTime<Utc>, to_date: NaiveDate, market_close: &MarketTime) -> f64 {
    let from_ts = TradingTimestamp::from_datetime_utc(from);
    let to_date_trading = TradingDate::from_naive_date(to_date);
    from_ts.time_to_expiry(&to_date_trading, market_close)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    fn make_bar(strike: f64, expiration: NaiveDate, is_call: bool, close: f64) -> OptionBar {
        OptionBar {
            strike,
            expiration,
            option_type: if is_call { CallPut::Call } else { CallPut::Put },
            close: Some(close),
            timestamp: None,
        }
    }

    #[test]
    fn test_builds_surface_from_chain() {
        let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let chain = vec![
            make_bar(95.0, exp, true, 6.0),
            make_bar(100.0, exp, true, 3.5),
            make_bar(105.0, exp, true, 1.5),
            make_bar(
                100.0,
                NaiveDate::from_ymd_opt(2025, 3, 21).unwrap(),
                true,
                5.0,
            ),
        ];

        let pricing_time = NaiveDate::from_ymd_opt(2025, 1, 15)
            .unwrap()
            .and_hms_opt(10, 0, 0)
            .unwrap()
            .and_utc();

        let surface = build_iv_surface(&chain, 100.0, pricing_time, "TEST");

        assert!(surface.is_some());
        let surface = surface.unwrap();
        assert_eq!(surface.underlying(), "TEST");
        assert!(!surface.points().is_empty());
    }

    #[test]
    fn test_empty_chain_returns_none() {
        let chain: Vec<OptionBar> = vec![];
        let pricing_time = Utc::now();
        let surface = build_iv_surface(&chain, 100.0, pricing_time, "TEST");
        assert!(surface.is_none());
    }

    #[test]
    fn surface_time_and_spot_come_from_the_latest_bar() {
        let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let day = NaiveDate::from_ymd_opt(2025, 1, 15).unwrap();
        let at = |h| day.and_hms_opt(h, 0, 0).unwrap().and_utc();
        // Latest bar listed first: the result must follow timestamps, not order.
        let chain: Vec<OptionBar> = [(17, 105.0, 1.5), (15, 100.0, 3.5)]
            .into_iter()
            .map(|(hour, strike, close)| OptionBar {
                timestamp: Some(at(hour)),
                ..make_bar(strike, exp, true, close)
            })
            .collect();
        let spot_at = |ts| Some(if ts == at(17) { 102.0 } else { 100.0 });

        let surface = build_iv_surface_with_spots(&chain, &spot_at, "TEST").unwrap();

        assert_eq!(surface.as_of_time(), at(17));
        assert_eq!(surface.spot_price(), Decimal::from(102));
    }

    #[tokio::test]
    async fn minute_aligned_surface_propagates_storage_error_and_skips_not_found() {
        use cs_domain::testing::{FaultInjectingEquityRepo, StubEquityRepo};

        let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let ts_ok = NaiveDate::from_ymd_opt(2025, 1, 15)
            .unwrap()
            .and_hms_opt(15, 0, 0)
            .unwrap()
            .and_utc();
        let ts_bad = ts_ok + chrono::Duration::minutes(1);
        let chain = vec![
            OptionBar {
                timestamp: Some(ts_ok),
                ..make_bar(100.0, exp, true, 3.5)
            },
            OptionBar {
                timestamp: Some(ts_bad),
                ..make_bar(105.0, exp, true, 1.5)
            },
        ];

        // Storage error on one bar timestamp aborts with ReadFailure naming symbol, ts_bad, cause
        let eq_storage =
            FaultInjectingEquityRepo::new(StubEquityRepo::constant_spot(Decimal::from(100)))
                .fail_spot(move |_, t| {
                    (t == ts_bad).then(|| RepositoryError::Storage("corrupt spot".into()))
                });
        let err = build_iv_surface_minute_aligned(&chain, &eq_storage, "TEST")
            .await
            .expect_err("Storage error must return ReadFailure");
        assert_eq!(err.symbol, "TEST");
        assert_eq!(err.time, ts_bad);
        assert!(matches!(err.source, RepositoryError::Storage(_)));
        assert!(err.to_string().contains("corrupt spot"), "{err}");

        // NotFound on one bar timestamp skips only that bar and keeps the valid point;
        // two bars sharing the same NotFound timestamp only query spot once.
        let nf_calls = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let nf_calls_clone = std::sync::Arc::clone(&nf_calls);
        let chain_with_dup_nf = vec![
            OptionBar {
                timestamp: Some(ts_ok),
                ..make_bar(100.0, exp, true, 3.5)
            },
            OptionBar {
                timestamp: Some(ts_bad),
                ..make_bar(105.0, exp, true, 1.5)
            },
            OptionBar {
                timestamp: Some(ts_bad),
                ..make_bar(110.0, exp, true, 0.8)
            },
        ];
        let eq_nf =
            FaultInjectingEquityRepo::new(StubEquityRepo::constant_spot(Decimal::from(100)))
                .fail_spot(move |_, t| {
                    if t == ts_bad {
                        nf_calls_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        Some(RepositoryError::NotFound("gap".into()))
                    } else {
                        None
                    }
                });
        let surface = build_iv_surface_minute_aligned(&chain_with_dup_nf, &eq_nf, "TEST")
            .await
            .expect("NotFound must not fail surface build")
            .expect("valid bar still produces surface");
        assert_eq!(surface.points().len(), 1);
        assert_eq!(surface.points()[0].strike, Decimal::from(100));
        assert_eq!(nf_calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn both_builders_make_the_same_points() {
        let exp = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
        let at = "2025-01-21T15:00:00Z".parse::<DateTime<Utc>>().unwrap();
        let chain: Vec<OptionBar> = [(95.0, 6.0), (100.0, 3.0), (105.0, 1.2)]
            .into_iter()
            .map(|(strike, close)| OptionBar {
                timestamp: Some(at),
                ..make_bar(strike, exp, true, close)
            })
            .collect();
        let one = build_iv_surface(&chain, 100.0, at, "TEST").unwrap();
        let per_bar = build_iv_surface_with_spots(&chain, &|_| Some(100.0), "TEST").unwrap();
        assert_eq!(one.points().len(), 3);
        assert_eq!(
            format!("{:?}", one.points()),
            format!("{:?}", per_bar.points())
        );
    }
}
