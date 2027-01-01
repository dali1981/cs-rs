# The "Hedge P&L" row and `BacktestResult::total_pnl()` left parts of a hedged run out

- **Date:** 2026-12-30
- **Kind:** bug
- **Where:** Initiative 01 (margin and P&L correctness), session S02, steps 3 and 4
- **Expected by the plan:** yes for the `Hedge P&L` row; the plan expected the two hedged reference runs to move, and they did not
- **Numbers from:** quoted from `work/archived/2026-12-23-01-signals-01-signal-structure-decoupling/audits/AUDIT-2026-12-23-strategy-recap-and-organic-hypothesis-diagnostics.md`, section 1; reference runs from this session

## Before and after

No reference run moved: all four printed the same numbers before and after, because their trades
placed no hedges (hedge cost $0).

The size of the error in an earlier hedged run is that run's total hedge transaction cost.
In the quoted Cross-Calendar row (Q3 2025):

| Value | USD |
|---|---|
| Option P&L | -5,183.68 |
| Hedge P&L as printed (before hedge costs) | +4,023.98 |
| Total P&L | -1,162.52 |
| Option plus printed hedge, minus total | 2.82 |

The $2.82 is read as hedge cost from how the total is computed; the run was not repeated.

For library callers, `total_pnl()` and `avg_pnl()` on a hedged run returned option P&L only,
so they were wrong by the whole net hedge P&L. The size in any particular past use is unknown.

## Cause

- `cs-cli/src/output/backtest.rs` printed `total_hedge_pnl()`, which summed hedge P&L before
  `HedgePosition::total_cost`. The total is computed after it (`cs-backtest/src/engine/runner/mod.rs:222`).
- `cs-backtest/src/engine/backtest_use_case/results.rs`: `total_pnl()` and `avg_pnl()` summed
  `r.pnl()` while `win_rate()` used the hedged total.

## Earlier results affected

- `Hedge P&L` values from hedged CLI runs before this change are overstated by the hedge costs.
  `Total P&L (with hedge)`, win rate and returns were already net and are not affected.
- `total pnl` averages from library calls (including `cs-app/examples/run_backtest.rs`, which printed
  `avg_pnl()`) on hedged runs excluded the hedge. Python never enables hedging, so it is not affected.
- Searched: Markdown, Python and text files in the repository for `Hedge P&L` and `total_hedge_pnl`.
  Run outputs outside the repository were not searched.

## How to reproduce

Run a backtest whose trades place hedges with a non-zero `cost_per_share`, before and after the S02
commit, and compare the `Hedge P&L` row with `Total P&L (with hedge)` minus `Option P&L`.

## What would have caught it

A test that option plus hedge equals the total on a hedged trade with a non-zero cost
(now `option_and_hedge_slices_add_up_to_the_total`). No reference run places a hedge.
