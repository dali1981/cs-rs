use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Timelike, Utc};
use chrono_tz::America::New_York;
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use crate::value_objects::ValidationError;

/// US Eastern timezone (handles EST/EDT automatically)
pub const EASTERN: Tz = New_York;

/// Convert Eastern time to UTC
///
/// Takes a date and time in US Eastern timezone and returns the equivalent UTC datetime.
/// Automatically handles EST/EDT transitions. A local time that happens twice (the autumn
/// overlap) is read as its first occurrence; one that does not exist (the spring gap) is read
/// as the instant the clock jumps to. Neither panics.
pub fn eastern_to_utc(date: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
    let naive_dt = date.and_time(time);
    EASTERN
        .from_local_datetime(&naive_dt)
        .earliest()
        // in a gap: one hour later is a real local time
        .or_else(|| {
            EASTERN
                .from_local_datetime(&(naive_dt + Duration::hours(1)))
                .earliest()
        })
        .expect("a local time one hour later than a DST gap exists")
        .with_timezone(&Utc)
}

/// Get current time in Eastern timezone
pub fn now_eastern() -> DateTime<Tz> {
    Utc::now().with_timezone(&EASTERN)
}

/// Days since Unix epoch (1970-01-01).
/// This is the internal representation matching Polars Date type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TradingDate(i32);

/// Nanoseconds since Unix epoch (1970-01-01).
/// This is the internal representation matching Polars Datetime type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TradingTimestamp(i64);

/// Time of day for market operations (no date component)
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(try_from = "RawMarketTime", into = "RawMarketTime")]
pub struct MarketTime {
    time: NaiveTime,
}

/// Wire shape of [`MarketTime`], so deserialization goes through [`MarketTime::new`].
#[derive(Serialize, Deserialize)]
struct RawMarketTime {
    hour: u32,
    minute: u32,
}

impl TryFrom<RawMarketTime> for MarketTime {
    type Error = ValidationError;

    fn try_from(raw: RawMarketTime) -> Result<Self, Self::Error> {
        Self::new(raw.hour, raw.minute)
    }
}

impl From<MarketTime> for RawMarketTime {
    fn from(time: MarketTime) -> Self {
        Self {
            hour: time.hour(),
            minute: time.minute(),
        }
    }
}

// Constants
/// Days in the year used to turn calendar time into years (act/365). One value for
/// the whole workspace; `cs_analytics::YEAR_DAYS` must equal it (pinned in cs-pricing).
pub const YEAR_DAYS: f64 = 365.0;
const NANOS_PER_SECOND: i64 = 1_000_000_000;
const NANOS_PER_DAY: i64 = 86_400 * NANOS_PER_SECOND;

impl TradingDate {
    /// Unix epoch reference date (1970-01-01)
    fn unix_epoch() -> NaiveDate {
        const UNIX_EPOCH: NaiveDate = match NaiveDate::from_ymd_opt(1970, 1, 1) {
            Some(date) => date,
            None => panic!("invalid Unix epoch"),
        };
        UNIX_EPOCH
    }

    /// Create from days since Unix epoch (Polars Date format)
    pub fn from_polars_date(days: i32) -> Self {
        Self(days)
    }

    /// Create from NaiveDate
    pub fn from_naive_date(date: NaiveDate) -> Self {
        let days = (date - Self::unix_epoch()).num_days() as i32;
        Self(days)
    }

    /// Create from year/month/day
    pub fn from_ymd(year: i32, month: u32, day: u32) -> Option<Self> {
        NaiveDate::from_ymd_opt(year, month, day).map(Self::from_naive_date)
    }

    /// Convert to Polars Date format (for filtering)
    pub fn to_polars_date(&self) -> i32 {
        self.0
    }

    /// Convert to NaiveDate (for display or external APIs)
    pub fn to_naive_date(&self) -> NaiveDate {
        Self::unix_epoch() + Duration::days(self.0 as i64)
    }

    /// Days to expiry from another date (self - from)
    pub fn dte(&self, from: &TradingDate) -> i32 {
        self.0 - from.0
    }

