//! Demo repository implementations that load from fixtures for showcase purposes.
//!
//! These repositories are always compiled but are the primary data source
//! when the `demo` feature is enabled. They load data from the fixtures/
//! directory which contains a small slice of NVDA options/equity data
//! around the November 2024 earnings.

use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use polars::prelude::*;
use rust_decimal::Decimal;
use std::collections::HashSet;
use std::path::PathBuf;

use super::option_bar_conversions::{dataframe_to_equity_bars, dataframe_to_option_bars};
use cs_domain::entities::EarningsEvent;
use cs_domain::repositories::{
    first_after_within, latest_closed_within, session_spot_bar, snapshot_time, sort_option_bars,
    EarningsRepository, EquityDataRepository, OptionsDataRepository, RepositoryError,
    DEFAULT_MAX_OPTION_BAR_AGE_MINUTES,
};
use cs_domain::timing::TradingCalendar;
use cs_domain::value_objects::{EarningsTime, EquityBar, OptionBar, SpotPrice, Strike};

/// Get the demo fixtures directory path (`DEMO_FIXTURES_DIR`, else `./fixtures`).
pub fn demo_fixtures_dir() -> PathBuf {
    std::env::var("DEMO_FIXTURES_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            // Default to ./fixtures relative to current working directory
            PathBuf::from("fixtures")
        })
}

/// Demo options repository that loads from fixtures/nvda_options.parquet
pub struct DemoOptionsRepository {
    options_df: DataFrame,
    max_bar_age: Duration,
}

impl DemoOptionsRepository {
    pub fn new() -> Result<Self, RepositoryError> {
        Self::from_dir(&demo_fixtures_dir())
    }

    pub fn from_dir(dir: &std::path::Path) -> Result<Self, RepositoryError> {
        let path = dir.join("nvda_options.parquet");
        if !path.exists() {
            return Err(RepositoryError::NotFound(format!(
                "Demo options file not found at {path:?}. Make sure fixtures/nvda_options.parquet exists."
            )));
        }
        tracing::debug!("Loading demo options from {:?}", path);
        let options_df = LazyFrame::scan_parquet(&path, Default::default())
            .map_err(|e| RepositoryError::Polars(e.to_string()))?
            .collect()
            .map_err(|e| RepositoryError::Polars(e.to_string()))?;

        tracing::info!("Demo options loaded: {} rows", options_df.height());
        Ok(Self {
            options_df,
            max_bar_age: Duration::minutes(DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into()),
        })
    }

    /// The oldest bar an as-of lookup accepts, from the bar's close to the target time.
    pub fn with_max_bar_age(mut self, max_bar_age: Duration) -> Self {
        self.max_bar_age = max_bar_age;
        self
    }
}

impl Default for DemoOptionsRepository {
    fn default() -> Self {
        Self::new().expect(
            "Failed to load demo options data. Ensure fixtures/nvda_options.parquet exists.",
        )
    }
}

#[async_trait]
impl OptionsDataRepository for DemoOptionsRepository {
    async fn get_option_bars_at_time_within(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_age: chrono::Duration,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        cs_domain::repositories::within_from_minute_bars(self, underlying, target_time, max_age)
            .await
    }

