use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use finq_sdk::Finq;
use polars::prelude::*;
use rust_decimal::Decimal;
use std::path::PathBuf;

use super::finq_error::map_finq_error;
use cs_data::option_bar_conversions::dataframe_to_option_bars;
use cs_domain::datetime::TradingTimestamp;
use cs_domain::repositories::{
    snapshot_time, sort_option_bars, OptionsDataRepository, RepositoryError,
    DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
};
use cs_domain::value_objects::{OptionBar, Strike};

/// The `timestamp` column of the flatfile bars is `Datetime(Milliseconds, UTC)`,
/// while `TradingTimestamp::to_nanos()` is nanoseconds since epoch. Comparing the
/// two directly makes every as-of filter a no-op -- a millisecond value is ~10^6
/// times smaller than the nanosecond bound, so `timestamp <= target` is true for
/// every row of the day, and the `.first()` after a descending sort then returns
/// the LAST bar of the session instead of the last bar at or before the target.
///
/// The effect was silent look-ahead: a backtest entering at 09:35 was priced on
/// the 15:5x trade of the same day. Always compare through this helper, which
/// converts the column to nanoseconds first, rather than against a bare integer.
fn ts_nanos() -> Expr {
    col("timestamp").dt().timestamp(TimeUnit::Nanoseconds)
}

/// A flatfile bar's `timestamp` is the start of its minute: the bar stamped
/// 09:35 holds the trades of 09:35:00-09:35:59 and closes at 09:36.
const BAR_NANOS: i64 = 60 * 1_000_000_000;

/// Bars that had closed by `target_nanos`, and closed at most
/// `max_age_nanos` before it.
///
/// `timestamp <= target` handed a 09:35:00 decision the close of the bar
/// stamped 09:35, 59 seconds in its future (RS-6.8), and took a contract's
/// last bar from any time of day as its current price (RS-6.2).
fn closed_within(target_nanos: i64, max_age_nanos: i64) -> Expr {
    ts_nanos()
        .lt_eq(lit(target_nanos - BAR_NANOS))
        .and(ts_nanos().gt_eq(lit(target_nanos - BAR_NANOS - max_age_nanos)))
}

pub struct FinqOptionsRepository {
    client: Finq,
    max_bar_age: Duration,
}

impl FinqOptionsRepository {
    /// A repository accepting bars up to `DEFAULT_MAX_OPTION_BAR_AGE_MINUTES` old
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            client: Finq::from_flatfiles(data_dir),
            max_bar_age: Duration::minutes(DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into()),
        }
    }

    /// The oldest bar an as-of lookup accepts, from the bar's close to the
    /// target time
    pub fn with_max_bar_age(mut self, max_bar_age: Duration) -> Self {
        self.max_bar_age = max_bar_age;
        self
    }

    fn max_age_nanos(&self) -> i64 {
        self.max_bar_age.num_nanoseconds().unwrap_or(i64::MAX / 2)
    }
}

#[async_trait]
impl OptionsDataRepository for FinqOptionsRepository {
    async fn get_option_bars_at_time_within(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_age: Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        cs_domain::repositories::within_from_minute_bars(self, underlying, target_time, max_age)
            .await
    }

    async fn get_option_bars(
        &self,
        underlying: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        let df = self
            .client
            .options()
            .chain_df(underlying, date)
            .await
            .map_err(|e| {
                map_finq_error(
                    e,
                    &format!("Failed to load option bars for {underlying} on {date}"),
                )
            })?;
        let mut bars = dataframe_to_option_bars(&df)?;
        sort_option_bars(&mut bars);
        Ok(bars)
    }

    async fn get_option_minute_bars(
        &self,
        underlying: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        let df = self
            .client
            .options()
            .bars_minute(underlying, date, date)
            .await
            .map_err(|e| {
                map_finq_error(
                    e,
                    &format!("Failed to load minute option bars for {underlying} on {date}"),
                )
            })?;
        let mut bars = dataframe_to_option_bars(&df)?;
        sort_option_bars(&mut bars);
        Ok(bars)
    }

    /// Returns each contract's latest 1-minute bar closed by `target_time`
    /// within `max_bar_age`. Because Polygon regular-session bars start at
    /// `09:30:00 ET` (`[09:30, 09:31)`) and close at `09:31:00 ET`, querying
    /// `09:30:00 ET` returns `RepositoryError::NotFound`.
    async fn get_option_bars_at_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        let date = target_time.date_naive();

        let df = self
            .client
            .options()
            .bars_minute(underlying, date, date)
            .await
            .map_err(|e| {
                map_finq_error(
                    e,
                    &format!("Failed to load minute option bars for {underlying} on {date}"),
                )
            })?;

