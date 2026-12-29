# Session S01: iron-butterfly margin scaling and BPR exit-spot handling

- **Implements Spec:** [`README.md`](../README.md) (Initiative 01: margin and P&L correctness)
- **Plan:** [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-margin-and-pnl-correctness.md`](../audits/AUDIT-margin-and-pnl-correctness.md)
- **Findings:** `TRG-01`, `TRG-02` in [`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md)
- **Depends on:** None
- **State:** Not started

## Goal

Fix multi-contract (`|qty| > 1`) iron-butterfly Reg-T margin double-scaling and eliminate the silent entry-spot fallback when `sim.exit_spot` fails `Decimal::try_from` in `build_bpr_contexts`.

## Scope

- [`cs-domain/src/accounting/bpr/mod.rs`](../../../../cs-domain/src/accounting/bpr/mod.rs#L402-L415): switch `RegTOptionEngine::iron_butterfly_margin` to fold `Decimal::from(leg.qty.signum()) * leg.mark_premium.value()` before scaling `per_contract` by `qty`, matching sibling multi-leg spread margin methods.
- [`cs-backtest/src/engine/runner/mod.rs`](../../../../cs-backtest/src/engine/runner/mod.rs#L60-L79) (and its enrichment call site in the same runner module): apply `D1 = A` so a non-convertible `sim.exit_spot` does not silently fabricate an exit BPR context from entry spot; instead omit the invalid exit context and/or surface explicit BPR degradation/diagnostic.
- Add failing-first unit tests for both behaviors.

## Out of scope

- `BacktestResult` P&L / `win_rate` semantics (`TRG-03`, handled in `S02`).
- Deleting test-only `execute_priced_trade` or unused `simulate_with_hedging` (`TRG-10`, handled in Initiative 02).
- Auditing the remaining 27 production `.unwrap()` sites (`TRG-08`, handled in Initiative 03).

## How it is checked

- Failing-first unit test in `cs-domain` verifying `iron_butterfly_margin` at `qty = 2` equals `2 ×` the `qty = 1` margin (both credit and debit iron butterflies, and no clamping to `0` from double-scaled credit).
- Failing-first unit test in `cs-backtest` verifying `build_bpr_contexts` with non-finite `sim.exit_spot` (`f64::NAN`, `f64::INFINITY`) never substitutes `entry_context.spot` as the exit spot.
- Full repo gate: `CARGO_LOCKED=1 CHECK_BASE=<base commit> bash scripts/check.sh full`.
- All four reference runs in `CONSTRAINTS.md` before and after (recording a significant-result entry if any counted number moves).
