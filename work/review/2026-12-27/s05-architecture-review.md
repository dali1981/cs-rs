# S05 pre-commit architecture review

**State:** Open. Deferred items 2 (legacy result types) and 4 (`TradeSimulator::prepare` / `campaign`) are done in [one-execution-path](../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) and [read-failures-stay-loud](../../archived/2026-12-26-01-cleanup-01b-read-failures-stay-loud/README.md). Left: deferred item 1 (pre-existing test mocks) and item 3 (`StructuredTradeResult` decomposition).

- **Date:** 2026-12-27
- **Context:** S05 Phase 3 Owner Check Gate under [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md) (R5, R6), reviewing [`S05-data-reads-and-time-rules.md`](../../archived/2026-12-26-01-cleanup-01-trustworthy-results/sessions/S05-data-reads-and-time-rules.md) alongside provisional follow-ups in [`data-adapter-and-study-followups.md`](data-adapter-and-study-followups.md).
- **Status:** Pre-commit refactors applied (uncommitted); awaiting second validator pass.

## Owner architectural critique points

1. **`MissingCloseMarket` repository mock in `matrix.rs`:** Misleading name (it injects `RepositoryError::Storage` on non-entry option lookups rather than simulating a missing close) and boilerplate re-implementation of all 9 repository trait methods.
2. **`HasDegradedEnrichments` in `cs-position/src/margin/bpr.rs` and engine trait bounds in `runner.rs`:** A generic accessor trait with 4 no-op impls for legacy result types sat inside `margin/bpr.rs` solely to keep `runner.rs` generic over `R`, even though `execute_trade_lifecycle` and `execute_priced_trade` only emit `StructuredTradeResult`.
3. **Overloaded `StructuredTradeResult`:** `degraded_enrichments` landed directly on an already-broad struct alongside settlement fields, attribution aggregates (`vega_pnl`, `unexplained_pnl`), and outcome flags (`success`, `failure_reason`).
4. **Over-specificity and reusability of S05 constructs:** Ad-hoc test doubles, per-crate counting loops, and duplicated enrichment/selection logic across S05 changes warranted consolidation into reusable domain/engine owners.

## Independent validator findings

In addition to confirming the owner's four critiques, the independent validator identified:

- **Duplicated unhedged attribution path:** `matrix.rs` (lines 403–453) re-implemented unhedged daily attribution separately from `runner.rs` (lines 568–606, hedged-only), causing divergent behavior between direct runner calls and matrix runs.
- **Duplicated degradation-counting loops:** `BacktestResult::degraded_enrichment_counts` / `degraded_trade_count` (`backtest_use_case.rs`) and `MatrixBacktestResult::degraded_enrichment_counts` / `degraded_trade_count` (`matrix.rs`) duplicated identical tally logic.
- **Duplicated time-window selection helpers:** `latest_closed_within`, `first_after_within`, and `last_prints_within` in `cs-domain/src/repositories.rs` duplicated per-contract HashMap selection + canonical sorting, with `last_prints_within` keying on `bool` rather than `CallPut`.
- **Result-model trade-offs (Models A / B / C for `StructuredTradeResult`):**
  - *Model A (selected for S05 pre-commit):* Keep `degraded_enrichments` on `StructuredTradeResult`, tighten its type from `Vec<EnrichmentDegradation>` to `BTreeSet<EnrichmentDegradation>`, delete `HasDegradedEnrichments`, and centralize enrichment attachment in `cs-backtest/src/engine/enrichment.rs`. Minimal blast radius inside S05.
  - *Model B (deferred):* Split `StructuredTradeResult` into core settlement record + `TradeDiagnostics` (carrying `degraded_enrichments`, `success`/`failure_reason`, pricing condition provenance).
  - *Model C (deferred):* Wrap core settlement trade in an `ExecutedTrade` envelope carrying optional enrichments (`bpr_timeline`, `position_attribution`, `daily_marks`) and diagnostics.
- **Construct audit summary:**

