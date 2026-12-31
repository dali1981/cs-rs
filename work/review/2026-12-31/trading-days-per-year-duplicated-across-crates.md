# `TRADING_DAYS_PER_YEAR` (`252.0`) is defined in four crates

**State:** Planned in [01-triage-silent-bugs-and-hygiene](01-triage-silent-bugs-and-hygiene/REVIEW-POINTS.md) (`TRG2-06`)

**Source:** Observed during `S03` validation of [`sizing-and-allocation-architecture`](../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S03-plan.md) (2026-12-31).

`S03` consolidated three copies of `TRADING_DAYS_PER_YEAR` inside `cs-backtest` into [`cs-backtest/src/portfolio/pnl.rs`](../../../cs-backtest/src/portfolio/pnl.rs#L15), leaving four separate definitions of `252.0` across the workspace:

- [`cs-analytics/src/stress_loss.rs`](../../../cs-analytics/src/stress_loss.rs#L11) (`const TRADING_DAYS_PER_YEAR: f64 = 252.0`)
- [`cs-position/src/sizing/unit_risk.rs`](../../../cs-position/src/sizing/unit_risk.rs#L16) (`const TRADING_DAYS_PER_YEAR: f64 = 252.0`)
- [`cs-position/src/sizing/position_sizer.rs`](../../../cs-position/src/sizing/position_sizer.rs#L14) (`const TRADING_DAYS_PER_YEAR: f64 = 252.0`)
- [`cs-backtest/src/portfolio/pnl.rs`](../../../cs-backtest/src/portfolio/pnl.rs#L15) (`pub(crate) const TRADING_DAYS_PER_YEAR: f64 = 252.0`)

Plus literal `252.0` in [`cs-domain/src/hedging/metrics.rs`](../../../cs-domain/src/hedging/metrics.rs#L31) and [`cs-domain/src/value_objects/volatility.rs`](../../../cs-domain/src/value_objects/volatility.rs#L256).

Out of scope for `S03`. Consider promoting `pub const TRADING_DAYS_PER_YEAR: f64 = 252.0` to `cs-domain` (alongside `YEAR_DAYS` in [`cs-domain/src/datetime.rs`](../../../cs-domain/src/datetime.rs#L81)) so `cs-position`, `cs-backtest`, and `cs-domain` share one owner (`clean-design` R1), with a parity test pinning `cs-analytics` if it stays independent.
