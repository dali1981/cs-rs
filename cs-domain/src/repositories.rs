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

/// The last minute bar that had closed by `target_time`. A bar's timestamp
/// is the start of its minute, so the bar stamped 09:35 closes at 09:36;
/// `timestamp <= target` gave a 09:35:00 decision its close, 59 seconds
/// early (RS-6.8).
pub fn last_closed_bar(bars: &[EquityBar], target_time: DateTime<Utc>) -> Option<&EquityBar> {
    bars.iter()
        .filter(|b| b.timestamp + Duration::minutes(1) <= target_time)
        .max_by_key(|b| b.timestamp)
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

/// Results persistence repository
#[async_trait]
pub trait ResultsRepository: Send + Sync {
    async fn save_results(
        &self,
        results: &[CalendarSpreadResult],
        run_id: &str,
    ) -> Result<(), RepositoryError>;

    async fn load_results(
        &self,
        run_id: &str,
    ) -> Result<Vec<CalendarSpreadResult>, RepositoryError>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn spot_uses_the_bar_closed_by_the_target() {
        let at = |minute| Utc.with_ymd_and_hms(2025, 2, 25, 14, minute, 0).unwrap();
        let bars = vec![
            EquityBar {
                close: 100.0,
                timestamp: at(34),
            },
            EquityBar {
                close: 101.0,
                timestamp: at(35),
            },
        ];
        // 09:35:00 ET: the 09:35 bar is still open, the 09:34 bar closed
        assert_eq!(last_closed_bar(&bars, at(35)).unwrap().close, 100.0);
        assert_eq!(last_closed_bar(&bars, at(36)).unwrap().close, 101.0);
        assert!(last_closed_bar(&bars, at(34)).is_none());
    }
}
