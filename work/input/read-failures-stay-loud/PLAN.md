# Plan: read failures stay loud

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md) (R6)

One session, [S01](sessions/S01-backtest-read-failures.md). Branch from `fix/trustworthy-results`, or from `main` once merged.

## Decided (owner, 2026-12-27)

A read failure (any `RepositoryError` other than `NotFound`) **stops the run**: non-zero exit, message with symbol, time and cause. `NotFound` keeps today's behaviour (`NO_MARKET_DATA`, run continues).