    async fn get_option_bars(
        &self,
        underlying: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        tracing::debug!(
            "DemoOptionsRepository::get_option_bars({}, {})",
            underlying,
            date
        );

        // Filter to requested underlying and date using polars
        let filtered = self
            .options_df
            .clone()
            .lazy()
            .filter(
                col("underlying")
                    .eq(lit(underlying))
                    .and(col("timestamp").dt().date().eq(lit(date))),
            )
            .collect()
            .map_err(|e| RepositoryError::Polars(e.to_string()))?;

        tracing::debug!("  -> found {} rows", filtered.height());

        if filtered.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No demo option bars for {} on {} (demo data only contains NVDA for Nov 2024)",
                underlying, date
            )));
        }

        let mut bars = dataframe_to_option_bars(&filtered)?;
        sort_option_bars(&mut bars);
        Ok(bars)
    }

    async fn get_option_minute_bars(
        &self,
        underlying: &str,
        date: NaiveDate,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        // Demo data is already minute-level snapshots
        self.get_option_bars(underlying, date).await
    }

    async fn get_option_bars_at_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
    ) -> Result<Vec<OptionBar>, RepositoryError> {
        let date = target_time.date_naive();
        let bars = self.get_option_bars(underlying, date).await?;
        let out = latest_closed_within(&bars, target_time, self.max_bar_age);

        if out.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No option bars closed within {} minutes before {} for {} on {}",
                self.max_bar_age.num_minutes(),
                target_time,
                underlying,
                date
            )));
        }

        Ok(out)
    }

    async fn get_option_bars_at_or_after_time(
        &self,
        underlying: &str,
        target_time: DateTime<Utc>,
        max_forward_minutes: u32,
    ) -> Result<(Vec<OptionBar>, DateTime<Utc>), RepositoryError> {
        // First try at target time (backward lookup)
        // The snapshot time is the latest bar's, not the target (RS-6.6)
        match self.get_option_bars_at_time(underlying, target_time).await {
            Ok(bars) => {
                let snapshot = snapshot_time(&bars, target_time);
                return Ok((bars, snapshot));
            }
            Err(RepositoryError::NotFound(_)) => {}
            Err(e) => return Err(e),
        }

        // Forward lookup: earliest bar per contract still open at target or later
        let date = target_time.date_naive();
        let bars = self.get_option_bars(underlying, date).await?;
        let result = first_after_within(
            &bars,
            target_time,
            Duration::minutes(max_forward_minutes as i64),
        );

        if result.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No option bars within {} minutes of {} for {} on {}",
                max_forward_minutes, target_time, underlying, date
            )));
        }

        let actual_snapshot_time = snapshot_time(&result, target_time);
        Ok((result, actual_snapshot_time))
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
            .collect::<HashSet<_>>()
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
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        result.sort();
        Ok(result)
    }
}

/// Demo equity repository that loads from fixtures/nvda_equity.parquet
pub struct DemoEquityRepository {
    equity_df: DataFrame,
}

impl DemoEquityRepository {
    pub fn new() -> Result<Self, RepositoryError> {
        Self::from_dir(&demo_fixtures_dir())
    }

    pub fn from_dir(dir: &std::path::Path) -> Result<Self, RepositoryError> {
        let path = dir.join("nvda_equity.parquet");
        if !path.exists() {
            return Err(RepositoryError::NotFound(format!(
                "Demo equity file not found at {path:?}. Make sure fixtures/nvda_equity.parquet exists."
            )));
        }
        let equity_df = LazyFrame::scan_parquet(&path, Default::default())
            .map_err(|e| RepositoryError::Polars(e.to_string()))?
            .collect()
            .map_err(|e| RepositoryError::Polars(e.to_string()))?;

        Ok(Self { equity_df })
    }
}

impl Default for DemoEquityRepository {
    fn default() -> Self {
        Self::new()
            .expect("Failed to load demo equity data. Ensure fixtures/nvda_equity.parquet exists.")
    }
}

#[async_trait]
impl EquityDataRepository for DemoEquityRepository {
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
        let filtered = self
            .equity_df
            .clone()
            .lazy()
            .filter(
                col("ticker")
                    .eq(lit(symbol))
                    .and(col("timestamp").dt().date().eq(lit(date))),
            )
            .collect()
            .map_err(|e| RepositoryError::Polars(e.to_string()))?;

        if filtered.is_empty() {
            return Err(RepositoryError::NotFound(format!(
                "No demo equity bars for {} on {} (demo data only contains NVDA for Nov 2024)",
                symbol, date
            )));
        }

        // Regular session only: extended-hours prints are not spot (RS-6.3)
        Ok(dataframe_to_equity_bars(&filtered)?
            .into_iter()
            .filter(|b| TradingCalendar::in_regular_session(b.timestamp))
            .collect())
    }
}