| Construct | Pre-refactor location | Disposition |
|---|---|---|
| `HasDegradedEnrichments` (5 impls, 4 no-op) | `cs-position/src/margin/bpr.rs` | Deleted; re-exports removed |
| `maybe_attach_bpr_timeline`, `maybe_attach_daily_marks`, hedged-only attribution | `cs-backtest/src/engine/runner.rs` | Replaced by `cs-backtest/src/engine/enrichment.rs` |
| Unhedged attribution copy | `cs-backtest/src/engine/matrix.rs:403-453` | Deleted; unified inside `enrichment.rs` |
| `degraded_enrichments: Vec<EnrichmentDegradation>` | `cs-domain/src/entities/structured_result.rs` | Changed to `BTreeSet<EnrichmentDegradation>` |
| Duplicate `degraded_enrichment_counts` / `degraded_trade_count` | `backtest_use_case.rs`, `matrix.rs` | Delegated to `cs-domain::value_objects::enrichment` |
| Duplicated time-window helpers (`bool` vs `CallPut` key) | `cs-domain/src/repositories.rs` | Unified via private `pick_per_contract` keyed on `CallPut` |
| `MissingCloseMarket`, `DegradedEnrichmentMarket`, 10 study mocks | `matrix.rs`, `runner.rs`, `cs-studies` | Replaced with `cs-domain/src/testing.rs` doubles |
| Pre-existing `SyntheticMarket`, `FixedMarket`, `ExitCountingMarket`, `SharedMarket`, `MinuteRepo` | `matrix.rs`, `runner.rs`, `repositories.rs` | Deferred follow-up debt |
| Legacy result types / `HasBprTimeline` / `HasDailyMarks` | `cs-position`, `cs-domain` | Deferred until `TradeExecutor` migrates |
| `StructuredTradeResult` decomposition (Models B/C) | `cs-domain/src/entities/structured_result.rs` | Deferred follow-up initiative |

## Pre-commit refactors applied

1. **Removed `HasDegradedEnrichments` & extracted `cs-backtest/src/engine/enrichment.rs`:**
   - Deleted `HasDegradedEnrichments` and its 5 impls from [`cs-position/src/margin/bpr.rs`](../../../cs-position/src/margin/bpr.rs) and removed re-exports from [`cs-position/src/margin/mod.rs`](../../../cs-position/src/margin/mod.rs) and [`cs-position/src/lib.rs`](../../../cs-position/src/lib.rs).
   - Created [`cs-backtest/src/engine/enrichment.rs`](../../../cs-backtest/src/engine/enrichment.rs) (`attach_bpr_timeline`, `attach_position_attribution`, `attach_daily_marks`, `attach_post_trade_enrichments`, `PostTradeEnrichmentContext`) registered privately as `mod enrichment;` in [`cs-backtest/src/engine/mod.rs`](../../../cs-backtest/src/engine/mod.rs).
   - Unified hedged and unhedged daily attribution in `attach_position_attribution`, removing the duplicated unhedged attribution block from [`cs-backtest/src/engine/matrix.rs`](../../../cs-backtest/src/engine/matrix.rs).
   - Specialized `execute_trade_lifecycle`, `execute_priced_trade`, and `simulate_and_finalize_trade` in [`cs-backtest/src/engine/runner.rs`](../../../cs-backtest/src/engine/runner.rs) to `StructuredTradeResult`, dropping generic `R` and `HasBprTimeline`/`HasDailyMarks`/`HasDegradedEnrichments` bounds.
   - Updated Case 3 of `app13_degraded_bpr_attribution_and_daily_marks_are_recorded_on_result` and added `unhedged_simulate_and_finalize_runs_attribution_and_records_failure` in `runner.rs`.
2. **Switched `degraded_enrichments` to `BTreeSet<EnrichmentDegradation>` & deduplicated counting:**
   - Added `count_degraded_enrichments` and `count_degraded_trades` in [`cs-domain/src/value_objects/enrichment.rs`](../../../cs-domain/src/value_objects/enrichment.rs).
   - Changed `StructuredTradeResult::degraded_enrichments` to `BTreeSet<EnrichmentDegradation>` in [`cs-domain/src/entities/structured_result.rs`](../../../cs-domain/src/entities/structured_result.rs) (simplifying `record_degraded_enrichment` to `insert`).
   - Updated `TradeResultMethods::degraded_enrichments`, `BacktestResult`, and `MatrixBacktestResult` to delegate to the shared `cs_domain` counters, and updated all `StructuredTradeResult` construction sites plus `join_degraded_enrichments` (`cs-cli/src/output/structured_df.rs`).
3. **Deduplicated time-window selection in `cs-domain/src/repositories.rs`:**
   - Extracted private `pick_per_contract` keyed on `(bar.strike.to_bits(), bar.expiration, bar.option_type)` (`CallPut`) and re-expressed `latest_closed_within`, `first_after_within`, and `last_prints_within` via it.