    /// Add days
    pub fn add_days(&self, days: i32) -> Self {
        Self(self.0 + days)
    }

    /// Subtract days
    pub fn sub_days(&self, days: i32) -> Self {
        Self(self.0 - days)
    }

    /// Combine with time to create timestamp
    pub fn with_time(&self, time: &MarketTime) -> TradingTimestamp {
        // Convert MarketTime (Eastern) to UTC
        let utc_datetime = eastern_to_utc(self.to_naive_date(), time.to_naive_time());
        TradingTimestamp::from_datetime_utc(utc_datetime)
    }

    /// Combine with an Eastern time of day to create a timestamp, as
    /// `with_time` does. It used to add the time to UTC midnight (RS-3.7).
    pub fn with_naive_time(&self, time: NaiveTime) -> TradingTimestamp {
        TradingTimestamp::from_datetime_utc(eastern_to_utc(self.to_naive_date(), time))
    }
}

impl TradingTimestamp {
    /// Create from nanoseconds since Unix epoch
    pub fn from_nanos(nanos: i64) -> Self {
        Self(nanos)
    }

    /// Create from DateTime<Utc>
    pub fn from_datetime_utc(dt: DateTime<Utc>) -> Self {
        Self(dt.timestamp_nanos_opt().unwrap_or(0))
    }

    /// Convert to nanoseconds (for Polars filtering)
    pub fn to_nanos(&self) -> i64 {
        self.0
    }

    /// Convert to DateTime<Utc> (for display)
    pub fn to_datetime_utc(&self) -> DateTime<Utc> {
        DateTime::from_timestamp_nanos(self.0)
    }

    /// Get the date component
    pub fn date(&self) -> TradingDate {
        TradingDate((self.0 / NANOS_PER_DAY) as i32)
    }

    /// Time to expiry in years (for Black-Scholes)
    pub fn time_to_expiry(&self, expiry: &TradingDate, market_close: &MarketTime) -> f64 {
        let expiry_ts = expiry.with_time(market_close);
        let diff_nanos = expiry_ts.0 - self.0;
        let diff_seconds = diff_nanos as f64 / NANOS_PER_SECOND as f64;
        diff_seconds / (YEAR_DAYS * 86400.0)
    }

    /// Years from `at` to 16:00 ET on `expiration`, on the pricer's act/365 clock;
    /// zero or less once the option has expired.
    pub fn years_to_market_close_expiry(at: DateTime<Utc>, expiration: NaiveDate) -> f64 {
        Self::from_datetime_utc(at).time_to_expiry(
            &TradingDate::from_naive_date(expiration),
            &MarketTime::MARKET_CLOSE,
        )
    }

    /// Time between two timestamps in hours
    pub fn hours_since(&self, earlier: &TradingTimestamp) -> f64 {
        let diff_nanos = self.0 - earlier.0;
        diff_nanos as f64 / (NANOS_PER_SECOND as f64 * 3600.0)
    }

    /// Days between two timestamps (fractional)
    pub fn days_since(&self, earlier: &TradingTimestamp) -> f64 {
        let diff_nanos = self.0 - earlier.0;
        diff_nanos as f64 / NANOS_PER_DAY as f64
    }
}

impl MarketTime {
    /// Default entry time for trades: 10:00 AM ET
    ///
    /// Chosen to avoid:
    /// - Market open volatility (9:30-10:00 AM)
    /// - Wide bid-ask spreads at open
    /// - Unstable pricing at market open
    ///
    /// This is the time used for:
    /// - Strike selection (queries spot at this time)
    /// - Trade entry (enters position at this time)
    /// - First hedge check (hedge immediately at entry)
    pub const DEFAULT_ENTRY: MarketTime = MarketTime::from_hm_const(10, 0);

    /// Default hedging check time: 3:45 PM ET
    ///
    /// Chosen as 15 minutes before market close (4:00 PM):
    /// - Stable pricing
    /// - Good liquidity
    /// - Consistent daily timing independent of entry time
    /// - Allows time to execute before close
    ///
    /// Note: First hedge happens at entry time, subsequent hedges at this time daily.
    pub const DEFAULT_HEDGE_CHECK: MarketTime = MarketTime::from_hm_const(15, 45);

