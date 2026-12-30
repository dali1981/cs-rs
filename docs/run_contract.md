# Run Contract

This document defines the single configuration and recorded-output boundary used by canonical backtest execution.

Source of truth:
- `cs-backtest/src/config/mod.rs` (`BacktestConfig`)
- `cs-app/src/run_contract.rs` (`RecordedRunConfig`)
- `cs-backtest/src/engine/backtest_use_case/results.rs` (`BacktestResult<StructuredTradeResult>`)

## Overview

The canonical run boundary consists of:
- `BacktestConfig`: sole application boundary carrying validated business intent (zero infrastructure fields: no `data_dir`, `data_source`, or `earnings_source`)
- `DataSourceConfig` and `EarningsSourceConfig` (in `cs-app`): infrastructure adapter configurations passed separately to `UseCaseFactory`
- `RecordedRunConfig` (in `cs-app`): serialized `run_config` metadata payload written beside backtest results, keeping `data_source` and `earnings_source` at the top level alongside the flattened `BacktestConfig`
- `BacktestResult<StructuredTradeResult>`: completed run result emitted by `BacktestUseCase::execute`

## `BacktestConfig`

`BacktestConfig` holds all period, strategy, selection, timing, execution, filter, rule, cost, margin, hedging, and attribution settings. It contains **zero** infrastructure fields and ignores legacy `"data_dir"` keys when deserializing older saved JSON payloads.

Boundary guarantees:
- validated via `BacktestConfig::validate()` (or `BacktestConfig::validate_for_matrix_vehicles()` for `cs matrix`), `BacktestConfig::timing_spec()`, and `cs_cli::config::validate_run_input` before any repository wiring or market-data loading
- serializes without `data_dir`, `data_source`, or `earnings_source`
- passed directly from `cs-cli` (`BacktestConfigBuilder::build`) into `cs_app::UseCaseFactory::{create_backtest, create_matrix_backtest}`, and from `cs-python` (`BacktestUseCase.execute`) into `cs_app::run_backtest`

## `RecordedRunConfig`

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordedRunConfig {
    pub data_source: DataSourceConfig,
    pub earnings_source: EarningsSourceConfig,
    #[serde(flatten)]
    pub config: BacktestConfig,
}
```

Serialization guarantees:
- `data_source` and `earnings_source` appear at the top level
- `BacktestConfig` fields are flattened at the top level (no nested `config` key)
- no top-level `data_dir` key is emitted (market-data path lives solely under `data_source.data_dir` when applicable)

## Completion Output

`BacktestUseCase::execute` returns `Result<BacktestResult<StructuredTradeResult>, BacktestError>`, which carries:
- `results: Vec<StructuredTradeResult>` (flat Model A trade records)
- `total_opportunities: usize`
- `dropped_events: Vec<TradeGenerationError>`
- `return_basis`, `margin_config`, `hedge_capital_basis`, `hedge_margin_rate`

Summary statistics (win rate, total/option/hedge P&L, mean/std return, Sharpe, basis metrics, degraded enrichments) are computed directly on `BacktestResult<StructuredTradeResult>` and displayed/saved by `BacktestOutputHandler`.

## Validation Notes

Contract-level deterministic tests exist in:
- `cs-backtest/tests/run_contract_spec.rs` (`backtest_config_serializes_without_infrastructure_fields`, `backtest_config_deserializes_legacy_json_with_data_dir`, `backtest_result_summary_invariants`, `spec_docs_exist_with_required_sections`)
- `cs-cli/src/config/boundary_tests.rs` (`backtest_config_builder_is_deterministic_and_separates_infra`, `built_backtest_config_carries_zero_infrastructure_fields`, `recorded_run_config_flattens_backtest_config_beside_infra`, `builder_rejects_invalid_dates_and_unsupported_spread_options`)
- `cs-app/src/run_contract.rs` unit tests (`recorded_run_config_*`)
