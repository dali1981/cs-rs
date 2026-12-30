# Session S02: remove discarded `compute_atm_ivs` call and update `cs --help`

- **Implements Spec:** [`README.md`](../README.md) (Initiative 02: dead code and CLI cleanup)
- **Plan:** [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-dead-code-and-cli-cleanup.md`](../audits/AUDIT-dead-code-and-cli-cleanup.md)
- **Findings:** `TRG-12`, `TRG-13` in [`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md)
- **Depends on:** [`S01-remove-dead-hedging-runner-and-result-helpers.md`](S01-remove-dead-hedging-runner-and-result-helpers.md)
- **State:** Not started

## Goal

Eliminate the duplicate discarded `compute_atm_ivs` call in `GenerateIvTimeSeriesUseCase` and replace the stale `"Calendar Spread Backtest CLI"` text in `cs --help` with an accurate multi-strategy description, pinned by a test and architecture guard.

## Scope

- [`cs-studies/src/atm_iv_use_case.rs`](../../../../cs-studies/src/atm_iv_use_case.rs#L194-L201): remove the discarded `let _results = self.atm_computer.compute_atm_ivs(...)` call while preserving `compute_rolling_ivs` and `compute_constant_maturity_ivs` behavior.
- [`cs-cli/src/cli.rs`](../../../../cs-cli/src/cli.rs#L11-L14): update the doc comment and `#[command(about = ...)]` on `Cli` to accurately describe the multi-strategy options backtest CLI.
- [`cs-cli/tests/demo_smoke.rs`](../../../../cs-cli/tests/demo_smoke.rs) (or CLI help unit/integration test): add a failing-first test verifying `cs --help` does not contain `"Calendar Spread Backtest"`.
- [`scripts/check_arch.sh`](../../../../scripts/check_arch.sh#L274): broaden or add a production-code guard so `"Calendar Spread Backtest"` cannot be reintroduced anywhere in `cs-cli/src`.

## Out of scope

- `cs-python/README.md` or other docs outside `cs-cli` unless explicitly needed.
- Refactoring `GenerateIvTimeSeriesUseCase` beyond removing the discarded call.
- Hardened gates and `.unwrap()` budget (`TRG-04`–`TRG-09`, handled in Initiative 03).

## How it is checked

- Failing-first test confirming `cs --help` rejects `"Calendar Spread Backtest"` and `cs-studies` ATM IV tests remain green.
- Runtime execution of `cs --help`.
- Full repo gate: `CARGO_LOCKED=1 CHECK_BASE=<base commit> bash scripts/check.sh full` (including `cs-cli --features experimental-cli` and `check_arch.sh`).
- All four reference runs in `CONSTRAINTS.md` are byte-for-byte identical before and after.
