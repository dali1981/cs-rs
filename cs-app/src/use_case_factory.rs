//! Shared use-case wiring for `cs-cli` and `cs-python`.

use anyhow::Result;

use cs_backtest::{
    BacktestConfig, BacktestDependencies, BacktestUseCase, CampaignConfig, CampaignUseCase,
    RunBacktestCommand,
};
use cs_studies::{GenerateIvTimeSeriesUseCase, MinuteAlignedIvUseCase};

use crate::{DataSourceConfig, EarningsSourceConfig, RecordedRunConfig, RepositoryFactory};

/// The option bar age bound for use cases without a setting for it.
fn default_max_bar_age() -> chrono::Duration {
    chrono::Duration::minutes(cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES.into())
}

/// Factory for creating use case instances with all dependencies wired up.
pub struct UseCaseFactory;

impl UseCaseFactory {
    /// Build a [`RecordedRunConfig`] preserving `data_source` and `earnings_source` at the top level.
    pub fn recorded_run_config(
        command: RunBacktestCommand,
        data_source: DataSourceConfig,
        earnings_source: EarningsSourceConfig,
    ) -> RecordedRunConfig {
        RecordedRunConfig {
            data_source,
            earnings_source,
            config: Self::command_to_config(command),
        }
    }

    /// Create a backtest use case with explicit command and infrastructure config.
    pub fn create_backtest(
        command: RunBacktestCommand,
        data_source: &DataSourceConfig,
        earnings_source: &EarningsSourceConfig,
    ) -> Result<BacktestUseCase> {
        let config = Self::command_to_config(command);
        Self::create_backtest_from_config(config, data_source, earnings_source)
    }

    /// Create a backtest use case directly from a `BacktestConfig`, `DataSourceConfig`, and `EarningsSourceConfig`.
    pub fn create_backtest_from_config(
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
        command: RunBacktestCommand,
        data_source: &DataSourceConfig,
        earnings_source: &EarningsSourceConfig,
    ) -> Result<BacktestUseCase> {
        let config = Self::command_to_config(command);
        let deps = cs_backtest::compose_matrix_dependencies(&config, earnings_source.to_string())?;
        Self::wire_backtest_use_case(data_source, earnings_source, &config, deps)
    }

    /// Reconstruct a `BacktestConfig` from an explicit command.
    ///
    /// Temporary shim until `BacktestUseCase` accepts `RunBacktestCommand` directly.
    /// Saved results carry it so a run can be reproduced from its output (RS-6.7).
    pub fn command_to_config(cmd: RunBacktestCommand) -> BacktestConfig {
        BacktestConfig {
            // Infrastructure (not in command)
            data_dir: None,

            // Period
            start_date: cmd.period.start_date,
            end_date: cmd.period.end_date,

            // Strategy
            spread: cmd.strategy.spread,
            selection_strategy: cmd.strategy.selection_strategy,
            selection: cmd.strategy.selection,
            option_type: cmd.strategy.option_type,
            timing: cmd.strategy.timing,
            timing_strategy: cmd.strategy.timing_strategy,
            entry_days_before: cmd.strategy.entry_days_before,
            exit_days_before: cmd.strategy.exit_days_before,
            entry_offset: cmd.strategy.entry_offset,
            holding_days: cmd.strategy.holding_days,
            exit_days_after: cmd.strategy.exit_days_after,
            wing_width: cmd.strategy.wing_width,
            straddle_entry_days: cmd.strategy.straddle_entry_days,
            straddle_exit_days: cmd.strategy.straddle_exit_days,
            min_straddle_dte: cmd.strategy.min_straddle_dte,
            post_earnings_holding_days: cmd.strategy.post_earnings_holding_days,

            // Execution
            parallel: cmd.execution.parallel,
            pricing_model: cmd.execution.pricing_model,
            fill_policy: cmd.execution.fill_policy,
            condition_pricing: cmd.execution.condition_pricing,
            vol_model: cmd.execution.vol_model,
            target_delta: cmd.execution.target_delta,
            delta_range: cmd.execution.delta_range,
            delta_scan_steps: cmd.execution.delta_scan_steps,
            strike_match_mode: cmd.execution.strike_match_mode,

            // Filters
            symbols: cmd.filters.symbols,
            min_market_cap: cmd.filters.min_market_cap,
            max_entry_iv: cmd.filters.max_entry_iv,
            max_leg_iv: cmd.filters.max_leg_iv,
            min_notional: cmd.filters.min_notional,
            max_option_bar_age_minutes: cmd.filters.max_option_bar_age_minutes,
            min_entry_price: cmd.filters.min_entry_price,
            max_entry_price: cmd.filters.max_entry_price,
            entry_checks: cmd.filters.entry_checks,
            rules: cmd.filters.rules,

            // Risk
            return_basis: cmd.risk.return_basis,
            margin: cmd.risk.margin,
            hedge_config: cmd.risk.hedge_config,
            attribution_config: cmd.risk.attribution_config,
            trading_costs: cmd.risk.trading_costs,
            capture_daily_marks: cmd.risk.capture_daily_marks,
        }
    }

    fn wire_backtest_use_case(
        data_source: &DataSourceConfig,
        earnings_source: &EarningsSourceConfig,
        config: &BacktestConfig,
        deps: BacktestDependencies,
    ) -> Result<BacktestUseCase> {
        let max_bar_age = chrono::Duration::minutes(config.max_option_bar_age_minutes.into());
        let (options_repo, equity_repo) =
            RepositoryFactory::create_market_data_repos(data_source, max_bar_age)?;
        let earnings_repo = RepositoryFactory::create_earnings_repo(earnings_source)?;

        Ok(BacktestUseCase::from_shared(
            earnings_repo,
            options_repo,
            equity_repo,
            deps,
        ))
    }

    /// Create a campaign use case with all dependencies wired.
    pub fn create_campaign(
        config: CampaignConfig,
        earnings_source: &EarningsSourceConfig,
    ) -> Result<CampaignUseCase> {
        let data_source = DataSourceConfig::for_data_dir(config.data_dir.clone());
        let (options_repo, equity_repo) =
            RepositoryFactory::create_market_data_repos(&data_source, default_max_bar_age())?;
        let earnings_repo = RepositoryFactory::create_earnings_repo(earnings_source)?;

        Ok(CampaignUseCase::new(
            earnings_repo,
            options_repo,
            equity_repo,
            config,
        ))
    }

    /// Create ATM IV generation use case.
    pub fn create_atm_iv(data_source: &DataSourceConfig) -> Result<GenerateIvTimeSeriesUseCase> {
        let (options_repo, equity_repo) =
            RepositoryFactory::create_market_data_repos(data_source, default_max_bar_age())?;
        Ok(GenerateIvTimeSeriesUseCase::from_shared(
            equity_repo,
            options_repo,
        ))
    }

    /// Create minute-aligned IV generation use case.
    pub fn create_minute_aligned_iv(
        data_source: &DataSourceConfig,
    ) -> Result<MinuteAlignedIvUseCase> {
        let (options_repo, equity_repo) =
            RepositoryFactory::create_market_data_repos(data_source, default_max_bar_age())?;
        Ok(MinuteAlignedIvUseCase::from_shared(
            equity_repo,
            options_repo,
        ))
    }
}
