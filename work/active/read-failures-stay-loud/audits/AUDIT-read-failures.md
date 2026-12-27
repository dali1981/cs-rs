# Audit: read failures in the backtest path

At `29e6601`. Rows 1-2 reproduced, rows 3-4 read from code. **S01 resolution (uncommitted, awaiting review):** rows 1-4 and hedging read failures now propagate typed `ReadFailure` and abort `cs backtest` and `cs matrix` with non-zero exit naming symbol, time, and cause; `NotFound` continues to drop and proceed.

| # | Where | Before S01 | After S01 (uncommitted) |
|---|---|---|---|
| 1 | `cs-backtest/src/engine/trade_simulator.rs` (`prepare`) | Every `RepositoryError` becomes a `PrepareError` string | `NotFound` → `NoOptionChain`/`NoSpot`; other `RepositoryError` → `PrepareError::Repository(ReadFailure)` |
| 2 | `cs-backtest/src/engine/runner.rs`, `matrix.rs` | Every `PrepareError` is dropped as `NO_MARKET_DATA` | `PrepareError::Repository(rf)` returns `Err(rf)` / `Err(BacktestError::DataRead(rf))` |
| 3 | `cs-pricing/src/iv_surface_builder.rs` (`build_iv_surface_minute_aligned`) | Failed spot read logged at `debug` and point omitted | `NotFound` skips bar; other `RepositoryError` returns `Err(ReadFailure)` |
| 4 | `cs-backtest/src/engine/runner.rs`, `cs-pricing/src/condition_pricer.rs`, `cs-position/src/hedging/engine.rs` | Read errors on entry/exit pricing or hedging dropped as `PRICING_FAILED` / `HEDGE_FAILED` or skipped via `.ok()?` | Typed `ReadFailure` propagates through `StepError::Fatal`, `PricingError::Repository`, `HedgeError::Repository`, `ExecutionError::Repository`, and `BacktestError::DataRead` |

Additional finding resolved in S01: `cs-data-finq/src/finq_error.rs` wildcard catch-all replaced with exhaustive `SdkError`/`FlatfileError`/`ClientError`/`WebSocketError` arms; `SdkError::Rest(ClientError::NotFound(_))` now maps to `RepositoryError::NotFound`.

Optional post-trade enrichments (`bpr.rs`, `daily_marks.rs`, `snapshot_collector.rs`, `valuation.rs`) intentionally remain non-fatal degradation-recording (see [`../STATUS.md`](../STATUS.md)); surface spot `ReadFailure` inside `bpr.rs`, `daily_marks.rs`, and `valuation.rs` now records degradation instead of continuing with a `None` surface.

Out-of-scope legacy `cs campaign` string-collapsing is recorded in [`campaign-read-failure-followups.md`](../../../review/2026-12-27/campaign-read-failure-followups.md).
