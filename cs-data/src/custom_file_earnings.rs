use async_trait::async_trait;
use chrono::NaiveDate;
use polars::prelude::*;
use std::path::PathBuf;

use crate::mappers::earnings::{market_cap_as_u64, parse_earnings_time};
use cs_domain::datetime::TradingDate;
use cs_domain::entities::EarningsEvent;
use cs_domain::repositories::{EarningsRepository, RepositoryError};

/// Custom file-based EarningsRepository for user-provided earnings files.
///
/// Supports:
/// - Parquet files with schema: symbol, earnings_date, earnings_time, company_name (opt), market_cap (opt)
/// - JSON files with array of {symbol, date, time} objects
///
/// File format is auto-detected by extension (.parquet or .json)
pub struct CustomFileEarningsReader {
    file_path: PathBuf,
}

impl CustomFileEarningsReader {
    /// Create reader from file path (auto-detects format). A missing file
    /// or an extension other than .parquet or .json is an error here, not
    /// at the first load.
    pub fn from_file(file_path: PathBuf) -> Result<Self, RepositoryError> {
        if !file_path.is_file() {
            return Err(RepositoryError::NotFound(format!(
                "Earnings file not found: {:?}",
                file_path
            )));
        }
        match file_path.extension().and_then(|ext| ext.to_str()) {
            Some("parquet") | Some("json") => Ok(Self { file_path }),
            _ => Err(RepositoryError::Parse(format!(
                "Earnings file {:?} must end in .parquet or .json",
                file_path
            ))),
        }
    }

    fn load_from_parquet(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
        symbols: Option<&[String]>,
    ) -> Result<Vec<EarningsEvent>, RepositoryError> {
        // Load parquet file
        let df = LazyFrame::scan_parquet(&self.file_path, Default::default())
            .map_err(|e| RepositoryError::Polars(e.to_string()))?;

        // Filter by date range
        let start_polars = TradingDate::from_naive_date(start_date).to_polars_date();
        let end_polars = TradingDate::from_naive_date(end_date).to_polars_date();

        let filtered = df.filter(
            col("earnings_date")
                .gt_eq(lit(start_polars))
                .and(col("earnings_date").lt_eq(lit(end_polars))),
        );

        let df = filtered
            .collect()
            .map_err(|e| RepositoryError::Polars(e.to_string()))?;

        if df.is_empty() {
            return Ok(Vec::new());
        }

        // Extract columns
        let symbols_col = df
            .column("symbol")
            .map_err(|e| RepositoryError::Parse(format!("Missing symbol column: {}", e)))?
            .str()
            .map_err(|e| RepositoryError::Parse(format!("Invalid symbol type: {}", e)))?;

        let dates_col = df
            .column("earnings_date")
            .map_err(|e| RepositoryError::Parse(format!("Missing earnings_date column: {}", e)))?
            .date()
            .map_err(|e| RepositoryError::Parse(format!("Invalid earnings_date type: {}", e)))?;

        let times_col = df
            .column("earnings_time")
            .map_err(|e| RepositoryError::Parse(format!("Missing earnings_time column: {}", e)))?
            .str()
            .map_err(|e| RepositoryError::Parse(format!("Invalid earnings_time type: {}", e)))?;

        let company_col = df.column("company_name").ok().and_then(|c| c.str().ok());

        let market_cap_owned = market_cap_as_u64(&df);
        let market_cap_col = market_cap_owned.as_ref().and_then(|c| c.u64().ok());

        // Convert rows to events
        let mut events = Vec::new();
        for i in 0..df.height() {
            let symbol = symbols_col
                .get(i)
                .ok_or_else(|| RepositoryError::Parse("Missing symbol value".into()))?
                .to_string();

            // Filter by symbols if provided
            if let Some(filter_symbols) = symbols {
                if !filter_symbols.contains(&symbol) {
                    continue;
                }
            }

            let earnings_date = dates_col
                .get(i)
                .map(|days| TradingDate::from_polars_date(days).to_naive_date())
                .ok_or_else(|| RepositoryError::Parse("Invalid earnings date".into()))?;

            let earnings_time_str = times_col
                .get(i)
                .ok_or_else(|| RepositoryError::Parse("Missing earnings_time value".into()))?;
            let earnings_time = parse_earnings_time(earnings_time_str);

            let company_name = company_col.and_then(|c| c.get(i).map(|s| s.to_string()));
            let market_cap = market_cap_col.and_then(|c| c.get(i));

            let mut event = EarningsEvent::new(symbol, earnings_date, earnings_time);
            if let Some(name) = company_name {
                event = event.with_company_name(name);
            }
            if let Some(cap) = market_cap {
                event = event.with_market_cap(cap);
            }

            events.push(event);
        }

        // Sort by date
        events.sort_by_key(|e| e.earnings_date);

        Ok(events)
    }

