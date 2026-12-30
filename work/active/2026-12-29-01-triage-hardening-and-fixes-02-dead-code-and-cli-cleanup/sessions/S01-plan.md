# Session S01 Plan: remove dead hedging, runner, and `BacktestResult` helpers

- **Session Card:** [`S01-remove-dead-hedging-runner-and-result-helpers.md`](S01-remove-dead-hedging-runner-and-result-helpers.md)
- **Implements Spec:** [`README.md`](../README.md) (Initiative 02: dead code and CLI cleanup; [`PLAN.md`](../PLAN.md))
- **Audit:** [`AUDIT-dead-code-and-cli-cleanup.md`](../audits/AUDIT-dead-code-and-cli-cleanup.md)
- **State:** Committed
- **Target Branch:** `refactor/dead-code-and-cli-cleanup`
- **Base Commit:** `e4596d0a7c90ecd4a459da605aa6106b75229e6e`
- **Numbers Move:** None — pure dead-code deletion and test-path migration; all four reference runs in `CONSTRAINTS.md` must remain byte-for-byte identical.
- **Pre-existing Uncommitted Planning Edits:** On `e4596d0`, the `to-sessions` output for this initiative is currently uncommitted (`work/README.md`, `work/input/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/README.md`, `work/input/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/README.md`, `work/review/2026-12-29/01-triage-hardening-and-fixes/REVIEW-POINTS.md`, `work/specs/PROGRAM-triage-hardening-and-fixes.md`, and `work/active/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/`). Validator should treat these as pre-existing planning files, not Implementer scope creep.
- **Roles:**
  - **Planner:** Gemini Neon (2026-12-30)
  - **Implementer:** Claude Sonnet 5.6 (2026-12-30)
  - **Validator:** Gemini Neon (2026-12-30)

---

## Owner Decisions

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D1` | Fate of `execute_priced_trade` (`TRG-10`) | **A:** Delete `execute_priced_trade` and its re-export in `cs-backtest/src/lib.rs`, migrate `lifecycle_tests.rs:280` onto the production runner entry point, and remove the redundant direct `execute_priced_trade` blocks in `read_failures_stay_loud.rs`.<br>**B:** Restrict `execute_priced_trade` to `#[cfg(test)]`. | **A** | **A (Locked in `README.md` / `PLAN.md`)** |
| `D-S01-1` | Architecture guard coverage for `TRG-11` (`BacktestResult` accounting helpers) | **A:** Add a `prod_code_check` guard in `scripts/check_arch.sh` banning reintroduction of `pub fn (capital_weighted_return\|total_capital_deployed\|return_on_capital\|return_basis_coverage)\b` in `cs-backtest/src/engine/backtest_use_case/` alongside the two `TRG-10` guards (`simulate_with_hedging`, `execute_priced_trade`), matching the existing `no BacktestResult::total_pnl_with_hedge alias` guard (`scripts/check_arch.sh:253`).<br>**B:** Add only the two `TRG-10` guards (`simulate_with_hedging`, `execute_priced_trade`) named in the session card. | **A** (satisfies `clean-design` R12 for both findings in `S01`) | **A (Approved by owner: "agreed on recommendations")** |

---

## Finding Provenance & Phase 0 Discovery

All sites were verified read-only against `e4596d0a7c90ecd4a459da605aa6106b75229e6e` across the full workspace (`rg -n` excluding `work/` and `target/`).

### 1. `TRG-10` — Unused `simulate_with_hedging` and test-only `execute_priced_trade`

