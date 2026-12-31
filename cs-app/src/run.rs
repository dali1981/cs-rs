//! High-level runs: one call from a resolved configuration to a result.

use anyhow::{Context, Result};
use cs_backtest::{
    BacktestConfig, BacktestResult, MatrixBacktestResult, PortfolioBacktestResult,
    PortfolioExecutionConfig, PortfolioStrategyStream,
};
use cs_domain::{StructuredTradeResult, TradingPeriodSpec};
use cs_strategy::{RuleEvaluator, SignalSpec, VehicleSpec};
use cs_studies::pricing_study::{self, Row, StudyConfig, StudyCounts};

use crate::use_case_factory::default_max_bar_age;
use crate::{DataSourceConfig, EarningsSourceConfig, RepositoryFactory, UseCaseFactory};

/// `selection.min_exit_dte` for matrix runs when neither TOML nor CLI sets it
pub const DEFAULT_MATRIX_MIN_EXIT_DTE: i64 = 1;

/// The signal label for a timing specification
fn infer_signal_name(spec: &TradingPeriodSpec) -> String {
    match spec {
        TradingPeriodSpec::PreEarnings {
            entry_days_before,
            exit_days_before,
            ..
        } => format!("pre-earnings-{entry_days_before}-{exit_days_before}"),
        TradingPeriodSpec::CrossEarnings {
            entry_days_before,
            exit_days_after,
            ..
        } => format!("cross-earnings-{entry_days_before}-{exit_days_after}"),
        TradingPeriodSpec::PostEarnings {
            entry_offset,
            holding_days,
            ..
        } => format!("post-earnings-{entry_offset}-{holding_days}"),
        TradingPeriodSpec::FixedDates {
            entry_date,
            exit_date,
            ..
        } => format!("fixed-dates-{entry_date}-{exit_date}"),
        TradingPeriodSpec::HoldingPeriod {
            entry_date,
            holding_days,
            ..
        } => format!("holding-period-{entry_date}-{holding_days}"),
    }
}

/// Check a matrix configuration against its vehicles and build its signal
pub fn resolve_matrix_signal(
    config: &BacktestConfig,
    vehicles: &[VehicleSpec],
    signal_name: Option<String>,
) -> Result<SignalSpec> {
    let timing_spec = config
        .timing_spec()
        .map_err(|e| anyhow::anyhow!("Invalid timing strategy configuration: {e}"))?;
    config
        .validate_for_matrix_vehicles(vehicles)
        .context("Invalid matrix configuration")?;
    let rules = config
        .build_rules_config()
        .context("Failed to build signal rules")?;
    let name = signal_name.unwrap_or_else(|| infer_signal_name(&timing_spec));
    Ok(SignalSpec::new(name, RuleEvaluator::new(rules)))
}

/// Wire the repositories and run a backtest
pub async fn run_backtest(
    config: BacktestConfig,
    data_source: &DataSourceConfig,
    earnings_source: &EarningsSourceConfig,
) -> Result<BacktestResult<StructuredTradeResult>> {
    UseCaseFactory::create_backtest(config, data_source, earnings_source)?
        .execute()
        .await
        .context("Backtest execution failed")
}

/// Wire the repositories and run the backtest chronologically through one sized portfolio
pub async fn run_portfolio_backtest(
    config: BacktestConfig,
    portfolio_config: &PortfolioExecutionConfig,
    data_source: &DataSourceConfig,
    earnings_source: &EarningsSourceConfig,
) -> Result<PortfolioBacktestResult> {
    let use_case = UseCaseFactory::create_backtest(config, data_source, earnings_source)?;
    let strategy = use_case.strategy();
    let stream = PortfolioStrategyStream::from_composed(strategy.vehicle().id.as_str(), strategy);
    use_case
        .execute_portfolio(&[stream], portfolio_config)
        .await
        .context("Portfolio backtest execution failed")
}

/// Validate, wire and run one signal across several payoff vehicles
pub async fn run_matrix(
    config: BacktestConfig,
    vehicles: &[VehicleSpec],
    signal_name: Option<String>,
    data_source: &DataSourceConfig,
    earnings_source: &EarningsSourceConfig,
) -> Result<MatrixBacktestResult> {
    let signal = resolve_matrix_signal(&config, vehicles, signal_name)?;
    UseCaseFactory::create_matrix_backtest(config, data_source, earnings_source)?
        .execute_vehicle_matrix(&signal, vehicles)
        .await
        .context("Matrix execution failed")
}

