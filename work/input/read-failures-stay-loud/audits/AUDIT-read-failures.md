# Audit: read failures in the backtest path

At `29e6601`. Rows 1-2 reproduced, rows 3-4 read from code.

| # | Where | What happens |
|---|---|---|
| 1 | `cs-backtest/src/engine/trade_simulator.rs` (`prepare`) | Every `RepositoryError` becomes a `PrepareError` string |
| 2 | `cs-backtest/src/engine/runner.rs:160`, `matrix.rs:170` | Every `PrepareError` is dropped as `NO_MARKET_DATA` (detail text is kept) |
| 3 | `cs-pricing/src/iv_surface_builder.rs:107` | A failed spot read is logged at `debug` and the point is left out of the surface |
| 4 | `cs-backtest/src/engine/runner.rs:242,286,336` | A read error on entry or exit pricing is dropped as `PRICING_FAILED` |

Before choosing abort: `cs-data-finq/src/finq_error.rs` maps every unlisted SDK error to `Polars`. Confirm none of them means "no data", or a normal gap will stop the run.

To check in S01: the other `continue` / `.ok()?` sites on repository reads, including `cs-pricing/src/spread_pricer.rs` and `cs-position/src/hedging/`.
