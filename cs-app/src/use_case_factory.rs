//! Shared use-case wiring for `cs-cli` and `cs-python`.

use anyhow::Result;

use cs_backtest::{BacktestConfig, BacktestDependencies, BacktestUseCase};
use cs_studies::{GenerateIvTimeSeriesUseCase, MinuteAlignedIvUseCase};

use crate::{DataSourceConfig, EarningsSourceConfig, RepositoryFactory};

/// The option bar age bound for use cases without a setting for it.
pub(crate) fn default_max_bar_age() -> chrono::Duration {
    chrono::Duration::minutes(cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into())
}

/// Factory for creating use case instances with all dependencies wired up.
pub struct UseCaseFactory;

impl UseCaseFactory {
    /// Create a backtest use case from a `BacktestConfig`, `DataSourceConfig`, and `EarningsSourceConfig`.
    pub fn create_backtest(
        config: BacktestConfig,
        data_source: &DataSourceConfig,
        earnings_source: &EarningsSourceConfig,
    ) -> Result<BacktestUseCase> {
        let deps =
            cs_backtest::compose_backtest_dependencies(&config, earnings_source.to_string())?;
        Self::wire_backtest_use_case(data_source, earnings_source, &config, deps)
    }

    /// Create a backtest use case configured for `cs matrix` (allows unhedged daily attribution).
    pub fn create_matrix_backtest(
        config: BacktestConfig,
        data_source: &DataSourceConfig,
        earnings_source: &EarningsSourceConfig,
    ) -> Result<BacktestUseCase> {
        let deps = cs_backtest::compose_matrix_dependencies(&config, earnings_source.to_string())?;
        Self::wire_backtest_use_case(data_source, earnings_source, &config, deps)
    }

    fn wire_backtest_use_case(
        data_source: &DataSourceConfig,
        earnings_source: &EarningsSourceConfig,
        config: &BacktestConfig,
        deps: BacktestDependencies,
    ) -> Result<BacktestUseCase> {
        let max_bar_age = chrono::Duration::minutes(config.max_option_bar_age_minutes.into());
        let options = RepositoryFactory::create_option_ports(data_source, max_bar_age)?;
        let equity_repo = RepositoryFactory::create_equity_repo(data_source)?;
        let earnings_repo = RepositoryFactory::create_earnings_repo(earnings_source)?;

        Ok(BacktestUseCase::new(
            earnings_repo,
            options,
            equity_repo,
            deps,
        ))
    }

    /// Create ATM IV generation use case.
    pub fn create_atm_iv(data_source: &DataSourceConfig) -> Result<GenerateIvTimeSeriesUseCase> {
        let options_repo =
            RepositoryFactory::create_option_bars_repo(data_source, default_max_bar_age())?;
        let equity_repo = RepositoryFactory::create_equity_repo(data_source)?;
        Ok(GenerateIvTimeSeriesUseCase::from_shared(
            equity_repo,
            options_repo,
        ))
    }

    /// Create minute-aligned IV generation use case.
    pub fn create_minute_aligned_iv(
        data_source: &DataSourceConfig,
    ) -> Result<MinuteAlignedIvUseCase> {
        let options_repo =
            RepositoryFactory::create_option_bars_repo(data_source, default_max_bar_age())?;
        let equity_repo = RepositoryFactory::create_equity_repo(data_source)?;
        Ok(MinuteAlignedIvUseCase::from_shared(
            equity_repo,
            options_repo,
        ))
    }
}
