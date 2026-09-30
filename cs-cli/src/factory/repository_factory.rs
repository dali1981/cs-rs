//! Repository factory for creating data access components

#[cfg(all(feature = "full", feature = "demo"))]
compile_error!("Features 'full' and 'demo' are mutually exclusive");

use std::path::PathBuf;

use chrono::Duration;
use cs_backtest::EarningsSourceConfig;
use cs_domain::{EarningsRepository, EquityDataRepository, OptionsDataRepository};

// Full mode imports
#[cfg(feature = "full")]
use cs_domain::infrastructure::{
    CustomFileEarningsReader, EarningsReaderAdapter, FinqEquityRepository, FinqOptionsRepository,
    ParquetEarningsRepository,
};

// Demo mode imports
#[cfg(feature = "demo")]
use cs_domain::infrastructure::{
    DemoEarningsRepository, DemoEquityRepository, DemoOptionsRepository,
};

/// Provider trait for building data repositories (pluggable for tests/alt providers)
pub trait DataRepositoryFactory {
    type OptionsRepo: OptionsDataRepository;
    type EquityRepo: EquityDataRepository;

    /// `max_bar_age`: the oldest option bar the as-of lookups accept (RS-6.2)
    fn create_options_repo(&self, data_dir: &PathBuf, max_bar_age: Duration) -> Self::OptionsRepo;
    fn create_equity_repo(&self, data_dir: &PathBuf) -> Self::EquityRepo;
    fn create_earnings_repo(
        &self,
        earnings_source: &EarningsSourceConfig,
    ) -> anyhow::Result<Box<dyn EarningsRepository>>;
}

// ============================================================================
// Full Mode: Finq-based repositories
// ============================================================================

#[cfg(feature = "full")]
pub struct RepositoryFactory;

#[cfg(feature = "full")]
impl RepositoryFactory {
    /// Create options repository
    pub fn create_options_repo(data_dir: &PathBuf, max_bar_age: Duration) -> FinqOptionsRepository {
        FinqOptionsRepository::new(data_dir.clone()).with_max_bar_age(max_bar_age)
    }

    /// Create equity repository
    pub fn create_equity_repo(data_dir: &PathBuf) -> FinqEquityRepository {
        FinqEquityRepository::new(data_dir.clone())
    }

    /// Create earnings repository based on unified configuration.
    ///
    /// A file source is one .parquet or .json file, or a directory of
    /// `earnings_{year}.parquet` files. Every path went to
    /// `ParquetEarningsRepository`, which joined `earnings_{year}.parquet`
    /// onto a file path and loaded nothing (RS-6.1).
    pub fn create_earnings_repo(
        earnings_source: &EarningsSourceConfig,
    ) -> anyhow::Result<Box<dyn EarningsRepository>> {
        Ok(match earnings_source {
            EarningsSourceConfig::File { path } if path.is_dir() => {
                Box::new(ParquetEarningsRepository::new(path.clone()))
            }
            EarningsSourceConfig::File { path } => Box::new(
                CustomFileEarningsReader::from_file(path.clone())
                    .map_err(|e| anyhow::anyhow!("--earnings-file: {e}"))?,
            ),
            EarningsSourceConfig::Provider { dir, source } => {
                // Use earnings-rs adapter with configured source
                Box::new(EarningsReaderAdapter::with_source(
                    dir.clone(),
                    source.to_earnings_rs(),
                ))
            }
        })
    }
}

#[cfg(feature = "full")]
impl DataRepositoryFactory for RepositoryFactory {
    type OptionsRepo = FinqOptionsRepository;
    type EquityRepo = FinqEquityRepository;

    fn create_options_repo(&self, data_dir: &PathBuf, max_bar_age: Duration) -> Self::OptionsRepo {
        RepositoryFactory::create_options_repo(data_dir, max_bar_age)
    }

    fn create_equity_repo(&self, data_dir: &PathBuf) -> Self::EquityRepo {
        RepositoryFactory::create_equity_repo(data_dir)
    }

    fn create_earnings_repo(
        &self,
        earnings_source: &EarningsSourceConfig,
    ) -> anyhow::Result<Box<dyn EarningsRepository>> {
        RepositoryFactory::create_earnings_repo(earnings_source)
    }
}

// ============================================================================
// Demo Mode: Fixture-based repositories
// ============================================================================

#[cfg(feature = "demo")]
pub struct RepositoryFactory;