/// Demo earnings repository that loads from fixtures/earnings.csv
pub struct DemoEarningsRepository {
    earnings: Vec<EarningsEvent>,
}

impl DemoEarningsRepository {
    pub fn new() -> Result<Self, RepositoryError> {
        Self::from_dir(&demo_fixtures_dir())
    }

    pub fn from_dir(dir: &std::path::Path) -> Result<Self, RepositoryError> {
        let path = dir.join("earnings.csv");
        if !path.exists() {
            return Err(RepositoryError::NotFound(format!(
                "Demo earnings file not found at {path:?}. Make sure fixtures/earnings.csv exists."
            )));
        }

        // Use LazyCsvReader for Polars 0.41+ API
        let df = LazyCsvReader::new(&path)
            .with_has_header(true)
            .finish()
            .map_err(|e| RepositoryError::Polars(e.to_string()))?
            .collect()
            .map_err(|e| RepositoryError::Polars(e.to_string()))?;

        let mut earnings = Vec::new();

        let symbols = df
            .column("symbol")
            .map_err(|e| RepositoryError::Parse(e.to_string()))?
            .str()
            .map_err(|e| RepositoryError::Parse(e.to_string()))?;

        let dates = df
            .column("earnings_date")
            .map_err(|e| RepositoryError::Parse(e.to_string()))?
            .str()
            .map_err(|e| RepositoryError::Parse(e.to_string()))?;

        let times = df
            .column("earnings_time")
            .map_err(|e| RepositoryError::Parse(e.to_string()))?
            .str()
            .map_err(|e| RepositoryError::Parse(e.to_string()))?;

        let companies: Option<&StringChunked> =
            df.column("company_name").ok().and_then(|c| c.str().ok());

        let market_caps: Option<&Int64Chunked> =
            df.column("market_cap").ok().and_then(|c| c.i64().ok());

        for i in 0..df.height() {
            let symbol = symbols
                .get(i)
                .ok_or_else(|| RepositoryError::Parse("Missing symbol".into()))?
                .to_string();

            let date_str = dates
                .get(i)
                .ok_or_else(|| RepositoryError::Parse("Missing date".into()))?;
            let earnings_date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d")
                .map_err(|e| RepositoryError::Parse(format!("Invalid date: {}", e)))?;

            let time_str = times
                .get(i)
                .ok_or_else(|| RepositoryError::Parse("Missing time".into()))?;
            let earnings_time = EarningsTime::parse(time_str);

            let mut event = EarningsEvent::new(symbol, earnings_date, earnings_time);

            if let Some(companies) = companies {
                if let Some(name) = companies.get(i) {
                    event = event.with_company_name(name.to_string());
                }
            }

            if let Some(caps) = market_caps {
                if let Some(cap) = caps.get(i) {
                    event = event.with_market_cap(cap as u64);
                }
            }

            earnings.push(event);
        }

        Ok(Self { earnings })
    }
}

impl Default for DemoEarningsRepository {
    fn default() -> Self {
        Self::new()
            .expect("Failed to load demo earnings data. Ensure fixtures/earnings.csv exists.")
    }
}

