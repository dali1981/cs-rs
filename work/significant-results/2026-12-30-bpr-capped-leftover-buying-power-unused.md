# `risk-sweep --policy bpr-capped` no longer spends leftover buying power in its second sizing pass

- **Date:** 2026-12-30
- **Kind:** intended change (owner decision during S02 implementation)
- **Where:** `work/archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture`, S02, step 3 (shared batch sizer)
- **Expected by the plan:** no. The plan said the shared rule was identical for both callers.
- **Numbers from:** `cs risk-sweep` built from `f5fbc8d` (before) and from the S02 working tree (after), on one matrix of 20 symbols, 2025-07-14 to 2025-08-08.

## Before and after

No reference run moved; none of the four calls the risk sweep.

`--target-grid 0.1,0.3,0.6,0.9 --equity-grid 5000,25000,100000,500000`, three risk measures:
417 of 528 grid points moved. Trades executed, summed over the moved points, fell from 4419 to 4008.

| Vehicle / signal (all three risk measures) | Cap | Equity | Trades before → after | Total return before → after |
|---|---|---|---|---|
| iron-butterfly-short / cross-earnings-1-1 | 0.6 | $5,000 | 9 → 12 | 92.08% → 45.70% |
| iron-butterfly-short / cross-earnings-1-1 | 0.3 | $5,000 | 8 → 7 | -13.16% → 30.50% |

Unchanged in the same comparison: every `fixed-fractional` and `target-vol` sweep, 40 `allocate`
runs and `evaluate`.

## Cause

Under `BprCapped` the sizer sets the risk-limited count equal to the buying-power count
(`cs-position/src/sizing/position_sizer.rs:190`), and tests the risk count first
(`position_sizer.rs:196`). So a trade that lacks only buying power is labelled
`MinLotExceedsRiskBudget`, never `InsufficientBpr`.

The old `RiskTargetSimulator` retried both labels in the second pass. The shared sizer retries
`MinLotExceedsRiskBudget` only when risk budget remains
(`cs-backtest/src/investment/batch_sizing.rs:256-263`), and `BprCapped` has no risk budget. The
second pass therefore never retries anything under `BprCapped` with `equal_share_pre_allocate`.

## Earlier results affected

Any `bpr-capped` sweep output made before this change is not comparable with one made after it.
Neither is wrong arithmetic; the allocation rule differs. No saved sweep output was searched for.
`fixed-fractional`, `target-vol`, `allocate`, `backtest` and `matrix` results are not affected.

## How to reproduce

```bash
cs matrix --conf configs/reference.toml --start 2025-07-14 --end 2025-08-08 \
  --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM,AAPL,MSFT,AMZN,META,AMD,NFLX,PFE,BA,CAT,V \
  --output m.parquet --daily-marks-output marks.parquet
cs risk-sweep --matrix m.parquet --daily-marks marks.parquet --policy bpr-capped \
  --target-grid 0.1,0.3,0.6,0.9 --equity-grid 5000,25000,100000,500000 --output out.json
```

Run the second command with a build of `f5fbc8d` and with a build of the S02 commit.

## What would have caught it

A test of the old second pass under `BprCapped`, and a reference run that calls `risk-sweep`.
