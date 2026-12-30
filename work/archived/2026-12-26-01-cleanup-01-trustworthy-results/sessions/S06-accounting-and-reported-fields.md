# S06: returns and result fields

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R2, R7)
- **Findings:** DOM-02, 05, 14, 16, APP-06, 20, PRG-04
- **Status:** Done (`1b67bfe`)

## Scope

1. One capital rule for short premium (`DOM-02`): deleted dead legacy rolling (`rolling_result.rs`, `TradeExecutor::execute_rolling`, `TradeExecutorFactory`) and `CapitalRequirement::for_premium_basis` (`CapitalCalculationMethod::CreditReceived`), keeping `MarginCalculator` via `HasAccounting` as the single capital rule (`ReturnBasis::Premium` remains selectable per ADR-0008). Verified identical short-straddle capital (`$2,904.20`) and return on capital across `StructuredTradeResult` and `StraddleResult`.
2. Fixed and wired `TradeStatistics` (`DOM-05`), deleted unused `from_string` fallbacks (`APP-20`), and removed fail-silent domain defaults (`DOM-16`):
   - Kept and fixed `TradeStatistics` (`TradeAccounting::capital_required: Option<CapitalRequirement>` so missing capital never drops trades; separate `option_pnl`, `hedge_pnl`, `hedge_costs`, `transaction_costs`, and `bpr_peak`/`bpr_avg` respecting `use_maintenance`; `Option` for undefined totals/ratios; `basis_coverage`; deleted dead `TradeStatisticsBuilder`), wired `BacktestResult::accounting_statistics_for_basis` into `cs-cli::display_capital_weighted`, and deleted CLI's duplicate `compute_basis_metrics`.
   - Deleted `HedgeConfig::shares_to_hedge`, `HedgeConfig::should_rehedge`, dead `HedgeState`, `TradeAccounting::from_pnl`, and dead `capital_from_debit`; made `HasAccounting` fallible-only (`try_capital_required`, `return_on_capital -> Option<f64>`, `to_accounting_with` non-dropping); changed `CompositeTrade::symbol` and `ExecutableTrade::symbol` to `Option<&str>`.
   - Deleted all 4 unused silent `from_string` methods (`SpreadType`, `SelectionType`, `PricingModel`, `InterpolationMode`).
3. Documented and fixed `TradeResult` gross sign/unit convention (`DOM-14`), removed constant/redundant metadata (`APP-06`), and replaced Python's calendar-only result with strategy-agnostic views (`PRG-04`):
   - Documented signed per-contract gross identity `exit_value() - entry_cost() == pnl()` on `TradeResult`; fixed `IronButterflyResult::{exit_value, exit_cash_flow}` (no `.abs()`, match direction) and `StrangleResult`/`ButterflyResult`/`CondorResult`/`IronCondorResult` `TradeResult::{entry_cost, exit_value}`.
   - Removed constant `sessions_processed`, redundant `total_entries`, and single-variant `UnifiedBacktestResult` (+ `display_unified`/`save_unified` wrappers); updated `fixtures/demo_golden.txt`, `demo_smoke.rs`, `CONSTRAINTS.md`, and run docs.
   - Added raw unsigned per-share optional entry Greeks (`entry_delta/gamma/theta/vega`) on `LegExecutionRecord`; added library-tested `cs_backtest::{LegExecutionView, TradeResultView}`; replaced `PyCalendarSpreadResult` with `PyLegResult`/`PyTradeResult` (omitting `pnl_per_contract`, `success`, `failure_reason`, using `Option<String>` earnings fields and `entry_iv_ratio` = `front/back`); removed unrunnable `#[cfg(test)]` block in `cs-python/src/domain.rs`.

## Acceptance

- [x] Each finding has a test that failed before its fix, or a note that it did not reproduce (see [`STATUS.md`](../STATUS.md#s06-notes)).
- [x] A short straddle has the same return on capital across `StructuredTradeResult` and `StraddleResult` (`$2,904.20`, `200 / 2904.20`, pinned in `dom02_short_straddle_capital_and_roc_match_across_structured_and_legacy`); dead legacy rolling (`3×` credit rule) deleted.
- [x] No published field is a constant or always empty (`sessions_processed`, `total_entries`, `UnifiedBacktestResult`, `pnl_per_contract`, `success`, `failure_reason`, and hard-coded `None` Python leg Greeks removed; `earnings_date`/`earnings_time` are `Option<String>`).

## Follow-ups

Deferred items captured in [`s06-accounting-and-result-followups.md`](../../../review/2026-12-27/s06-accounting-and-result-followups.md).