- **Origin:** [triage report](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-10-unused-simulate_with_hedging-and-test-only-execute_priced_trade) (from [s04-unused-simulate-with-hedging-and-test-only-execute-priced-trade.md](../../../review/2026-12-29/s04-unused-simulate-with-hedging-and-test-only-execute-priced-trade.md)).
- **`simulate_with_hedging` inventory (0 callers across the workspace; all live code calls `simulate_with_hedging_prepriced`):**
  - `cs-position/src/hedging/engine.rs:24` — stale module-level doc example (`//! let sim = simulate_with_hedging(...)` inside `ignore` fence; update to `simulate_with_hedging_prepriced` so doc-test ignore count remains 7/15 per `CONSTRAINTS.md`).
  - `cs-position/src/hedging/engine.rs:262-339` — doc comment and `pub async fn simulate_with_hedging<T>(...)` definition (delete; `build_iv_surface_minute_aligned` remains used at line 450 in `simulate_with_hedging_prepriced`).
  - `cs-position/src/hedging/mod.rs:10` — re-export `simulate_with_hedging` (remove).
  - `cs-position/src/lib.rs:18` — re-export `simulate_with_hedging` (remove).
  - `cs-backtest/src/lib.rs:29` — re-export `simulate_with_hedging` (remove).
- **`execute_priced_trade` inventory (0 production callers; 5 test-only calls in 2 files):**
  - `cs-backtest/src/engine/runner/mod.rs:13` — `use cs_strategy::rules::RuleEvaluator;` (becomes unused after deletion; remove).
  - `cs-backtest/src/engine/runner/mod.rs:254-336` — doc comment and `pub async fn execute_priced_trade<T>(...)` definition (delete; note all `pub(crate)` helpers `prepare_density_entry_window`, `price_entry_with_fill_policy`, `entry_price_per_contract`, `passes_market_rules`, `passes_trade_rules`, `simulate_and_finalize_trade`, `StepError` remain actively used by `cs-backtest/src/engine/matrix/event_execution.rs`).
  - `cs-backtest/src/lib.rs:33` — re-export `execute_priced_trade` in `pub use runner::{execute_priced_trade, TradeExecutionOutcome};` (change to `pub use runner::TradeExecutionOutcome;`).
  - `cs-backtest/src/engine/runner/lifecycle_tests.rs:7,9,243-303` — `pricing_failure_is_dropped` builds a `StructuredTrade` manually and calls `execute_priced_trade` with an empty chain (`FixedMarket { chain: Vec::new(), ... }`), asserting `Dropped { reason: "PRICING_FAILED", phase: "entry" }`. On the production runner (`execute_calendar` -> `BacktestUseCase::execute`), an empty chain drops earlier as `NO_MARKET_DATA` (already tested at line 135). To preserve exact `PRICING_FAILED` / `phase: "entry"` coverage through `execute_calendar`, supply a put-only chain at both calendar expirations `(2025-01-31, 2025-02-14)` (strike 100) so `TradeSimulator::prepare` and `VehicleBuilder::build_trade` select `calendar-call`, and `price_entry_with_fill_policy` fails entry pricing for the missing call legs with `PRICING_FAILED` / `phase: "entry"`. Also remove newly unused imports (`OptionDataPorts`, `CompositePricer`) in `lifecycle_tests.rs`.
  - `cs-backtest/tests/read_failures_stay_loud.rs:3,15-16,32,35,267-288,354-373,429-447,727-783`:
    - Lines 354-373 (density entry `Storage` error) are directly preceded by `assert_runner_and_matrix_abort("density entry", ...)` at line 341.
    - Lines 429-447 (fixed-window exit `Storage` error) are directly preceded by `assert_runner_and_matrix_abort("fixed-window exit", ...)` at line 416.
    - Lines 727-758 (exit `NotFound` -> `Ok(Dropped)` with `"No options data"`) and 760-783 (healthy happy path) are directly preceded by `exit_nf_uc.execute()` at lines 702-725, which tests both `BAD` (exit `NotFound` -> `Dropped` with `"No options data"` and not `"read failed"`) and `GOOD` (healthy `Executed`) through the production runner.
    - Helper `prepare_healthy_trade` (lines 267-288) is called **only** by those 4 blocks; delete it along with newly unused imports (`execute_priced_trade`, `TradeExecutionOutcome`, `CompositePricer`, `StrategyContext`, `VehicleBuilder`) and update the module doc comment (line 3).

