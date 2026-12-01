use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use finq_core::Timeframe;
use finq_flatfiles::{FlatfileConfig, FlatfileError, StockBarReader, StockBarRepository};
use rust_decimal::Decimal;
use std::path::PathBuf;

use super::option_bar_conversions::dataframe_to_equity_bars;
use cs_domain::repositories::{session_spot_bar, EquityDataRepository, RepositoryError};
use cs_domain::timing::TradingCalendar;
use cs_domain::value_objects::{EquityBar, SpotPrice};

pub struct FinqEquityRepository {
    repository: StockBarRepository,
}

impl FinqEquityRepository {
    pub fn new(data_dir: PathBuf) -> Self {
        let config = FlatfileConfig::new(data_dir);
        Self {
            repository: StockBarRepository::new(config),
        }
    }
}

#[async_trait]
impl EquityDataRepository for FinqEquityRepository {
    /// Returns the close of the latest regular-session 1-minute bar closed by
    /// `target_time` (via [`session_spot_bar`]).
    ///
    /// Polygon 1-minute bars cover `[t, t + 1m)` and close at `t + 1m`, so the
    /// first regular-session bar `[09:30:00, 09:31:00)` closes at `09:31:00 ET`.
    /// Querying `09:30:00 ET` therefore yields `RepositoryError::NotFound`.
    async fn get_spot_price(
        &self,
        symbol: &str,
        target_time: DateTime<Utc>,
    ) -> Result<SpotPrice, RepositoryError> {
        let date = target_time.date_naive();
        let bars = self.get_bars(symbol, date).await?;

        if bars.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No bars found for {} on {}",
                symbol, date
            )));
        }

        let bar = session_spot_bar(&bars, target_time)
            .map_err(|e| RepositoryError::NotFound(format!("{symbol}: {e}")))?;

        Ok(SpotPrice {
            value: Decimal::try_from(bar.close)
                .map_err(|e| RepositoryError::Parse(format!("Invalid decimal: {}", e)))?,
            timestamp: bar.timestamp,
        })
    }

    async fn get_bars(
        &self,
        symbol: &str,
        date: NaiveDate,
    ) -> Result<Vec<EquityBar>, RepositoryError> {
        let df = self
            .repository
            .get_bars_dataframe(symbol, Timeframe::MINUTE, date, date)
            .await
            .map_err(|e| match e {
                // Only an absent file is "no data"; a corrupt or unreadable
                // one must not read as a day without bars (RS-0.10)
                FlatfileError::NoDataAvailable { .. } | FlatfileError::FileNotFound { .. } => {
                    RepositoryError::NotFound(format!("No equity bars for {symbol} on {date}: {e}"))
                }
                e => RepositoryError::Polars(format!(
                    "Failed to load equity bars for {symbol} on {date}: {e}"
                )),
            })?;
        // Regular session only: extended-hours prints are not spot (RS-6.3)
        Ok(dataframe_to_equity_bars(&df)?
            .into_iter()
            .filter(|b| TradingCalendar::in_regular_session(b.timestamp))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jan_2() -> NaiveDate {
        NaiveDate::from_ymd_opt(2024, 1, 2).unwrap()
    }

    /// No file for the day is "no data" (RS-0.10)
    #[tokio::test]
    async fn absent_file_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let repo = FinqEquityRepository::new(dir.path().to_path_buf());

        let err = repo.get_bars("AAPL", jan_2()).await.unwrap_err();
        assert!(matches!(err, RepositoryError::NotFound(_)), "{err}");
    }

    /// A corrupt file is an error, not a day without bars (RS-0.10)
    #[tokio::test]
    async fn corrupt_file_is_not_reported_as_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let day = dir
            .path()
            .join("flatfiles/stocks/minute_aggs/2024/2024-01-02");
        std::fs::create_dir_all(&day).unwrap();
        std::fs::write(day.join("AAPL.parquet"), b"not parquet").unwrap();
        let repo = FinqEquityRepository::new(dir.path().to_path_buf());

        let err = repo.get_bars("AAPL", jan_2()).await.unwrap_err();
        assert!(!matches!(err, RepositoryError::NotFound(_)), "{err}");
    }
    #[tokio::test]
    #[ignore] // Requires actual finq data
    async fn test_finq_equity_repository_get_bars() {
        let repo = FinqEquityRepository::new(PathBuf::from(
            std::env::var("FINQ_DATA_DIR").unwrap_or_else(|_| "~/finq_data".to_string()),
        ));

        let date = NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
        let result = repo.get_bars("AAPL", date).await;

        let bars = result.expect("AAPL equity bars for 2024-01-02 (set FINQ_DATA_DIR)");
        assert!(!bars.is_empty());
    }

    #[tokio::test]
    #[ignore] // Requires actual finq data
    async fn test_finq_equity_repository_get_spot_price() {
        let repo = FinqEquityRepository::new(PathBuf::from(
            std::env::var("FINQ_DATA_DIR").unwrap_or_else(|_| "~/finq_data".to_string()),
        ));

        let date = NaiveDate::from_ymd_opt(2024, 1, 2).unwrap();
        let target_time = date.and_hms_opt(15, 30, 0).unwrap().and_utc();

        let result = repo.get_spot_price("AAPL", target_time).await;

        let spot = result.expect("AAPL spot price on 2024-01-02 (set FINQ_DATA_DIR)");
        assert!(spot.value > Decimal::ZERO);
        assert!(spot.timestamp <= target_time);
    }
}
