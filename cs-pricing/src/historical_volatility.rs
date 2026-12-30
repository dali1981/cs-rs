//! Close-to-close historical volatility: the one HV that hedging and
//! attribution use.

use chrono::{DateTime, NaiveDate, Utc};
use cs_analytics::realized_volatility;
use cs_domain::datetime::EASTERN;
use cs_domain::repositories::{EquityDataRepository, ReadFailure, RepositoryError};

/// Error returned by [`historical_volatility`], keeping repository read failures
/// distinct from insufficient daily history.
#[derive(Debug, thiserror::Error)]
pub enum HistoricalVolatilityError {
    #[error("{0}")]
    Repository(#[from] ReadFailure),
    #[error(
        "Insufficient data for HV: {found} of {needed} daily closes for {symbol} before {before}"
    )]
    InsufficientData {
        symbol: String,
        before: NaiveDate,
        found: usize,
        needed: usize,
    },
}

/// Annualised close-to-close volatility as of `as_of`: log returns of the
/// last `window + 1` daily closes dated before `as_of`'s ET date, scaled by
/// √252.
///
/// Only closes from earlier days count, so an intraday check never sees a
/// price from later that day. It used to take the last `window` one-minute
/// returns of the day itself, after-hours included, which read about 1% for
/// a 40%-vol stock (RS-5.1).
pub async fn historical_volatility(
    equity_repo: &dyn EquityDataRepository,
    symbol: &str,
    as_of: DateTime<Utc>,
    window: u32,
) -> Result<f64, HistoricalVolatilityError> {
    let before = as_of.with_timezone(&EASTERN).date_naive();
    let needed = window as usize + 1;
    let closes: Vec<f64> = match equity_repo.get_daily_closes(symbol, before, needed).await {
        Ok(bars) => bars.iter().map(|bar| bar.close).collect(),
        Err(RepositoryError::NotFound(_)) => {
            return Err(HistoricalVolatilityError::InsufficientData {
                symbol: symbol.to_string(),
                before,
                found: 0,
                needed,
            });
        }
        Err(err) => {
            return Err(HistoricalVolatilityError::Repository(ReadFailure::new(
                symbol, as_of, err,
            )));
        }
    };

    realized_volatility(&closes, window as usize, 252.0).ok_or_else(|| {
        HistoricalVolatilityError::InsufficientData {
            symbol: symbol.to_string(),
            before,
            found: closes.len(),
            needed,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use chrono::{NaiveDate, NaiveTime};
    use cs_domain::datetime::eastern_to_utc;
    use cs_domain::repositories::RepositoryError;
    use cs_domain::value_objects::{EquityBar, SpotPrice};
    use cs_domain::TradingCalendar;
    use std::collections::HashMap;

    const VOL: f64 = 0.40;

    fn et(date: NaiveDate, hour: u32, minute: u32) -> DateTime<Utc> {
        eastern_to_utc(date, NaiveTime::from_hms_opt(hour, minute, 0).unwrap())
    }

    /// Minute bars by date: a pre-market bar, the session's 09:30 and 15:59
    /// bars, and an after-hours bar at 19:59 that jumps by `after_hours`.
    struct Bars(HashMap<NaiveDate, Vec<EquityBar>>);

    impl Bars {
        /// A pre-market bar, the open, the session's last minute (12:59 on
        /// an early close such as 2025-07-03) and an after-hours bar
        fn day(date: NaiveDate, close: f64, after_hours: f64) -> Vec<EquityBar> {
            let bar = |hour, minute, close| EquityBar {
                close,
                timestamp: et(date, hour, minute),
            };
            let last = eastern_to_utc(date, TradingCalendar::session_close(date))
                - chrono::Duration::minutes(1);
            vec![
                bar(8, 0, close * 0.97),
                bar(9, 30, close * 1.01),
                EquityBar {
                    close,
                    timestamp: last,
                },
                bar(19, 59, close * (1.0 + after_hours)),
            ]
        }

        /// 22 sessions before `entry` whose closes alternate by ±40%/√252 in
        /// log terms, with a missing weekday among them, plus `entry` itself.
        fn gbm_like(entry: NaiveDate, entry_spike: f64) -> Self {
            let step = VOL / 252f64.sqrt();
            let missing = TradingCalendar::n_trading_days_before(entry, 5);
            let mut days = HashMap::new();
            let mut date = entry;
            let mut log_price = 100f64.ln();
            for i in 0..22 {
                date = TradingCalendar::previous_trading_day(date);
                if date == missing {
                    date = TradingCalendar::previous_trading_day(date);
                }
                days.insert(date, Self::day(date, log_price.exp(), 0.05));
                log_price += if i % 2 == 0 { step } else { -step };
            }
            days.insert(entry, Self::day(entry, 100.0, entry_spike));
            Self(days)
        }
    }

    #[async_trait]
    impl EquityDataRepository for Bars {
        async fn get_spot_price(
            &self,
            _symbol: &str,
            _target_time: DateTime<Utc>,
        ) -> Result<SpotPrice, RepositoryError> {
            unreachable!("HV reads daily closes only")
        }

        async fn get_bars(
            &self,
            _symbol: &str,
            date: NaiveDate,
        ) -> Result<Vec<EquityBar>, RepositoryError> {
            self.0
                .get(&date)
                .cloned()
                .ok_or_else(|| RepositoryError::NotFound(date.to_string()))
        }
    }

    #[tokio::test]
    async fn entry_hv_uses_prior_daily_closes() {
        let entry = NaiveDate::from_ymd_opt(2025, 7, 15).unwrap();
        let at = et(entry, 10, 0);
        let with_spike = Bars::gbm_like(entry, 0.10);
        let without = Bars::gbm_like(entry, 0.0);

        let hv = historical_volatility(&with_spike, "TEST", at, 20)
            .await
            .unwrap();
        // 20 alternating returns of ±step: sample std = step × √(20/19)
        assert!(
            (hv - VOL * (20.0f64 / 19.0).sqrt()).abs() < 1e-9,
            "got {hv}"
        );
        assert!((0.30..=0.50).contains(&hv));
        assert_eq!(
            hv,
            historical_volatility(&without, "TEST", at, 20)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn too_few_closes_is_an_error() {
        let entry = NaiveDate::from_ymd_opt(2025, 7, 15).unwrap();
        let err = historical_volatility(&Bars::gbm_like(entry, 0.0), "TEST", et(entry, 10, 0), 30)
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                HistoricalVolatilityError::InsufficientData {
                    found: 22,
                    needed: 31,
                    ..
                }
            ),
            "{err:?}"
        );
        assert!(err.to_string().contains("22 of 31"), "{err}");
    }

    #[tokio::test]
    async fn storage_error_in_daily_closes_returns_repository_error() {
        use cs_domain::testing::{FaultInjectingEquityRepo, StubEquityRepo};

        let entry = NaiveDate::from_ymd_opt(2025, 7, 15).unwrap();
        let as_of = et(entry, 10, 0);
        let bad_date = TradingCalendar::previous_trading_day(entry);
        let repo = FaultInjectingEquityRepo::new(StubEquityRepo::new()).fail_bars(move |_, d| {
            (d == bad_date).then(|| RepositoryError::Storage("corrupt equity day".into()))
        });
        let err = historical_volatility(&repo, "TEST", as_of, 5)
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                HistoricalVolatilityError::Repository(ReadFailure {
                    time,
                    source: RepositoryError::Storage(_),
                    ..
                }) if time == as_of
            ),
            "{err:?}"
        );
        assert!(err.to_string().contains("TEST"), "{err}");
        assert!(err.to_string().contains("corrupt equity day"), "{err}");
    }

    struct NotFoundDailyClosesRepo;

    #[async_trait]
    impl EquityDataRepository for NotFoundDailyClosesRepo {
        async fn get_spot_price(
            &self,
            _symbol: &str,
            _timestamp: DateTime<Utc>,
        ) -> Result<SpotPrice, RepositoryError> {
            Err(RepositoryError::NotFound("unused".into()))
        }

        async fn get_bars(
            &self,
            _symbol: &str,
            _date: NaiveDate,
        ) -> Result<Vec<EquityBar>, RepositoryError> {
            Err(RepositoryError::NotFound("unused".into()))
        }

        async fn get_daily_closes(
            &self,
            _symbol: &str,
            _before: NaiveDate,
            _count: usize,
        ) -> Result<Vec<EquityBar>, RepositoryError> {
            Err(RepositoryError::NotFound("no daily closes".into()))
        }
    }

    #[tokio::test]
    async fn not_found_in_daily_closes_maps_to_insufficient_data() {
        let entry = NaiveDate::from_ymd_opt(2025, 7, 15).unwrap();
        let err = historical_volatility(&NotFoundDailyClosesRepo, "TEST", et(entry, 10, 0), 5)
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                HistoricalVolatilityError::InsufficientData {
                    found: 0,
                    needed: 6,
                    ..
                }
            ),
            "{err:?}"
        );
    }
}
