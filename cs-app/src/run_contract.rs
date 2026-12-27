//! Canonical run input/output and serialized run-config contracts.

use cs_backtest::{
    BacktestConfig, RunBacktestCommand, RunSummary, StrategyFamily, UnifiedBacktestResult,
};
use serde::{Deserialize, Serialize};

use crate::{DataSourceConfig, EarningsSourceConfig};

/// Explicit run input contract for a canonical backtest execution.
#[derive(Debug, Clone)]
pub struct RunInput {
    pub command: RunBacktestCommand,
    pub data_source: DataSourceConfig,
    pub earnings_source: EarningsSourceConfig,
}

/// Explicit run output contract for a completed canonical backtest.
#[derive(Debug, Clone)]
pub struct RunOutput {
    pub input: RunInput,
    pub summary: RunSummary,
}

impl RunOutput {
    pub fn from_result(input: RunInput, result: &UnifiedBacktestResult) -> Self {
        let strategy = input.command.strategy.spread;
        let strategy_family = StrategyFamily::from_spread(strategy);
        let selection_strategy = input.command.strategy.selection_strategy;
        let period = &input.command.period;
        let return_basis = input.command.risk.return_basis;

        let UnifiedBacktestResult::Structured(r) = result;
        let summary = RunSummary::from_backtest_result(
            strategy_family,
            strategy,
            selection_strategy,
            period,
            return_basis,
            r,
        );

        Self { input, summary }
    }
}

/// Serialized `run_config` payload written beside backtest results, keeping
/// `data_source` and `earnings_source` at the top level alongside the
/// flattened `BacktestConfig`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedRunConfig {
    pub data_source: DataSourceConfig,
    pub earnings_source: EarningsSourceConfig,
    #[serde(flatten)]
    pub config: BacktestConfig,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn recorded_run_config_flattens_data_source_at_top_level() {
        let recorded = RecordedRunConfig {
            data_source: DataSourceConfig::for_data_dir(PathBuf::from("/tmp/polygon")),
            earnings_source: EarningsSourceConfig::default(),
            config: BacktestConfig::default(),
        };
        let value = serde_json::to_value(&recorded).unwrap();
        assert_eq!(value["data_source"]["provider"], "finq");
        assert_eq!(value["data_source"]["data_dir"], "/tmp/polygon");
        assert_eq!(value["earnings_source"]["type"], "provider");
        assert_eq!(value["earnings_source"]["source"], "nasdaq");
        assert!(value.get("config").is_none());
        assert!(value.get("start_date").is_some());
        assert!(value.get("earnings_source").is_some());
        let round_trip: RecordedRunConfig = serde_json::from_value(value).unwrap();
        assert_eq!(round_trip.data_source, recorded.data_source);
        assert_eq!(round_trip.earnings_source, recorded.earnings_source);
    }
}
