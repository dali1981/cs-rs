# Session S01: remove dead hedging, runner, and `BacktestResult` helpers

- **Implements Spec:** [`README.md`](../README.md) (Initiative 02: dead code and CLI cleanup)
- **Plan:** [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-dead-code-and-cli-cleanup.md`](../audits/AUDIT-dead-code-and-cli-cleanup.md)
- **Findings:** `TRG-10`, `TRG-11` in [`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md)
- **Depends on:** None
- **State:** Done

## Goal

Delete unused `simulate_with_hedging`, `execute_priced_trade` (per locked `D1 = A`), and the four unused `BacktestResult` accounting helpers so `simulate_with_hedging_prepriced`, the production runner, and `TradeStatistics` are the sole owners.

## Scope

- [`cs-position/src/hedging/engine.rs`](../../../../cs-position/src/hedging/engine.rs#L285-L339), [`cs-position/src/hedging/mod.rs`](../../../../cs-position/src/hedging/mod.rs#L10), [`cs-position/src/lib.rs`](../../../../cs-position/src/lib.rs#L18), [`cs-backtest/src/lib.rs`](../../../../cs-backtest/src/lib.rs#L29): delete `simulate_with_hedging` and its re-exports, and update the stale doc comment in `engine.rs:24`.
- [`cs-backtest/src/engine/runner/mod.rs`](../../../../cs-backtest/src/engine/runner/mod.rs#L255-L336), [`cs-backtest/src/lib.rs`](../../../../cs-backtest/src/lib.rs#L33): delete `execute_priced_trade` and its re-export; migrate [`cs-backtest/src/engine/runner/lifecycle_tests.rs:280`](../../../../cs-backtest/src/engine/runner/lifecycle_tests.rs#L280) to the production runner entry point and remove the redundant direct `execute_priced_trade` test blocks in [`cs-backtest/tests/read_failures_stay_loud.rs`](../../../../cs-backtest/tests/read_failures_stay_loud.rs#L357) (ensuring no error-path coverage is lost).
- [`cs-backtest/src/engine/backtest_use_case/results.rs`](../../../../cs-backtest/src/engine/backtest_use_case/results.rs#L298-L441): delete `capital_weighted_return`, `total_capital_deployed`, `return_on_capital`, and `return_basis_coverage` (and any newly unused imports).
- [`scripts/check_arch.sh`](../../../../scripts/check_arch.sh): add production-code guards preventing reintroduction of `simulate_with_hedging` and `execute_priced_trade`.

## Out of scope

- `GenerateIvTimeSeriesUseCase` (`TRG-12`) and `cs --help` (`TRG-13`) — handled in `S02`.
- `cs-domain::TradeStatistics` or `cs-domain::PnlStatistics` methods (still live and used).
- Any behavior change to backtest execution or summary numbers.

## How it is checked

- `cargo test --workspace` passes with zero lost error-path coverage in `lifecycle_tests.rs` and `read_failures_stay_loud.rs`.
- Full repo gate: `CARGO_LOCKED=1 CHECK_BASE=<base commit> bash scripts/check.sh full` passes (including new `check_arch.sh` guards and `0` compiler warnings across all 15 crates).
- All four reference runs in `CONSTRAINTS.md` are byte-for-byte identical before and after.
