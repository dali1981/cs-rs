# PLAN: dead code and CLI cleanup

- **Initiative:** [`README.md`](README.md) (`work/archived/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/`)
- **Program:** [`PROGRAM-triage-hardening-and-fixes.md`](../../specs/PROGRAM-triage-hardening-and-fixes.md) (Initiative 2 of 3)
- **Audit:** [`audits/AUDIT-dead-code-and-cli-cleanup.md`](audits/AUDIT-dead-code-and-cli-cleanup.md)
- **Status:** [`STATUS.md`](STATUS.md)

## Decisions

1. **`D1` (`S01`) — Fate of `execute_priced_trade` (`TRG-10`):** **A (Locked)** — Delete `execute_priced_trade` and its re-export in `cs-backtest/src/lib.rs`, migrate `cs-backtest/src/engine/runner/lifecycle_tests.rs:280` onto the production runner entry point, and remove the redundant direct `execute_priced_trade` blocks in `cs-backtest/tests/read_failures_stay_loud.rs` (where `assert_runner_and_matrix_abort` already covers the real runner and matrix entry points).

## Sessions (in order)

| Session | Card | Findings | Goal | Depends on |
|---|---|---|---|---|
| `S01` | [`S01-remove-dead-hedging-runner-and-result-helpers.md`](sessions/S01-remove-dead-hedging-runner-and-result-helpers.md) | `TRG-10`, `TRG-11` | Delete unused `simulate_with_hedging`, `execute_priced_trade`, and the 4 unused `BacktestResult` accounting helpers so `simulate_with_hedging_prepriced`, the production runner, and `TradeStatistics` are the sole owners. | None |
| `S02` | [`S02-remove-discarded-atm-iv-call-and-update-cli-help.md`](sessions/S02-remove-discarded-atm-iv-call-and-update-cli-help.md) | `TRG-12`, `TRG-13` | Remove the duplicate discarded `compute_atm_ivs` call in `GenerateIvTimeSeriesUseCase` and replace `"Calendar Spread Backtest CLI"` in `cs --help` with a regression test and guard. | `S01` |

## Why in this order

1. **`S01` first:** Removes dead execution and summary APIs across `cs-position` and `cs-backtest` and pins them with architecture guards so no later work reintroduces parallel paths.
2. **`S02` second:** Cleans up the remaining study-layer wasted call (`cs-studies`) and CLI help text (`cs-cli`) independently on top of the cleaned core crates.
