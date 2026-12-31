# execution_paths

## Canonical CLI command

```bash
cargo run -p cs-cli --bin cs -- backtest \
  --conf configs/reference.toml \
  --start 2025-01-01 \
  --end 2025-03-31 \
  --output out/backtest_2025q1.json
```

Canonical production path:

```text
CLI -> config -> use_case -> services -> domain -> adapters
```

## What runs for canonical `cs backtest`

1. `cs-cli/src/main.rs::main` parses CLI and dispatches `Commands::Backtest`.
2. `cs-cli/src/commands/backtest.rs::BacktestCommand::build_config` builds `(BacktestConfig, DataSourceConfig, EarningsSourceConfig)` via `BacktestConfigBuilder`.
3. `cs-app/src/use_case_factory.rs::UseCaseFactory::create_backtest` wires repositories via `cs_app::RepositoryFactory` (`cs-data-finq`, `cs-data-ib`, `cs-data-earnings`, or `cs-data` in `demo`) and constructs `BacktestUseCase`.
4. `cs-backtest/src/engine/backtest_use_case/mod.rs::BacktestUseCase::execute` builds the signal and vehicle from the config and calls `execute_structured_vehicles` (`cs-backtest/src/engine/matrix/mod.rs`).
5. `cs-backtest/src/engine/matrix/{mod.rs,event_execution.rs}` and `cs-backtest/src/engine/runner/{mod.rs,entry_pricing.rs,rules.rs}` discover events, apply rules (`cs-strategy/src/rules/evaluator.rs`), price (`cs-pricing/src/composite_pricer.rs`), hedge (`cs-position/src/hedging/engine.rs`) and assemble results.
6. `cs-cli/src/output/backtest.rs::{display_with_accounting,save}` emits terminal summary and optional JSON output.

No other command path is part of canonical production execution for `cs backtest`.

## Chronological portfolio mode (`cs backtest --account-equity`)

Opt-in. It replaces steps 4 and 6 above; without the flag nothing changes.

1. `cs-cli/src/args/backtest.rs::PortfolioBacktestArgs::to_execution_config` validates the sizing flags and rejects `--return-basis`, attribution and realized-vol tracking, which the portfolio report cannot carry.
2. `cs-app/src/run.rs::run_portfolio_backtest` calls `cs-backtest/src/engine/portfolio_execution/mod.rs::BacktestUseCase::execute_portfolio`.
3. The clock (`cs-backtest/src/engine/portfolio_execution/clock.rs`) runs serially in time order and drives `cs-backtest/src/portfolio/state.rs::Portfolio`.
4. `cs-cli/src/output/portfolio_backtest.rs` prints the report; `cs-app/src/artifacts.rs::save_portfolio_backtest_result` writes `--output` (`.json` or `.parquet` with sidecars).

## Classification legend

- `production`: used by canonical `cs backtest` execution path.
- `test-support`: only used by tests or test-only assertions.
- `benchmark`: only used by benchmark harnesses.
- `experimental`: intentionally retained, runnable, but non-canonical for production backtest path.
- `dead`: unreachable, obsolete, or misleading relative to current runtime contract.

## Module/function classification inventory

The table below classifies all audited executable surfaces (entrypoints, orchestration modules, strategy dispatch, utility binaries, tests, and known legacy APIs).

