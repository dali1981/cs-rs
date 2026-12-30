//! Trade entry/exit and earnings announcement timing.

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};

use serde::{Deserialize, Serialize};

use super::ValidationError;
use crate::MarketTime;

/// Timing configuration for trade entry/exit
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(try_from = "RawTimingConfig", into = "RawTimingConfig")]
pub struct TimingConfig {
    entry: MarketTime,
    exit: MarketTime,
}

/// Wire shape of [`TimingConfig`], so deserialization goes through [`TimingConfig::new`].
#[derive(Serialize, Deserialize)]
struct RawTimingConfig {
    entry_hour: u32,
    entry_minute: u32,
    exit_hour: u32,
    exit_minute: u32,
}

impl TryFrom<RawTimingConfig> for TimingConfig {
    type Error = ValidationError;

    fn try_from(raw: RawTimingConfig) -> Result<Self, Self::Error> {
        Self::new(
            raw.entry_hour,
            raw.entry_minute,
            raw.exit_hour,
            raw.exit_minute,
        )
    }
}

impl From<TimingConfig> for RawTimingConfig {
    fn from(config: TimingConfig) -> Self {
        Self {
            entry_hour: config.entry_hour(),
            entry_minute: config.entry_minute(),
            exit_hour: config.exit_hour(),
            exit_minute: config.exit_minute(),
        }
    }
}

impl Default for TimingConfig {
    fn default() -> Self {
        Self {
            entry: MarketTime::DEFAULT_ENTRY,
            exit: MarketTime::DEFAULT_HEDGE_CHECK,
        }
    }
}

impl TimingConfig {
    /// Build from the four wire fields; an error names the bad one.
    pub fn new(
        entry_hour: u32,
        entry_minute: u32,
        exit_hour: u32,
        exit_minute: u32,
    ) -> Result<Self, ValidationError> {
        for (field, value, max) in [
            ("entry_hour", entry_hour, 23),
            ("entry_minute", entry_minute, 59),
            ("exit_hour", exit_hour, 23),
            ("exit_minute", exit_minute, 59),
        ] {
            if value > max {
                return Err(ValidationError::InvalidTimingField { field, value, max });
            }
        }
        Ok(Self {
            entry: MarketTime::new(entry_hour, entry_minute)?,
            exit: MarketTime::new(exit_hour, exit_minute)?,
        })
    }

    pub fn entry_hour(&self) -> u32 {
        self.entry.hour()
    }

    pub fn entry_minute(&self) -> u32 {
        self.entry.minute()
    }

    pub fn exit_hour(&self) -> u32 {
        self.exit.hour()
    }

    pub fn exit_minute(&self) -> u32 {
        self.exit.minute()
    }

    pub fn entry_time(&self) -> NaiveTime {
        self.entry.to_naive_time()
    }

    pub fn exit_time(&self) -> NaiveTime {
        self.exit.to_naive_time()
    }

    /// The entry time on `date`, read as Eastern, in UTC. It used to label
    /// the Eastern wall-clock time as UTC: 10:00 ET became 06:00 EDT (RS-3.7).
    pub fn entry_datetime(&self, date: NaiveDate) -> DateTime<Utc> {
        crate::datetime::eastern_to_utc(date, self.entry_time())
    }

    /// The exit time on `date`, read as Eastern, in UTC
    pub fn exit_datetime(&self, date: NaiveDate) -> DateTime<Utc> {
        crate::datetime::eastern_to_utc(date, self.exit_time())
    }
}

/// Earnings announcement timing
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EarningsTime {
    BeforeMarketOpen,
    AfterMarketClose,
    Unknown,
}

