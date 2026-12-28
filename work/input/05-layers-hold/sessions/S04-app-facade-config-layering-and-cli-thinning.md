# S04: Unified `cs-app` run facade, config layering, and CLI thinning

- **Implements Spec:** [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md) (R4, R7; `D5 = A` approved)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-layers-hold.md`](../audits/AUDIT-layers-hold.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `PRG-02` · `PRG-07` · `PRG-13` · `PRG-15` · `PRG-16` · `APP-14`
- **Depends on:** S03
- **Status:** Planned

## Scope

1. Add a high-level run facade in `cs-app` (`run_backtest`, `run_matrix`, `run_pricing_study`, default earnings/data path resolution) and move matrix orchestration (`infer_signal_name`, `min_exit_dte`, `validate_for_matrix_vehicles`) out of `cs-cli/src/commands/matrix.rs`.
2. Remove `.expect()` panics from `Demo*::default()` (`cs-data/src/demo_repos.rs`) and replace literal `Duration::minutes(15)` in `cs-cli/src/commands/pricing_study.rs:72` with `cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES`.
3. Route `atm-iv` and `pricing-study` through `AppConfig` layering; extract `CommonRunArgs` flattened into `BacktestArgs` and `MatrixArgs` to delete `MatrixArgs::to_backtest_args`; convert `--data-source` to a `ValueEnum`; remove the `"Calendar Spread Backtest - Rust Edition"` stdout banner completely (`D5 = A`).
4. Narrow `cs-cli/src/lib.rs` so internal modules are not all `pub` (migrate `backtest_config_boundary.rs` to minimal public surface or binary/app tests).

## Red-Phase First

- Add a clap `Arg` coverage test verifying every shared run flag propagates into config without manual copying.
- Add an `AppConfig` layering test covering `atm-iv` and `pricing-study`.

## Acceptance

- `CARGO_LOCKED=1 CHECK_BASE=<branch-base> bash scripts/check.sh full` exits `0`.
- `fixtures/demo_golden.txt` SHA-256 (or documented `D5` re-pin) and `configs/reference.toml` baseline match [`../STATUS.md`](../STATUS.md).
