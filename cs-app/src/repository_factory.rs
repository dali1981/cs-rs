//! Repository factory dispatching at runtime across compiled vendor adapters and demo fixtures.

use std::sync::Arc;

use anyhow::Result;
use chrono::Duration;
use cs_data::{
    CustomFileEarningsReader, DemoEarningsRepository, DemoEquityRepository, DemoOptionsRepository,
    ParquetEarningsRepository,
};
use cs_domain::{EarningsRepository, EquityDataRepository, OptionBarRepository, OptionDataPorts};

use crate::{DataSourceConfig, EarningsSourceConfig};

#[cfg(feature = "earnings")]
use crate::EarningsProvider;
#[cfg(feature = "earnings")]
use cs_data_earnings::{EarningsReaderAdapter, EarningsRsProvider};
#[cfg(feature = "finq")]
use cs_data_finq::{FinqEquityRepository, FinqOptionsRepository};
#[cfg(feature = "ib")]
use cs_data_ib::{IbEquityRepository, IbOptionsRepository};

/// Composition-root factory returning trait-object repositories with identical
/// signatures regardless of which optional vendor features are enabled.
pub struct RepositoryFactory;

impl RepositoryFactory {
    /// Create the option data ports for the configured market data source. IB
    /// serves chain snapshots only, so its `bars` port is `None`.
    pub fn create_option_ports(
        data_source: &DataSourceConfig,
        max_bar_age: Duration,
    ) -> Result<OptionDataPorts> {
        match data_source {
            DataSourceConfig::Demo => {
                let repo = DemoOptionsRepository::from_dir(&crate::demo_fixtures_dir())
                    .map_err(|e| anyhow::anyhow!("Failed to create demo options repository: {e}"))?
                    .with_max_bar_age(max_bar_age);
                Ok(OptionDataPorts::from_combined(Arc::new(repo)))
            }
            #[cfg(feature = "finq")]
            DataSourceConfig::Finq { data_dir } => Ok(OptionDataPorts::from_combined(Arc::new(
                FinqOptionsRepository::new(data_dir.clone()).with_max_bar_age(max_bar_age),
            ))),
            #[cfg(not(feature = "finq"))]
            DataSourceConfig::Finq { .. } => anyhow::bail!(
                "Data source 'finq' is not compiled in; rebuild with `--features finq` or default features"
            ),
            #[cfg(feature = "ib")]
            DataSourceConfig::Ib { data_dir } => IbOptionsRepository::new(data_dir)
                .map(|repo| {
                    OptionDataPorts::chain_only(Arc::new(repo.with_max_bar_age(max_bar_age)))
                })
                .map_err(|e| anyhow::anyhow!("Failed to create IB options repository: {e}")),
            #[cfg(not(feature = "ib"))]
            DataSourceConfig::Ib { .. } => anyhow::bail!(
                "Data source 'ib' is not compiled in; rebuild with `--features ib` or default features"
            ),
        }
    }

