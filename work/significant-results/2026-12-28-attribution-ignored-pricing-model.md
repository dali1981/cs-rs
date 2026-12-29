# Daily P&L attribution ignored the run's pricing model

- **Date:** 2026-12-28 (entry written 2026-12-29, after the fact)
- **Kind:** bug
- **Where:** `one-definition`, session S06, step 2; commit `29986c8`
- **Expected by the plan:** yes, owner decision D3
- **Numbers from:** quoted from the S06 notes in
  [`one-definition/STATUS.md`](../archived/2026-12-26-01-cleanup-04-one-definition/STATUS.md#s06-notes). The "after" column was
  rerun on 2026-12-29 at `ed02dc6` and matches; the "before" column was not rerun

## Before and after

Totals over 8 trades, on a run with `--pricing-model sticky-strike --attribution`:

| Attribution total | Before (always sticky moneyness) | After (the run's sticky strike) |
|---|---|---|
| Gross and net delta P&L | $207.73 | $103.80 |
| Gamma P&L | $-24.32 | $-25.50 |
| Theta P&L | $2637.95 | $2597.98 |
| Vega P&L | $-1446.74 | $-1043.66 |
| Unexplained | $-1313.79 | $-1571.79 |

Only attribution moved. Trade P&L and every other trade field were identical, and neither reference
run moved, because both have attribution off.

## Cause

With the `CurrentMarketIV` volatility source, which is the default, attribution valued each daily
snapshot with a hard-coded `PricingModel::StickyMoneyness`
(`cs-position/src/attribution/valuation.rs:81` before the fix). The run's `--pricing-model` never
reached it. The fix passes the run's model through.

Most of the vega, delta and unexplained change comes from the NOW trade. The unexplained part grew,
so the new attribution follows the run's model but is not shown to explain more of the P&L.

## Earlier results affected

- **Affected:** any run before `29986c8` that combined `--attribution`, the `CurrentMarketIV` source
  and a pricing model other than sticky moneyness. The model was hard-coded from the first version
  of attribution (`5320b85`, 2026-01-07).
- **Not affected:** trade P&L in any run, and attribution under the default sticky moneyness model.
- **Searched:** `work/`, `docs/`, `notebooks/`, `configs/`, `research/`, `plans/` and `tasks/` record
  no earlier run with that combination. Saved outputs under `results/` were not checked.

## How to reproduce

Run this at `8706874` (before) and at `29986c8` (after), then sum the attribution fields over the
trades in the JSON output:

```bash
cs backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 \
  --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel \
  --pricing-model sticky-strike --attribution --output attribution.json
```

## What would have caught it

- A test that changing the pricing model changes attribution (`clean-design` R7: every option takes
  effect). S06 added one, and a `check_arch.sh` guard against the hard-coded model.
- A reference run with attribution on and a model other than the default. There was none until
  2026-12-29; `CONSTRAINTS.md` now lists one.
