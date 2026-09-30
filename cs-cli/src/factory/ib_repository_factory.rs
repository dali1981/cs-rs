// ! IB repository factory for creating IB data access components

use std::path::PathBuf;

use chrono::Duration;
use cs_backtest::EarningsSourceConfig;
use cs_domain::{
    infrastructure::{IbEquityRepository, IbOptionsRepository},
    EarningsRepository,
};

use super::repository_factory::{DataRepositoryFactory, RepositoryFactory};

/// Factory for creating IB repository instances
pub struct IbRepositoryFactory;

impl IbRepositoryFactory {
    /// Create IB options repository
    pub fn create_options_repo(
        data_dir: &PathBuf,
        max_bar_age: Duration,
    ) -> Result<IbOptionsRepository, String> {
        IbOptionsRepository::new(data_dir)
            .map(|repo| repo.with_max_bar_age(max_bar_age))
            .map_err(|e| format!("Failed to create IB options repository: {}", e))
    }

    /// Create IB equity repository
    pub fn create_equity_repo(data_dir: &PathBuf) -> Result<IbEquityRepository, String> {
        IbEquityRepository::new(data_dir)
            .map_err(|e| format!("Failed to create IB equity repository: {}", e))
    }

    /// Create earnings repository based on unified configuration; the
    /// earnings sources do not depend on the market-data provider
    pub fn create_earnings_repo(
        earnings_source: &EarningsSourceConfig,
    ) -> anyhow::Result<Box<dyn EarningsRepository>> {
        RepositoryFactory::create_earnings_repo(earnings_source)
    }
}

impl DataRepositoryFactory for IbRepositoryFactory {
    type OptionsRepo = IbOptionsRepository;
    type EquityRepo = IbEquityRepository;

    fn create_options_repo(&self, data_dir: &PathBuf, max_bar_age: Duration) -> Self::OptionsRepo {
        IbRepositoryFactory::create_options_repo(data_dir, max_bar_age)
            .expect("Failed to create IB options repository")
    }

    fn create_equity_repo(&self, data_dir: &PathBuf) -> Self::EquityRepo {
        IbRepositoryFactory::create_equity_repo(data_dir)
            .expect("Failed to create IB equity repository")
    }

    fn create_earnings_repo(
        &self,
        earnings_source: &EarningsSourceConfig,
    ) -> anyhow::Result<Box<dyn EarningsRepository>> {
        IbRepositoryFactory::create_earnings_repo(earnings_source)
    }
}