| Surface | Classification | Evidence / reason |
|---|---|---|
| `cs-cli/src/main.rs::main` | `production` | Canonical CLI entrypoint for `cs` binary. |
| `cs-cli/src/cli.rs::Commands::Backtest` | `production` | Canonical subcommand selection for runtime path. |
| `cs-cli/src/commands/backtest.rs::{build_config,execute}` | `production` | Canonical backtest command handler and executor. |
| `cs-cli/src/config/builder.rs::{build,build_raw_config,parse_date}` | `production` | Canonical config layering/validation before execution. |
| `cs-cli/src/config/app.rs` | `production` | Source for merged `AppConfig` -> `BacktestConfig` conversion used by builder. |
| `cs-app/src/use_case_factory.rs::{create_backtest,create_matrix_backtest}` | `production` | Repository wiring and use-case construction shared by CLI and Python. |
| `cs-app/src/repository_factory.rs` | `production` | Uniform (full/demo) trait-object repo factory selecting per-vendor adapter crates (`cs-data-finq`, `cs-data-ib`, `cs-data-earnings`) or `cs-data` demo fixtures. |
| `cs-app/src/data_source.rs` | `production` | Composition-side `DataSourceConfig` resolution and provenance labeling. |
| `cs-app/src/earnings_source.rs` | `production` | Composition-side `EarningsProvider` and `EarningsSourceConfig` resolution. |
| `cs-backtest/src/config/mod.rs::BacktestConfig` | `production` | Single application boundary config (zero infrastructure fields). |
| `cs-backtest/src/config/mod.rs` | `production` | Runtime spread/selection/timing config used by execute path. |
| `cs-backtest/src/engine/backtest_use_case/{mod.rs,results.rs}` | `production` | Core orchestration path and result type of the canonical command. |
| `cs-backtest/src/engine/matrix/{mod.rs,event_execution.rs}` | `production` | Event discovery and per-event vehicle execution. |
| `cs-backtest/src/engine/runner/{mod.rs,entry_pricing.rs,rules.rs}` | `production` | Entry pricing, rule gating and trade simulation. |
| `cs-strategy/src/rules/evaluator.rs` | `production` | Entry-rule evaluation. |
| `cs-cli/src/commands/matrix.rs` + `cs-app/src/run.rs::run_matrix` | `production` | `cs matrix`: one signal across several vehicles. |
| `cs-cli/src/commands/portfolio.rs` + `cs-backtest/src/{portfolio,evaluation}/*` | `production` | `cs evaluate`, `cs risk-sweep`, `cs allocate`. |
| `cs-app/src/run_contract.rs::RecordedRunConfig` | `production` | Serialized run-config metadata payload combining top-level infrastructure fields + flattened `BacktestConfig`. |
| `cs-cli/src/output/backtest.rs::{display_with_accounting,save}` | `production` | Canonical output path. |
| `cs-backtest/src/engine/portfolio_execution/*` + `cs-cli/src/output/portfolio_backtest.rs` | `production` | `cs backtest --account-equity`: chronological sized portfolio. |
| `cs-domain/src/repositories.rs` + `cs-data/src/{custom_file_earnings.rs,earnings_repo.rs,demo_repos.rs}` + `cs-data-finq/src/*` + `cs-data-ib/src/*` + `cs-data-earnings/src/*` | `production` | Domain ports and per-vendor adapter crates wired by `cs-app`. |
| `cs-cli/src/config/boundary_tests.rs` | `test-support` | Verifies single `BacktestConfig` boundary invariants only in tests. |
| `cs-cli/tests/demo_smoke.rs` | `test-support` | Demo smoke contract test, not runtime production code. |
| `cs-backtest/tests/run_contract_spec.rs` | `test-support` | Run-contract and docs guard tests. |
| `cs-cli/src/parsing/time_config.rs` test module (`#[cfg(test)]`) | `test-support` | Test-only validation of parsing helpers. |
| `cs-cli/src/commands/atm_iv.rs` | `experimental` | Runnable command, but outside canonical `cs backtest` production path. |
| `cs-studies/src/{atm_iv_use_case.rs,minute_aligned_iv_use_case.rs}` | `experimental` | Support `atm-iv`, not the canonical backtest path. |
| `cs-cli/src/commands/pricing_study.rs` + `cs-studies/src/pricing_study.rs` | `experimental` | `cs pricing-study`, behind `experimental-cli`. |
| `cs-cli/src/parsing/time_config.rs::parse_delta_range` | `test-support` | Currently exercised only by local unit tests; not part of runtime path. |
| `workspace benches` | `benchmark` | No benchmark harnesses currently present in this repository. |

## Dead/misleading paths and proposed actions

No surface is classified `dead` today. New ones get a `remove` or `quarantine` action here.

| Item | Problem | Proposed action |
|---|---|---|
| `atm-iv`, `pricing-study` command surfaces | Non-canonical paths can appear production-like when always exposed. | `quarantine` complete: gated behind the non-default `experimental-cli` feature. |

## Historical: DAL-153 removals

- Removed the CLI `handlers` module and the earnings and roll-policy parsing helpers.
- Removed the date-centric internals and strategy wrapper methods of `BacktestUseCase`.
- Later removals: the legacy pricers, the `price`, `analyze` and `earnings-analysis` commands, and the campaign system.

## Benchmark status

`benchmark` classification currently has no members because no benchmark harnesses are checked in. If benchmark files are added later (`*/benches/*`), classify them under `benchmark` only.

## Canonical command clarity statement

Invoking the canonical command (`cs backtest ...`) executes only the production chain listed above; ATM-IV/pricing-study/analysis command paths are outside canonical execution and should not be used as runtime architecture references. (The campaign system was removed in `one-execution-path` S01.)
