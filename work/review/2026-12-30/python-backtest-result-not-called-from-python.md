# The Python backtest result has not been called from Python since its totals changed

**State:** Open

**Source:** Left unrun in `S02` of [`margin-and-pnl-correctness`](../../archived/2026-12-29-01-triage-hardening-and-fixes-01-margin-and-pnl-correctness/sessions/S02-plan.md) (2026-12-30).

`PyBacktestResult` in [`cs-python/src/backtest.rs`](../../../cs-python/src/backtest.rs) now reads `win_rate`,
`total_pnl` and `avg_pnl` from `BacktestResult::summary()`. The crate compiles in the full gate, but no
`cs_rs` module is installed for `python3` and the repository has no Python tests, so no call was made.
Build the module (for example with `maturin develop` on Python 3.13), run a backtest and read the three values.
