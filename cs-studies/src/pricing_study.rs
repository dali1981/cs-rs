//! Pricing study: how well does each way of pricing a leg without a fresh
//! print predict what the contract trades at, independent of any strategy.
//!
//! For a sample of (symbol, date, decision time) and of the contracts that traded
//! that day, one row records what is known at the decision time (the last print and
//! its age, a surface price, a put-call-parity price) next to what happened (the
//! first print after the decision time, if within the horizon, and the spot then).
//! Everything else is a query on the rows:
//!
//! - model error where a print exists: rows with a fresh last print, `surface_px_at_last`
//!   against `last_close`;
//! - which method predicts the fill: rows with a next print, `last_close`,
//!   `surface_px` and `parity_px` against `next_close`, by `last_age_min`;
//! - coverage: the share of rows with a last print of at most X minutes.
//!
//! The surface of a row never contains the row's own contract (`surface_px`), nor
//! its put-call twin (`surface_nt_px`). Rows are drawn from contracts that traded
//! at some point that day, so coverage is read against that universe, and the
//! next-print rows are conditioned on the contract printing again.

use std::collections::{hash_map::DefaultHasher, HashMap};
use std::hash::{Hash, Hasher};

use chrono::{DateTime, Duration, NaiveDate, NaiveTime, Utc};
use rust_decimal::Decimal;

use cs_analytics::{bs_price, BSConfig, IVPoint, IVSurface, PricingModel};
use cs_domain::datetime::eastern_to_utc;
use cs_domain::repositories::{session_spot_bar, EquityDataRepository, OptionsDataRepository};
use cs_domain::{CallPut, EquityBar, MarketTime, OptionBar, RepositoryError, TradingCalendar};
use cs_pricing::iv_surface_builder::{build_iv_surface_with_spots, calculate_ttm};

