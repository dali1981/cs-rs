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
    EarningsReaderAdapter, FinqEquityRepository, FinqOptionsRepository, ParquetEarningsRepository,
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
    ) -> Box<dyn EarningsRepository>;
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

    /// Create earnings repository based on unified configuration
    pub fn create_earnings_repo(
        earnings_source: &EarningsSourceConfig,
    ) -> Box<dyn EarningsRepository> {
        match earnings_source {
            EarningsSourceConfig::File { path } => {
                // Custom file (parquet)
                Box::new(ParquetEarningsRepository::new(path.clone()))
            }
            EarningsSourceConfig::Provider { dir, source } => {
                // Use earnings-rs adapter with configured source
                Box::new(EarningsReaderAdapter::with_source(
                    dir.clone(),
                    source.to_earnings_rs(),
                ))
            }
        }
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
    ) -> Box<dyn EarningsRepository> {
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
    ) -> Box<dyn EarningsRepository> {
        Box::new(DemoEarningsRepository::default())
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
    ) -> Box<dyn EarningsRepository> {
        RepositoryFactory::create_earnings_repo(earnings_source)
    }
}
