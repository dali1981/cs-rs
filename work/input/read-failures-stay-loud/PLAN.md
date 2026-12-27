# Plan: read failures stay loud

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md) (R6)

One session, [S01](sessions/S01-backtest-read-failures.md). Branch from `fix/trustworthy-results`, or from `main` once merged.

## To validate

| # | Question | Recommendation |
|---|---|---|
| 1 | On a non-`NotFound` read error: abort the run, or drop the event as `DATA_READ_ERROR`? | Abort. A corrupt file makes the whole result untrustworthy |
