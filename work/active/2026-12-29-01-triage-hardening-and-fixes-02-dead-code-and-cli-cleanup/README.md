# Initiative 02: dead code and CLI cleanup

**Where it came from:** The [triage review of 2026-12-29](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md). See [what the review found and who handles it](../../review/2026-12-29/01-triage-hardening-and-fixes/REVIEW-POINTS.md).

- **State:** `active` (`work/active/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/`, branch `refactor/dead-code-and-cli-cleanup`) — `S01` and `S02` done; not yet merged, so not archived
- **Program:** [`PROGRAM-triage-hardening-and-fixes.md`](../../specs/PROGRAM-triage-hardening-and-fixes.md) — **Initiative 2 of 3**
- **Plan:** [`PLAN.md`](PLAN.md) · **Status:** [`STATUS.md`](STATUS.md) · **Audit:** [`audits/AUDIT-dead-code-and-cli-cleanup.md`](audits/AUDIT-dead-code-and-cli-cleanup.md)
- **Depends on:** [margin-and-pnl-correctness](../2026-12-29-01-triage-hardening-and-fixes-01-margin-and-pnl-correctness/README.md) (done & merged; runs before [hardened-gates-and-clean-design-checks](../../input/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/README.md) so new falling caps and `cargo machete` measure only live code)

## Goal

Remove unused hedging, runner, and `BacktestResult` helper paths, eliminate the duplicate discarded `compute_atm_ivs` call, and update the stale `cs --help` description with zero change to backtest results.

## Done when

- `simulate_with_hedging` is deleted (along with its re-exports) and `execute_priced_trade` is either restricted to test visibility (`#[cfg(test)]` / test helper) or removed if tests can go through the production runner entry point.
- Unused `BacktestResult` accounting helpers (`capital_weighted_return`, `total_capital_deployed`, `return_on_capital`, `return_basis_coverage`) are deleted, leaving `TradeStatistics` as the single owner of those metrics.
- The discarded `let _results = self.atm_computer.compute_atm_ivs(...)` call in `GenerateIvTimeSeriesUseCase` is removed.
- `cs --help` describes the multi-strategy options backtest CLI accurately (no `"Calendar Spread Backtest CLI"` text), with a guard or CLI test preventing regression.
- All four reference runs in `CONSTRAINTS.md` are byte-for-byte unchanged and `scripts/check.sh full` passes.

## What it remedies

- Unused `simulate_with_hedging` and test-only `execute_priced_trade` ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-10-unused-simulate_with_hedging-and-test-only-execute_priced_trade), originally noted in [s04-unused-simulate-with-hedging-and-test-only-execute-priced-trade.md](../../review/2026-12-29/s04-unused-simulate-with-hedging-and-test-only-execute-priced-trade.md)).
- Unused `BacktestResult` accounting helper methods ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-11-unused-backtestresult-accounting-helper-methods), originally noted in [s06-accounting-and-result-followups.md](../../review/2026-12-27/s06-accounting-and-result-followups.md)).
- Duplicate discarded `compute_atm_ivs` call in `GenerateIvTimeSeriesUseCase` ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-12-duplicate-discarded-compute_atm_ivs-call-in-generateivtimeseriesusecase), originally noted in [data-adapter-and-study-followups.md](../../review/2026-12-27/data-adapter-and-study-followups.md)).
- `cs --help` still describes the CLI as `"Calendar Spread Backtest CLI"` ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-13-cs---help-still-describes-the-cli-as-calendar-spread-backtest-cli), originally noted in [cli-help-still-says-calendar-spread.md](../../review/2026-12-29/cli-help-still-says-calendar-spread.md)).

## Decisions

1. **`D1` (`S01`) — Fate of `execute_priced_trade` (`TRG-10`):** **A (Settled)** — Delete `execute_priced_trade` and its re-export in `cs-backtest/src/lib.rs`, migrate `lifecycle_tests.rs:280` onto the production runner entry point, and remove the redundant direct `execute_priced_trade` blocks in `read_failures_stay_loud.rs`.
