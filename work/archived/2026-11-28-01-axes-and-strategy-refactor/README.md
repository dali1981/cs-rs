# Initiative: Axes & Strategy Abstraction Refactor (P6–P10)

**Where it came from:** The plan for [separating strategy, position and pricing](../../specs/SPEC-axes-and-strategy-abstraction.md), written after an [audit of 2026-11-28](audits/AUDIT-2026-11-28-axes-and-defects.md).

- **State:** `active` (Executing P6–P10 on `refactor/cs-backtest`)
- **Implements Spec:** [`SPEC-axes-and-strategy-abstraction.md`](../../specs/SPEC-axes-and-strategy-abstraction.md)
- **Diagnostic Audit:** [`audits/AUDIT-2026-11-28-axes-and-defects.md`](audits/AUDIT-2026-11-28-axes-and-defects.md)
- **Actionable Plan:** [`PLAN.md`](PLAN.md)
- **Status Tracker:** [`STATUS.md`](STATUS.md)

## Goal

Complete the architectural separation started in P0–P5 (`refactor/cs-backtest`) by:
1. Eliminating all script-style `*helpers*` modules, dead code (`greeks_helpers` 6/7 functions, `hedging_executor.rs`), unused `polars` in `cs-analytics`, and leaky `cs-pricing` re-exports in `cs-backtest`.
2. Extracting a **pure Strategy axis (`cs-strategy`)** so all options strategies can be inspected, tested, and composed independently of pricing models, fill policies, hedging, margin/BPR, or backtest loops.
3. Separating **Position Mechanics (`cs-position`)** — hedging, PnL settlement, costs, BPR timelines, and Greek attribution — so they work anywhere, not only inside backtests.
4. Shrinking **`cs-backtest`** to a pure simulation runner and unifying the duplicate `campaign/` execution path.
5. Locking **Library vs. Program** boundaries mechanically in `scripts/check_dependencies.py`, `scripts/check_arch.sh`, `CONSTRAINTS.md`, and `docs/architecture/bounded-context-map.md`.

## Executable Sessions

| Session | Phase | Scope | Status |
|---|---|---|---|
| [S01](sessions/S01-purge-helpers-dead-code-and-polars.md) | P6 | Purge `*helpers*`, dead code, unused `polars`, and `cs-pricing` re-exports | Done |
| [S02](sessions/S02-extract-pure-strategy-axis.md) | P7 | Extract pure `cs-strategy` axis (strategies, strike selection, timing, rules) | Done |
| [S03](sessions/S03-separate-position-mechanics-hedging-and-pnl.md) | P8 | Extract `cs-position` (hedging simulator, delta providers, PnL/cost settlement, BPR, attribution) | Done |
| [S04](sessions/S04-shrink-backtest-to-pure-runner-and-unify-campaign.md) | P9 | Shrink `cs-backtest` to pure runner & unify `campaign/` execution path | Done |
| [S05](sessions/S05-enforce-library-vs-program-boundaries-and-docs.md) | P10 | Lock Library vs. Program boundaries, decouple `cs-studies` I/O, update arch checks & docs | Pending |
