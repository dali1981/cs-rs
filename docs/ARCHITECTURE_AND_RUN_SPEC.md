# ARCHITECTURE_AND_RUN_SPEC

## Goal
Freeze the intended behavior of a canonical backtest run so a new reader can understand how runs work without reading implementation code first.

## Canonical Entrypoint

### Canonical command
```bash
cargo run -p cs-cli --bin cs -- backtest \
  --conf configs/reference.toml \
  --start 2025-01-01 \
  --end 2025-03-31 \
  --output out/backtest_2025q1.json
```

This is the canonical runtime path for backtests:

```text
CLI -> config -> use_case -> services -> domain -> adapters
```

Code path:
- `cs-cli/src/main.rs`
- `cs-cli/src/commands/backtest.rs`
- `cs-cli/src/config/builder.rs`
- `cs-app/src/use_case_factory.rs`
- `cs-backtest/src/engine/backtest_use_case/mod.rs`
- `cs-cli/src/output/backtest.rs`

### Example output (representative)
```text
Running backtest...
  Data source: Finq { data_dir: ".../polygon/data" }
  Earnings source: TradingView (.../nasdaq_earnings/data)
  Strategy: Calendar
  Selection: ATM
  Period: 2025-01-01 to 2025-03-31

Results:
Total Opportunities: ...
Trades Entered: ...
Win Rate: ...
Total P&L: ...
```

## Run Lifecycle

The run lifecycle is intentionally split into four phases.

### 1) Init
- Parse CLI and global args in `cs-cli/src/main.rs` and `cs-cli/src/cli.rs`.
- Build `BacktestCommand` in `cs-cli/src/commands/backtest.rs`.
- Build and validate merged `BacktestConfig` alongside separate `DataSourceConfig` and `EarningsSourceConfig` in `BacktestConfigBuilder` (`cs-cli/src/config/builder.rs`), including layering from defaults/system/TOML/CLI.
- Wire repositories via `UseCaseFactory::create_backtest` in `cs-app/src/use_case_factory.rs`.

### 2) Validate
- Dates are parsed as `YYYY-MM-DD` and fail fast in `BacktestConfigBuilder::parse_date`.
- `--data-source ib` requires `--ib-data-dir` or `IB_DATA_DIR` and fails fast in `DataSourceConfig::resolve` (`cs-app/src/data_source.rs`, called from `BacktestConfigBuilder::build_raw_config`).
- Earnings provider values are validated by `EarningsProvider::from_str` in `cs-app/src/earnings_source.rs`.
- Timing strategy and times are validated by `BacktestConfig::timing_spec` (`cs-backtest/src/config/mod.rs`), returning `TimingSpecError`.
- Invalid config is returned as `BacktestError::Config`, repository/data failures as `BacktestError::Repository` (`cs-backtest/src/engine/backtest_use_case/mod.rs`).

### 3) Execute
- `BacktestUseCase::execute` dispatches strategy from config spread type (`cs-backtest/src/engine/backtest_use_case/mod.rs`).
- `execute` calls `execute_structured_vehicles` (`cs-backtest/src/engine/matrix/mod.rs`), which performs:
  - event search range derivation from timing spec
  - earnings loading
  - tradable event discovery
  - event-level filtering (symbols, market cap, configured rules)
  - trade execution batch (parallel/sequential)
  - post-execution filter checks and dropped-event accounting
- Results are collected in `BacktestResult<StructuredTradeResult>`.

### 4) Emit
- Terminal summary and metrics are emitted via `BacktestOutputHandler::display_with_accounting` (`cs-cli/src/output/backtest.rs`).
- Optional persisted output is emitted with `BacktestOutputHandler::save` (`--output`), embedding `RecordedRunConfig` (`cs-app/src/run_contract.rs`) as `run_config`.

### Chronological portfolio mode

`cs backtest --account-equity <DOLLARS>` sizes trades through one causal `Portfolio` (ADR-0014) instead of running each at one contract. Optional: `--sizing-policy` with `--target-risk`, `--risk-measure`, `--daily-marks`, `--option-only`; each fails without `--account-equity`. With it, `--return-basis` (or a non-default `[metrics] return_basis`), attribution and realized-vol tracking are rejected. The run is serial across timestamps, records `parallel: false`, goes through `run_portfolio_backtest` (`cs-app/src/run.rs`), prints `cs-cli/src/output/portfolio_backtest.rs` and saves `.json` or `.parquet` (`cs-app/src/artifacts.rs`). Unresolved exits are reported, never counted as zero P&L.

## Config Contract

