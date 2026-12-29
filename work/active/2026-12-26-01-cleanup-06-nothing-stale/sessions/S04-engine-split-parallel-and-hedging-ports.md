# S04: split `cs-backtest/src/engine/` god files, real `parallel` execution, and hedging port decoupling

- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R4)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-nothing-stale.md`](../audits/AUDIT-nothing-stale.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings / Handoffs:** `APP-15` (`D4 = A`), `APP-18` (engine scope, `D2 = A`), [`s01-hedging-engine-needs-both-option-ports.md`](../../../review/2026-12-28/s01-hedging-engine-needs-both-option-ports.md) (`D6 = A`)
- **State:** Done
- **Depends on:** [S02](S02-trade-invariants-and-typed-units.md), [S03](S03-split-domain-god-files.md)

## Goal

Split the three `cs-backtest/src/engine/` god files into cohesive submodules, make `BatchRunner`'s `parallel` mode genuinely concurrent and deterministic, and decouple the hedging engine from requiring both option repository ports when only chain snapshots are needed.

## Scope

- **`APP-18` (engine scope, `D2 = A`):**
  - Split `cs-backtest/src/engine/matrix.rs` (2,197L), `runner.rs` (1,815L), and `backtest_use_case.rs` (1,104L) into focused submodules with one clear job each (`clean-design` R10).
- **`APP-15` (`D4 = A`):**
  - Replace `futures::future::join_all` / `try_join_all` in `cs-backtest/src/engine/batch.rs` with bounded concurrency (`tokio::task::spawn_blocking` / `buffer_unordered` or equivalent) while preserving deterministic sorted output order.
- **`s01` hedging port decoupling (`D6 = A`):**
  - Decouple `run_hedge_loop` (`cs-position/src/hedging/engine.rs`) and `simulate_and_finalize*` (`cs-backtest/src/engine/runner.rs`) from requiring the combined `OptionsDataRepository` supertrait when only chain snapshots (`OptionChainRepository`) are needed, so snapshot-only sources can run backtests without failing on missing minute-bar support.

## Out of Scope

- `cs-backtest/src/investment/{portfolio_allocator.rs,risk_target.rs,pure_signal.rs}` (explicitly deferred to Initiative 07 `07-sizing-and-allocation-architecture` per `D2 = A`).
- Notebooks and docs (S05–S06).

## How It Is Checked

- Red-phase tests:
  - `BatchRunner` concurrency test proving `parallel: true` actually overlaps blocking work and produces identical deterministic order to sequential execution.
  - Snapshot-only repository test proving a backtest without `OptionBarRepository` succeeds when minute-bar hedging is not requested.
- Full gate: `scripts/check.sh full`.
- Reference runs: zero number movement expected.
