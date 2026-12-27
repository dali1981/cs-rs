//! Repository factory selecting per-vendor adapters (full mode) or demo fixtures (demo mode).

#[cfg(all(feature = "full", feature = "demo"))]
compile_error!("Features 'full' and 'demo' are mutually exclusive");

#[cfg(not(any(feature = "full", feature = "demo")))]
compile_error!("Enable either 'full' or 'demo' feature on cs-app");

use std::sync::Arc;

use anyhow::Result;
use chrono::Duration;
use cs_domain::{EarningsRepository, EquityDataRepository, OptionsDataRepository};

use crate::{DataSourceConfig, EarningsSourceConfig};

#[cfg(feature = "full")]
use crate::EarningsProvider;
#[cfg(feature = "full")]
use cs_data::{CustomFileEarningsReader, ParquetEarningsRepository};
#[cfg(feature = "full")]
use cs_data_earnings::{EarningsReaderAdapter, EarningsRsProvider};
#[cfg(feature = "full")]
use cs_data_finq::{FinqEquityRepository, FinqOptionsRepository};
#[cfg(feature = "full")]
use cs_data_ib::{IbEquityRepository, IbOptionsRepository};

#[cfg(feature = "demo")]
use cs_data::{DemoEarningsRepository, DemoEquityRepository, DemoOptionsRepository};

/// Composition-root factory returning trait-object repositories with identical
/// signatures in `full` and `demo` modes.
pub struct RepositoryFactory;

#[cfg(feature = "full")]
impl RepositoryFactory {
    /// Create options repository for the configured market data source.
    pub fn create_options_repo(
        data_source: &DataSourceConfig,
        max_bar_age: Duration,
    ) -> Result<Arc<dyn OptionsDataRepository>> {
        match data_source {
            DataSourceConfig::Finq { data_dir } => Ok(Arc::new(
                FinqOptionsRepository::new(data_dir.clone()).with_max_bar_age(max_bar_age),
            )),
            DataSourceConfig::Ib { data_dir } => IbOptionsRepository::new(data_dir)
                .map(|repo| {
                    Arc::new(repo.with_max_bar_age(max_bar_age)) as Arc<dyn OptionsDataRepository>
                })
                .map_err(|e| anyhow::anyhow!("Failed to create IB options repository: {e}")),
        }
    }

    /// Create equity repository for the configured market data source.
    pub fn create_equity_repo(
        data_source: &DataSourceConfig,
    ) -> Result<Arc<dyn EquityDataRepository>> {
        match data_source {
            DataSourceConfig::Finq { data_dir } => {
                Ok(Arc::new(FinqEquityRepository::new(data_dir.clone())))
            }
            DataSourceConfig::Ib { data_dir } => IbEquityRepository::new(data_dir)
                .map(|repo| Arc::new(repo) as Arc<dyn EquityDataRepository>)
                .map_err(|e| anyhow::anyhow!("Failed to create IB equity repository: {e}")),
        }
    }

    /// Create both options and equity repositories for the configured market data source.
    pub fn create_market_data_repos(
        data_source: &DataSourceConfig,
        max_bar_age: Duration,
    ) -> Result<(
        Arc<dyn OptionsDataRepository>,
        Arc<dyn EquityDataRepository>,
    )> {
        Ok((
            Self::create_options_repo(data_source, max_bar_age)?,
            Self::create_equity_repo(data_source)?,
        ))
    }

    /// Create earnings repository based on unified configuration.
    ///
    /// A file source is one .parquet or .json file, or a directory of
    /// `earnings_{year}.parquet` files. Every path went to
    /// `ParquetEarningsRepository`, which joined `earnings_{year}.parquet`
    /// onto a file path and loaded nothing (RS-6.1).
    pub fn create_earnings_repo(
        earnings_source: &EarningsSourceConfig,
    ) -> Result<Box<dyn EarningsRepository>> {
        Ok(match earnings_source {
            EarningsSourceConfig::File { path } if path.is_dir() => {
                Box::new(ParquetEarningsRepository::new(path.clone()))
            }
            EarningsSourceConfig::File { path } => Box::new(
                CustomFileEarningsReader::from_file(path.clone())
                    .map_err(|e| anyhow::anyhow!("--earnings-file: {e}"))?,
            ),
            EarningsSourceConfig::Provider { dir, source } => {
                let adapter_provider = match source {
                    EarningsProvider::Nasdaq => EarningsRsProvider::Nasdaq,
                    EarningsProvider::TradingView => EarningsRsProvider::TradingView,
                    EarningsProvider::Yahoo => EarningsRsProvider::Yahoo,
                };
                Box::new(EarningsReaderAdapter::with_provider(
                    dir.clone(),
                    adapter_provider,
                ))
            }
        })
    }
}

#[cfg(feature = "demo")]
impl RepositoryFactory {
    /// Create demo options repository (loads from fixtures/).
    pub fn create_options_repo(
        _data_source: &DataSourceConfig,
        max_bar_age: Duration,
    ) -> Result<Arc<dyn OptionsDataRepository>> {
        let repo = DemoOptionsRepository::new()
            .map_err(|e| anyhow::anyhow!("Failed to create demo options repository: {e}"))?
            .with_max_bar_age(max_bar_age);
        Ok(Arc::new(repo))
    }

    /// Create demo equity repository (loads from fixtures/).
    pub fn create_equity_repo(
        _data_source: &DataSourceConfig,
    ) -> Result<Arc<dyn EquityDataRepository>> {
        let repo = DemoEquityRepository::new()
            .map_err(|e| anyhow::anyhow!("Failed to create demo equity repository: {e}"))?;
        Ok(Arc::new(repo))
    }

    /// Create demo options and equity repositories (loads from fixtures/).
    pub fn create_market_data_repos(
        data_source: &DataSourceConfig,
        max_bar_age: Duration,
    ) -> Result<(
        Arc<dyn OptionsDataRepository>,
        Arc<dyn EquityDataRepository>,
    )> {
        Ok((
            Self::create_options_repo(data_source, max_bar_age)?,
            Self::create_equity_repo(data_source)?,
        ))
    }

    /// Create demo earnings repository (loads from fixtures/).
    pub fn create_earnings_repo(
        _earnings_source: &EarningsSourceConfig,
    ) -> Result<Box<dyn EarningsRepository>> {
        let repo = DemoEarningsRepository::new()
            .map_err(|e| anyhow::anyhow!("Failed to create demo earnings repository: {e}"))?;
        Ok(Box::new(repo))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[cfg(feature = "full")]
    #[test]
    fn create_market_data_repos_succeeds_for_finq_source() {
        let data_source = DataSourceConfig::for_data_dir(PathBuf::from("/tmp/nonexistent"));
        let result = RepositoryFactory::create_market_data_repos(
            &data_source,
            Duration::minutes(cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into()),
        );
        assert!(result.is_ok());
    }

    #[cfg(feature = "demo")]
    #[test]
    fn create_market_data_repos_succeeds_in_demo_mode() {
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures");
        std::env::set_var("DEMO_FIXTURES_DIR", &fixtures);
        let data_source = DataSourceConfig::for_data_dir(PathBuf::from("/tmp/nonexistent"));
        let result = RepositoryFactory::create_market_data_repos(
            &data_source,
            Duration::minutes(cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into()),
        );
        assert!(result.is_ok());
    }

    #[cfg(feature = "full")]
    mod full_tests {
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
}
