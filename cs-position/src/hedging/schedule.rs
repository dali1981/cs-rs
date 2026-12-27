use chrono::{DateTime, Duration, Utc};
use cs_domain::{HedgeStrategy, TradingCalendar};

/// Whether a rehedge check at `time` falls in the regular session. The
/// window used to be 14:00-21:00 UTC, which is 10:00-17:00 in summer and
/// 09:00-16:00 in winter, so summer checks at 16:35 hedged at after-hours
/// prices; time-based hedging had no window at all (RS-3.2).
fn in_regular_session(time: DateTime<Utc>) -> bool {
    TradingCalendar::in_regular_session(time)
}

/// Generates rehedge check timestamps between entry and exit for a hedging strategy.
pub struct RehedgeSchedule;

impl RehedgeSchedule {
    /// Compute rehedge timestamps between entry and exit.
    ///
    /// Returns a vector of timestamps when delta hedge should be checked/executed.
    /// The actual decision to rehedge is made by `RehedgePolicy::should_rehedge()`.
    pub fn times(
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
        strategy: &HedgeStrategy,
    ) -> Vec<DateTime<Utc>> {
        match strategy {
            HedgeStrategy::None => vec![],
            HedgeStrategy::TimeBased { interval } => {
                // Include entry_time as first hedge to ensure delta-neutral entry
                let mut times = vec![entry_time];
                // A zero or negative interval never advances; the config rejects it, and this
                // keeps the loop finite for any other caller
                if *interval <= Duration::zero() {
                    return times;
                }
                let mut current = entry_time + *interval;
                while current < exit_time {
                    if in_regular_session(current) {
                        times.push(current);
                    }
                    current = current + *interval;
                }
                times
            }
            HedgeStrategy::DeltaThreshold { .. }
            | HedgeStrategy::GammaDrift { .. }
            | HedgeStrategy::GammaDollar { .. } => {
                Self::generate_check_times(entry_time, exit_time)
            }
        }
    }

    /// Generate hourly check times in the regular session (09:30 - 16:00 ET).
    fn generate_check_times(
        entry_time: DateTime<Utc>,
        exit_time: DateTime<Utc>,
    ) -> Vec<DateTime<Utc>> {
        let check_interval = Duration::hours(1);

        let mut times = vec![entry_time];
        let mut current = entry_time + check_interval;

        while current < exit_time {
            if in_regular_session(current) {
                times.push(current);
            }
            current = current + check_interval;
        }
        times
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use cs_domain::datetime::EASTERN;
    use cs_domain::MarketTime;

    /// A zero interval used to push the entry time forever; it is the entry hedge alone
    #[test]
    fn a_zero_hedge_interval_ends_with_the_entry_hedge() {
        use cs_domain::eastern_to_utc;
        let at = |d, hour| {
            eastern_to_utc(
                NaiveDate::from_ymd_opt(2025, 1, d).unwrap(),
                chrono::NaiveTime::from_hms_opt(hour, 0, 0).unwrap(),
            )
        };
        for interval in [Duration::zero(), Duration::hours(-1)] {
            let strategy = HedgeStrategy::TimeBased { interval };
            let times = RehedgeSchedule::times(at(28, 10), at(30, 15), &strategy);
            assert_eq!(times, vec![at(28, 10)]);
        }
    }

    #[test]
    fn rehedge_checks_inside_eastern_session() {
        use chrono::{NaiveTime, Timelike};
        use cs_domain::eastern_to_utc;

        let at = |y, m, d, hour, minute| {
            eastern_to_utc(
                NaiveDate::from_ymd_opt(y, m, d).unwrap(),
                NaiveTime::from_hms_opt(hour, minute, 0).unwrap(),
            )
        };
        let open = MarketTime::MARKET_OPEN.to_naive_time();
        let close = MarketTime::MARKET_CLOSE.to_naive_time();
        let strategies = [
            HedgeStrategy::DeltaThreshold { threshold: 0.10 },
            HedgeStrategy::TimeBased {
                interval: Duration::hours(4),
            },
        ];

        // Summer (EDT) and winter (EST) entries, each held two nights
        for (entry, exit) in [
            (at(2025, 7, 15, 9, 35), at(2025, 7, 17, 15, 55)),
            (at(2025, 1, 28, 10, 0), at(2025, 1, 30, 15, 55)),
        ] {
            for strategy in &strategies {
                let times = RehedgeSchedule::times(entry, exit, strategy);
                assert_eq!(times[0], entry);
                for time in &times {
                    let et = time.with_timezone(&EASTERN).time();
                    assert!(et >= open && et < close, "{strategy:?}: check at {et} ET");
                }
            }
        }

        // The summer hourly checks run 09:35-15:35 ET each day, no 16:35
        let hourly = RehedgeSchedule::times(
            at(2025, 7, 15, 9, 35),
            at(2025, 7, 17, 15, 55),
            &strategies[0],
        );
        assert_eq!(hourly.len(), 21);
        assert!(hourly
            .iter()
            .all(|t| t.with_timezone(&EASTERN).time().minute() == 35));

        // The day after Thanksgiving closes at 13:00 ET; Thanksgiving is shut
        assert!(in_regular_session(at(2024, 11, 29, 12, 35)));
        assert!(!in_regular_session(at(2024, 11, 29, 13, 35)));
        assert!(!in_regular_session(at(2024, 11, 28, 10, 35)));
    }
}