#[derive(Debug, Clone)]
pub struct StudyConfig {
    pub symbols: Vec<String>,
    pub start: NaiveDate,
    pub end: NaiveDate,
    /// Sample every n-th trading day
    pub every_n_days: usize,
    /// Decision times, Eastern
    pub times: Vec<NaiveTime>,
    /// Contracts drawn per (symbol, date, time)
    pub contracts_per_sample: usize,
    /// A print counts toward the surface and the parity price if it closed this recently
    pub window: Duration,
    /// How far ahead the next print is looked for
    pub horizon: Duration,
    pub pricing_model: PricingModel,
    /// Put and call prints inform one surface: each point is also entered as the other type
    pub merge_types: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum StudyError {
    #[error("repository error: {0}")]
    Repository(#[from] RepositoryError),
}

/// What happened to the sample set of a run
#[derive(Debug, Default, Clone)]
pub struct StudyCounts {
    pub days_read: usize,
    pub days_missing: usize,
    pub samples: usize,
    pub samples_without_spot: usize,
    pub samples_without_surface: usize,
}

/// One contract at one decision time
#[derive(Debug, Clone)]
pub struct Row {
    pub symbol: String,
    pub date: NaiveDate,
    pub time_et: NaiveTime,
    pub strike: f64,
    pub expiration: NaiveDate,
    pub is_call: bool,
    pub dte: i64,
    pub spot: f64,
    pub moneyness: f64,
    pub ttm: f64,
    /// Minutes from the last print's close to the decision time
    pub last_age_min: Option<f64>,
    pub last_close: Option<f64>,
    /// Minutes from the decision time to the next print's close, within the horizon
    pub next_wait_min: Option<f64>,
    pub next_close: Option<f64>,
    pub spot_next: Option<f64>,
    /// Age of the put-call twin's last print, if within the window
    pub twin_age_min: Option<f64>,
    /// The contract's own surface price at the decision time and spot
    pub surface_px: Option<f64>,
    /// The same IV priced at the last print's spot and time (removes drift)
    pub surface_px_at_last: Option<f64>,
    /// The same IV priced at the next print's spot and time (removes drift)
    pub surface_px_at_next: Option<f64>,
    /// As `surface_px` with the twin also left out of the surface
    pub surface_nt_px: Option<f64>,
    pub parity_px: Option<f64>,
    pub surface_points: usize,
    /// Distinct contracts with a valid positive finite print in the 15 minutes before `t` (production count)
    pub prints_15m: usize,
    /// Distinct contracts in that 15-minute window that also produce a valid BS implied volatility
    pub valid_iv_15m: usize,
    /// Minute bars with a print for this contract that day, whole day
    pub day_prints: usize,
    /// Minute bars with a print in the hour before the decision time
    pub hour_prints: usize,
}

type Key = (u64, NaiveDate, bool);

fn key(bar: &OptionBar) -> Key {
    (
        bar.strike.to_bits(),
        bar.expiration,
        matches!(bar.option_type, CallPut::Call),
    )
}

/// A print: the bar's start (what spot lookups use), its close time, its close
struct Print {
    start: DateTime<Utc>,
    closed: DateTime<Utc>,
    close: f64,
}

fn prints_by_contract(bars: &[OptionBar]) -> HashMap<Key, Vec<Print>> {
    let mut map: HashMap<Key, Vec<Print>> = HashMap::new();
    for bar in bars {
        let (Some(start), Some(close)) = (
            bar.timestamp,
            bar.close.filter(|c| c.is_finite() && *c > 0.0),
        ) else {
            continue;
        };
        map.entry(key(bar)).or_default().push(Print {
            start,
            closed: start + Duration::minutes(1),
            close,
        });
    }
    for prints in map.values_mut() {
        prints.sort_by_key(|p| p.closed);
    }
    map
}

fn last_at_or_before(prints: &[Print], t: DateTime<Utc>) -> Option<&Print> {
    let n = prints.partition_point(|p| p.closed <= t);
    n.checked_sub(1).map(|i| &prints[i])
}

fn first_after(prints: &[Print], t: DateTime<Utc>) -> Option<&Print> {
    prints.get(prints.partition_point(|p| p.closed <= t))
}

fn minutes(d: Duration) -> f64 {
    d.num_milliseconds() as f64 / 60_000.0
}

/// Deterministic draw: the same inputs always pick the same contracts
fn draw_order(symbol: &str, date: NaiveDate, t: DateTime<Utc>, k: &Key) -> u64 {
    let mut h = DefaultHasher::new();
    (symbol, date, t, k).hash(&mut h);
    h.finish()
}

fn price_at(spot: f64, strike: f64, ttm: f64, iv: f64, is_call: bool, r: f64) -> Option<f64> {
    let p = bs_price(spot, strike, ttm, iv, is_call, r)?;
    (p.is_finite() && p > 0.0).then_some(p)
}

/// The rows of one (symbol, date, decision time) from the day's option bars
/// (with timestamps) and a spot lookup. Empty if the spot or the surface is missing.
pub fn rows_for_sample(
    symbol: &str,
    date: NaiveDate,
    time_et: NaiveTime,
    bars: &[OptionBar],
    spot_at: &dyn Fn(DateTime<Utc>) -> Option<f64>,
    cfg: &StudyConfig,
    counts: &mut StudyCounts,
) -> Vec<Row> {
    counts.samples += 1;
    let t = eastern_to_utc(date, time_et);
    let Some(spot) = spot_at(t) else {
        counts.samples_without_spot += 1;
        return vec![];
    };
    let r = BSConfig::default().risk_free_rate;
    let close_time = MarketTime::MARKET_CLOSE;
    let provider = cfg.pricing_model.to_provider_with_rate(r);
    let prints = prints_by_contract(bars);

    // The chain a decision at `t` could see: each contract's last print inside the window
    let fresh: Vec<OptionBar> = prints
        .iter()
        .filter_map(|(k, ps)| {
            let p = last_at_or_before(ps, t)?;
            (t - p.closed <= cfg.window).then(|| OptionBar {
                strike: f64::from_bits(k.0),
                expiration: k.1,
                option_type: if k.2 { CallPut::Call } else { CallPut::Put },
                close: Some(p.close),
                timestamp: Some(p.start),
            })
        })
        .collect();
    let Some(surface) = build_iv_surface_with_spots(&fresh, spot_at, symbol) else {
        counts.samples_without_surface += 1;
        return vec![];
    };

    // Production 15-minute density count (`prints_15m`) and its valid-IV subset (`valid_iv_15m`)
    let density_window = Duration::minutes(15);
    let (prints_15m, valid_iv_15m) = if cfg.window == density_window {
        (fresh.len(), surface.points().len())
    } else {
        let fresh_15m: Vec<OptionBar> = prints
            .iter()
            .filter_map(|(k, ps)| {
                let p = last_at_or_before(ps, t)?;
                (t - p.closed <= density_window).then(|| OptionBar {
                    strike: f64::from_bits(k.0),
                    expiration: k.1,
                    option_type: if k.2 { CallPut::Call } else { CallPut::Put },
                    close: Some(p.close),
                    timestamp: Some(p.start),
                })
            })
            .collect();
        let valid_iv = build_iv_surface_with_spots(&fresh_15m, spot_at, symbol)
            .map_or(0, |s| s.points().len());
        (fresh_15m.len(), valid_iv)
    };

    let mut keys: Vec<&Key> = prints.keys().collect();
    keys.sort_by_key(|k| draw_order(symbol, date, t, k));
    keys.truncate(cfg.contracts_per_sample);

    let surface_without = |drop: &dyn Fn(&IVPoint) -> bool| {
        let mut points = surface
            .points()
            .iter()
            .filter(|p| !drop(p))
            .cloned()
            .collect::<Vec<_>>();
        if cfg.merge_types {
            // An option's IV is the same for its put and call: enter every point as both
            let flipped = points
                .iter()
                .map(|p| IVPoint {
                    is_call: !p.is_call,
                    ..p.clone()
                })
                .collect::<Vec<_>>();
            points.extend(flipped);
        }
        IVSurface::new(
            points,
            symbol.to_string(),
            surface.as_of_time(),
            surface.spot_price(),
        )
    };

    let mut rows = Vec::with_capacity(keys.len());
    for k in keys {
        let (strike, expiration, is_call) = (f64::from_bits(k.0), k.1, k.2);
        let ttm = calculate_ttm(t, expiration, &close_time);
        if ttm <= 0.0 {
            continue;
        }
        let Ok(strike_dec) = Decimal::try_from(strike) else {
            continue;
        };
        let own = &prints[k];
        let last = last_at_or_before(own, t);
        let next = first_after(own, t).filter(|p| p.closed - t <= cfg.horizon);

        let same_contract = |p: &IVPoint| {
            p.strike == strike_dec && p.expiration == expiration && p.is_call == is_call
        };
        let same_strike = |p: &IVPoint| p.strike == strike_dec && p.expiration == expiration;
        let loo = surface_without(&same_contract);
        let loo_nt = surface_without(&same_strike);

        let iv = provider.get_iv(&loo, strike_dec, expiration, is_call);
        let surface_px = iv.and_then(|iv| price_at(spot, strike, ttm, iv, is_call, r));
        let at = |p: Option<&Print>| -> Option<f64> {
            let p = p?;
            let s = spot_at(p.start)?;
            let tt = calculate_ttm(p.closed, expiration, &close_time);
            price_at(s, strike, tt, iv?, is_call, r)
        };
        let surface_nt_px = provider
            .get_iv(&loo_nt, strike_dec, expiration, is_call)
            .and_then(|iv| price_at(spot, strike, ttm, iv, is_call, r));

        // Put-call parity from the twin's last print, as the pricer does
        let twin = prints
            .get(&(k.0, k.1, !k.2))
            .and_then(|ps| last_at_or_before(ps, t))
            .filter(|p| t - p.closed <= cfg.window);
        let parity_px = twin.and_then(|p| {
            let pv_strike = strike * (-r * ttm).exp();
            let derived = if is_call {
                p.close + spot - pv_strike
            } else {
                p.close - spot + pv_strike
            };
            (derived > 0.0).then_some(derived)
        });

        rows.push(Row {
            symbol: symbol.to_string(),
            date,
            time_et,
            strike,
            expiration,
            is_call,
            dte: (expiration - date).num_days(),
            spot,
            moneyness: strike / spot,
            ttm,
            last_age_min: last.map(|p| minutes(t - p.closed)),
            last_close: last.map(|p| p.close),
            next_wait_min: next.map(|p| minutes(p.closed - t)),
            next_close: next.map(|p| p.close),
            spot_next: next.and_then(|p| spot_at(p.start)),
            twin_age_min: twin.map(|p| minutes(t - p.closed)),
            surface_px,
            surface_px_at_last: at(last),
            surface_px_at_next: at(next),
            surface_nt_px,
            parity_px,
            surface_points: loo.points().len(),
            prints_15m,
            valid_iv_15m,
            day_prints: own.len(),
            hour_prints: own
                .iter()
                .filter(|p| p.closed <= t && t - p.closed < Duration::minutes(60))
                .count(),
        });
    }
    rows
}

/// Run the study over the configured symbols and days
pub async fn run(
    cfg: &StudyConfig,
    options_repo: &dyn OptionsDataRepository,
    equity_repo: &dyn EquityDataRepository,
) -> Result<(Vec<Row>, StudyCounts), StudyError> {
    let mut rows = Vec::new();
    let mut counts = StudyCounts::default();
    let mut day = cfg.start;
    let mut trading_day_index = 0usize;
    while day <= cfg.end {
        if TradingCalendar::is_trading_day(day) {
            if trading_day_index.is_multiple_of(cfg.every_n_days.max(1)) {
                for symbol in &cfg.symbols {
                    let Some((bars, equity)) =
                        read_day(options_repo, equity_repo, symbol, day).await?
                    else {
                        counts.days_missing += 1;
                        continue;
                    };
                    counts.days_read += 1;
                    let spot_at = |ts: DateTime<Utc>| -> Option<f64> {
                        session_spot_bar(&equity, ts).ok().map(|b| b.close)
                    };
                    for time in &cfg.times {
                        rows.extend(rows_for_sample(
                            symbol,
                            day,
                            *time,
                            &bars,
                            &spot_at,
                            cfg,
                            &mut counts,
                        ));
                    }
                }
            }
            trading_day_index += 1;
        }
        day = day.succ_opt().expect("date in range");
    }
    Ok((rows, counts))
}

/// A day with no option or equity file is skipped; any other error stops the run
async fn read_day(
    options_repo: &dyn OptionsDataRepository,
    equity_repo: &dyn EquityDataRepository,
    symbol: &str,
    day: NaiveDate,
) -> Result<Option<(Vec<OptionBar>, Vec<EquityBar>)>, StudyError> {
    let bars = match options_repo.get_option_minute_bars(symbol, day).await {
        Ok(b) => b,
        Err(RepositoryError::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let equity = match equity_repo.get_bars(symbol, day).await {
        Ok(b) => b,
        Err(RepositoryError::NotFound(_)) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    Ok(Some((bars, equity)))
}

fn cell(x: Option<f64>) -> String {
    x.map(|v| format!("{v}")).unwrap_or_default()
}

impl Row {
    pub const CSV_HEADER: &'static str = "symbol,date,time_et,strike,expiration,is_call,dte,spot,\
moneyness,ttm,last_age_min,last_close,next_wait_min,next_close,spot_next,twin_age_min,surface_px,\
surface_px_at_last,surface_px_at_next,surface_nt_px,parity_px,surface_points,prints_15m,valid_iv_15m,day_prints,hour_prints";

    pub fn csv_line(&self) -> String {
        [
            self.symbol.clone(),
            self.date.to_string(),
            self.time_et.format("%H:%M").to_string(),
            self.strike.to_string(),
            self.expiration.to_string(),
            self.is_call.to_string(),
            self.dte.to_string(),
            self.spot.to_string(),
            self.moneyness.to_string(),
            self.ttm.to_string(),
            cell(self.last_age_min),
            cell(self.last_close),
            cell(self.next_wait_min),
            cell(self.next_close),
            cell(self.spot_next),
            cell(self.twin_age_min),
            cell(self.surface_px),
            cell(self.surface_px_at_last),
            cell(self.surface_px_at_next),
            cell(self.surface_nt_px),
            cell(self.parity_px),
            self.surface_points.to_string(),
            self.prints_15m.to_string(),
            self.valid_iv_15m.to_string(),
            self.day_prints.to_string(),
            self.hour_prints.to_string(),
        ]
        .join(",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn noon() -> NaiveTime {
        NaiveTime::from_hms_opt(12, 0, 0).unwrap()
    }

    fn t0() -> DateTime<Utc> {
        eastern_to_utc(ymd(2025, 3, 3), noon())
    }

    fn cfg() -> StudyConfig {
        StudyConfig {
            symbols: vec!["T".into()],
            start: ymd(2025, 3, 3),
            end: ymd(2025, 3, 3),
            every_n_days: 1,
            times: vec![noon()],
            contracts_per_sample: 100,
            window: Duration::minutes(15),
            horizon: Duration::minutes(30),
            pricing_model: PricingModel::StickyStrike,
            merge_types: false,
        }
    }

    fn rows_of(bars: &[OptionBar]) -> Vec<Row> {
        let mut counts = StudyCounts::default();
        rows_for_sample(
            "T",
            ymd(2025, 3, 3),
            noon(),
            bars,
            &|_| Some(100.0),
            &cfg(),
            &mut counts,
        )
    }

    /// A bar priced by Black-Scholes at a flat 40% vol, so a surface built from the
    /// other strikes must price a left-out strike back at its own print
    fn flat_vol_bar(strike: f64, is_call: bool, start: DateTime<Utc>) -> OptionBar {
        let exp = ymd(2025, 4, 18);
        let ttm = calculate_ttm(start + Duration::minutes(1), exp, &MarketTime::new(16, 0));
        let r = BSConfig::default().risk_free_rate;
        OptionBar {
            strike,
            expiration: exp,
            option_type: if is_call { CallPut::Call } else { CallPut::Put },
            close: Some(
                bs_price(100.0, strike, ttm, 0.40, is_call, r).expect("valid bs_price inputs"),
            ),
            timestamp: Some(start),
        }
    }

    #[test]
    fn left_out_contract_is_priced_back_on_a_flat_surface() {
        // bar starts 3 minutes before t and closes 2 minutes before it
        let start = t0() - Duration::minutes(3);
        let bars: Vec<OptionBar> = [90.0, 95.0, 100.0, 105.0, 110.0]
            .into_iter()
            .map(|k| flat_vol_bar(k, true, start))
            .collect();
        let rows = rows_of(&bars);
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|r| r.day_prints == 1 && r.hour_prints == 1));
        for row in &rows {
            let (printed, model) = (row.last_close.unwrap(), row.surface_px_at_last.unwrap());
            assert!(
                (printed - model).abs() < 1e-3 * printed.max(1.0),
                "{} {printed} {model}",
                row.strike
            );
            assert_eq!(row.surface_points, 4, "the contract itself is left out");
            assert!((row.last_age_min.unwrap() - 2.0).abs() < 1e-9);
            assert!(row.next_close.is_none());
        }
    }

    #[test]
    fn next_print_inside_the_horizon_only() {
        let mut bars: Vec<OptionBar> = [95.0, 100.0, 105.0]
            .into_iter()
            .map(|k| flat_vol_bar(k, true, t0() - Duration::minutes(5)))
            .collect();
        bars.push(flat_vol_bar(100.0, true, t0() + Duration::minutes(9))); // closes t+10
        bars.push(flat_vol_bar(105.0, true, t0() + Duration::minutes(44))); // closes t+45
        let rows = rows_of(&bars);
        let at = |k: f64| rows.iter().find(|r| r.strike == k).unwrap();
        assert_eq!(at(100.0).next_wait_min, Some(10.0));
        assert_eq!(
            at(105.0).next_wait_min,
            None,
            "45 minutes is past the horizon"
        );
        assert_eq!(at(95.0).next_wait_min, None);
    }

    #[test]
    fn stale_print_is_kept_but_stays_out_of_the_surface() {
        let mut bars: Vec<OptionBar> = [95.0, 100.0, 105.0]
            .into_iter()
            .map(|k| flat_vol_bar(k, true, t0() - Duration::minutes(5)))
            .collect();
        bars.push(flat_vol_bar(110.0, true, t0() - Duration::minutes(120)));
        let rows = rows_of(&bars);
        let stale = rows.iter().find(|r| r.strike == 110.0).unwrap();
        assert!(stale.last_age_min.unwrap() > 100.0);
        assert_eq!(stale.surface_points, 3);
        assert!(stale.surface_px.is_some(), "priced from the other strikes");
    }

    #[test]
    fn missing_spot_gives_no_rows() {
        let mut counts = StudyCounts::default();
        let rows = rows_for_sample(
            "T",
            ymd(2025, 3, 3),
            noon(),
            &[],
            &|_| None,
            &cfg(),
            &mut counts,
        );
        assert!(rows.is_empty());
        assert_eq!(counts.samples_without_spot, 1);
    }

    #[test]
    fn parity_price_comes_from_the_twin_and_matches_the_model() {
        let start = t0() - Duration::minutes(3);
        let mut bars: Vec<OptionBar> = [90.0, 95.0, 105.0, 110.0]
            .into_iter()
            .map(|k| flat_vol_bar(k, true, start))
            .collect();
        bars.push(flat_vol_bar(100.0, false, start)); // the put prints, its call does not
        bars.push(flat_vol_bar(100.0, true, t0() + Duration::minutes(5))); // call prints later
        let rows = rows_of(&bars);
        let call = rows
            .iter()
            .find(|r| r.strike == 100.0 && r.is_call)
            .unwrap();
        // no call print before t, a fresh put twin: parity gives the call a price near
        // the flat-vol model price (spot unchanged, 3 minutes of time decay)
        assert!(call.last_close.is_none());
        assert!(call.twin_age_min.is_some());
        let (parity, model) = (call.parity_px.unwrap(), call.surface_px.unwrap());
        assert!(
            (parity - model).abs() < 0.02 * model,
            "parity {parity} model {model}"
        );
    }

    /// With put and call merged, a call with no print is priced from the put at its strike
    #[test]
    fn merged_types_price_a_call_from_its_twin() {
        let start = t0() - Duration::minutes(3);
        let mut bars: Vec<OptionBar> = vec![flat_vol_bar(100.0, false, start)]; // only the put prints
        bars.push(flat_vol_bar(100.0, true, t0() + Duration::minutes(5))); // call prints later
        let call_px = |merge: bool| {
            let mut counts = StudyCounts::default();
            let c = StudyConfig {
                merge_types: merge,
                pricing_model: PricingModel::StickyMoneyness,
                ..cfg()
            };
            rows_for_sample(
                "T",
                ymd(2025, 3, 3),
                noon(),
                &bars,
                &|_| Some(100.0),
                &c,
                &mut counts,
            )
            .into_iter()
            .find(|r| r.is_call)
            .and_then(|r| r.surface_px)
        };
        assert!(
            call_px(false).is_none(),
            "same-type surface has no call point"
        );
        let merged = call_px(true).expect("priced from the put's IV");
        assert!(merged > 0.0);
    }

    #[test]
    fn prints_15m_counts_valid_prints_even_when_iv_fails() {
        let start = t0() - Duration::minutes(3);
        let exp = ymd(2025, 4, 18);
        let mut bars: Vec<OptionBar> = [95.0, 100.0, 105.0]
            .into_iter()
            .map(|k| flat_vol_bar(k, true, start))
            .collect();
        // Deep ITM call priced below intrinsic ($50 strike with $100 spot -> intrinsic ~$50, close = 1.0):
        // valid positive print, but BS IV fails.
        bars.push(OptionBar {
            strike: 50.0,
            expiration: exp,
            option_type: CallPut::Call,
            close: Some(1.0),
            timestamp: Some(start),
        });
        let rows = rows_of(&bars);
        assert_eq!(rows[0].prints_15m, 4);
        assert_eq!(rows[0].valid_iv_15m, 3);
    }

    #[test]
    fn prints_15m_excludes_older_bars_in_120m_surface_window() {
        let mut bars: Vec<OptionBar> = [95.0, 100.0, 105.0]
            .into_iter()
            .map(|k| flat_vol_bar(k, true, t0() - Duration::minutes(5)))
            .collect();
        // 40 min old: inside 120m surface window, outside 15m density window
        bars.push(flat_vol_bar(110.0, true, t0() - Duration::minutes(41)));
        let mut counts = StudyCounts::default();
        let c = StudyConfig {
            window: Duration::minutes(120),
            ..cfg()
        };
        let rows = rows_for_sample(
            "T",
            ymd(2025, 3, 3),
            noon(),
            &bars,
            &|_| Some(100.0),
            &c,
            &mut counts,
        );
        let r95 = rows.iter().find(|r| r.strike == 95.0).unwrap();
        assert_eq!(r95.surface_points, 3); // 4 total minus self
        assert_eq!(r95.prints_15m, 3);
        assert_eq!(r95.valid_iv_15m, 3);
    }

    #[test]
    fn at_0935_et_only_prints_closing_by_0935_are_counted() {
        let d = ymd(2025, 3, 3);
        let t935 = NaiveTime::from_hms_opt(9, 35, 0).unwrap();
        let utc935 = eastern_to_utc(d, t935);
        let bars = vec![
            flat_vol_bar(95.0, true, utc935 - Duration::minutes(4)), // 09:31, closes 09:32
            flat_vol_bar(100.0, true, utc935 - Duration::minutes(1)), // 09:34, closes 09:35 (included)
            flat_vol_bar(105.0, true, utc935), // 09:35, closes 09:36 (excluded)
        ];
        let mut counts = StudyCounts::default();
        let rows = rows_for_sample("T", d, t935, &bars, &|_| Some(100.0), &cfg(), &mut counts);
        assert_eq!(rows.len(), 3);
        assert!(rows
            .iter()
            .find(|r| r.strike == 105.0)
            .unwrap()
            .last_close
            .is_none());
        assert!(rows
            .iter()
            .all(|r| r.prints_15m == 2 && r.valid_iv_15m == 2));
    }

    #[tokio::test]
    async fn app11_pricing_study_fails_loudly_on_corrupt_files() {
        use cs_domain::testing::{StubEquityRepo, StubOptionsRepo};

        let bad_opts =
            StubOptionsRepo::failing(|| RepositoryError::Storage("corrupt options".into()));
        let bad_eq = StubEquityRepo::failing(|| RepositoryError::Storage("corrupt equity".into()));
        assert!(matches!(
            run(&cfg(), &bad_opts, &bad_eq).await,
            Err(StudyError::Repository(RepositoryError::Storage(_)))
        ));
        let ok_opts = StubOptionsRepo::failing(|| RepositoryError::Storage("corrupt".into()))
            .with_minute_bars(|_, _| Ok(vec![]));
        assert!(matches!(
            run(&cfg(), &ok_opts, &bad_eq).await,
            Err(StudyError::Repository(RepositoryError::Storage(_)))
        ));
    }
}
