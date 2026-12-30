# S06: sync all documentation and add automated doc-path checks

- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R6)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-nothing-stale.md`](../audits/AUDIT-nothing-stale.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `PRG-03`, `APP-05`, `LAY-16`
- **State:** Done — see [S06-plan](S06-plan.md)
- **Depends on:** [S01](S01-dead-code-deps-and-stubs.md)–[S05](S05-notebooks-and-root-clutter.md)

## Goal

Bring all repository documentation into exact sync with the post-cleanup 15-crate workspace and CLI, and strengthen automated tests so stale doc paths fail closed.

## Scope

- **`PRG-03` & `LAY-16`:**
  - Update `README.md` (CLI examples using `-p cs-cli --bin cs`, live crate count & architecture, live strategy/structure list, real examples path).
  - Update `CONSTRAINTS.md` (current source line count, remove legacy `652 pass` line, verify crate/test counts).
  - Update `configs/README.md` (remove nonexistent `short_straddle_iv_filtered.toml`; document `demo.toml` and `reference.toml`).
  - Update `docs/ARCHITECTURE_AND_RUN_SPEC.md` and `docs/adr/0002-demo-is-first-class.md` (fix stale `configs/defaults.toml`, `cs-backtest/src/backtest_use_case.rs`, `earnings_source.rs`, `cs-domain/src/infrastructure/demo_repos.rs`, and demo dates).
- **`APP-05`:**
  - Update `docs/execution_paths.md` to remove nonexistent files (`trade_strategy.rs`, `execution/`, `rules/evaluator.rs`) and document live commands (`evaluate`, `risk-sweep`, `allocate`, `matrix`, `backtest`, etc.).
  - Strengthen `cs-backtest/tests/execution_paths_spec.rs` to parse backticked file paths in `docs/execution_paths.md` and assert every referenced path exists on disk (`clean-design` R12).
- **Initiative archive:** Once S06 passes validation and is approved for commit, archive `2026-12-26-01-cleanup-06-nothing-stale` → `work/archived/` and update `work/README.md`, `PROGRAM-review-remediation.md`, and `REVIEW-POINTS.md`.

## Out of Scope

- Any Rust production logic changes.
- Initiative 07 (`07-sizing-and-allocation-architecture`) design work.

## How It Is Checked

- Red-phase test: strengthened `cs-backtest/tests/execution_paths_spec.rs` fails on the stale paths in `docs/execution_paths.md` before docs are updated, and passes after.
- Full gate: `scripts/check.sh full`.
- Zero broken relative links across `README.md`, `docs/`, `configs/`, and `work/`.
