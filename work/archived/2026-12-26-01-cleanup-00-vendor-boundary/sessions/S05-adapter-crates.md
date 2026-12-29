# S05: one adapter crate per vendor

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../../specs/SPEC-vendor-boundary.md) (R4)
- **Status:** Done

## Scope

1. Split `cs-data` into `cs-data-finq`, `cs-data-ib`, `cs-data-earnings`; `cs-data` keeps the demo and custom-file adapters and shared helpers.
2. Move `DataSourceConfig` and (follow-up, 2026-12-27) `EarningsProvider`/`EarningsSourceConfig` out of `cs-domain` (and `cs-backtest`) to the composition side (`cs-app`).
3. Make wiring the one place that names vendors, for both CLI and Python.
4. Update the gate, `check_dependencies.py` layer rules, and docs.

## Design decision (`cs-app`)

A dedicated shared composition crate `cs-app` sits between `{cs-backtest, cs-studies, cs-data, cs-data-finq, cs-data-ib, cs-data-earnings}` and `{cs-cli, cs-python}`:

- `cs-domain` stays pure (no vendor config or adapter imports).
- `cs-data` stays vendor-free (depended on by `cs-data-finq`), so hosting vendor wiring there would create a cycle.
- `cs-backtest` and `cs-studies` stay pure DI libraries (forbidden from depending on `cs-data*` or `polars`).
- `cs-python` stays independent of `cs-cli`.
- `cs-app` is the **sole** workspace crate allowed to depend directly on `cs-data-finq`, `cs-data-ib`, and `cs-data-earnings` (behind `full`; `demo` compiles only `cs-data`). It owns `DataSourceConfig`, `EarningsProvider`, `EarningsSourceConfig`, `RunInput`, `RunOutput`, `RecordedRunConfig`, `RepositoryFactory`, and `UseCaseFactory`. `cs-data-earnings` exposes adapter-local `EarningsRsProvider` mapped in `cs-app/src/repository_factory.rs`, and `RecordedRunConfig` flattens `data_source` and `earnings_source` beside `BacktestConfig`.
- `BacktestUseCase`, `GenerateIvTimeSeriesUseCase`, and `MinuteAlignedIvUseCase` hold `Arc<dyn ...>` repository traits so `full` and `demo` share identical signatures and `BacktestUseCaseEnum` is gone.

Splitting crates does not by itself give a clean-clone build: Cargo still reads optional path manifests (LAY-01), which remains out of scope for this initiative.

## Verification

- Gate tests first (red phase): `python3 scripts/test_check_dependencies.py` failed with 3 failures and 2 errors across 9 tests before tightening `scripts/check_dependencies.py`.
- Gate green phase: `python3 scripts/test_check_dependencies.py` (9/9), `python3 scripts/check_dependencies.py` (128/128: 126 forbidden-edge rules, per-vendor owner gate, `cs-app` wiring gate).
- Formatting and purity: `cargo fmt` across all 14 crates passed; `bash scripts/check_public_api.sh` (90 files clean).
- Warning budget: `python3 scripts/check_warning_budget.py` (0 warnings across all 14 crates; baseline 0 in each).
- Demo and isolated checks: `cargo check --no-default-features --features demo -p cs-app` passed; `cargo test --no-default-features --features demo -p cs-app` (5/5); `cargo check --examples -p cs-data-ib -p cs-data-earnings` passed; `cargo check -p cs-cli --features experimental-cli --bin test_earnings --bin test_ib_chain_schema` (0 warnings); `cargo check -p cs-python` (0 warnings).
- Workspace checks: `CHECK_BASE=ea6e295 scripts/check.sh task` passed (`check_arch.sh`, `clippy_domain`, `experimental_cli_tests`, `demo_smoke` 2/2, `guard: ok`); `CHECK_BASE=ea6e295 scripts/check.sh full` passed (772 workspace passed, 0 failed, 16 ignored; plus 90 `experimental-cli` tests and 2 `demo_smoke` tests; `fixtures/demo_golden.txt` unchanged).
- Real-data parity on `~/polygon/data` and `~/trading_project/nasdaq_earnings/data` (recorded in `STATUS.md`): exact match with S04 on all metrics (`9` opportunities, `8` trades, `1` dropped `SAP`, Win Rate `50.00%`, Option/Total P&L `$-94.96`, Mean Return `-13.77%`, total basis `$2131.37`, Daily-Normalized Sharpe `-1.86`), and `run_config.data_source` flattened at the top level of JSON output.
- Follow-up (`EarningsProvider`/`EarningsSourceConfig`, 2026-12-27): `python3 scripts/test_check_dependencies.py` (9/9), `python3 scripts/check_dependencies.py` (128/128), `bash scripts/check_public_api.sh` (89 files clean), `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check_arch.sh` & `check_warning_budget.py` (0 warnings across all 14 crates, 4 new `EarningsSourceConfig`/`EarningsProvider` guards), `cargo clippy -q -p cs-domain --offline -- -D warnings` (clean), `cargo test --no-default-features --features demo -p cs-app` (7/7), `cargo test --workspace --no-fail-fast` (774 passed, 0 failed, 16 ignored), `cargo test -p cs-cli --features experimental-cli --lib --bin cs` (91 passed, 0 failed, 0 ignored), `demo_smoke` (2/2, `fixtures/demo_golden.txt` unchanged), `CHECK_BASE=HEAD scripts/check.sh guard` (`guard: ok`).