    /// Create the option day-bar repository, failing for a source without one.
    pub fn create_option_bars_repo(
        data_source: &DataSourceConfig,
        max_bar_age: Duration,
    ) -> Result<Arc<dyn OptionBarRepository>> {
        Self::create_option_ports(data_source, max_bar_age)?
            .bars
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "This data source has no option day bars, which this command needs; use 'finq' or 'demo'"
                )
            })
    }

    /// Create equity repository for the configured market data source.
    pub fn create_equity_repo(
        data_source: &DataSourceConfig,
    ) -> Result<Arc<dyn EquityDataRepository>> {
        match data_source {
            DataSourceConfig::Demo => {
                let repo = DemoEquityRepository::from_dir(&crate::demo_fixtures_dir())
                    .map_err(|e| anyhow::anyhow!("Failed to create demo equity repository: {e}"))?;
                Ok(Arc::new(repo))
            }
            #[cfg(feature = "finq")]
            DataSourceConfig::Finq { data_dir } => {
                Ok(Arc::new(FinqEquityRepository::new(data_dir.clone())))
            }
            #[cfg(not(feature = "finq"))]
            DataSourceConfig::Finq { .. } => anyhow::bail!(
                "Data source 'finq' is not compiled in; rebuild with `--features finq` or default features"
            ),
            #[cfg(feature = "ib")]
            DataSourceConfig::Ib { data_dir } => IbEquityRepository::new(data_dir)
                .map(|repo| Arc::new(repo) as Arc<dyn EquityDataRepository>)
                .map_err(|e| anyhow::anyhow!("Failed to create IB equity repository: {e}")),
            #[cfg(not(feature = "ib"))]
            DataSourceConfig::Ib { .. } => anyhow::bail!(
                "Data source 'ib' is not compiled in; rebuild with `--features ib` or default features"
            ),
        }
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
            EarningsSourceConfig::Demo => {
                let repo = DemoEarningsRepository::from_dir(&crate::demo_fixtures_dir()).map_err(|e| {
                    anyhow::anyhow!("Failed to create demo earnings repository: {e}")
                })?;
                Box::new(repo)
            }
            EarningsSourceConfig::File { path } if path.is_dir() => {
                Box::new(ParquetEarningsRepository::new(path.clone()))
            }
            EarningsSourceConfig::File { path } => Box::new(
                CustomFileEarningsReader::from_file(path.clone())
                    .map_err(|e| anyhow::anyhow!("--earnings-file: {e}"))?,
            ),
            #[cfg(feature = "earnings")]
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
            #[cfg(not(feature = "earnings"))]
            EarningsSourceConfig::Provider { .. } => anyhow::bail!(
                "Earnings provider source is not compiled in; rebuild with `--features earnings` or default features"
            ),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[cfg(feature = "finq")]
    #[test]
    fn create_option_ports_succeeds_for_finq_source() {
        let data_source = DataSourceConfig::for_data_dir(PathBuf::from("/tmp/nonexistent"));
        let result = RepositoryFactory::create_option_ports(
            &data_source,
            Duration::minutes(cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into()),
        );
        assert!(result.is_ok());
    }

    #[cfg(not(feature = "finq"))]
    #[test]
    fn finq_source_returns_feature_disabled_error_when_feature_off() {
        let data_source = DataSourceConfig::for_data_dir(PathBuf::from("/tmp/nonexistent"));
        let err = RepositoryFactory::create_option_ports(
            &data_source,
            Duration::minutes(cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into()),
        )
        .err()
        .expect("finq should fail when feature is disabled");
        assert!(err.to_string().contains("--features finq"), "{err}");
    }

    #[cfg(not(feature = "ib"))]
    #[test]
    fn ib_source_returns_feature_disabled_error_when_feature_off() {
        let data_source = DataSourceConfig::Ib {
            data_dir: PathBuf::from("/tmp/nonexistent"),
        };
        let err = RepositoryFactory::create_option_ports(
            &data_source,
            Duration::minutes(cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into()),
        )
        .err()
        .expect("ib should fail when feature is disabled");
        assert!(err.to_string().contains("--features ib"), "{err}");
    }

    #[cfg(feature = "ib")]
    #[test]
    fn ib_source_has_no_day_bars_and_bar_commands_reject_it() {
        let dir = std::env::temp_dir().join(format!("s04_ib_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = DataSourceConfig::Ib {
            data_dir: dir.clone(),
        };
        let age = Duration::minutes(cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into());
        let ports = RepositoryFactory::create_option_ports(&source, age).unwrap();
        assert!(ports.bars.is_none());
        let err = RepositoryFactory::create_option_bars_repo(&source, age)
            .err()
            .expect("ib has no day bars");
        assert!(err.to_string().contains("no option day bars"), "{err}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(not(feature = "earnings"))]
    #[test]
    fn earnings_provider_returns_feature_disabled_error_when_feature_off() {
        let err = RepositoryFactory::create_earnings_repo(&EarningsSourceConfig::default())
            .err()
            .expect("earnings provider should fail when feature is disabled");
        assert!(err.to_string().contains("--features earnings"), "{err}");
    }

    #[test]
    fn create_repos_succeeds_in_demo_mode() {
        let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures");
        std::env::set_var("DEMO_FIXTURES_DIR", &fixtures);
        let result = RepositoryFactory::create_option_ports(
            &DataSourceConfig::Demo,
            Duration::minutes(cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into()),
        );
        assert!(result.is_ok());
        assert!(RepositoryFactory::create_earnings_repo(&EarningsSourceConfig::Demo).is_ok());
    }

    mod file_earnings_tests {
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
