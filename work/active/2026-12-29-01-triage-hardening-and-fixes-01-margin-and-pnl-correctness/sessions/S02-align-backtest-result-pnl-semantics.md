# Session S02: decomposable and composable P&L summary metrics

- **Implements Spec:** [`README.md`](../README.md) (Initiative 01: margin and P&L correctness)
- **Plan:** [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-margin-and-pnl-correctness.md`](../audits/AUDIT-margin-and-pnl-correctness.md)
- **Findings:** `TRG-03` in [`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md)
- **Depends on:** [`S01-iron-butterfly-margin-and-bpr-exit-spot.md`](S01-iron-butterfly-margin-and-bpr-exit-spot.md)
- **State:** Not started

## Goal

Make `BacktestResult` P&L and summary statistics (`total_pnl`, `avg_pnl`, `win_rate`, etc.) decomposable and composable across components (per-leg / option-only, hedge-only, and combined/hedged aggregate), and align all workspace callers so no summary mixes option-only and hedge-included semantics.

## Scope

- [`cs-domain/src/pnl/`](../../../../cs-domain/src/pnl/) or [`cs-backtest/src/engine/backtest_use_case/results.rs`](../../../../cs-backtest/src/engine/backtest_use_case/results.rs#L102-L145): introduce one pure `PnlSummary` aggregator (`count`, `total_pnl`, `avg_pnl`, `win_rate`, `avg_winner`, `avg_loser`) computed over any `Iterator<Item = Decimal>`.
- [`cs-domain/src/entities/structured_result.rs`](../../../../cs-domain/src/entities/structured_result.rs#L21-L44) (and construction site [`cs-position/src/settlement/structured_trade_impl.rs:459`](../../../../cs-position/src/settlement/structured_trade_impl.rs#L459-L478)): add contract `qty` on `LegExecutionRecord` (`#[serde(default = ...)]` = `1` for backwards compatibility), add per-leg gross P&L (scaled by `qty`) and per-leg return % helpers, and align `StructuredTradeResult::is_winner()` semantics.
- [`cs-backtest/src/engine/backtest_use_case/results.rs`](../../../../cs-backtest/src/engine/backtest_use_case/results.rs#L102-L145): expose `option_summary()` (over `r.pnl()`), `hedge_summary()` (over net hedge P&L `hedge_pnl - hedge_cost`), `summary()` (over `r.net_total_pnl()`), and `leg_summaries()` (per-leg aggregated `PnlSummary` across trades), and make top-level `total_pnl()`, `avg_pnl()`, and `win_rate()` all delegate to `summary()`. Keep explicit option-only accessor(s) for option-leg display rows (`display_summary` `"Option P&L"` and `display_trading_costs`). Ensure combo-executed trades (empty `legs` or combo fill price independent of leg marks) work cleanly in `option_summary()`, `summary()`, and `leg_summaries()` without requiring per-leg fills.
- Update all callers across the workspace:
  - [`cs-backtest/src/reporting.rs`](../../../../cs-backtest/src/reporting.rs#L117-L121)
  - [`cs-cli/src/output/backtest.rs`](../../../../cs-cli/src/output/backtest.rs#L35-L78) (including `display_trading_costs` at line 332)
  - [`cs-app/examples/run_backtest.rs`](../../../../cs-app/examples/run_backtest.rs#L45-L47)
  - [`cs-python/src/backtest.rs`](../../../../cs-python/src/backtest.rs#L200-L201) (and lines 331–333)
- Add failing-first unit tests covering:
  - Hedged trades where option-only, hedge-only, and combined/hedged P&L have different signs, verifying additivity (`option_summary().total_pnl + hedge_summary().total_pnl == summary().total_pnl`) and consistent `win_rate` / `total_pnl` / `avg_pnl` per slice.
  - Per-leg `qty` scaling, per-leg gross P&L & return %, backwards-compatible deserialization when `qty` is absent from older JSON, `leg_summaries()` aggregation summing to total option gross P&L for leg-priced trades, and clean handling of atomic combo-executed trades (e.g., empty `legs` or combo price improvement where `combo_gross_pnl != sum(legs)`).

## Out of scope

- Allocating trade-level `trading_costs` across individual legs (per-leg summaries are gross option P&L).
- Percentage-return (`mean_return`, `std_return`, `per_trade_sharpe`) slices for standalone hedge-only streams (no standalone hedge capital basis defined).
- Removing unused `BacktestResult` accounting helpers (`capital_weighted_return`, `total_capital_deployed`, `return_on_capital`, `return_basis_coverage` — `TRG-11`, handled in Initiative 02).
- Exposing new hedging configuration or granular backtest APIs in `cs-python` (deferred to Initiative 8).

## How it is checked

- Failing-first unit tests in `cs-backtest` verifying:
  - Option-only, hedge-only, and combined/hedged summary slices each compute consistent `total_pnl`, `avg_pnl`, and `win_rate` over their own component P&L.
  - Combined `total_pnl` equals `option.total_pnl + hedge.total_pnl` (minus hedge costs, per trade accounting rules) and agrees with `win_rate` on sign.
  - Unhedged backtests remain numerically identical across all callers.
- Full repo gate: `CARGO_LOCKED=1 CHECK_BASE=<base commit> bash scripts/check.sh full` (including `library_examples` and `cs-python` build).
- All four reference runs in `CONSTRAINTS.md` before and after (recording a significant-result entry if any counted number moves).