/// Wire the repositories and run the pricing study. The study applies its own print
/// window, so the repositories' bar-age bound is the default one.
pub async fn run_pricing_study(
    config: &StudyConfig,
    data_source: &DataSourceConfig,
) -> Result<(Vec<Row>, StudyCounts)> {
    let options = RepositoryFactory::create_option_bars_repo(data_source, default_max_bar_age())?;
    let equity = RepositoryFactory::create_equity_repo(data_source)?;
    Ok(pricing_study::run(config, options.as_ref(), equity.as_ref()).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, NaiveTime};
    use cs_backtest::portfolio::RiskTargetConfig;
    use cs_backtest::{SelectionType, SpreadType};
    use cs_domain::WingWidthSpec;
    use rust_decimal::Decimal;

    #[test]
    fn signal_names_cover_every_timing_spec() {
        let time = NaiveTime::MIN;
        let date = |d| NaiveDate::from_ymd_opt(2025, 1, d).unwrap();
        let cases = [
            (
                TradingPeriodSpec::PreEarnings {
                    entry_days_before: 5,
                    exit_days_before: 1,
                    entry_time: time,
                    exit_time: time,
                },
                "pre-earnings-5-1",
            ),
            (
                TradingPeriodSpec::CrossEarnings {
                    entry_days_before: 1,
                    exit_days_after: 2,
                    entry_time: time,
                    exit_time: time,
                },
                "cross-earnings-1-2",
            ),
            (
                TradingPeriodSpec::PostEarnings {
                    entry_offset: 0,
                    holding_days: 5,
                    entry_time: time,
                    exit_time: time,
                },
                "post-earnings-0-5",
            ),
            (
                TradingPeriodSpec::FixedDates {
                    entry_date: date(2),
                    exit_date: date(9),
                    entry_time: time,
                    exit_time: time,
                },
                "fixed-dates-2025-01-02-2025-01-09",
            ),
            (
                TradingPeriodSpec::HoldingPeriod {
                    entry_date: date(2),
                    holding_days: 3,
                    entry_time: time,
                    exit_time: time,
                },
                "holding-period-2025-01-02-3",
            ),
        ];
        for (spec, name) in cases {
            assert_eq!(infer_signal_name(&spec), name);
        }
    }

    #[test]
    fn matrix_signal_rejects_delta_selection_for_a_non_calendar_vehicle() {
        let config = BacktestConfig {
            selection_strategy: SelectionType::Delta,
            ..BacktestConfig::default()
        };
        let straddle = VehicleSpec::parse_for_schedule(
            "straddle-long",
            WingWidthSpec::pct_of_spot(0.05).unwrap(),
            None,
            &config.expiry_schedule(),
        )
        .unwrap();
        let err = resolve_matrix_signal(&config, &[straddle], None)
            .err()
            .unwrap();
        assert_eq!(err.to_string(), "Invalid matrix configuration");
    }

    #[tokio::test]
    async fn run_backtest_on_the_demo_fixtures_finds_the_nvda_event() {
        std::env::set_var(
            "DEMO_FIXTURES_DIR",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures"),
        );
        let config = BacktestConfig {
            start_date: NaiveDate::from_ymd_opt(2024, 8, 14).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2024, 8, 28).unwrap(),
            spread: SpreadType::Straddle,
            symbols: Some(vec!["NVDA".to_string()]),
            ..BacktestConfig::default()
        };
        let result = run_backtest(config, &DataSourceConfig::Demo, &EarningsSourceConfig::Demo)
            .await
            .unwrap();
        assert_eq!(result.total_opportunities, 1);
    }

    #[tokio::test]
    async fn run_portfolio_backtest_sizes_the_demo_straddle() {
        std::env::set_var(
            "DEMO_FIXTURES_DIR",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../fixtures"),
        );
        // the parameters of configs/demo.toml
        let mut config = BacktestConfig {
            start_date: NaiveDate::from_ymd_opt(2024, 8, 14).unwrap(),
            end_date: NaiveDate::from_ymd_opt(2024, 8, 28).unwrap(),
            spread: SpreadType::Straddle,
            symbols: Some(vec!["NVDA".to_string()]),
            straddle_entry_days: 6,
            straddle_exit_days: 2,
            timing: cs_domain::TimingConfig::new(14, 30, 14, 30).unwrap(),
            ..BacktestConfig::default()
        };
        config.selection.min_short_dte = 5;
        config.selection.max_short_dte = 45;
        config.selection.min_long_dte = 15;
        config.selection.max_long_dte = 60;
        let portfolio = PortfolioExecutionConfig::from_risk_target(
            Decimal::from(100_000),
            &RiskTargetConfig::default(),
        );
        let result = run_portfolio_backtest(
            config,
            &portfolio,
            &DataSourceConfig::Demo,
            &EarningsSourceConfig::Demo,
        )
        .await
        .unwrap();
        assert_eq!(result.sized_trades.len(), 1);
        assert_ne!(result.final_equity, result.initial_equity);
        assert!(result.unresolved_exits.is_empty());
        assert!(!result.equity_curve.is_empty());
    }
}
