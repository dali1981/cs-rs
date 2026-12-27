# S04: collapse run-contract shim to a single `BacktestConfig` boundary

- **Implements Spec:** [`SPEC-one-execution-path.md`](../../../specs/SPEC-one-execution-path.md) (R5, R6)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-execution-path.md`](../audits/AUDIT-one-execution-path.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Depends On:** [`S03`](S03-port-four-strike-condor-and-iron-condor.md)
- **Findings:** `APP-04`
- **Owner Decisions:** `D-S04-1 = A` (delete deprecated `BacktestConfig::data_dir` & `AppConfig::to_backtest_config` population; keep legacy JSON deserialization), `D-S04-2 = A` (collapse `create_backtest_from_config` into `create_backtest`, remove `command_to_config` and 1-line `recorded_run_config` wrapper), `D-S04-3 = A` (rename `command_mapper.rs` → `backtest_config_boundary.rs`), `D-S04-4 = A` (update all 6 living docs + `adr/0013` + `adr/0003` status note; add 5 `check_arch.sh` guards)
- **Status:** Done (uncommitted, awaiting review)

## Phase 0 Pre-Flight Check (Read-Only)

Run a single workspace-wide `rg` inventory for:
- `RunInput`, `RunOutput`, `RunSummary`, `StrategyFamily`, `RunBacktestCommand`
- `BacktestPeriod`, `StrategySpec`, `ExecutionSpec`, `FilterSet`, `RiskConfig`
- `command_to_config`, `map_config_to_command`, `cs-cli/src/mapping/`
- References in `cs-app`, `cs-backtest`, `cs-cli`, `cs-python`, `docs/`, `scripts/`, and `CONSTRAINTS.md`.

## Red-Phase / Baseline Proofs (Record Before Deleting)

1. Confirm `RunInput`, `RunOutput`, `RunSummary`, and `StrategyFamily` have zero production callers outside definitions, re-exports, and `run_contract_spec.rs`.
2. Confirm `cs-app::UseCaseFactory::create_backtest` and `create_matrix_backtest` convert `RunBacktestCommand` back into `BacktestConfig` via the 60-line `command_to_config` shim (`cs-app/src/use_case_factory.rs:71-130`).
3. Record `fixtures/demo_golden.txt` checksum and `configs/reference.toml` baseline output prior to editing.

## Implementation Steps

1. **Remove unused run-contract and command types (`cs-backtest`, `cs-app`):**
   - Delete `cs-backtest/src/engine/commands.rs` (`RunBacktestCommand`, `BacktestPeriod`, `StrategySpec`, `ExecutionSpec`, `FilterSet`, `RiskConfig`).
   - Delete `cs-backtest/src/engine/run_contract.rs` (`RunSummary`, `StrategyFamily`).
   - Remove their module declarations and re-exports from `cs-backtest/src/engine/mod.rs` and `cs-backtest/src/lib.rs`.
   - Delete `RunInput` and `RunOutput` from `cs-app/src/run_contract.rs` and `cs-app/src/lib.rs`, **keeping `RecordedRunConfig`** (top-level `data_source` + `earnings_source` + flattened `BacktestConfig` for serialized run output).
   - Delete `UseCaseFactory::command_to_config` in `cs-app/src/use_case_factory.rs`; update `recorded_run_config`, `create_backtest`, and `create_matrix_backtest` to accept `BacktestConfig` directly (removing `create_backtest_from_config` duplication if it collapses into `create_backtest`).
2. **Remove `cs-cli` command-mapping layer:**
   - Delete `cs-cli/src/mapping/` and its registration in `cs-cli/src/lib.rs` / `cs-cli/src/main.rs` (verifying every file in Phase 0).
   - Update `BacktestConfigBuilder::build` (`cs-cli/src/config/builder.rs`) to return `(BacktestConfig, DataSourceConfig, EarningsSourceConfig)` directly.
   - Update `cs-cli/src/commands/backtest.rs` and `cs-cli/src/commands/matrix.rs` to pass `BacktestConfig` straight to `UseCaseFactory`.
   - Check `cs-python` for any imports of deleted types and update if present.
3. **Update contract tests and documentation:**
   - Re-target `cs-cli/tests/command_mapper.rs` to assert directly that `BacktestConfig` carries zero infrastructure fields (`data_dir` absent or checked per current layering) and clean builder validation.
   - Update or replace `cs-backtest/tests/run_contract_spec.rs` to pin the single `BacktestConfig` + `RecordedRunConfig` boundary instead of deleted `RunInput`/`RunOutput`/`RunSummary`.
   - Rewrite `docs/run_contract.md` and update `docs/ARCHITECTURE_AND_RUN_SPEC.md` (and `CONSTRAINTS.md` if it references deleted types) to match the single boundary.

## Acceptance & Verification Gate (Final Initiative Closeout)

- Zero remaining references to `RunInput`, `RunOutput`, `RunSummary`, `StrategyFamily`, `RunBacktestCommand`, `command_to_config`, or `map_config_to_command` across `cs-*/` and `docs/`.
- `BacktestConfig` (+ `RecordedRunConfig` in `cs-app` for serialization) is the sole application boundary.
- `scripts/check.sh full` exits `0` with zero new warnings, `#[ignore]`, `#[allow(..)]`, or raised baselines.
- `cargo test --locked --no-default-features -p cs-cli --test demo_smoke` exits `0` (`fixtures/demo_golden.txt` byte-identical).
- `cargo check --locked --workspace --all-features` exits `0`.
- `configs/reference.toml` matches [`STATUS.md`](../STATUS.md) baseline exactly.
- Independent read-only **Pro validator** returns **PASS** across S04 and full initiative invariants (`R1`–`R6`) before owner commit approval and archiving.