4. **Consolidated S05/study test repository doubles in `cs-domain/src/testing.rs`:**
   - Added `StubOptionsRepo`, `StubEquityRepo`, and `FaultInjectingOptionsRepo<R>` using explicit closure type aliases (zero `#[allow]`).
   - Replaced `MissingCloseMarket` (`matrix.rs`), `DegradedEnrichmentMarket` (`runner.rs`), `MockEquityRepo`/`MockOptionsRepo`/`FailingEquityRepo`/`FailingOptionsRepo`/`NotFoundEquityRepo` (`atm_iv_use_case.rs`), `StaticOptionsRepo`/`ScriptedEquityRepo`/`SkipReasonEquityRepo`/`HistoryEquityRepo` (`minute_aligned_iv_use_case.rs`), and `FailingStudyRepo` (`pricing_study.rs`).

## Deferred pre-existing debt (follow-up sessions)

1. Consolidate remaining pre-existing mocks (`SyntheticMarket`, `FixedMarket`, `ExitCountingMarket`, `SharedMarket`, `MinuteRepo`).
2. Retire legacy per-structure result types (`CalendarSpreadResult`, `IronButterflyResult`, `StraddleResult`, `CalendarStraddleResult`) along with `HasBprTimeline` and `HasDailyMarks` once `TradeExecutor` migrates to `StructuredTrade`.
3. Decompose `StructuredTradeResult` into core settlement trade + `TradeDiagnostics` / `ExecutedTrade` envelope (Models B/C).
4. Address `TradeSimulator::prepare` collapsing `RepositoryError` into `NO_MARKET_DATA` and silent attribution warnings in `cs-backtest/src/campaign/trade_executor.rs` (S06).

## Post-Refactor Re-Validation

Second independent read-only validation pass completed after the pre-commit refactors above. **Verdict: PASS — ready for Phase 3 owner sign-off** (no remaining architectural fixes needed for S05).

- **Remove `HasDegradedEnrichments`:** PASS — deleted from `cs-position/src/margin/bpr.rs`, `margin/mod.rs`, and `lib.rs`; zero remaining references across `cs-*/src` and `cs-*/tests`.
- **Unified post-trade enrichment (incl. unhedged attribution):** PASS — `cs-backtest/src/engine/enrichment.rs` handles BPR timeline, hedged + unhedged attribution, and daily marks directly on `&mut StructuredTradeResult`; `runner.rs` is specialized without trait soup; duplicated unhedged block in `matrix.rs` removed; `unhedged_simulate_and_finalize_runs_attribution_and_records_failure` covers both healthy and failing unhedged attribution.
- **Time-window helper deduplication:** PASS — `pick_per_contract` in `cs-domain/src/repositories.rs` keyed on `(strike.to_bits(), expiration, option_type)` (`CallPut`).
- **Shared degradation counting helpers:** PASS — `BacktestResult` and `MatrixBacktestResult` delegate to `cs_domain::{count_degraded_enrichments, count_degraded_trades}`.
- **`BTreeSet<EnrichmentDegradation>` on `StructuredTradeResult`:** PASS — uses `#[serde(default, skip_serializing_if = "BTreeSet::is_empty")]`, `insert` replaces manual sort/dedup, and `TradeResultMethods::degraded_enrichments` / `join_degraded_enrichments` are aligned.
- **Test double consolidation (S05 & `cs-studies` mocks):** PASS — `StubOptionsRepo`, `StubEquityRepo`, and `FaultInjectingOptionsRepo<R>` in `cs-domain/src/testing.rs` replace `MissingCloseMarket`, `DegradedEnrichmentMarket`, all 9 `cs-studies` IV mocks, and `FailingStudyRepo` (pre-existing `MockEquityRepo`/`MockOptionsRepo` in `cs-position/tests/position_mechanics.rs` and `SyntheticMarket` et al. remain deferred).
- **New defects check:** None — zero new layer leakage, duplication, dead code, silent no-ops, or lint suppressions.
- **Doc accuracy check:** `s05-architecture-review.md` and `S05-data-reads-and-time-rules.md` match the refactored code with all relative links intact.
- **Verification on refactored tree:** `CHECK_BASE=519f84f bash scripts/check.sh task` and `full` exited `0` (951 passed, 0 failed, 16 ignored across 40 suites; `check_arch.sh` 0 warnings across 14 crates; `cs-domain` clippy `-D warnings` clean; `guard: ok`; `fixtures/demo_golden.txt` unchanged); reference backtest matched baseline exactly (1 session, 9 opps, 8 trades, 1 dropped `SELECTION_FAILED`, Win Rate `50.00%`, Total P&L `$-94.96`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe `-0.15`, Daily-Normalized Sharpe `-1.86`).
