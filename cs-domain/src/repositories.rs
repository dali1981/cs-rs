use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use thiserror::Error;

use crate::datetime::{MarketTime, EASTERN};
use crate::entities::*;
use crate::timing::TradingCalendar;
use crate::value_objects::*;

#[derive(Error, Debug)]
pub enum RepositoryError {
    #[error("Data not found: {0}")]
    NotFound(String),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Parse error: {0}")]
    Parse(String),
    #[error("Polars error: {0}")]
    Polars(String),
}

/// Earnings data repository
#[async_trait]
pub trait EarningsRepository: Send + Sync {
    async fn load_earnings(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
        symbols: Option<&[String]>,
    ) -> Result<Vec<EarningsEvent>, RepositoryError>;
}

/// Default for the oldest option bar an as-of lookup accepts, in minutes
/// from the bar's close to the target time (RS-6.2)
pub const DEFAULT_MAX_OPTION_BAR_AGE_MINUTES: u32 = 15;

/// The time of an option snapshot: its latest bar's timestamp, the data
/// actually used, or `fallback` when no bar carries one. Exit lookups
/// reported the target time instead, while entry reported the bar time
/// (RS-6.6).
pub fn snapshot_time(bars: &[OptionBar], fallback: DateTime<Utc>) -> DateTime<Utc> {
    bars.iter()
        .filter_map(|bar| bar.timestamp)
        .max()
        .unwrap_or(fallback)
}

/// Each contract's last bar that had closed by `target` and closed at most `max_age`
/// before it. A bar stamped 09:34 closes at 09:35; bars without a timestamp or a
/// positive close (null, zero, negative, NaN) are skipped first, so an older valid print
/// stands in for a newer unusable one. This is the density rule; the legacy as-of chain
/// takes the latest bar first.
pub fn last_prints_within(
    bars: &[OptionBar],
    target: DateTime<Utc>,
    max_age: Duration,
) -> Vec<OptionBar> {
    let mut last: std::collections::HashMap<(u64, NaiveDate, bool), &OptionBar> =
        std::collections::HashMap::new();
    for bar in bars {
        let (Some(start), Some(close)) = (bar.timestamp, bar.close) else {
            continue;
        };
        let closed = start + Duration::minutes(1);
        // `!(close > 0.0)` also rejects NaN, which `close <= 0.0` lets through
        if !(close > 0.0) || closed > target || target - closed > max_age {
            continue;
        }
        let key = (
            bar.strike.to_bits(),
            bar.expiration,
            matches!(bar.option_type, CallPut::Call),
        );
        if last
            .get(&key)
            .is_none_or(|prev| prev.timestamp < bar.timestamp)
        {
            last.insert(key, bar);
        }
    }
    last.into_values().cloned().collect()
}

/// The `within` chain for an adapter whose storage is the day's minute bars:
/// [`last_prints_within`] over `get_option_minute_bars`, or NotFound when nothing qualifies.
pub async fn within_from_minute_bars<R: OptionsDataRepository + ?Sized>(
    repo: &R,
    underlying: &str,
    target_time: DateTime<Utc>,
    max_age: Duration,
) -> Result<Vec<OptionBar>, RepositoryError> {
    let bars = repo
        .get_option_minute_bars(underlying, target_time.date_naive())
        .await?;
    let chain = last_prints_within(&bars, target_time, max_age);
    if chain.is_empty() {
        return Err(RepositoryError::NotFound(format!(
            "No option bars closed within {} minutes before {} for {}",
            max_age.num_minutes(),
            target_time,
            underlying
        )));
    }
    Ok(chain)
}

