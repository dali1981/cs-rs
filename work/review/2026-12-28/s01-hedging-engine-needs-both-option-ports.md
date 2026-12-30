# Provisional Note: the hedging engine requires both option ports

**State:** Done in [S04](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S04-engine-split-parallel-and-hedging-ports.md).

- **Date:** 2026-12-28
- **Origin:** `layers-hold` S01 (port split, `DOM-07`); raised by the owner after implementation
- **Target Initiative:** Initiative #6 (`nothing-stale`) in [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md), or earlier if a snapshot-only data source (live feed, replay) is built

## What

`cs-position/src/hedging/engine.rs` (`run_hedge_loop` and its two callers) and the two `simulate_and_finalize*` functions in `cs-backtest/src/engine/runner.rs` take `OptionsDataRepository` (chain snapshots and day bars). The delta mode is chosen at run time: `current-iv` reads snapshots, `historical-iv` reads day bars, the other four read neither.

## Consequences

- A snapshot-only source must write two bar methods that return `Unsupported` to run a backtest.
- `IbOptionsRepository` has no day bars, so `historical-iv` with it fails with a read error during the run, not at start.

## Options

- Give the engine a chain source plus an optional bar source, and reject `historical-iv` at start when there are no bars. Touches the backtest setup (`BacktestUseCase`, `RepositoryFactory`).
- Compute `historical-iv` from each day's closing snapshot. This can move backtest numbers.