    fn load_from_json(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
        symbols: Option<&[String]>,
    ) -> Result<Vec<EarningsEvent>, RepositoryError> {
        #[derive(serde::Deserialize)]
        struct JsonEarningsEvent {
            symbol: String,
            date: String,
            time: String,
            #[serde(default)]
            company_name: Option<String>,
            #[serde(default)]
            market_cap: Option<u64>,
        }

        let content = std::fs::read_to_string(&self.file_path).map_err(RepositoryError::Io)?;

        let json_events: Vec<JsonEarningsEvent> = serde_json::from_str(&content)
            .map_err(|e| RepositoryError::Parse(format!("Invalid JSON: {}", e)))?;

        let mut events = Vec::new();
        for json_event in json_events {
            // Parse date
            let earnings_date =
                NaiveDate::parse_from_str(&json_event.date, "%Y-%m-%d").map_err(|e| {
                    RepositoryError::Parse(format!("Invalid date '{}': {}", json_event.date, e))
                })?;

            // Filter by date range
            if earnings_date < start_date || earnings_date > end_date {
                continue;
            }

            // Filter by symbols
            if let Some(syms) = symbols {
                if !syms.contains(&json_event.symbol) {
                    continue;
                }
            }

            let earnings_time = parse_earnings_time(&json_event.time);

            let mut event = EarningsEvent::new(json_event.symbol, earnings_date, earnings_time);
            if let Some(name) = json_event.company_name {
                event = event.with_company_name(name);
            }
            if let Some(cap) = json_event.market_cap {
                event = event.with_market_cap(cap);
            }

            events.push(event);
        }

        // Sort by date
        events.sort_by_key(|e| e.earnings_date);

        Ok(events)
    }
}