    /// Market open: 9:30 AM ET
    pub const MARKET_OPEN: MarketTime = MarketTime::from_hm_const(9, 30);

    /// Market close: 4:00 PM ET
    pub const MARKET_CLOSE: MarketTime = MarketTime::from_hm_const(16, 0);

    /// Early close: 1:00 PM ET, the NYSE close on the day after Thanksgiving
    /// and on July 3 and December 24 when they trade
    pub const EARLY_CLOSE: MarketTime = MarketTime::from_hm_const(13, 0);

    /// For the constants above: a bad literal fails the build.
    const fn from_hm_const(hour: u32, minute: u32) -> Self {
        match NaiveTime::from_hms_opt(hour, minute, 0) {
            Some(time) => Self { time },
            None => panic!("invalid market time constant"),
        }
    }

    pub fn new(hour: u32, minute: u32) -> Result<Self, ValidationError> {
        NaiveTime::from_hms_opt(hour, minute, 0)
            .map(|time| Self { time })
            .ok_or(ValidationError::InvalidMarketTime { hour, minute })
    }

    pub fn hour(&self) -> u32 {
        self.time.hour()
    }

    pub fn minute(&self) -> u32 {
        self.time.minute()
    }

    pub fn to_naive_time(&self) -> NaiveTime {
        self.time
    }
}

// Display implementations
impl std::fmt::Display for TradingDate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.to_naive_date().format("%Y-%m-%d"))
    }
}

impl std::fmt::Display for TradingTimestamp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            self.to_datetime_utc().format("%Y-%m-%d %H:%M:%S UTC")
        )
    }
}

