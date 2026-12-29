# Initiative 01: margin and P&L correctness

**Where it came from:** The [triage review of 2026-12-29](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md). See [what the review found and who handles it](../../review/2026-12-29/01-triage-hardening-and-fixes/REVIEW-POINTS.md).

- **State:** `active` (`work/active/2026-12-29-01-triage-hardening-and-fixes-01-margin-and-pnl-correctness/`, branch `fix/margin-and-pnl-correctness`) — `S01` and `S02` done; not yet merged, so not archived
- **Program:** [`PROGRAM-triage-hardening-and-fixes.md`](../../specs/PROGRAM-triage-hardening-and-fixes.md) — **Initiative 1 of 3**
- **Plan:** [`PLAN.md`](PLAN.md) · **Status:** [`STATUS.md`](STATUS.md) · **Audit:** [`audits/AUDIT-margin-and-pnl-correctness.md`](audits/AUDIT-margin-and-pnl-correctness.md)
- **Depends on:** None (runs first because these findings can produce wrong results silently, and P&L semantics must be aligned before Initiative 8 exposes hedging in Python)

## Goal

Ensure multi-contract iron-butterfly Reg-T margin, BPR exit-spot conversion, and `BacktestResult` summary P&L metrics cannot silently miscalculate or mix option-only and hedge-included semantics.

## Done when

- `RegTOptionEngine::iron_butterfly_margin` computes per-contract `net_premium` using `leg.qty.signum()` before scaling by `qty`, pinned by a multi-contract (`|qty| > 1`) unit test that fails on the current implementation.
- `build_bpr_contexts` never silently substitutes entry spot when `Decimal::try_from(sim.exit_spot)` fails; invalid/non-finite exit spot either surfaces a typed error or explicitly marks BPR unavailable/degraded, pinned by a test.
- `BacktestResult::total_pnl()`, `avg_pnl()`, `total_pnl_with_hedge()`, and `win_rate()` have explicit, consistent, documented semantics across option-only vs. hedge-included P&L, pinned by unit tests with hedged trades.
- Any reference-run movement is recorded in `work/significant-results/` per `CONSTRAINTS.md`, and `scripts/check.sh full` passes.

## What it remedies

- `RegTOptionEngine::iron_butterfly_margin` double-scales `qty > 1` on `net_premium` ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-01-regtoptionengineiron_butterfly_margin-double-scales-qty--1), originally noted in [regt-iron-butterfly-multi-contract-qty.md](../../review/2026-12-27/regt-iron-butterfly-multi-contract-qty.md)).
- `build_bpr_contexts` silently substitutes entry spot when exit spot fails `Decimal::try_from` ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-02-build_bpr_contexts-silently-substitutes-entry-spot-when-exit-spot-fails-decimaltry_from), originally noted in [bpr-exit-spot-falls-back-to-entry-spot.md](../../review/2026-12-29/bpr-exit-spot-falls-back-to-entry-spot.md)).
- `BacktestResult::total_pnl()` / `avg_pnl()` sum option-leg P&L only while `win_rate()` uses hedge-included P&L ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-03-backtestresulttotal_pnl--avg_pnl-sum-option-leg-pl-only-while-win_rate-uses-hedge-included-pl), originally noted in [s05-python-and-serde-observations.md](../../review/2026-12-29/s05-python-and-serde-observations.md)).

## Decisions

1. **`D1` (`S01`) — Non-convertible `sim.exit_spot` in `build_bpr_contexts`:** **A (Settled)** — Do not fabricate an exit BPR context from entry spot; omit the invalid exit context and/or record explicit BPR degradation/diagnostic (exact representation locked in `S01-plan.md`).
2. **`D2` (`S02`) — `BacktestResult` P&L and summary semantics:** **Settled** — Introduce one pure `PnlSummary` aggregator (`count`, `total_pnl`, `avg_pnl`, `win_rate`, `avg_winner`, `avg_loser`) computed over any P&L stream. Add explicit contract `qty` (`#[serde(default = ...)]` = `1` for backwards compatibility) and per-leg analytical quantities (gross P&L, leg return %) on `LegExecutionRecord`. On `BacktestResult`, expose composable summaries across all slices — `option_summary()`, `hedge_summary()` (net hedge P&L `hedge_pnl - hedge_cost`), `summary()` (`net_total_pnl()`), and aggregated per-leg summaries (`leg_summaries()`) — with top-level `total_pnl()`, `avg_pnl()`, and `win_rate()` all delegating to `summary()` so they never disagree. **Allow for combos executed together:** combo-level execution (`entry_net_cost` / `exit_net_cost` / `pnl`) remains first-class and never requires per-leg fills (`option_summary()` / `summary()` use combo-level P&L directly, and `leg_summaries()` handles combo-executed trades with absent/indicative leg fills cleanly without forcing `sum(legs) == combo_gross_pnl` when a combo fills as a unit). (Per-leg net trading-cost allocation remains out of scope unless needed.)
