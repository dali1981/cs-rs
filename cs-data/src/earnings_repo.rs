use async_trait::async_trait;
use chrono::{Datelike, NaiveDate};
use polars::prelude::*;
use std::path::PathBuf;

use crate::mappers::earnings::dataframe_to_earnings_events;
use cs_domain::datetime::TradingDate;
use cs_domain::entities::EarningsEvent;
use cs_domain::repositories::{EarningsRepository, RepositoryError};

/// Parquet-based EarningsRepository implementation
///
/// Loads earnings from parquet files with schema:
/// - symbol: String
/// - earnings_date: Date
/// - earnings_time: String (BMO/AMC)
/// - company_name: String (optional)
/// - market_cap: UInt64 (optional)
pub struct ParquetEarningsRepository {
    data_dir: PathBuf,
}

impl ParquetEarningsRepository {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    fn get_parquet_path(&self, year: i32) -> PathBuf {
        self.data_dir.join(format!("earnings_{}.parquet", year))
    }
}

#[async_trait]
impl EarningsRepository for ParquetEarningsRepository {
    async fn load_earnings(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
        symbols: Option<&[String]>,
    ) -> Result<Vec<EarningsEvent>, RepositoryError> {
        // Determine which parquet files to read based on date range
        let start_year = start_date.year();
        let end_year = end_date.year();

        let mut all_events = Vec::new();

        for year in start_year..=end_year {
            let path = self.get_parquet_path(year);

            if !path.exists() {
                return Err(RepositoryError::NotFound(format!(
                    "earnings file for {year}: {}",
                    path.display()
                )));
            }

            // Convert NaiveDate to Polars date (days since Unix epoch)
            let start_polars = TradingDate::from_naive_date(start_date).to_polars_date();
            let end_polars = TradingDate::from_naive_date(end_date).to_polars_date();

            let df = LazyFrame::scan_parquet(&path, Default::default())
                .map_err(|e| RepositoryError::Storage(e.to_string()))?
                .filter(
                    col("earnings_date")
                        .gt_eq(lit(start_polars))
                        .and(col("earnings_date").lt_eq(lit(end_polars))),
                )
                .collect()
                .map_err(|e| RepositoryError::Storage(e.to_string()))?;

            if df.is_empty() {
                continue;
            }

            all_events.extend(dataframe_to_earnings_events(&df, symbols)?);
        }

        Ok(all_events)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn missing_year_file_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let repo = ParquetEarningsRepository::new(dir.path().to_path_buf());
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 31).unwrap();

        let err = repo.load_earnings(start, end, None).await.unwrap_err();
        assert!(matches!(err, RepositoryError::NotFound(_)), "{err}");
    }

    #[tokio::test]
    async fn symbol_filter_ignores_case() {
        let dir = tempfile::tempdir().unwrap();
        let date = NaiveDate::from_ymd_opt(2024, 1, 15).unwrap();
        let mut df = DataFrame::new(vec![
            Series::new("symbol".into(), &["AAPL"]),
            Series::new(
                "earnings_date".into(),
                &[TradingDate::from_naive_date(date).to_polars_date()],
            )
            .cast(&DataType::Date)
            .unwrap(),
            Series::new("earnings_time".into(), &["BMO"]),
        ])
        .unwrap();
        let file = std::fs::File::create(dir.path().join("earnings_2024.parquet")).unwrap();
        ParquetWriter::new(file).finish(&mut df).unwrap();

        let repo = ParquetEarningsRepository::new(dir.path().to_path_buf());
        let events = repo
            .load_earnings(date, date, Some(&["aapl".to_string()]))
            .await
            .unwrap();
        assert_eq!(events.len(), 1);
    }

    #[tokio::test]
    async fn app08_corrupt_year_file_is_not_reported_as_not_found() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("earnings_2024.parquet"), b"not parquet").unwrap();
        let repo = ParquetEarningsRepository::new(dir.path().to_path_buf());
        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 31).unwrap();

        let err = repo.load_earnings(start, end, None).await.unwrap_err();
        assert!(
            !matches!(err, RepositoryError::NotFound(_)),
            "corrupt earnings parquet must not be NotFound: {err:?}"
        );
    }

    #[tokio::test]
    #[ignore] // Requires actual earnings data
    async fn test_parquet_earnings_repository() {
        let data_dir = PathBuf::from(
            std::env::var("EARNINGS_DATA_DIR").unwrap_or_else(|_| "~/earnings_data".to_string()),
        );
        let repo = ParquetEarningsRepository::new(data_dir);

        let start = NaiveDate::from_ymd_opt(2024, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 1, 31).unwrap();

        let result = repo.load_earnings(start, end, None).await;

        let events = result.expect("earnings for January 2024 (set EARNINGS_DATA_DIR)");
        // Events should be within date range
        for event in &events {
            assert!(event.earnings_date >= start);
            assert!(event.earnings_date <= end);
        }
    }
}