impl std::fmt::Display for MarketTime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:02}:{:02}", self.hour(), self.minute())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 02:30 ET on 2025-03-09 does not exist (the clock jumps 02:00 -> 03:00); 01:30 ET on
    /// 2025-11-02 happens twice. Both used to panic.
    #[test]
    fn eastern_to_utc_resolves_dst_gaps_and_overlaps() {
        let at = |m, d, h, min| {
            eastern_to_utc(
                NaiveDate::from_ymd_opt(2025, m, d).unwrap(),
                NaiveTime::from_hms_opt(h, min, 0).unwrap(),
            )
        };
        // the gap reads as the instant the clock jumps to: 03:30 EDT = 07:30Z
        assert_eq!(
            at(3, 9, 2, 30),
            Utc.with_ymd_and_hms(2025, 3, 9, 7, 30, 0).unwrap()
        );
        // the overlap reads as its first occurrence: 01:30 EDT = 05:30Z
        assert_eq!(
            at(11, 2, 1, 30),
            Utc.with_ymd_and_hms(2025, 11, 2, 5, 30, 0).unwrap()
        );
    }

    #[test]
    fn market_time_new_rejects_out_of_range() {
        for (hour, minute) in [(24, 0), (10, 60)] {
            assert!(matches!(
                MarketTime::new(hour, minute),
                Err(ValidationError::InvalidMarketTime { .. })
            ));
        }
    }

    #[test]
    fn market_time_deserialize_rejects_out_of_range() {
        for json in [r#"{"hour":25,"minute":0}"#, r#"{"hour":10,"minute":60}"#] {
            let err = serde_json::from_str::<MarketTime>(json)
                .unwrap_err()
                .to_string();
            assert!(err.contains("Invalid market time"), "{err}");
        }
        let json = r#"{"hour":9,"minute":30}"#;
        let open: MarketTime = serde_json::from_str(json).unwrap();
        assert_eq!(open, MarketTime::MARKET_OPEN);
        assert_eq!(serde_json::to_string(&open).unwrap(), json);
    }

    #[test]
    fn test_eastern_to_utc_est() {
        // Nov 3, 2025 is in EST (UTC-5)
        let date = NaiveDate::from_ymd_opt(2025, 11, 3).unwrap();
        let time = NaiveTime::from_hms_opt(9, 35, 0).unwrap();

        let utc = eastern_to_utc(date, time);

        // 09:35 EST = 14:35 UTC
        assert_eq!(utc.date_naive(), date);
        assert_eq!(utc.hour(), 14);
        assert_eq!(utc.minute(), 35);
    }

    #[test]
    fn test_eastern_to_utc_edt() {
        // Jul 15, 2025 is in EDT (UTC-4)
        let date = NaiveDate::from_ymd_opt(2025, 7, 15).unwrap();
        let time = NaiveTime::from_hms_opt(9, 35, 0).unwrap();

        let utc = eastern_to_utc(date, time);

        // 09:35 EDT = 13:35 UTC
        assert_eq!(utc.date_naive(), date);
        assert_eq!(utc.hour(), 13);
        assert_eq!(utc.minute(), 35);
    }

    #[test]
    fn test_roundtrip_naive_date() {
        let original = NaiveDate::from_ymd_opt(2025, 11, 3).unwrap();
        let trading = TradingDate::from_naive_date(original);
        assert_eq!(trading.to_naive_date(), original);
    }

    #[test]
    fn test_polars_date_format() {
        // Nov 3, 2025 should be ~20,395 days since 1970-01-01
        let trading = TradingDate::from_ymd(2025, 11, 3).unwrap();
        let polars_days = trading.to_polars_date();
        // Verify it's in the expected range
        assert!(polars_days > 20000 && polars_days < 21000);

        // Verify roundtrip
        let back = TradingDate::from_polars_date(polars_days);
        assert_eq!(back, trading);
    }

    #[test]
    fn test_dte_calculation() {
        let nov_3 = TradingDate::from_ymd(2025, 11, 3).unwrap();
        let nov_21 = TradingDate::from_ymd(2025, 11, 21).unwrap();
        assert_eq!(nov_21.dte(&nov_3), 18);
    }

    #[test]
    fn test_with_time() {
        let date = TradingDate::from_ymd(2025, 11, 3).unwrap();
        let time = MarketTime::new(9, 35).unwrap();
        let ts = date.with_time(&time);
        let dt = ts.to_datetime_utc();
        // Nov 3, 2025 is EST (UTC-5), so 9:35 EST = 14:35 UTC
        assert_eq!(dt.hour(), 14);
        assert_eq!(dt.minute(), 35);
    }

    /// 10:00 ET on 2025-06-20 (EDT) is 14:00 UTC, not 10:00 UTC (RS-3.7)
    #[test]
    fn with_naive_time_reads_eastern() {
        let date = TradingDate::from_ymd(2025, 6, 20).unwrap();
        let dt = date
            .with_naive_time(NaiveTime::from_hms_opt(10, 0, 0).unwrap())
            .to_datetime_utc();
        assert_eq!((dt.hour(), dt.minute()), (14, 0));
    }

    #[test]
    fn test_unix_epoch() {
        let epoch = TradingDate::from_ymd(1970, 1, 1).unwrap();
        assert_eq!(epoch.to_polars_date(), 0);
    }

    #[test]
    fn test_timestamp_roundtrip() {
        let dt = Utc::now();
        let ts = TradingTimestamp::from_datetime_utc(dt);
        let back = ts.to_datetime_utc();
        // Allow some precision loss due to nanos conversion
        assert_eq!(dt.timestamp(), back.timestamp());
    }

    #[test]
    fn test_time_to_expiry() {
        let nov_3 = TradingDate::from_ymd(2025, 11, 3).unwrap();
        let nov_21 = TradingDate::from_ymd(2025, 11, 21).unwrap();
        let entry_time = MarketTime::new(9, 35).unwrap();
        let exit_time = MarketTime::new(16, 0).unwrap();

        let entry_ts = nov_3.with_time(&entry_time);
        let ttm = entry_ts.time_to_expiry(&nov_21, &exit_time);

        // Should be approximately 18.27 days / 365 = ~0.05 years
        // (18 days + 6h25m from 09:35 to 16:00)
        assert!(ttm > 0.04 && ttm < 0.06);
    }
}