#[async_trait]
impl EarningsRepository for DemoEarningsRepository {
    async fn load_earnings(
        &self,
        start_date: NaiveDate,
        end_date: NaiveDate,
        symbols: Option<&[String]>,
    ) -> Result<Vec<EarningsEvent>, RepositoryError> {
        let filtered: Vec<EarningsEvent> = self
            .earnings
            .iter()
            .filter(|e| e.earnings_date >= start_date && e.earnings_date <= end_date)
            .filter(|e| symbols.is_none_or(|s| s.contains(&e.symbol)))
            .cloned()
            .collect();

        Ok(filtered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore] // Requires fixtures directory
    async fn test_demo_options_repository() {
        let repo = DemoOptionsRepository::new().unwrap();
        let date = NaiveDate::from_ymd_opt(2024, 11, 14).unwrap();
        let result = repo.get_option_bars("NVDA", date).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    #[ignore] // Requires fixtures directory
    async fn test_demo_equity_repository() {
        let repo = DemoEquityRepository::new().unwrap();
        let date = NaiveDate::from_ymd_opt(2024, 11, 14).unwrap();
        let result = repo.get_bars("NVDA", date).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    #[ignore] // Requires fixtures directory
    async fn test_demo_earnings_repository() {
        let repo = DemoEarningsRepository::new().unwrap();
        let start = NaiveDate::from_ymd_opt(2024, 11, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2024, 11, 30).unwrap();
        let result = repo.load_earnings(start, end, None).await;
        assert!(result.is_ok());
        let events = result.unwrap();
        assert!(!events.is_empty());
    }

    #[tokio::test]
    async fn get_option_bars_at_time_excludes_still_open_bar() {
        use chrono::TimeZone;
        let dir = tempfile::tempdir().unwrap();
        let target = Utc.with_ymd_and_hms(2024, 8, 20, 18, 30, 0).unwrap();
        let closed_ts = (target - chrono::Duration::minutes(1)).timestamp_millis();
        let open_ts = target.timestamp_millis();
        let exp_days = cs_domain::datetime::TradingDate::from_naive_date(
            NaiveDate::from_ymd_opt(2024, 8, 30).unwrap(),
        )
        .to_polars_date();

        let ts_series = Series::new("timestamp".into(), &[closed_ts, open_ts])
            .cast(&DataType::Datetime(
                TimeUnit::Milliseconds,
                Some("UTC".into()),
            ))
            .unwrap();
        let exp_series = Series::new("expiration".into(), &[exp_days, exp_days])
            .cast(&DataType::Date)
            .unwrap();
        let mut df = DataFrame::new(vec![
            Series::new("underlying".into(), &["NVDA", "NVDA"]),
            Series::new("strike".into(), &[120.0_f64, 120.0_f64]),
            exp_series,
            Series::new("option_type".into(), &["call", "call"]),
            Series::new("close".into(), &[5.0_f64, 9.0_f64]),
            ts_series,
        ])
        .unwrap();
        let file = std::fs::File::create(dir.path().join("nvda_options.parquet")).unwrap();
        ParquetWriter::new(file).finish(&mut df).unwrap();

        let repo = DemoOptionsRepository::from_dir(dir.path()).unwrap();
        let bars = repo.get_option_bars_at_time("NVDA", target).await.unwrap();
        assert_eq!(bars.len(), 1);
        assert_eq!(
            bars[0].close,
            Some(5.0),
            "must return the 18:29 bar (closed at 18:30), not the still-open 18:30 bar"
        );
    }

    #[tokio::test]
    async fn app16_demo_options_returns_sorted_canonical_order() {
        use chrono::TimeZone;
        let dir = tempfile::tempdir().unwrap();
        let target = Utc.with_ymd_and_hms(2024, 8, 20, 18, 30, 0).unwrap();
        let closed_ts = (target - chrono::Duration::minutes(2)).timestamp_millis();
        let forward_ts = (target + chrono::Duration::minutes(2)).timestamp_millis();
        let exp1 = cs_domain::datetime::TradingDate::from_naive_date(
            NaiveDate::from_ymd_opt(2024, 8, 30).unwrap(),
        )
        .to_polars_date();
        let exp2 = cs_domain::datetime::TradingDate::from_naive_date(
            NaiveDate::from_ymd_opt(2024, 9, 20).unwrap(),
        )
        .to_polars_date();

        let strikes_in = [120.0_f64, 95.0, 110.0, 100.0, 105.0];
        let mut underlyings = Vec::new();
        let mut strikes = Vec::new();
        let mut exps = Vec::new();
        let mut opt_types = Vec::new();
        let mut closes = Vec::new();
        let mut timestamps = Vec::new();
        for &exp in &[exp2, exp1] {
            for &opt in &["put", "call"] {
                for &strike in &strikes_in {
                    underlyings.push("NVDA");
                    strikes.push(strike);
                    exps.push(exp);
                    opt_types.push(opt);
                    closes.push(5.0_f64);
                    timestamps.push(closed_ts);
                }
            }
        }
        // Also write a second symbol with only forward bars (ts > target) for at_or_after forward branch
        for &exp in &[exp2, exp1] {
            for &opt in &["put", "call"] {
                for &strike in &strikes_in {
                    underlyings.push("NVDA_FWD");
                    strikes.push(strike);
                    exps.push(exp);
                    opt_types.push(opt);
                    closes.push(5.0_f64);
                    timestamps.push(forward_ts);
                }
            }
        }

        let mut df = DataFrame::new(vec![
            Series::new("underlying".into(), underlyings),
            Series::new("strike".into(), strikes),
            Series::new("expiration".into(), exps)
                .cast(&DataType::Date)
                .unwrap(),
            Series::new("option_type".into(), opt_types),
            Series::new("close".into(), closes),
            Series::new("timestamp".into(), timestamps)
                .cast(&DataType::Datetime(
                    TimeUnit::Milliseconds,
                    Some("UTC".into()),
                ))
                .unwrap(),
        ])
        .unwrap();
        let file = std::fs::File::create(dir.path().join("nvda_options.parquet")).unwrap();
        ParquetWriter::new(file).finish(&mut df).unwrap();

        let repo = DemoOptionsRepository::from_dir(dir.path()).unwrap();
        let key = |b: &OptionBar| (b.expiration, b.strike.to_bits(), !b.option_type.is_call());

        let at_time = repo.get_option_bars_at_time("NVDA", target).await.unwrap();
        assert_eq!(at_time.len(), 20);
        let actual: Vec<_> = at_time.iter().map(key).collect();
        let mut expected = actual.clone();
        expected.sort();
        assert_eq!(actual, expected, "get_option_bars_at_time must be sorted");

        let (fwd, _) = repo
            .get_option_bars_at_or_after_time("NVDA_FWD", target, 10)
            .await
            .unwrap();
        assert_eq!(fwd.len(), 20);
        let actual_fwd: Vec<_> = fwd.iter().map(key).collect();
        assert_eq!(
            actual_fwd, expected,
            "get_option_bars_at_or_after_time forward branch must be sorted"
        );
    }

    #[test]
    fn app08_demo_corrupt_files_are_not_reported_as_not_found() {
        let dir = tempfile::tempdir().unwrap();
        // Absent files -> NotFound
        assert!(matches!(
            DemoOptionsRepository::from_dir(dir.path()),
            Err(RepositoryError::NotFound(_))
        ));
        assert!(matches!(
            DemoEquityRepository::from_dir(dir.path()),
            Err(RepositoryError::NotFound(_))
        ));
        assert!(matches!(
            DemoEarningsRepository::from_dir(dir.path()),
            Err(RepositoryError::NotFound(_))
        ));

        // Corrupt existing files -> NOT NotFound
        std::fs::write(dir.path().join("nvda_options.parquet"), b"not parquet").unwrap();
        std::fs::write(dir.path().join("nvda_equity.parquet"), b"not parquet").unwrap();
        std::fs::write(dir.path().join("earnings.csv"), b"not,valid\ncsv").unwrap();

        let opt_err = DemoOptionsRepository::from_dir(dir.path()).err().unwrap();
        assert!(
            !matches!(opt_err, RepositoryError::NotFound(_)),
            "corrupt demo options must not be NotFound: {opt_err:?}"
        );
        let eq_err = DemoEquityRepository::from_dir(dir.path()).err().unwrap();
        assert!(
            !matches!(eq_err, RepositoryError::NotFound(_)),
            "corrupt demo equity must not be NotFound: {eq_err:?}"
        );
        let earn_err = DemoEarningsRepository::from_dir(dir.path()).err().unwrap();
        assert!(
            !matches!(earn_err, RepositoryError::NotFound(_)),
            "corrupt demo earnings must not be NotFound: {earn_err:?}"
        );
    }
}
