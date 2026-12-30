//! Trade entry/exit and earnings announcement timing.

use chrono::{DateTime, NaiveDate, NaiveTime, Utc};

use serde::{Deserialize, Serialize};

/// Timing configuration for trade entry/exit
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(try_from = "RawTimingConfig")]
pub struct TimingConfig {
    pub entry_hour: u32,
    pub entry_minute: u32,
    pub exit_hour: u32,
    pub exit_minute: u32,
}

/// Wire shape of [`TimingConfig`], so deserialization goes through `validate`.
#[derive(Deserialize)]
struct RawTimingConfig {
    entry_hour: u32,
    entry_minute: u32,
    exit_hour: u32,
    exit_minute: u32,
}

impl TryFrom<RawTimingConfig> for TimingConfig {
    type Error = String;

    fn try_from(raw: RawTimingConfig) -> Result<Self, Self::Error> {
        let config = Self {
            entry_hour: raw.entry_hour,
            entry_minute: raw.entry_minute,
            exit_hour: raw.exit_hour,
            exit_minute: raw.exit_minute,
        };
        config.validate()?;
        Ok(config)
    }
}

impl Default for TimingConfig {
    fn default() -> Self {
        use crate::MarketTime;
        Self {
            entry_hour: MarketTime::DEFAULT_ENTRY.hour,
            entry_minute: MarketTime::DEFAULT_ENTRY.minute,
            exit_hour: MarketTime::DEFAULT_HEDGE_CHECK.hour,
            exit_minute: MarketTime::DEFAULT_HEDGE_CHECK.minute,
        }
    }
}

impl TimingConfig {
    /// Reject an hour or minute that is not a time of day. `entry_time` and `exit_time`
    /// unwrap, so every boundary that builds a `TimingConfig` from user input calls this first.
    pub fn validate(&self) -> Result<(), String> {
        for (key, hour, minute) in [
            ("entry", self.entry_hour, self.entry_minute),
            ("exit", self.exit_hour, self.exit_minute),
        ] {
            if hour > 23 {
                return Err(format!("{key}_hour must be 0-23 (got {hour})"));
            }
            if minute > 59 {
                return Err(format!("{key}_minute must be 0-59 (got {minute})"));
            }
        }
        Ok(())
    }

    pub fn entry_time(&self) -> NaiveTime {
        NaiveTime::from_hms_opt(self.entry_hour, self.entry_minute, 0).unwrap()
    }

    pub fn exit_time(&self) -> NaiveTime {
        NaiveTime::from_hms_opt(self.exit_hour, self.exit_minute, 0).unwrap()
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
    use crate::MarketTime;
    use chrono::Timelike;

    #[test]
    fn test_timing_config_default() {
        let config = TimingConfig::default();
        assert_eq!(config.entry_hour, MarketTime::DEFAULT_ENTRY.hour);
        assert_eq!(config.entry_minute, MarketTime::DEFAULT_ENTRY.minute);
        assert_eq!(config.exit_hour, MarketTime::DEFAULT_HEDGE_CHECK.hour);
        assert_eq!(config.exit_minute, MarketTime::DEFAULT_HEDGE_CHECK.minute);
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
    fn timing_config_validate_names_the_bad_field() {
        assert!(TimingConfig::default().validate().is_ok());
        for (field, config) in [
            (
                "entry_hour",
                TimingConfig {
                    entry_hour: 25,
                    ..TimingConfig::default()
                },
            ),
            (
                "entry_minute",
                TimingConfig {
                    entry_minute: 60,
                    ..TimingConfig::default()
                },
            ),
            (
                "exit_hour",
                TimingConfig {
                    exit_hour: 24,
                    ..TimingConfig::default()
                },
            ),
            (
                "exit_minute",
                TimingConfig {
                    exit_minute: 99,
                    ..TimingConfig::default()
                },
            ),
        ] {
            let err = config.validate().unwrap_err();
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