        if df.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No minute bars found for {} on {}",
                underlying, date
            )));
        }

        let target_nanos = TradingTimestamp::from_datetime_utc(target_time).to_nanos();

        let filtered = df
            .lazy()
            .filter(closed_within(target_nanos, self.max_age_nanos()))
            .sort(
                ["strike", "expiration", "option_type", "timestamp"],
                SortMultipleOptions::default()
                    .with_order_descending_multi(vec![false, false, false, true]),
            )
            .group_by([col("strike"), col("expiration"), col("option_type")])
            .agg([
                col("close").first().alias("close"),
                col("timestamp").first().alias("timestamp"),
            ])
            .collect()
            .map_err(|e| RepositoryError::Polars(e.to_string()))?;

        if filtered.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No option bars closed within {} minutes before {} for {} on {}",
                self.max_bar_age.num_minutes(),
                target_time,
                underlying,
                date
            )));
        }

        let mut bars = dataframe_to_option_bars(&filtered)?;
        sort_option_bars(&mut bars);
        Ok(bars)
    }

    async fn get_option_bars_at_or_after_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_forward_minutes: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
        let date = target_time.date_naive();

        let df = self
            .client
            .options()
            .bars_minute(underlying, date, date)
            .await
            .map_err(|e| {
                map_finq_error(
                    e,
                    &format!("Failed to load minute option bars for {underlying} on {date}"),
                )
            })?;

        if df.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No minute bars found for {} on {}",
                underlying, date
            )));
        }

        let target_nanos = TradingTimestamp::from_datetime_utc(target_time).to_nanos();

        let backward = df
            .clone()
            .lazy()
            .filter(closed_within(target_nanos, self.max_age_nanos()))
            .sort(
                ["strike", "expiration", "option_type", "timestamp"],
                SortMultipleOptions::default()
                    .with_order_descending_multi(vec![false, false, false, true]),
            )
            .group_by([col("strike"), col("expiration"), col("option_type")])
            .agg([
                col("close").first().alias("close"),
                col("timestamp").first().alias("timestamp"),
            ])
            .collect()
            .map_err(|e| RepositoryError::Polars(e.to_string()))?;

        if !backward.is_empty() {
            let mut bars = dataframe_to_option_bars(&backward)?;
            sort_option_bars(&mut bars);
            let snapshot = snapshot_time(&bars, target_time);
            return Ok((bars, snapshot));
        }

        let max_forward_nanos = target_nanos + (max_forward_minutes as i64 * 60 * 1_000_000_000);

        let forward = df
            .lazy()
            // The bars the backward lookup cannot use: still open at the
            // target, or later
            .filter(
                ts_nanos()
                    .gt(lit(target_nanos - BAR_NANOS))
                    .and(ts_nanos().lt_eq(lit(max_forward_nanos))),
            )
            .sort(
                ["strike", "expiration", "option_type", "timestamp"],
                SortMultipleOptions::default()
                    .with_order_descending_multi(vec![false, false, false, false]),
            )
            .group_by([col("strike"), col("expiration"), col("option_type")])
            .agg([
                col("close").first().alias("close"),
                col("timestamp").first().alias("timestamp"),
            ])
            .collect()
            .map_err(|e| RepositoryError::Polars(e.to_string()))?;

        if forward.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No option bars within {} minutes of {} for {} on {}",
                max_forward_minutes, target_time, underlying, date
            )));
        }

        // Read the snapshot time off the converted bars rather than off the raw column:
        // `dataframe_to_option_bars` is the one place that knows how to interpret this
        // column's unit. Reading it a second time here is what made the previous version
        // wrong -- it called `.i64()` on a `datetime[ms]` column (a dtype error, so every
        // forward fill failed) and then read the physical value as nanoseconds.
        let mut bars = dataframe_to_option_bars(&forward)?;
        sort_option_bars(&mut bars);

        let actual_snapshot_time = bars
            .iter()
            .filter_map(|bar| bar.timestamp)
            .max()
            .ok_or_else(|| RepositoryError::NotFound("No timestamp in forward data".to_string()))?;

        Ok((bars, actual_snapshot_time))
    }

    async fn get_available_expirations(
        &self,
        underlying: &str,
        as_of_date: NaiveDate,
    ) -> Result<Vec<NaiveDate>, RepositoryError> {
        let bars = self.get_option_bars(underlying, as_of_date).await?;
        let mut result: Vec<NaiveDate> = bars
            .iter()
            .map(|b| b.expiration)
            .filter(|&exp| exp > as_of_date)
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        result.sort();
        Ok(result)
    }

    async fn get_available_strikes(
        &self,
        underlying: &str,
        expiration: NaiveDate,
        as_of_date: NaiveDate,
    ) -> Result<Vec<Strike>, RepositoryError> {
        let bars = self.get_option_bars(underlying, as_of_date).await?;
        let mut result: Vec<Strike> = bars
            .iter()
            .filter(|b| b.expiration == expiration)
            .filter_map(|b| {
                Decimal::try_from(b.strike)
                    .ok()
                    .and_then(|d| Strike::new(d).ok())
            })
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect();
        result.sort();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore] // Requires actual finq data
    async fn test_finq_options_repository_get_bars() {
        let repo = FinqOptionsRepository::new(PathBuf::from(
            std::env::var("FINQ_DATA_DIR").unwrap_or_else(|_| "~/finq_data".to_string()),
        ));

        let date = NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
        let result = repo.get_option_bars("AAPL", date).await;

        let bars = result.expect("AAPL option bars for 2024-01-02 (set FINQ_DATA_DIR)");
        assert!(!bars.is_empty());
    }

    #[tokio::test]
    #[ignore] // Requires actual finq data
    async fn test_finq_options_repository_get_expirations() {
        let repo = FinqOptionsRepository::new(PathBuf::from(
            std::env::var("FINQ_DATA_DIR").unwrap_or_else(|_| "~/finq_data".to_string()),
        ));

        let date = NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
        let result = repo.get_available_expirations("AAPL", date).await;

        let expirations = result.expect("AAPL expirations for 2024-01-02 (set FINQ_DATA_DIR)");
        assert!(!expirations.is_empty());
        for i in 1..expirations.len() {
            assert!(expirations[i] > expirations[i - 1]);
        }
    }
}
