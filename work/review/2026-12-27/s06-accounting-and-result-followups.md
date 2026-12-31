# S06 accounting and result-model follow-ups (provisional)

**State:** Open. Item 1 (legacy result structs) and item 5 (`TradeSimulator::prepare` / `campaign`) are done; item 3 (unused `BacktestResult` helpers) is done in [session S01](../../archived/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/sessions/S01-plan.md); item 4 (`PyBacktestConfig` widening) is planned in [python-research-backtest-api.md](../2026-12-29/python-research-backtest-api.md) (`full`/`demo` feature split done); item 6 (`Avg Winner`/`Avg Loser` `$0.00` formatting) is planned in [01-triage-silent-bugs-and-hygiene](../2026-12-31/01-triage-silent-bugs-and-hygiene/REVIEW-POINTS.md). Left: item 1 remainder (`StructuredTradeResult::success` & leg/combo rolling) and item 2 (`TradeStatistics` relocation).

- **Date:** 2026-12-27
- **Context:** Provisional notes captured during Session S06 (`work/archived/2026-12-26-01-cleanup-01-trustworthy-results/sessions/S06-accounting-and-reported-fields.md`) under [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md) (R2, R7).
- **Status:** Provisional — deferred out of S06 scope.

## Deferred items

1. **Retire legacy per-structure result structs & design leg/combo-level rolling (`DOM-01`, `DOM-03`, `APP-01`, `APP-02` · Program initiative 3):**
   - S06 deleted dead legacy rolling (`rolling_result.rs`, `TradeExecutor::execute_rolling`, `TradeExecutorFactory`), fixed the sign/unit mismatches on the legacy `TradeResult` impls (`IronButterflyResult::{exit_value, exit_cash_flow}`, `StrangleResult`, `ButterflyResult`, `CondorResult`, `IronCondorResult`), and verified short-straddle capital/RoC parity across `StructuredTradeResult` and `StraddleResult`.
   - The 8 legacy per-strategy result records (`CalendarSpreadResult`, `StraddleResult`, `IronButterflyResult`, `CalendarStraddleResult`, `StrangleResult`, `ButterflyResult`, `CondorResult`, `IronCondorResult`) and `SessionExecutor` (`execute_straddle` ignoring `session.trade_direction`, `SessionPnL` omitting capital/RoC) remain until initiative 3 migrates campaigns to `StructuredTrade` / `StructuredTradeResult`.
   - Future rolling should operate at the leg or `StructuredTrade` combo level (explicitly deciding how combo mid pricing applies when rolling) rather than adding `RollableTrade` impls on legacy per-strategy types like `ShortStraddle`.
   - `CalendarSpreadResult.pnl_per_contract` duplicates `pnl` and should be deleted when legacy results retire.
   - `StructuredTradeResult::{success, failure_reason}` can be retired once legacy `ExecutableTrade` returns only executed trades (drops already live in `dropped_events`).

2. **Relocate `TradeStatistics` out of `cs-domain::accounting` (Program initiative 5):**
   - S06 kept and fixed `TradeStatistics` (fixing option P&L vs hedge cost separation, total costs, non-dropping `capital_required: Option<CapitalRequirement>`, BPR `use_maintenance` support, `Option` for undefined metrics, and wiring it as the single implementation behind `cs-cli`'s `display_capital_weighted`).
   - Consider moving strategy-level aggregation (`TradeStatistics`, alongside `PnlStatistics`) into a dedicated results/analytics module during initiative 5 layer cleanup.

3. **Unused `BacktestResult` accounting helper methods (`PRG-09`):**
   - `BacktestResult::{capital_weighted_return, total_capital_deployed, return_on_capital, return_basis_coverage}` (`cs-backtest/src/engine/backtest_use_case.rs`) have zero production callers now that `cs-cli` delegates directly to `accounting_statistics_for_basis`. Consolidate them into a single serializable summary DTO under `PRG-09`.

4. **`PyBacktestConfig` widening & `full`/`demo` feature unification (`PRG-02`, `PRG-12`):**
   - `cs-python` now exposes strategy-agnostic `PyTradeResult` + `PyLegResult` backed by the library-tested `cs_backtest::TradeResultView` / `LegExecutionView` with populated raw unsigned per-share entry Greeks.
   - End-to-end Python execution on demo fixtures and non-calendar strategies remains blocked by `PyBacktestConfig` (still calendar + ATM only, with `09:35`/`15:55` defaults and inline `HOME` earnings-dir default) and mutually exclusive `full`/`demo` features in `cs-app`.

5. **S05 carryover items (still deferred):**
   - `TradeSimulator::prepare` collapsing `RepositoryError` into `NO_MARKET_DATA` (`data-adapter-and-study-followups.md`).
   - Silent attribution failure warnings in `cs-backtest/src/campaign/trade_executor.rs` (should propagate degradation or fail consistently once campaigns unify with the main runner).

6. **Minor `cs-cli` zero-winner / zero-loser formatting:**
   - `display_summary` still formats `Avg Winner` / `Avg Loser` as `$0.00 (0.00%)` when there are zero winners or zero losers (visible in `fixtures/demo_golden.txt`). Consider switching `BacktestResult::avg_winner*` / `avg_loser*` to `Option` (or reading them from `TradeStatistics`, which already returns `Option`) in a reporting cleanup (`PRG-09`).