### 2. `TRG-11` — Unused `BacktestResult` accounting helper methods

- **Origin:** [triage report](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-11-unused-backtestresult-accounting-helper-methods) (from [s06-accounting-and-result-followups.md](../../../review/2026-12-27/s06-accounting-and-result-followups.md) #3).
- **Inventory in `cs-backtest/src/engine/backtest_use_case/results.rs` (0 callers across the workspace):**
  - `capital_weighted_return(&self) -> f64` (lines 289-332, including doc comment)
  - `total_capital_deployed(&self) -> Decimal` (lines 334-346)
  - `return_on_capital(&self) -> f64` (lines 348-368)
  - `return_basis_coverage(&self) -> (usize, usize)` (lines 426-441)
- **Verified live owners (do NOT touch):**
  - `cs_domain::TradeStatistics` (`cs-domain/src/accounting/statistics.rs`) via `BacktestResult::accounting_statistics()` / `accounting_statistics_for_basis()`.
  - `cs_domain::HasAccounting::return_on_capital` (`cs-domain/src/accounting/has_accounting.rs:76`) and `TradeAccounting.return_on_capital` (`cs-domain/src/accounting/trade_accounting.rs:104`).
  - `cs_domain::pnl::PnlStatistics::capital_weighted_return` (`cs-domain/src/pnl/statistics.rs:155`).
- **Import check:** All imports in `cs-backtest/src/engine/backtest_use_case/results.rs` (`decimal_to_f64`, `Decimal`, `cs_domain::*`, etc.) remain used by `profit_factor` and the other methods in the file.

---

## Design (`clean-design` Six Answers)

1. **Modules (R3, R10):**
   - `cs-position/src/hedging/engine.rs` (+ `hedging/mod.rs`, `lib.rs`): owns dynamic delta/gamma hedging simulation; narrowed to a single entry point (`simulate_with_hedging_prepriced`).
   - `cs-backtest/src/engine/runner/mod.rs` (+ `cs-backtest/src/lib.rs`): owns post-entry trade simulation/finalization and runner helpers; dead `execute_priced_trade` wrapper removed.
   - `cs-backtest/src/engine/backtest_use_case/results.rs`: owns `BacktestResult` container and delegation to `TradeStatistics`/`PnlStatistics`; duplicate accounting helpers removed.
   - `scripts/check_arch.sh`: owns machine-enforced architecture/vocabulary regression guards.
2. **Boundaries and dependency direction (R3, R4):**
   - No new dependencies or cross-crate edges. Public surface of `cs-position` and `cs-backtest` strictly shrinks by removing dead re-exports.
3. **Interfaces (R5, R7, R8, R11):**
   - Removed public items with zero production callers: `cs_position::simulate_with_hedging`, `cs_backtest::simulate_with_hedging`, `cs_backtest::execute_priced_trade`, and `BacktestResult::{capital_weighted_return, total_capital_deployed, return_on_capital, return_basis_coverage}`.
   - No new public items or options added.
4. **Error handling (R6):**
   - No change to production error handling; `pricing_failure_is_dropped` in `lifecycle_tests.rs` continues to assert `PRICING_FAILED` at `phase: "entry"` via the production runner, and `read_failures_stay_loud.rs` retains full `Storage` abort and `NotFound` drop coverage via `BacktestUseCase::execute` and `execute_vehicle_matrix`.
5. **Reuse and removal (R1, R2, R9):**
   - Searched the entire workspace via `rg` for all 6 symbols; verified zero production callers for every removed item and confirmed `simulate_with_hedging_prepriced`, `BacktestUseCase::execute` / `execute_vehicle_matrix`, and `cs_domain::TradeStatistics` are the sole remaining owners.
6. **Tests and checks (R12):**
   - Red phase: add all three new `prod_code_check` guards in `scripts/check_arch.sh` first and confirm they fail on the current tree (catching `simulate_with_hedging`, `execute_priced_trade`, and the 4 `BacktestResult` methods).
   - Green phase: delete the dead code, migrate `lifecycle_tests.rs`, clean `read_failures_stay_loud.rs`, and verify the guards, `cargo test --workspace`, `scripts/check.sh full`, and all 4 reference runs pass.

---

## Implementation Plan (Logical Steps)

### Step 1 — Red-Phase Architecture Guards (`scripts/check_arch.sh`)

- **File:** `scripts/check_arch.sh` (section 3, alongside the `prod_code_check` block near line 253).
- **Add guards:**
  - `prod_code_check "no simulate_with_hedging wrapper" '\bsimulate_with_hedging\b' cs-position/src cs-backtest/src`
  - `prod_code_check "no execute_priced_trade wrapper" '\bexecute_priced_trade\b' cs-backtest/src`
  - `prod_code_check "no BacktestResult accounting helper duplicates" 'pub fn (capital_weighted_return|total_capital_deployed|return_on_capital|return_basis_coverage)\b' cs-backtest/src/engine/backtest_use_case/`
- **Red-phase check:** Run `bash scripts/check_arch.sh` before any Rust edits and record the exact failures on `cs-position/src/hedging/engine.rs:285`, `cs-position/src/hedging/mod.rs:10`, `cs-position/src/lib.rs:18`, `cs-backtest/src/lib.rs:29,33`, `cs-backtest/src/engine/runner/mod.rs:255`, and `cs-backtest/src/engine/backtest_use_case/results.rs:298,335,349,427`. Confirm `\bsimulate_with_hedging\b` does **not** false-positive on `simulate_with_hedging_prepriced`.

### Step 2 — Delete `simulate_with_hedging` and Its Re-Exports (`TRG-10`)

- **`cs-position/src/hedging/engine.rs`:**
  - Update module doc example at lines 22-33 to reference `simulate_with_hedging_prepriced` (keeping the `ignore` fence so doc-test ignore count remains unchanged).
  - Delete doc comment and `pub async fn simulate_with_hedging<T>` (lines 262-339).
- **`cs-position/src/hedging/mod.rs:10`:** remove `simulate_with_hedging` from `pub use engine::{...}`.
- **`cs-position/src/lib.rs:18`:** remove `simulate_with_hedging` from `pub use hedging::{...}`.
- **`cs-backtest/src/lib.rs:29`:** remove `simulate_with_hedging` from `pub use cs_position::{...}`.

### Step 3 — Delete `execute_priced_trade` and Migrate/Clean Tests (`TRG-10`, `D1 = A`)

- **`cs-backtest/src/engine/runner/mod.rs`:**
  - Delete `pub async fn execute_priced_trade<T>` and its doc comment (lines 254-336).
  - Remove now-unused `use cs_strategy::rules::RuleEvaluator;` (line 13).
- **`cs-backtest/src/lib.rs:33`:** change `pub use runner::{execute_priced_trade, TradeExecutionOutcome};` to `pub use runner::TradeExecutionOutcome;`.
- **`cs-backtest/src/engine/runner/lifecycle_tests.rs`:**
  - Rewrite `pricing_failure_is_dropped` (lines 243-303) to call `execute_calendar` with a put-only `FixedMarket` chain at strike `100.0` for expirations `(2025-01-31, 2025-02-14)` (closes `1.00`, `2.00`), so `TradeSimulator::prepare` and `VehicleBuilder::build_trade` select `calendar-call` and entry pricing fails with `TradeExecutionOutcome::Dropped(error)` where `error.reason == "PRICING_FAILED"` and `error.phase == "entry"`.
  - Remove newly unused imports (`OptionDataPorts`, `CompositePricer`).
- **`cs-backtest/tests/read_failures_stay_loud.rs`:**
  - Remove the 4 redundant direct `execute_priced_trade` blocks (lines 354-373, 429-447, 727-783), where `assert_runner_and_matrix_abort` and `exit_nf_uc.execute()` immediately above already cover the exact same `Storage` abort and `NotFound` drop / happy-path behavior via the production runner and matrix.
  - Delete the now-unused `prepare_healthy_trade` helper (lines 267-288).
  - Remove newly unused imports (`execute_priced_trade`, `TradeExecutionOutcome`, `CompositePricer`, `StrategyContext`, `VehicleBuilder`) and update the module doc comment (line 3).

### Step 4 — Delete Unused `BacktestResult` Accounting Helpers (`TRG-11`)

- **`cs-backtest/src/engine/backtest_use_case/results.rs`:**
  - Delete `capital_weighted_return` (lines 289-332), `total_capital_deployed` (lines 334-346), `return_on_capital` (lines 348-368), and `return_basis_coverage` (lines 426-441) along with their doc comments.
  - Verify zero unused imports or compiler warnings in `cs-backtest`.

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT touch `TRG-12` or `TRG-13`** (`cs-studies/src/atm_iv_use_case.rs`, `cs-cli/src/cli.rs`) — those belong to `S02`.
- **Do NOT touch `cs-domain`** (`TradeStatistics`, `PnlStatistics`, `HasAccounting`, `TradeAccounting`) — all of those are live owners.
- **Do NOT touch `simulate_with_hedging_prepriced`**, `simulate_and_finalize_trade`, `prepare_density_entry_window`, `price_entry_with_fill_policy`, or `cs-backtest/src/engine/matrix/event_execution.rs`.
- **Do NOT add `#[allow(...)]`, `#[ignore]`, or modify `scripts/warning_baseline.json` or `CONSTRAINTS.md` ceilings.**

---

## Verification & Parity Checklist

1. **Targeted tests:**
   - `cargo test --locked -p cs-position`
   - `cargo test --locked -p cs-backtest --lib engine::runner::lifecycle_tests`
   - `cargo test --locked -p cs-backtest --test read_failures_stay_loud`
2. **Full repo gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=e4596d0a7c90ecd4a459da605aa6106b75229e6e bash scripts/check.sh full`
   - Confirms `cargo fmt --all -- --check`, `check_dependencies.py`, `api-purity`, `check_arch.sh` (including new guards + `0` warnings across all 15 crates), `cargo test --workspace` (ignored ceiling <= 15), `experimental-cli`, `demo_golden`, `library_examples`, `clippy -p cs-domain`, and `guard`.
3. **Reference runs (`CONSTRAINTS.md`, before & after; expected move: NONE — byte-for-byte identical):**
   - Demo: `bash scripts/demo_command.sh` (matches `fixtures/demo_golden.txt`)
   - Reference config: `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`
   - Attribution, sticky strike: `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel --pricing-model sticky-strike --attribution --output "$OUT"` + `jq` totals
   - Matrix, all default vehicles: `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- matrix --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6, 2026-12-30.
- **HEAD / Working Tree Check:** `HEAD` is `e4596d0a7c90ecd4a459da605aa6106b75229e6e`, equal to the Base Commit. Nothing is staged or committed.
- **Red-Phase Outputs:** `bash scripts/check_arch.sh` with the three new guards and no Rust edits exited 1. `simulate_with_hedging_prepriced` did not match.

```text
  FAIL [no simulate_with_hedging wrapper]: pattern '\bsimulate_with_hedging\b'
    cs-position/src/hedging/engine.rs:285: pub async fn simulate_with_hedging<T>(
    cs-position/src/hedging/mod.rs:10: simulate_with_hedging, simulate_with_hedging_prepriced, EntryPricingContext, HasDelta,
    cs-position/src/lib.rs:18: simulate_with_hedging, simulate_with_hedging_prepriced, EntryPricingContext, HasDelta,
    cs-backtest/src/lib.rs:29: simulate_with_hedging, simulate_with_hedging_prepriced, EntryPricingContext, ExecutableTrade,
  FAIL [no execute_priced_trade wrapper]: pattern '\bexecute_priced_trade\b'
    cs-backtest/src/engine/runner/mod.rs:255: pub async fn execute_priced_trade<T>(
    cs-backtest/src/lib.rs:33: pub use runner::{execute_priced_trade, TradeExecutionOutcome};
  FAIL [no BacktestResult accounting helper duplicates]: pattern 'pub fn (capital_weighted_return|total_capital_deployed|return_on_capital|return_basis_coverage)\b'
    cs-backtest/src/engine/backtest_use_case/results.rs:298: pub fn capital_weighted_return(&self) -> f64 {
    cs-backtest/src/engine/backtest_use_case/results.rs:335: pub fn total_capital_deployed(&self) -> Decimal {
    cs-backtest/src/engine/backtest_use_case/results.rs:349: pub fn return_on_capital(&self) -> f64 {
    cs-backtest/src/engine/backtest_use_case/results.rs:427: pub fn return_basis_coverage(&self) -> (usize, usize) {
```

- **Files Modified (by Step):**
  - Step 1: `scripts/check_arch.sh` (three guards).
  - Step 2: `cs-position/src/hedging/engine.rs`, `cs-position/src/hedging/mod.rs`, `cs-position/src/lib.rs`, `cs-backtest/src/lib.rs`.
  - Step 3: `cs-backtest/src/engine/runner/mod.rs`, `cs-backtest/src/lib.rs`, `cs-backtest/src/engine/runner/lifecycle_tests.rs`, `cs-backtest/tests/read_failures_stay_loud.rs`.
  - Step 4: `cs-backtest/src/engine/backtest_use_case/results.rs`.
- **Verification & Parity Outputs (including Reference Runs Before/After):**
  - `cargo test --locked -p cs-position`: passed. `--lib engine::runner::lifecycle_tests`: 13 passed. `--test read_failures_stay_loud`: 9 passed.
  - `CARGO_LOCKED=1 CHECK_BASE=e4596d0a… bash scripts/check.sh full`: exit 0; 1024 tests passed, 0 failed, 14 ignored (ceiling 15) across 53 result lines; architecture guards and `guard` passed; warning budget 0 in every crate.
  - Reference runs: demo (`Total P&L $-99.00`, `Mean Return -6.45%`), reference config (8 trades, `$66.55`, `-11.00%`) and matrix (91 executed, 8 dropped) are identical before and after. Attribution (8 trades, `$60.82`, `-11.27%`) and its `jq` totals are identical; the only differing line is the path of the saved JSON file. Trade order in `Sample Trades` was sorted before comparing.
- **Significant Results:** none.
- **Checks Not Run:** none.
- **Deviations / Out-of-Scope Observations:**
  - Removing the direct calls left one unused binding in each of two tests in `read_failures_stay_loud.rs` (`exit`, `entry`); both are now `_`.
  - `CompositePricer`, `OptionDataPorts` were removed from `lifecycle_tests.rs` as planned.
  - `scripts/check_arch.sh` run on its own needs `PYO3_PYTHON` set to Python 3.13; otherwise its `cs-python` check picks Python 3.15 and fails. `scripts/check.sh` sets it. This predates the session.
  - `CONSTRAINTS.md` records 87,055 source lines ("hold it"); the tree has 87,305 after this session's net deletion, so it was already above that number at the base commit.

---

## Validation Report

- **Validator:** Gemini Neon (2026-12-30)
- **Verdict:** **PASS** (awaiting owner commit approval)
- **HEAD / Working Tree Check:** `HEAD` is `e4596d0a7c90ecd4a459da605aa6106b75229e6e` (matches Base Commit); all changes remain uncommitted and unstaged.
- **Audit Checklist:**
  - **Owner Decisions (`D1 = A`, `D-S01-1 = A`):** PASS — `execute_priced_trade` and its re-export in `cs-backtest/src/lib.rs:33` are deleted, `lifecycle_tests.rs:240-262` is migrated onto `execute_calendar`, the 4 redundant direct `execute_priced_trade` blocks and `prepare_healthy_trade` are removed from `read_failures_stay_loud.rs`, and all three `prod_code_check` guards are added in `scripts/check_arch.sh:258-260`.
  - **Spec Rules (`README.md`, `PLAN.md`, `S01` card):** PASS — `simulate_with_hedging` and its re-exports (`cs-position/src/hedging/engine.rs`, `cs-position/src/hedging/mod.rs:10`, `cs-position/src/lib.rs:18`, `cs-backtest/src/lib.rs:29`) and the 4 unused `BacktestResult` accounting helpers (`cs-backtest/src/engine/backtest_use_case/results.rs`) are deleted; `cs-position/src/hedging/engine.rs:24` doc comment updated to `simulate_with_hedging_prepriced` while preserving the `ignore` fence.
  - **Guards & Tests:** PASS — `scripts/check_arch.sh:258-260` all report `OK` with zero false positives on `simulate_with_hedging_prepriced` or `cs-domain` live owners; zero new `#[ignore]`, `#[allow(..)]`, `todo!()`, `unimplemented!()`, or weakened assertions (`guard: ok`, 0 warnings in all 15 crates).
  - **Scope:** PASS — only planned files and initiative docs modified (plus pre-existing `to-sessions` planning edits noted in header). `TRG-12`, `TRG-13`, `cs-domain`, `simulate_with_hedging_prepriced`, and `matrix/event_execution.rs` untouched.
  - **Parity & Significant Results:** PASS — all four `CONSTRAINTS.md` reference runs match with zero movement; significant results: none.
  - **Docs & Links:** PASS — 72 relative links checked across `work/active/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/**/*.md`, 0 broken; all initiative docs consistent.
- **Clean-Design Checklist:**
  - **R1:** **yes** — `rg -n '\b(simulate_with_hedging|execute_priced_trade|capital_weighted_return|total_capital_deployed|return_on_capital|return_basis_coverage)\b' --glob '!work/**' --glob '!target/**' --glob '!scripts/check_arch.sh'` confirms zero remaining definitions/re-exports of `simulate_with_hedging` or `execute_priced_trade`, and `cs-domain` (`cs-domain/src/accounting/statistics.rs:46,78`, `cs-domain/src/accounting/has_accounting.rs:76`, `cs-domain/src/pnl/statistics.rs:155`) is the sole owner of the accounting/PnL metrics.
  - **R2:** **yes** — replaced/dead paths and re-exports deleted (`cs-position/src/hedging/engine.rs`, `cs-position/src/hedging/mod.rs:10`, `cs-position/src/lib.rs:18`, `cs-backtest/src/engine/runner/mod.rs`, `cs-backtest/src/lib.rs:29,33`, `cs-backtest/src/engine/backtest_use_case/results.rs`); `lifecycle_tests.rs:240-262` migrated to `execute_calendar`.
  - **R3:** **n/a** — no entry points modified for business logic.
  - **R4:** **yes** — no new imports or cross-crate edges; dead re-exports removed (`cs-position/src/lib.rs:18-20`, `cs-backtest/src/lib.rs:29-33`); `check_dependencies.py` passed (`4 passed, 0 failed`).
  - **R5:** **n/a** — no new or changed domain types/constructors.
  - **R6:** **yes** — production error handling unchanged; `lifecycle_tests.rs:240-262` retains `PRICING_FAILED` / `phase: "entry"` coverage via `execute_calendar`, and `read_failures_stay_loud.rs` retains `Storage` abort and `NotFound` drop coverage via `assert_runner_and_matrix_abort` and `exit_nf_uc.execute()`.
  - **R7:** **n/a** — no new options, fields, commands, or runnable examples added.
  - **R8:** **n/a** — no trait or interface implementations changed.
  - **R9:** **n/a** — no closed-set dispatch changed.
  - **R10:** **yes** — each edited module keeps one job: `cs-position/src/hedging/engine.rs` (hedging simulation via `simulate_with_hedging_prepriced`), `cs-backtest/src/engine/runner/mod.rs` (runner helpers and post-entry simulation), `cs-backtest/src/engine/backtest_use_case/results.rs` (`BacktestResult` container delegating to `TradeStatistics`/`PnlStatistics`), `scripts/check_arch.sh` (machine-enforced architecture guards).
  - **R11:** **yes** — no new abstractions, options, public items, or dependencies added; 6 unused public items and 1 test-only helper (`prepare_healthy_trade`) deleted.
  - **R12:** **yes** — all three new guards in `scripts/check_arch.sh:258-260` failed before the deletions (verified in red-phase log) and pass after (`scripts/check.sh full` exit 0); tests are deterministic and hermetic.
- **Independent Verification & Reference Run Re-Run:**
  - `cargo test --locked -p cs-position`: 62 unit + 1 integration passed, 1 doc-test ignored, 0 failed.
  - `cargo test --locked -p cs-backtest --lib engine::runner::lifecycle_tests`: 13 passed, 0 failed.
  - `cargo test --locked -p cs-backtest --test read_failures_stay_loud`: 9 passed, 0 failed.
  - `CARGO_LOCKED=1 CHECK_BASE=e4596d0a7c90ecd4a459da605aa6106b75229e6e bash scripts/check.sh full`: exit 0 (`check_dependencies.py` 4 passed, `api-purity` 89 files clean, `check_arch.sh` passed including all 3 new guards and 0 warnings across all 15 crates, `workspace test totals: 43 suites, 904 passed, 0 failed, 14 ignored (ceiling 15)`, `experimental-cli` passed, `library_examples: ok`, `guard: ok`).
  - Reference runs (all 4 independently re-run):
    - Demo (`bash scripts/demo_command.sh`): `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return (simple) -6.45%`, `premium`/`capital-required`/`max-loss` `$1536.00`, `Mean Daily Return -1.1043%` — matches `fixtures/demo_golden.txt` and before.
    - Reference config: `Trades Entered 8`, `Trades Dropped 1`, `Total P&L (with hedge) $66.55`, `Mean Return (simple) -11.00%`, `Profit Factor 1.11`, `total_basis $1969.85 (8/8)` — matches before.
    - Attribution (sticky strike): `Trades Entered 8`, `Total P&L (with hedge) $60.82`, `Mean Return (simple) -11.27%`; `jq` totals (`total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`) — matches before.
    - Matrix (all default vehicles): `Opportunities: 99 | Executed: 91 | Dropped: 8` — matches before.
- **Disposition of Implementer Deviations / Observations:**
  - `_` bindings for `exit`/`entry` in `read_failures_stay_loud.rs:305,358` and unused import removals in `lifecycle_tests.rs`: accepted (required for 0-warning budget).
  - `scripts/check_arch.sh` standalone `PYO3_PYTHON` requirement: pre-existing environment behavior (`scripts/check.sh` sets `PYO3_PYTHON`); non-blocking.
  - `CONSTRAINTS.md` measured source lines (87,055 recorded vs 87,305 actual, independently verified via `git ls-files '*.rs' | xargs cat | wc -l`): pre-existing overrun (S01 is a net deletion of ~450 lines); non-blocking.
- **Checks Still Not Run:** none.
- **Blocking Issues / Provisional Notes:** none.