The runtime contract is a layered config that materializes into:
- `BacktestConfig` (business intent, zero infrastructure fields, in `cs-backtest/src/config/mod.rs`)
- `DataSourceConfig` and `EarningsSourceConfig` (infrastructure, in `cs-app`)

Required CLI fields for canonical `backtest` execution:
- `--start <YYYY-MM-DD>`
- `--end <YYYY-MM-DD>`

Core source fields:
- `--data-source`: `finq | ib | demo` (default: `finq`)
- `--ib-data-dir`: required when `--data-source ib`
- `--earnings-source`: `nasdaq | tradingview | yahoo` (default: `nasdaq`)
- `--earnings-dir` or `--earnings-file` (mutually exclusive)

Strategy fields:
- `--spread`: `calendar | iron-butterfly | long-iron-butterfly | straddle | short-straddle | calendar-straddle | post-earnings-straddle`
- `--selection`: `atm | delta | delta-scan`
- Timing and strike-selection overrides are optional but validated if present.

Risk/metrics fields:
- `--hedge`, hedging mode fields, and attribution fields
- `--return-basis`
- Optional entry rule flags (`--entry-iv-slope`, `--entry-iv-vs-hv`)

Reference structs:
- `cs-cli/src/config/app.rs` (`AppConfig` and nested sections)
- `cs-backtest/src/config/mod.rs` (`BacktestConfig`)
- `cs-app/src/run_contract.rs` (`RecordedRunConfig`)

## Input / Output Contract

The single application boundary and serialized metadata payload are:
- `BacktestConfig` (execution input, zero infrastructure fields)
- `DataSourceConfig` and `EarningsSourceConfig` (infrastructure inputs, passed separately)
- `RecordedRunConfig` (serialized `run_config` metadata combining top-level infrastructure fields + flattened `BacktestConfig`)
- `BacktestResult<StructuredTradeResult>` (execution output)

Location:
- `cs-backtest/src/config/mod.rs` (`BacktestConfig`)
- `cs-app/src/run_contract.rs` (`RecordedRunConfig`)
- `cs-backtest/src/engine/backtest_use_case/results.rs` (`BacktestResult`)

Detailed field-level contract:
- `docs/run_contract.md`

## Invariants

Each invariant is intentionally testable and tied to concrete code paths.

1. Determinism envelope:
- Invariant: same dataset + same `(BacktestConfig, DataSourceConfig, EarningsSourceConfig)` produce the same `BacktestResult<StructuredTradeResult>` metrics (`total_opportunities`, `successful_trades()`, `win_rate()`, `total_pnl()`), assuming identical underlying data files and deterministic providers.
- Verification point: use fixed fixtures (`fixtures/demo_golden.txt`) and boundary tests (`cs-backtest/tests/run_contract_spec.rs`, `cs-cli/src/config/boundary_tests.rs`).

2. Fast config failure:
- Invariant: malformed dates, unknown timing strategy, or missing IB dir fail before event loading/execution.
- Enforcement: `BacktestConfigBuilder::parse_date`, `BacktestConfigBuilder::build_raw_config`, `BacktestConfig::timing_spec`.

3. Completed run always emits summary metrics:
- Invariant: every successful run yields a summary including strategy, date range, trade count, and PnL metrics.
- Enforcement: `BacktestResult` + `BacktestOutputHandler::display_with_accounting`.

4. Transaction cost model is explicit:
- Invariant: costs are only applied through explicit `TradingCostConfig`; there is no implicit cost deduction.
- Enforcement: `BacktestConfig.trading_costs` and cost-specific aggregation paths.

5. Missing required data is hard failure:
- Invariant: repository/data-loading failures return errors and stop execution instead of silently skipping the whole run.
- Enforcement: repository errors mapped to `BacktestError::Repository`.

## Strategy Support Matrix

### Officially supported (canonical `cs backtest`)
- `calendar`
- `iron-butterfly`
- `long-iron-butterfly`
- `straddle`
- `short-straddle`
- `calendar-straddle`
- `post-earnings-straddle`

### Experimental or non-canonical run surfaces
- The legacy campaign / `SessionExecutor` path (`strangle`, `butterfly`, `condor`, `iron_condor`) was retired in `one-execution-path` S01. Real 4-strike single-right `Condor` and `IronCondor` are implemented on `StructureKind`/`VehicleBuilder` and exposed in `cs matrix` as of `one-execution-path` S03.
- Legacy direct strategy wrapper methods in `BacktestUseCase` were removed in DAL-153; canonical execution routes through `execute`.
