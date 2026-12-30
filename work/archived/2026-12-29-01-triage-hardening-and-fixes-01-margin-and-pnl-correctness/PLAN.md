# PLAN: margin and P&L correctness

- **Initiative:** [`README.md`](README.md) (`work/archived/2026-12-29-01-triage-hardening-and-fixes-01-margin-and-pnl-correctness/`)
- **Program:** [`PROGRAM-triage-hardening-and-fixes.md`](../../specs/PROGRAM-triage-hardening-and-fixes.md) (Initiative 1 of 3)
- **Audit:** [`audits/AUDIT-margin-and-pnl-correctness.md`](audits/AUDIT-margin-and-pnl-correctness.md)
- **Status:** [`STATUS.md`](STATUS.md)

## Decisions

1. **`D1` (`S01`) — Non-convertible `sim.exit_spot` in `build_bpr_contexts`:** **A (Locked)** — Do not fabricate an exit BPR context from entry spot when `Decimal::try_from(sim.exit_spot)` fails. Omit the invalid exit context and/or record explicit BPR degradation/diagnostic so BPR evaluation never silently reuses the entry spot. Exact failure/degradation representation is locked in `S01-plan.md`.
2. **`D2` (`S02`) — Composable & decomposable P&L / summary semantics on `BacktestResult`:** **Locked** — Introduce one pure `PnlSummary` aggregator (`count`, `total_pnl`, `avg_pnl`, `win_rate`, `avg_winner`, `avg_loser`) computed over any `Iterator<Item = Decimal>`.
   - On `LegExecutionRecord`, add contract `qty` (backwards-compatible serde default `1`) and per-leg analytical quantities (gross P&L scaled by `qty`, per-leg return %).
   - On `BacktestResult`, expose composable summaries over every slice using `PnlSummary`:
     - `option_summary()` over `r.pnl()` (option legs net of option costs)
     - `hedge_summary()` (`Option<PnlSummary>`) over net hedge P&L (`hedge_pnl - hedge_cost`) so `option_net + hedge_net == total_net`
     - `summary()` over `r.net_total_pnl()` (combined/hedged), with top-level `total_pnl()`, `avg_pnl()`, and `win_rate()` all delegating to `summary()`
     - `leg_summaries()` aggregating per-leg P&L across trades using the same `PnlSummary` (exact leg grouping key and whether duplicate butterfly legs stay 1-contract entries or collapse with `qty` locked in `S02-plan.md`).
   - **Combo executed together:** combo-level P&L (`entry_net_cost`, `exit_net_cost`, `pnl`) is first-class and never derived by requiring per-leg fills. When a combo executes as a single order (e.g., combo fill price differs from sum of leg marks, or per-leg fills are absent/empty), `option_summary()` and `summary()` still aggregate combo P&L directly, while `leg_summaries()` gracefully skips trades without per-leg fills (reporting coverage / not asserting `sum(legs) == combo_gross_pnl` for atomic combo fills).

## Sessions (in order)

| Session | Card | Findings | Goal | Depends on |
|---|---|---|---|---|
| `S01` | [`S01-iron-butterfly-margin-and-bpr-exit-spot.md`](sessions/S01-iron-butterfly-margin-and-bpr-exit-spot.md) | `TRG-01`, `TRG-02` | Fix multi-contract iron-butterfly Reg-T margin double-scaling and remove the silent entry-spot fallback in `build_bpr_contexts`. | None |
| `S02` | [`S02-align-backtest-result-pnl-semantics.md`](sessions/S02-align-backtest-result-pnl-semantics.md) | `TRG-03` | Make `BacktestResult` P&L and summary metrics decomposable and composable across option-only, hedge-only, and combined/hedged views, and align all callers. | `S01` |

## Why in this order

1. **`S01` first:** Both `TRG-01` (`cs-domain`) and `TRG-02` (`cs-backtest/src/engine/runner/mod.rs`) are localized BPR/margin correctness fixes with no cross-crate public API changes. Landing them first keeps any margin-related behavior change isolated from summary-metric API changes.
2. **`S02` second:** `TRG-03` aligns `BacktestResult` summary metrics across `cs-backtest`, `cs-cli`, `cs-app`, and `cs-python` under a uniform decomposable/composable model, which is cleanest to plan, implement, and verify on its own once BPR/margin correctness is settled.