#[async_trait]
impl EarningsRepository for CustomFileEarningsReader {
    async fn load_earnings(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
        symbols: Option<&[String]>,
    ) -> Result<Vec<EarningsEvent>, RepositoryError> {
        // Auto-detect format by extension
        let extension = self
            .file_path
            .extension()
            .and_then(|ext| ext.to_str())
            .ok_or_else(|| {
                RepositoryError::Parse("File has no extension (expected .parquet or .json)".into())
            })?;

        match extension {
            "parquet" => self.load_from_parquet(start_date, end_date, symbols),
            "json" => self.load_from_json(start_date, end_date, symbols),
            ext => Err(RepositoryError::Parse(format!(
                "Unsupported file extension '{}'. Use .parquet or .json",
                ext
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cs_domain::value_objects::EarningsTime;
    use tempfile::NamedTempFile;

    #[tokio::test]
    async fn test_load_parquet() {
        // Create test DataFrame
        let symbols = Series::new("symbol".into(), &["AAPL", "MSFT"]);
        let dates = Series::new(
            "earnings_date".into(),
            &[
                TradingDate::from_naive_date(NaiveDate::from_ymd_opt(2025, 1, 15).unwrap())
                    .to_polars_date(),
                TradingDate::from_naive_date(NaiveDate::from_ymd_opt(2025, 1, 20).unwrap())
                    .to_polars_date(),
            ],
        );
        let times = Series::new("earnings_time".into(), &["BMO", "AMC"]);

        let mut df = DataFrame::new(vec![symbols, dates, times]).unwrap();
        let cast_col = df
            .column("earnings_date")
            .unwrap()
            .clone()
            .cast(&DataType::Date)
            .unwrap();
        df.with_column(cast_col).unwrap();

        // Write to temp parquet
        let temp_file = NamedTempFile::with_suffix(".parquet").unwrap();
        let file = std::fs::File::create(temp_file.path()).unwrap();
        ParquetWriter::new(file).finish(&mut df).unwrap();

        // Test loading
        let reader = CustomFileEarningsReader::from_file(temp_file.path().to_path_buf()).unwrap();
        let events = reader
            .load_earnings(
                NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
                NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
                None,
            )
            .await
            .unwrap();

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].symbol, "AAPL");
        assert_eq!(events[0].earnings_time, EarningsTime::BeforeMarketOpen);
        assert_eq!(events[1].symbol, "MSFT");
        assert_eq!(events[1].earnings_time, EarningsTime::AfterMarketClose);
    }

    /// An Int64 market_cap column keeps its caps; read only as u64 it
    /// dropped every one (RS-6.9)
    #[tokio::test]
    async fn parquet_earnings_reads_int64_market_cap() {
        let day = |d| {
            TradingDate::from_naive_date(NaiveDate::from_ymd_opt(2025, 1, d).unwrap())
                .to_polars_date()
        };
        let mut df = DataFrame::new(vec![
            Series::new("symbol".into(), &["AAPL", "MSFT"]),
            Series::new("earnings_date".into(), &[day(15), day(20)])
                .cast(&DataType::Date)
                .unwrap(),
            Series::new("earnings_time".into(), &["BMO", "AMC"]),
            Series::new(
                "market_cap".into(),
                &[3_400_000_000_000i64, 3_100_000_000_000i64],
            ),
        ])
        .unwrap();
        let temp_file = NamedTempFile::with_suffix(".parquet").unwrap();
        ParquetWriter::new(std::fs::File::create(temp_file.path()).unwrap())
            .finish(&mut df)
            .unwrap();

        let reader = CustomFileEarningsReader::from_file(temp_file.path().to_path_buf()).unwrap();
        let events = reader
            .load_earnings(
                NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
                NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
                None,
            )
            .await
            .unwrap();

        assert_eq!(events[0].market_cap, Some(3_400_000_000_000));
        assert_eq!(events[1].market_cap, Some(3_100_000_000_000));
    }

    #[tokio::test]
    async fn test_load_json() {
        let json_content = r#"[
            {"symbol": "AAPL", "date": "2025-01-15", "time": "BMO"},
            {"symbol": "MSFT", "date": "2025-01-20", "time": "AMC"}
        ]"#;

        let temp_file = NamedTempFile::with_suffix(".json").unwrap();
        std::fs::write(temp_file.path(), json_content).unwrap();

        let reader = CustomFileEarningsReader::from_file(temp_file.path().to_path_buf()).unwrap();
        let events = reader
            .load_earnings(
                NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
                NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
                None,
            )
            .await
            .unwrap();

        assert_eq!(events.len(), 2);
        assert_eq!(events[0].symbol, "AAPL");
        assert_eq!(events[1].symbol, "MSFT");
    }

    #[tokio::test]
    async fn test_symbol_filter() {
        let json_content = r#"[
            {"symbol": "AAPL", "date": "2025-01-15", "time": "BMO"},
            {"symbol": "MSFT", "date": "2025-01-20", "time": "AMC"},
            {"symbol": "GOOGL", "date": "2025-01-25", "time": "BMO"}
        ]"#;

        let temp_file = NamedTempFile::with_suffix(".json").unwrap();
        std::fs::write(temp_file.path(), json_content).unwrap();

        let reader = CustomFileEarningsReader::from_file(temp_file.path().to_path_buf()).unwrap();
        let events = reader
            .load_earnings(
                NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
                NaiveDate::from_ymd_opt(2025, 1, 31).unwrap(),
                Some(&["AAPL".to_string(), "GOOGL".to_string()]),
            )
            .await
            .unwrap();

        assert_eq!(events.len(), 2);
        assert!(events
            .iter()
            .all(|e| e.symbol == "AAPL" || e.symbol == "GOOGL"));
    }

    #[tokio::test]
    async fn app08_corrupt_custom_earnings_files_are_not_reported_as_not_found() {
        let start = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2025, 1, 31).unwrap();

        let bad_pq = NamedTempFile::with_suffix(".parquet").unwrap();
        std::fs::write(bad_pq.path(), b"not parquet").unwrap();
        let pq_reader = CustomFileEarningsReader::from_file(bad_pq.path().to_path_buf()).unwrap();
        let pq_err = pq_reader.load_earnings(start, end, None).await.unwrap_err();
        assert!(
            !matches!(pq_err, RepositoryError::NotFound(_)),
            "corrupt parquet must not be NotFound: {pq_err:?}"
        );

        let bad_json = NamedTempFile::with_suffix(".json").unwrap();
        std::fs::write(bad_json.path(), b"{not json").unwrap();
        let json_reader =
            CustomFileEarningsReader::from_file(bad_json.path().to_path_buf()).unwrap();
        let json_err = json_reader
            .load_earnings(start, end, None)
            .await
            .unwrap_err();
        assert!(
            !matches!(json_err, RepositoryError::NotFound(_)),
            "corrupt json must not be NotFound: {json_err:?}"
        );
    }
}
