# Review: trustworthy-results

**State:** Done (`F1`–`F3` fixed in [read-failures-stay-loud](../../archived/2026-12-26-01-cleanup-01b-read-failures-stay-loud/README.md); `F4` fixed in [one-execution-path](../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md); `F5`–`F6` dropped as historical process notes on an archived initiative).

- **Date:** 2026-12-27 · **Commit:** `29e6601`
- **Reviewer:** Mohamed-Ali Ben Hamouda
- **Type:** closing spot check. **Not independent:** this model wrote the spec and plan. Not a line-by-line diff review.

## Verdict

The gate passes. Rules R1-R7 are not all met: R6 fails.

## Evidence

- `scripts/check.sh full`: exit 0, 961 passed, 0 failed, 15 ignored.
- `guard` (`CHECK_BASE=519f84f`): failed on prose in the S05 review note; passes after rewording.
- Not re-run: reference-run parity, Python smoke check.

## Findings

| # | Severity | Finding | Evidence |
|---|---|---|---|
| F1 | High | A corrupt entry chain is reported as `NO_MARKET_DATA` and the run succeeds (R6) | **Reproduced** with a temporary probe: `reason=NO_MARKET_DATA details=no option chain at ...: Storage error: corrupt file` |
| F2 | High | Read errors on entry and exit pricing are dropped as `PRICING_FAILED` | Read: `cs-backtest/src/engine/runner.rs:242,286,336` |
| F3 | High | A failed spot read is logged at `debug` and the point is left out of the IV surface, so the trade runs on a thinner surface | Read: `cs-pricing/src/iv_surface_builder.rs:107` |
| F4 | Medium | Long iron butterfly breakevens are `center +/- (wing - debit)`, should be `center +/- debit` (legacy path) | Read: `cs-position/src/settlement/iron_butterfly_impl.rs:440-460` |
| F5 | Medium | No independent review is recorded for S01-S04 | `STATUS.md` |
| F6 | Low | S06 ran `guard` with `CHECK_BASE=HEAD`, which checks nothing committed | `STATUS.md` |

F1-F3 go to [`read-failures-stay-loud`](../../archived/2026-12-26-01-cleanup-01b-read-failures-stay-loud/README.md). F4 goes to `one-execution-path`.
