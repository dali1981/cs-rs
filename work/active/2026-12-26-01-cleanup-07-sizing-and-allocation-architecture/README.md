# Initiative 07: sizing and allocation architecture

**Where it came from:** The [codebase review of 2026-12-26](../../review/2026-12-26/01-cleanup/00-INDEX.md). It was split on 2026-12-27 from the initiative on [one execution path](../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md). See [what the review found and who handles it](../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md).

- **State:** `active` (`work/active/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/`, branch `refactor/sizing-and-allocation-architecture`) — awaiting `to-sessions` (owner decision, live audit, spec, plan, and session cards)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) — **Initiative 7 of 7** (2026-12-26 codebase review remediation; split from Initiative 3 on 2026-12-27)
- **Starts after:** [`06-nothing-stale`](../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) *(can also be pulled ahead of #6 if you want to settle the investment god-file split before tidying)*
- **Spec:** _To be written after owner decision on the backtest-vs-report boundary._
- **Status:** [`STATUS.md`](STATUS.md)

## Goal

Settle the architectural boundary between backtesting and portfolio sizing/allocation, and replace the two parallel capital ledgers (`risk_target.rs` and `portfolio_allocator.rs`) with one shared capital ledger so single-sleeve risk targeting is simply the 1-sleeve case of multi-sleeve allocation.

## Done when

- An explicit architectural decision (ADR) defines whether equity/BPR sizing and multi-sleeve allocation live inside the backtest engine or as one shared offline Parquet replay ledger.
- One shared capital ledger implements exits-before-entries, zero-duration settlement, causal history, MTM booking, batch sizing, and cost-stressed trade P&L scaling.
- Single-sleeve parity between risk targeting and 1-sleeve portfolio allocation is pinned by an automated test.
- Duplicate `scale_trade_pnl` and `can_use_marks` implementations are retired.
- Full repo gate (`scripts/check.sh full`) and baseline parity stay green.

## Findings (from 2026-12-26 review)

> **Not yet re-checked against post-`05`/`06` code.** Will be audited against live code when Initiative 07 becomes active.

| ID | Severity | Title | Re-checked | Report |
|---|---|---|---|---|
| `APP-17` | High (maintainability & divergence risk) | Two capital ledgers (`RiskTargetSimulator::simulate` vs. `simulate_unified_ledger`) | Not yet | [05-application](../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L359) |

*Related findings handled in earlier initiatives:* `APP-19` (investment use-case typed errors & input port — Initiative 05), `APP-18` (god-file split of `portfolio_allocator.rs` / `risk_target.rs` — coordinated with Initiative 06).

*Triaged follow-ups folded into Initiative 07 (2026-12-29):*
- Replace silent `f64 -> Decimal` zero/fallback conversions in `portfolio_allocator.rs` and `risk_target.rs` ([portfolio-allocator-f64-to-decimal-zero-fallback.md](../../review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md)).
- Confirm or separate ex-post exit-info quality flags in `pure_signal.rs` vs. causal entry-only flags ([REVIEW-POINTS.md](../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md#points-with-no-initiative)).

## Open Decisions (to settle when planning Initiative 07)

1. **Where do sizing and multi-sleeve allocation live?**
   - **A (Recommended):** Keep them as **one shared offline Parquet replay ledger** (consuming exported matrix/backtest snapshots), cleanly separated from the trade-level backtest engine. Extract one `LotLedger` + sizing-budget strategy so single-sleeve risk targeting is the 1-sleeve case.
   - **B:** Fold equity/BPR sizing into the live backtest engine loop itself.
2. **Parity rule:** Pin single-sleeve parity between `RiskTargetSimulator` and `PortfolioAllocator` on the reference dataset before consolidating, and document any intentional cost-stress / mark-eligibility differences.

## What it needs first

- Owner decision on A vs. B (offline replay ledger vs. in-engine sizing).
- Fresh audit of `cs-backtest/src/investment/` against the live tree, followed by `SPEC-sizing-and-allocation-architecture.md`, `PLAN.md`, and session cards.