impl EarningsTime {
    /// Parse a provider's timing text. Case, surrounding whitespace, spaces and
    /// hyphens do not matter ("BMO ", "before market", "Pre-Market"). Text that
    /// is not recognised is `Unknown`, which is timed as after-close; the data
    /// adapter logs a non-empty miss (the domain does no logging).
    pub fn parse(s: &str) -> Self {
        let key = s.trim().to_lowercase().replace([' ', '-'], "_");
        match key.as_str() {
            "bmo" | "before_market_open" | "before_market" | "beforemarket"
            | "beforemarketopen" | "pre_market" | "premarket" => Self::BeforeMarketOpen,
            "amc" | "after_market_close" | "after_market" | "aftermarket" | "aftermarketclose"
            | "post_market" | "postmarket" => Self::AfterMarketClose,
            _ => Self::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Timelike;

    #[test]
    fn test_timing_config_default() {
        let config = TimingConfig::default();
        assert_eq!(config.entry_hour(), MarketTime::DEFAULT_ENTRY.hour());
        assert_eq!(config.entry_minute(), MarketTime::DEFAULT_ENTRY.minute());
        assert_eq!(config.exit_hour(), MarketTime::DEFAULT_HEDGE_CHECK.hour());
        assert_eq!(
            config.exit_minute(),
            MarketTime::DEFAULT_HEDGE_CHECK.minute()
        );
    }

    #[test]
    fn test_timing_config_entry_time() {
        let config = TimingConfig::default();
        let time = config.entry_time();
        assert_eq!(time, MarketTime::DEFAULT_ENTRY.to_naive_time());
    }

    #[test]
    fn test_timing_config_entry_datetime() {
        let config = TimingConfig::default();
        let date = NaiveDate::from_ymd_opt(2025, 6, 20).unwrap();
        let dt = config.entry_datetime(date);

        // 10:00 EDT (UTC-4) = 14:00 UTC
        assert_eq!(dt.date_naive(), date);
        assert_eq!(dt.time().hour(), 14);
        assert_eq!(dt.time().minute(), 0);
    }

    #[test]
    fn test_earnings_time_from_str() {
        assert_eq!(EarningsTime::parse("bmo"), EarningsTime::BeforeMarketOpen);
        assert_eq!(EarningsTime::parse("BMO"), EarningsTime::BeforeMarketOpen);
        assert_eq!(
            EarningsTime::parse("before_market_open"),
            EarningsTime::BeforeMarketOpen
        );
        assert_eq!(EarningsTime::parse("amc"), EarningsTime::AfterMarketClose);
        assert_eq!(EarningsTime::parse("AMC"), EarningsTime::AfterMarketClose);
        assert_eq!(
            EarningsTime::parse("after_market_close"),
            EarningsTime::AfterMarketClose
        );
        assert_eq!(
            EarningsTime::parse("AfterMarketClose"),
            EarningsTime::AfterMarketClose
        );
        assert_eq!(
            EarningsTime::parse("BeforeMarketOpen"),
            EarningsTime::BeforeMarketOpen
        );
        assert_eq!(EarningsTime::parse("unknown"), EarningsTime::Unknown);
    }

    #[test]
    fn timing_config_new_names_the_bad_field() {
        for (field, [eh, em, xh, xm]) in [
            ("entry_hour", [25, 0, 15, 45]),
            ("entry_minute", [10, 60, 15, 45]),
            ("exit_hour", [10, 0, 24, 0]),
            ("exit_minute", [10, 0, 15, 99]),
        ] {
            let err = TimingConfig::new(eh, em, xh, xm).unwrap_err().to_string();
            assert!(err.contains(field), "{err}");
        }
    }

    #[test]
    fn earnings_time_from_str_ignores_whitespace_and_separators() {
        for s in [
            "BMO ",
            " bmo",
            "before market",
            "Pre-Market",
            "BEFORE_MARKET",
        ] {
            assert_eq!(
                EarningsTime::parse(s),
                EarningsTime::BeforeMarketOpen,
                "{s}"
            );
        }
        for s in ["AMC\n", "after market", "Post-Market", "AfterMarket"] {
            assert_eq!(
                EarningsTime::parse(s),
                EarningsTime::AfterMarketClose,
                "{s}"
            );
        }
    }

    #[test]
    fn timing_config_deserialize_rejects_out_of_range_fields() {
        let valid = serde_json::to_value(TimingConfig::default()).unwrap();
        for (key, bad) in [
            ("entry_hour", 24),
            ("entry_minute", 60),
            ("exit_hour", 24),
            ("exit_minute", 60),
        ] {
            let mut json = valid.clone();
            json[key] = bad.into();
            let err = serde_json::from_value::<TimingConfig>(json)
                .unwrap_err()
                .to_string();
            assert!(err.contains(key), "{err}");
        }
        let back: TimingConfig = serde_json::from_value(valid.clone()).unwrap();
        assert_eq!(serde_json::to_value(back).unwrap(), valid);
    }
}