#[cfg(feature = "demo")]
impl RepositoryFactory {
    /// Create demo options repository (loads from fixtures/). The fixtures
    /// carry one snapshot per time, so there is no bar age to bound.
    pub fn create_options_repo(
        _data_dir: &PathBuf,
        _max_bar_age: Duration,
    ) -> DemoOptionsRepository {
        DemoOptionsRepository::default()
    }

    /// Create demo equity repository (loads from fixtures/)
    pub fn create_equity_repo(_data_dir: &PathBuf) -> DemoEquityRepository {
        DemoEquityRepository::default()
    }

    /// Create demo earnings repository (loads from fixtures/)
    pub fn create_earnings_repo(
        _earnings_source: &EarningsSourceConfig,
    ) -> anyhow::Result<Box<dyn EarningsRepository>> {
        Ok(Box::new(DemoEarningsRepository::default()))
    }
}

#[cfg(feature = "demo")]
impl DataRepositoryFactory for RepositoryFactory {
    type OptionsRepo = DemoOptionsRepository;
    type EquityRepo = DemoEquityRepository;

    fn create_options_repo(&self, data_dir: &PathBuf, max_bar_age: Duration) -> Self::OptionsRepo {
        RepositoryFactory::create_options_repo(data_dir, max_bar_age)
    }

    fn create_equity_repo(&self, data_dir: &PathBuf) -> Self::EquityRepo {
        RepositoryFactory::create_equity_repo(data_dir)
    }

    fn create_earnings_repo(
        &self,
        earnings_source: &EarningsSourceConfig,
    ) -> anyhow::Result<Box<dyn EarningsRepository>> {
        RepositoryFactory::create_earnings_repo(earnings_source)
    }
}

#[cfg(all(test, feature = "full"))]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use polars::prelude::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch_dir(name: &str) -> PathBuf {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("rs61_{name}_{ts}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn earnings_frame() -> DataFrame {
        let epoch = NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
        let days: Vec<i32> = [14, 15, 16, 17]
            .iter()
            .map(|d| (NaiveDate::from_ymd_opt(2025, 7, *d).unwrap() - epoch).num_days() as i32)
            .collect();
        DataFrame::new(vec![
            Series::new("symbol", &["JPM", "NFLX", "ASML", "TSM"]),
            Series::new("earnings_date", days)
                .cast(&DataType::Date)
                .unwrap(),
            Series::new("earnings_time", &["BMO", "AMC", "BMO", "BMO"]),
        ])
        .unwrap()
    }

    async fn load(source: &EarningsSourceConfig) -> usize {
        let repo = RepositoryFactory::create_earnings_repo(source).unwrap();
        repo.load_earnings(
            NaiveDate::from_ymd_opt(2025, 7, 14).unwrap(),
            NaiveDate::from_ymd_opt(2025, 7, 18).unwrap(),
            None,
        )
        .await
        .unwrap()
        .len()
    }

    /// --earnings-file with one .parquet file loads its events; the path
    /// used to be read as a directory, so 0 loaded (RS-6.1)
    #[tokio::test]
    async fn earnings_file_loads_single_parquet() {
        let dir = scratch_dir("parquet");
        let file = dir.join("earnings_2025.parquet");
        ParquetWriter::new(std::fs::File::create(&file).unwrap())
            .finish(&mut earnings_frame())
            .unwrap();

        assert_eq!(load(&EarningsSourceConfig::file(file)).await, 4);
        // A directory of earnings_{year}.parquet files still loads
        assert_eq!(load(&EarningsSourceConfig::file(dir.clone())).await, 4);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn earnings_file_loads_json_and_rejects_other_extensions() {
        let dir = scratch_dir("json");
        let json = dir.join("earnings.json");
        std::fs::write(
            &json,
            r#"[{"symbol": "JPM", "date": "2025-07-15", "time": "BMO"},
                {"symbol": "NFLX", "date": "2025-07-17", "time": "AMC"}]"#,
        )
        .unwrap();
        assert_eq!(load(&EarningsSourceConfig::file(json)).await, 2);

        let csv = dir.join("earnings.csv");
        std::fs::write(&csv, "symbol,date\n").unwrap();
        let err = RepositoryFactory::create_earnings_repo(&EarningsSourceConfig::file(csv))
            .err()
            .expect("a .csv earnings file is an error");
        assert!(err.to_string().contains(".parquet or .json"), "{err}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