/// Options data repository
///
/// All methods return domain types (`Vec<OptionBar>`). Repository implementations
/// are responsible for converting provider-specific storage formats (DataFrames,
/// provider DTOs, parquet files) to these canonical types internally.
#[async_trait]
pub trait OptionsDataRepository: Send + Sync {
    /// Get option bars for a specific date (daily aggregated snapshot)
    async fn get_option_bars(
        &self,
        underlying: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError>;

    /// Get minute-level option bars for a specific date
    async fn get_option_minute_bars(
        &self,
        underlying: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError>;

    /// Get option chain snapshot at a specific point in time (minute-aligned).
    ///
    /// Returns each contract's last minute bar that had closed by
    /// `target_time` (a bar stamped 09:34 closes at 09:35), and closed no
    /// longer ago than the repository's maximum bar age. A contract whose
    /// last trade is older is left out, so its leg reads as missing rather
    /// than as a current price (RS-6.2, RS-6.8).
    async fn get_option_bars_at_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError>;

    /// The chain at `target_time` with an explicit age bound: each contract's last usable bar
    /// that closed by it and no more than `max_age` before it, with its timestamp.
    ///
    /// For pricing, which reads a longer window than trade selection does (the repository's
    /// own bound). No default body: every adapter states how its own storage answers this,
    /// so a new adapter cannot silently fail at run time. Adapters built on minute bars call
    /// [`within_from_minute_bars`]; the age rule itself is [`last_prints_within`] (ADR-0011).
    async fn get_option_bars_at_time_within(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_age: Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError>;

    /// Get option chain snapshot at or after a specific time (forward-looking).
    ///
    /// For exit pricing when no data exists at the exact time (illiquid stocks).
    /// First tries the backward lookup of `get_option_bars_at_time`, then
    /// looks forward up to max_forward_minutes.
    /// Returns `(bars, actual_snapshot_time)` where `actual_snapshot_time` is the
    /// timestamp of the data actually used.
    async fn get_option_bars_at_or_after_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_forward_minutes: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError>;

    async fn get_available_expirations(
        &self,
        underlying: &str,
        as_of_date: NaiveDate,
    ) -> Result<Vec<NaiveDate>, RepositoryError>;

    async fn get_available_strikes(
        &self,
        underlying: &str,
        expiration: NaiveDate,
        as_of_date: NaiveDate,
    ) -> Result<Vec<Strike>, RepositoryError>;
}

/// The oldest spot bar accepted, in minutes from its close to the target
/// time: the bound options have (RS-0.11). An illiquid name's last print
/// from hours earlier is not its spot.
pub const MAX_SPOT_BAR_AGE_MINUTES: i64 = 15;

/// The spot at `target_time`: the last regular-session bar closed by it,
/// no more than [`MAX_SPOT_BAR_AGE_MINUTES`] before it.
/// A bar's timestamp is the start of its minute, so the bar stamped 09:35
/// closes at 09:36; `timestamp <= target` gave a 09:35:00 decision its
/// close, 59 seconds early (RS-6.8).
///
/// A target outside the session (before a regular minute has closed, after
/// the close, or on a closed day) is an error: the bar at or before it was
/// a pre- or after-market print, such as 17:35 and 05:35 ET hedges (RS-6.3).
pub fn session_spot_bar(
    bars: &[EquityBar],
    target_time: DateTime<Utc>,
) -> Result<&EquityBar, RepositoryError> {
    if !TradingCalendar::in_regular_session(target_time - Duration::minutes(1)) {
        return Err(RepositoryError::NotFound(format!(
            "{target_time} is outside the regular session; no spot"
        )));
    }
    let session: Vec<&EquityBar> = bars
        .iter()
        .filter(|b| TradingCalendar::in_regular_session(b.timestamp))
        .collect();
    session
        .into_iter()
        .filter(|b| b.timestamp + Duration::minutes(1) <= target_time)
        .max_by_key(|b| b.timestamp)
        .filter(|b| {
            target_time - (b.timestamp + Duration::minutes(1))
                <= Duration::minutes(MAX_SPOT_BAR_AGE_MINUTES)
        })
        .ok_or_else(|| {
            RepositoryError::NotFound(format!(
                "No regular-session bar closed within {MAX_SPOT_BAR_AGE_MINUTES} minutes of {target_time}"
            ))
        })
}

/// Equity data repository
#[async_trait]
pub trait EquityDataRepository: Send + Sync {
    async fn get_spot_price(
        &self,
        symbol: &str,
        target_time: DateTime<Utc>,
    ) -> Result<SpotPrice, RepositoryError>;

    /// Get minute-level equity bars for a specific date.
    ///
    /// Returns domain `EquityBar` types. Repository implementations convert
    /// their internal storage format before returning.
    async fn get_bars(
        &self,
        symbol: &str,
        date: NaiveDate,
    ) -> Result<Vec<EquityBar>, RepositoryError>;

    /// Daily closes for the `count` trading days before `before` (an ET
    /// date), oldest first. Each is the day's last regular-session minute
    /// bar: opening at or after 09:30 ET and before the day's close (16:00,
    /// or 13:00 on an early close).
    ///
    /// Holidays are not trading days; a trading day with no such bar
    /// (missing data) is skipped. The walk back stops after `2 * count + 10`
    /// trading days, so fewer than `count` closes can come back; callers
    /// check the length.
    async fn get_daily_closes(
        &self,
        symbol: &str,
        before: NaiveDate,
        count: usize,
    ) -> Result<Vec<EquityBar>, RepositoryError> {
        let open = MarketTime::MARKET_OPEN.to_naive_time();
        let mut closes = Vec::with_capacity(count);
        let mut date = before;
        for _ in 0..(2 * count + 10) {
            if closes.len() == count {
                break;
            }
            date = TradingCalendar::previous_trading_day(date);
            let bars = match self.get_bars(symbol, date).await {
                Ok(bars) => bars,
                Err(RepositoryError::NotFound(_)) => continue,
                Err(e) => return Err(e),
            };
            let close = TradingCalendar::session_close(date);
            let session_close = bars
                .into_iter()
                .filter(|bar| {
                    let et = bar.timestamp.with_timezone(&EASTERN);
                    et.date_naive() == date && et.time() >= open && et.time() < close
                })
                .max_by_key(|bar| bar.timestamp);
            if let Some(bar) = session_close {
                closes.push(bar);
            }
        }
        closes.reverse();
        Ok(closes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn bar(minute: u32, hour: u32, close: f64) -> EquityBar {
        EquityBar {
            close,
            timestamp: Utc.with_ymd_and_hms(2025, 2, 25, hour, minute, 0).unwrap(),
        }
    }

    /// 2025-02-25 is EST: 09:35 ET = 14:35Z, 15:59 ET = 20:59Z
    #[test]
    fn spot_uses_the_bar_closed_by_the_target() {
        let at = |hour, minute| Utc.with_ymd_and_hms(2025, 2, 25, hour, minute, 0).unwrap();
        let bars = vec![bar(34, 14, 100.0), bar(35, 14, 101.0)];
        // 09:35:00 ET: the 09:35 bar is still open, the 09:34 bar closed
        assert_eq!(session_spot_bar(&bars, at(14, 35)).unwrap().close, 100.0);
        assert_eq!(session_spot_bar(&bars, at(14, 36)).unwrap().close, 101.0);
    }

    /// AAPL hedged at 17:35 and 05:35 ET on pre- and after-market prints (RS-6.3)
    #[test]
    fn spot_price_rejects_after_hours_target() {
        let at = |hour, minute| Utc.with_ymd_and_hms(2025, 2, 25, hour, minute, 0).unwrap();
        let bars = vec![
            bar(0, 13, 99.0),   // 08:00 ET, pre-market
            bar(58, 20, 100.0), // 15:58 ET
            bar(59, 20, 101.0), // 15:59 ET
            bar(0, 21, 102.0),  // 16:00 ET, after hours
            bar(35, 22, 103.0), // 17:35 ET
        ];
        assert!(session_spot_bar(&bars, at(22, 35)).is_err(), "17:35 ET");
        assert!(session_spot_bar(&bars, at(10, 35)).is_err(), "05:35 ET");
        assert!(
            session_spot_bar(&bars, at(14, 30)).is_err(),
            "09:30 ET, nothing closed yet"
        );
        assert_eq!(session_spot_bar(&bars, at(20, 59)).unwrap().close, 100.0);
        assert_eq!(session_spot_bar(&bars, at(21, 0)).unwrap().close, 101.0);
    }

    /// A bar closed hours before the target is not the spot (RS-0.11)
    #[test]
    fn spot_rejects_a_stale_bar() {
        let at = |hour, minute| Utc.with_ymd_and_hms(2025, 2, 25, hour, minute, 0).unwrap();
        let bars = vec![bar(35, 14, 100.0)]; // 09:35 ET, closes 09:36
                                             // 15 minutes after the close is the limit
        assert!(session_spot_bar(&bars, at(14, 51)).is_ok());
        assert!(session_spot_bar(&bars, at(14, 52)).is_err());
        assert!(session_spot_bar(&bars, at(19, 0)).is_err(), "14:00 ET");
    }

    fn print(strike: f64, start_minute: i64, close: f64) -> OptionBar {
        OptionBar {
            strike,
            expiration: NaiveDate::from_ymd_opt(2025, 4, 18).unwrap(),
            option_type: CallPut::Call,
            close: Some(close),
            timestamp: Some(
                Utc.with_ymd_and_hms(2025, 3, 3, 17, 0, 0).unwrap()
                    + Duration::minutes(start_minute),
            ),
        }
    }

    /// A bar without a usable close is skipped, so an older valid print stands: bars at 15:40
    /// (1.20) and 15:43 (null or NaN) with the target at 15:45 give 1.20. The legacy as-of chain
    /// takes the latest bar first and would carry no price here; `within` is the density rule.
    #[test]
    fn last_prints_within_skips_unusable_closes_and_keeps_the_last_valid_print() {
        let target = Utc.with_ymd_and_hms(2025, 3, 3, 18, 0, 0).unwrap();
        let at = |minutes_before_target: i64, close: Option<f64>| OptionBar {
            close,
            ..print(100.0, 60 - minutes_before_target - 1, 0.0)
        };
        for bad in [None, Some(f64::NAN), Some(0.0), Some(-1.0)] {
            let bars = vec![at(5, Some(1.20)), at(2, bad)];
            let chain = last_prints_within(&bars, target, Duration::minutes(30));
            assert_eq!(chain.len(), 1, "{bad:?}");
            assert_eq!(chain[0].close, Some(1.20), "{bad:?}");
        }
    }

    /// A repository that holds one day of minute bars and nothing else
    struct MinuteRepo(Vec<OptionBar>);

    #[async_trait]
    impl OptionsDataRepository for MinuteRepo {
        async fn get_option_bars(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            Err(RepositoryError::NotFound("minute repo".into()))
        }
        async fn get_option_minute_bars(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            Ok(self.0.clone())
        }
        async fn get_option_bars_at_time(
            &self,
            _: &str,
            _: DateTime<Utc>,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            Err(RepositoryError::NotFound("minute repo".into()))
        }
        async fn get_option_bars_at_time_within(
            &self,
            u: &str,
            t: DateTime<Utc>,
            a: Duration,
        ) -> Result<Vec<OptionBar>, RepositoryError> {
            within_from_minute_bars(self, u, t, a).await
        }
        async fn get_option_bars_at_or_after_time(
            &self,
            _: &str,
            _: DateTime<Utc>,
            _: u32,
        ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
            Err(RepositoryError::NotFound("minute repo".into()))
        }
        async fn get_available_expirations(
            &self,
            _: &str,
            _: NaiveDate,
        ) -> Result<Vec<NaiveDate>, RepositoryError> {
            Err(RepositoryError::NotFound("minute repo".into()))
        }
        async fn get_available_strikes(
            &self,
            _: &str,
            _: NaiveDate,
            _: NaiveDate,
        ) -> Result<Vec<Strike>, RepositoryError> {
            Err(RepositoryError::NotFound("minute repo".into()))
        }
    }

    /// The adapter-level answer is the shared age rule, and "nothing qualifies" is NotFound,
    /// never an empty chain returned as Ok
    #[tokio::test]
    async fn within_from_minute_bars_applies_the_age_rule_and_never_returns_an_empty_ok() {
        let target = Utc.with_ymd_and_hms(2025, 3, 3, 18, 0, 0).unwrap();
        let repo = MinuteRepo(vec![print(100.0, 40, 2.0), print(105.0, 5, 9.0)]);
        let chain = repo
            .get_option_bars_at_time_within("X", target, Duration::minutes(30))
            .await
            .unwrap();
        assert_eq!(chain.len(), 1);
        assert_eq!(chain[0].strike, 100.0);
        let none = repo
            .get_option_bars_at_time_within("X", target, Duration::minutes(5))
            .await;
        assert!(matches!(none, Err(RepositoryError::NotFound(_))));
    }

    /// The last bar per contract that closed in (target - max_age, target]
    #[test]
    fn last_prints_within_takes_the_latest_closed_bar_inside_the_age() {
        let target = Utc.with_ymd_and_hms(2025, 3, 3, 18, 0, 0).unwrap();
        let bars = vec![
            print(100.0, 20, 1.0), // closes 17:21, 39 min before
            print(100.0, 40, 2.0), // closes 17:41, 19 min before: the latest
            print(100.0, 59, 3.0), // closes 18:00 = target: closed by it
            print(105.0, 61, 9.0), // closes 18:02: not closed yet
            print(110.0, 10, 4.0), // closes 17:11, 49 min before: too old for 30
        ];
        let chain = last_prints_within(&bars, target, Duration::minutes(30));
        assert_eq!(chain.len(), 1);
        assert_eq!((chain[0].strike, chain[0].close), (100.0, Some(3.0)));
        let wide = last_prints_within(&bars, target, Duration::minutes(60));
        assert_eq!(wide.len(), 2, "the 110 strike comes back with a wider age");
    }
}
