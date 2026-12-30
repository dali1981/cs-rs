# Session S02 Plan: Decomposable and Composable P&L Summary Metrics

- **Session Card:** [`S02-align-backtest-result-pnl-semantics.md`](S02-align-backtest-result-pnl-semantics.md)
- **Implements Spec:** [`README.md`](../README.md) (Initiative 01: margin and P&L correctness) · [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-margin-and-pnl-correctness.md`](../audits/AUDIT-margin-and-pnl-correctness.md)
- **Findings:** `TRG-03` ([`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md))
- **State:** `Committed`
- **Target Branch:** `fix/margin-and-pnl-correctness`
- **Base Commit:** `c8425d7c68628163d1a44a9d3ee9705de3092b3d`
- **Numbers Move:** `Demo` and `Matrix` do **not** move. In `Reference config` and `Attribution, sticky strike` (both use `configs/reference.toml` with `hedging.enabled = true`, `cost_per_share = 0.01`), only the CLI `"Hedge P&L"` row moves by `-hedge_cost` so that `Option P&L + Hedge P&L == Total P&L (with hedge)` holds visually (per locked `D-S02-3 = A`; record in `work/significant-results/` per `CONSTRAINTS.md`). `Option P&L`, `Total P&L (with hedge)`, `Avg P&L per Trade`, `Win Rate`, and all attribution totals remain unchanged.
- **Roles:**
  - **Planner:** Gemini Neon
  - **Implementer:** Claude Sonnet 5.6
  - **Validator:** Gemini Neon

---

## Owner Decisions

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D2` | Composable & decomposable P&L / summary semantics on `BacktestResult` (from `PLAN.md`) | Pure `PnlSummary` aggregator (`count`, `total_pnl`, `avg_pnl`, `win_rate`, `avg_winner`, `avg_loser`) over any `Iterator<Item = Decimal>`; contract `qty` (backwards-compatible serde default `1`) and per-leg gross P&L & return % on `LegExecutionRecord`; `option_summary()`, `hedge_summary()` (net `hedge_pnl - hedge_cost`), `summary()` (`net_total_pnl()`), and `leg_summaries()` on `BacktestResult`; top-level `total_pnl()`, `avg_pnl()`, `win_rate()`, `avg_winner()`, `avg_loser()` delegate to `summary()`; combo-executed trades remain first-class without requiring per-leg fills. | Pre-locked in `PLAN.md` | **Locked (from `PLAN.md`)** |
| `D-S02-1` | Leg grouping key and return type for `BacktestResult::leg_summaries()` | **A (Recommended):** `LegSummaryKey { pub leg_index: usize, pub position: LegPosition, pub option_type: CallPut }` inside `LegSummaries { pub by_leg: BTreeMap<LegSummaryKey, PnlSummary>, pub trades_with_legs: usize, pub total_trades: usize }`. Distinguishes every leg of every structure (including lower vs. upper wings of a Butterfly/Condor and front vs. back of a Calendar), deterministic `BTreeMap` ordering, and explicitly reports coverage when atomic combo trades have empty `legs`.<br>**B:** Group by `(LegPosition, CallPut)` only (4 buckets: Long/Short × Call/Put). Simpler key, but merges lower and upper wings of a Butterfly/Condor into one bucket. | **A** | **A (Approved — distinct from contract-level `LegKey`)** |
| `D-S02-2` | Duplicate butterfly center legs in `StructuredTradeResult::legs` | **A (Recommended):** Keep `cs-position/src/settlement/structured_trade_impl.rs` emitting 1-contract entries (`qty = 1`) matching `StructuredTrade::legs_slice()` (4 entries for a Butterfly). Preserves `legs.len() == n_legs`, `entry_leg_sources` counts, `TradeResultView`, and existing butterfly tests, while `LegExecutionRecord.qty` supports multi-contract legs wherever constructed or deserialized (and `unit_risk.rs` scales leg premium by `qty`).<br>**B:** Collapse identical center legs of `Butterfly` into 1 `LegExecutionRecord` with `qty = 2`. Makes `legs.len() == 3` while `n_legs == 4` and requires updating `entry_leg_sources`/tests. | **A** | **A (Approved)** |
| `D-S02-3` | CLI `"Hedge P&L"` row and superseded `BacktestResult::total_hedge_pnl()` / `total_pnl_with_hedge()` | **A (Recommended):** Display **net** hedge P&L (`result.hedge_summary().map_or(Decimal::ZERO, |h| h.total_pnl)`) in `cs-cli` `"Hedge P&L"` so the CLI table is visually additive (`Option P&L + Hedge P&L == Total P&L (with hedge)`), and delete both superseded methods `BacktestResult::total_hedge_pnl()` and `BacktestResult::total_pnl_with_hedge()` (R2, R11). Moves only `"Hedge P&L"` by `-hedge_cost` in the two hedged reference runs (recorded in `work/significant-results/`).<br>**B:** Keep `cs-cli` `"Hedge P&L"` printing gross `result.total_hedge_pnl()` (documented as gross before hedge costs) so zero reference-run numbers move; still delete `BacktestResult::total_pnl_with_hedge()` (superseded by `total_pnl()`). | **A** | **A (Approved)** |
| `D-S02-4` | Type of `LegExecutionRecord::qty` | **A (Recommended):** `std::num::NonZeroU32` with `#[serde(default = "default_leg_qty")]` (`NonZeroU32::MIN`, i.e., `1`). Enforces `qty >= 1` at compile time and JSON deserialization (R5: `"qty": 0` is rejected by serde); serializes identically to JSON integer `1`, `2`, ...<br>**B:** Plain `u32` with `#[serde(default = "default_leg_qty")]` (`1`). Simpler in struct literals, but allows `qty: 0` unless guarded separately. | **A** | **A (Approved)** |

---

## Finding Provenance & Phase 0 Discovery

### `TRG-03`: `BacktestResult::total_pnl()` / `avg_pnl()` sum option-leg P&L only while `win_rate()` uses hedge-included P&L
- **Provenance:** [`work/review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-03-backtestresulttotal_pnl--avg_pnl-sum-option-leg-pl-only-while-win_rate-uses-hedge-included-pl), originally noted in [`work/review/2026-12-29/s05-python-and-serde-observations.md`](../../../review/2026-12-29/s05-python-and-serde-observations.md) (#2).
- **Verified live sites and caller inventory:**

| File & Lines | Current Behavior | Issue / Action |
|---|---|---|
| [`cs-domain/src/pnl/mod.rs`](../../../../cs-domain/src/pnl/mod.rs) | Exports `convert`, `record`, `statistics` (`PnlStatistics`, `sample_std`, `per_trade_sharpe`, `TradePnlRecord`, `ToPnlRecord`). | Add `summary.rs` exporting `PnlSummary`, `LegSummaryKey`, `LegSummaries` (re-exported from `cs-domain/src/lib.rs`). |
| [`cs-domain/src/entities/structured_result.rs:21-44`](../../../../cs-domain/src/entities/structured_result.rs#L21-L44) | `LegExecutionRecord` has no `qty` field and no per-leg P&L or return helpers. | Add `qty` (`#[serde(default = "default_leg_qty")]`), `gross_pnl(&self) -> PerContract`, and `return_pct(&self) -> Option<Decimal>`. |
| [`cs-domain/src/entities/structured_result.rs:160-163`](../../../../cs-domain/src/entities/structured_result.rs#L160-L163) | `StructuredTradeResult::is_winner(&self)` checks `self.success && self.pnl > PerContract::ZERO` (option-only!), contradicting `BacktestResult::win_rate()` (`net_total_pnl()`). | Add `net_total_pnl(&self) -> PerContract` and `net_hedge_pnl(&self) -> Option<PerContract>` on `StructuredTradeResult`; align `is_winner(&self)` to `self.success && self.net_total_pnl() > PerContract::ZERO`. |
| [`cs-position/src/settlement/structured_trade_impl.rs:459-478`](../../../../cs-position/src/settlement/structured_trade_impl.rs#L459-L478) | Constructs `LegExecutionRecord` from `self.legs_slice()`. | Populate `qty: default_leg_qty()` (1 contract per leg entry per `D-S02-2 = A`). |
| [`cs-position/src/sizing/unit_risk.rs:444-455, 897-930`](../../../../cs-position/src/sizing/unit_risk.rs#L444-L455) | Sums `price(l).abs()` over `result.legs` without scaling by `qty`; tests construct `LegExecutionRecord` literals. | Scale per-leg premium by `Decimal::from(l.qty.get())` (or `l.qty`) so multi-contract `LegExecutionRecord`s are never understated; update test literals. |
| [`cs-backtest/src/engine/backtest_use_case/results.rs:25-98`](../../../../cs-backtest/src/engine/backtest_use_case/results.rs#L25-L98) | `TradeResultMethods` has `pnl()`, `hedge_pnl()` (gross), `total_pnl_with_hedge()`, `net_total_pnl()`; no `hedge_cost()`, `net_hedge_pnl()`, or `legs()`. | Add `hedge_cost(&self) -> Decimal` (default `ZERO`, overridden on `StructuredTradeResult` via `self.hedge_position.as_ref().map(|p| p.total_cost).unwrap_or(Decimal::ZERO)`), `net_hedge_pnl(&self) -> Option<Decimal>`, and `legs(&self) -> &[LegExecutionRecord]` (default `&[]`, overridden on `StructuredTradeResult`). |
| [`cs-backtest/src/engine/backtest_use_case/results.rs:102-240`](../../../../cs-backtest/src/engine/backtest_use_case/results.rs#L102-L240) | `win_rate()`, `avg_winner()`, `avg_loser()` use `net_total_pnl()` (hedge-included); `total_pnl()` and `avg_pnl()` sum `r.pnl()` (option-only); `total_hedge_pnl()` sums gross `r.hedge_pnl()`; `total_pnl_with_hedge()` sums `net_total_pnl()`. Private helper `average_pnl()` duplicates `PnlSummary`. | Add `option_summary() -> PnlSummary`, `hedge_summary() -> Option<PnlSummary>`, `summary() -> PnlSummary`, and `leg_summaries() -> LegSummaries`. Delegate `total_pnl()`, `avg_pnl()`, `win_rate()`, `avg_winner()`, `avg_loser()` to `summary()`. Delete dead `average_pnl()`, `total_pnl_with_hedge()`, and (under `D-S02-3 = A`) `total_hedge_pnl()`. |
| [`cs-backtest/src/reporting.rs:117-121`](../../../../cs-backtest/src/reporting.rs#L117-L121) | Manually branches `if self.has_hedging() { self.total_pnl_with_hedge() } else { self.total_pnl() }`. | Simplify to `let total_pnl = self.total_pnl();`. |
| [`cs-cli/src/output/backtest.rs:35-115`](../../../../cs-cli/src/output/backtest.rs#L35-L115) | Reads `result.win_rate()`, `result.total_pnl()` (as `"Option P&L"` when hedged), `result.total_hedge_pnl()`, `result.total_pnl_with_hedge()`, and computes `Avg P&L per Trade` with inline division in `cs-cli` (lines 84–90, 106–114). | Read `let summary = result.summary();`, `result.option_summary().total_pnl` for `"Option P&L"`, `summary.total_pnl` for `"Total P&L"` / `"Total P&L (with hedge)"`, `summary.avg_pnl` for `"Avg P&L per Trade"` (removing inline division from `cs-cli`), `summary.win_rate`, `summary.avg_winner`, `summary.avg_loser`; and for `"Hedge P&L"`, use `result.hedge_summary().map_or(Decimal::ZERO, |h| h.total_pnl)` (`D-S02-3 = A`) or `result.total_hedge_pnl()` (`D-S02-3 = B`). |
| [`cs-cli/src/output/backtest.rs:331-332`](../../../../cs-cli/src/output/backtest.rs#L331-L332) | `display_trading_costs` pairs `result.total_gross_pnl()` (option-leg gross) with `result.total_pnl()` (previously option-leg net). | Switch `net_pnl` to `result.option_summary().total_pnl` so `Gross P&L - Total Costs == Net P&L` (option-leg) stays exact when hedging is enabled. |
| [`cs-app/examples/run_backtest.rs:45-47`](../../../../cs-app/examples/run_backtest.rs#L45-L47) | Prints `result.total_pnl_with_hedge()`, `result.avg_pnl()` (was option-only!), and `result.win_rate()` (hedge-included!). | Print `result.total_pnl()`, `result.avg_pnl()`, `result.win_rate()` (all from `summary()`). |
| [`cs-python/src/backtest.rs:170-176, 331-333`](../../../../cs-python/src/backtest.rs#L170-L176) | Doc comments say `total_pnl` is `"Option-leg P&L summed over trades, USD"` while `win_rate` is hedge-included; calls `result.win_rate()`, `result.total_pnl()`, `result.avg_pnl()`. | Read `let summary = result.summary();` once and update doc comments on `PyBacktestResult` to reflect net total P&L (hedge-included when hedged). |
| Test struct literals for `LegExecutionRecord` | [`cs-domain/src/entities/structured_result.rs:462`](../../../../cs-domain/src/entities/structured_result.rs#L462), [`cs-backtest/src/engine/trade_view.rs:204`](../../../../cs-backtest/src/engine/trade_view.rs#L204), [`cs-position/src/sizing/unit_risk.rs:897,914`](../../../../cs-position/src/sizing/unit_risk.rs#L897) | Add `qty` field to test constructors (only 3 files across the entire workspace). |

### Verified Non-Issues / Honest Discovery Notes
- `configs/reference.toml` enables hedging (`enabled = true`, `cost_per_share = 0.01`). That is why `D-S02-3` directly determines whether the CLI `"Hedge P&L"` row moves in the `Reference config` and `Attribution, sticky strike` reference runs.
- `cs-backtest/src/engine/backtest_use_case/results.rs:264-393` still has the 4 unused accounting helpers (`capital_weighted_return`, `total_capital_deployed`, `return_on_capital`, `return_basis_coverage`); those are `TRG-11` and explicitly assigned to Initiative 02 (`dead-code-and-cli-cleanup`).
- `cs-backtest/src/engine/trade_view.rs:180` (`TradeResultView::is_winner`) and `cs-python/src/domain.rs:198` (`PyTradeResult::is_winner`) operate on `TradeResultView`, which does not yet expose hedging fields (Python never enables hedging today; deferred to Initiative 8).

---

## Design (`clean-design`)

1. **Modules (R3, R10):**
   - `cs-domain/src/pnl/summary.rs` (new): pure P&L slice aggregator (`PnlSummary`, `LegSummaryKey`, `LegSummaries`) with zero I/O or strategy coupling.
   - `cs-domain/src/entities/structured_result.rs` (edited): adds validated contract `qty`, per-leg analytical helpers (`gross_pnl`, `return_pct`), and trade-level `net_total_pnl` / `net_hedge_pnl` / aligned `is_winner` on `StructuredTradeResult`.
   - `cs-backtest/src/engine/backtest_use_case/results.rs` (edited): exposes composable `BacktestResult` slice summaries (`option_summary`, `hedge_summary`, `summary`, `leg_summaries`) and delegates top-level summary accessors to `summary()`.
   - `cs-position/src/settlement/structured_trade_impl.rs` & `cs-position/src/sizing/unit_risk.rs` (edited): populate and respect `LegExecutionRecord.qty`.
   - `cs-backtest/src/reporting.rs`, `cs-cli/src/output/backtest.rs`, `cs-app/examples/run_backtest.rs`, `cs-python/src/backtest.rs` (edited): thin callers consuming library summaries with zero inline average/branch math.
2. **Boundaries and dependency direction (R3, R4):**
   - `PnlSummary`, `LegSummaryKey`, `LegSummaries` live in `cs-domain::pnl` (bottom of the dependency DAG; pure `rust_decimal` + `std` + `serde`, zero vendor/polars/clap/tracing deps).
   - `cs-backtest` composes `cs_domain::pnl::PnlSummary` over `BacktestResult<R>`; `cs-cli`, `cs-app`, and `cs-python` only format/expose the library's summary values (removing the inline `total / count` division previously in `cs-cli/src/output/backtest.rs`).
3. **Interfaces (R5, R7, R8, R11):**
   - `PnlSummary::from_pnls<I: IntoIterator<Item = Decimal>>(pnls: I) -> Self`: fields `count: usize`, `total_pnl: Decimal`, `avg_pnl: Decimal`, `win_rate: f64`, `avg_winner: Decimal`, `avg_loser: Decimal`. Production callers: `BacktestResult::option_summary`, `hedge_summary`, `summary`, `leg_summaries`.
   - `LegExecutionRecord`: adds `qty: NonZeroU32` (under `D-S02-4 = A`, with `#[serde(default = "default_leg_qty")]`), `gross_pnl(&self) -> PerContract`, `return_pct(&self) -> Option<Decimal>`. Units are explicit in types (`PerContract`, `PerShare`) and names (`_pct`). Production callers: `BacktestResult::leg_summaries` (`gross_pnl`), `unit_risk.rs` (`qty`).
   - `StructuredTradeResult`: `net_total_pnl(&self) -> PerContract`, `net_hedge_pnl(&self) -> Option<PerContract>`, `is_winner(&self) -> bool` (aligned to `net_total_pnl`). Production callers: `TradeResultMethods for StructuredTradeResult`.
   - `BacktestResult<R>`: `option_summary(&self) -> PnlSummary`, `hedge_summary(&self) -> Option<PnlSummary>`, `summary(&self) -> PnlSummary`, `leg_summaries(&self) -> LegSummaries`; top-level `total_pnl()`, `avg_pnl()`, `win_rate()`, `avg_winner()`, `avg_loser()` delegate to `summary()`. Production callers: `cs-cli`, `cs-backtest/src/reporting.rs`, `cs-app/examples/run_backtest.rs`, `cs-python/src/backtest.rs`.
   - Note on `return_pct()` and `leg_summaries()` (R11): both are explicitly required by locked `D2` in `PLAN.md` as public domain/library API for Initiative 01 and upcoming Initiative 8; all other helpers have direct production callers in this change.
4. **Error handling (R6):**
   - `LegExecutionRecord::qty: NonZeroU32` (under `D-S02-4 = A`) rejects `0` at construction and serde deserialization instead of silently computing zero P&L.
   - `LegExecutionRecord::return_pct()` returns `Option<Decimal>`: `None` when `entry_price == PerShare::ZERO` (never silently `0`).
   - `BacktestResult::hedge_summary()` returns `Option<PnlSummary>`: `None` when no trade has hedge data (never treats unhedged trades as `0.0` hedge trades in `win_rate` or `avg_pnl`).
   - `BacktestResult::leg_summaries()` records `(trades_with_legs, total_trades)` so atomic combo-executed trades with empty `legs` are visibly excluded from per-leg sums without panicking or fabricating leg fills.
5. **Reuse and removal (R1, R2, R9):**
   - Searched workspace with `rg` for `PnlSummary`, `total_pnl(`, `avg_pnl(`, `win_rate(`, `total_hedge_pnl(`, `total_pnl_with_hedge(`, `LegExecutionRecord`.
   - Reuses existing `PerShare::to_per_contract()`, `LegPosition::sign_decimal()`, `StructuredTradeResult::pnl`, `hedge_pnl`, `hedge_position.total_cost`, `total_pnl_with_hedge`, and `TradeResultMethods::net_total_pnl()`.
   - Removes duplicated private `average_pnl()` in `results.rs`, removes `BacktestResult::total_pnl_with_hedge()` (superseded by `total_pnl()`), removes inline `if self.has_hedging()` branch in `cs-backtest/src/reporting.rs`, removes inline `Avg P&L per Trade` division in `cs-cli/src/output/backtest.rs`, and (under `D-S02-3 = A`) removes `BacktestResult::total_hedge_pnl()`.
6. **Tests and checks (R12):**
   - Failing-first unit tests in `cs-domain` (for `PnlSummary`, `LegExecutionRecord::gross_pnl` / `return_pct` / serde backwards compatibility / `qty == 0` rejection, and `StructuredTradeResult::is_winner` on hedged trades) and in `cs-backtest` (for hedged trades with opposite-sign option vs. hedge vs. total P&L, additivity `option + hedge == total`, mixed hedged/unhedged batches, `leg_summaries()` aggregation for leg-priced trades, and atomic combo trades with empty `legs` or combo price improvement).
   - Architecture guard in `scripts/check_arch.sh` ensuring `BacktestResult::total_pnl_with_hedge` is not reintroduced and `cs-cli/src/output/backtest.rs` does not perform inline division on `successful_trades()`.
   - Full repo gate (`scripts/check.sh full`), `cs-app` `run_backtest` example execution, and all 4 `CONSTRAINTS.md` reference runs before and after.

---

## Implementation Plan (Logical Steps)

### Step 1 — Add `PnlSummary`, `LegSummaryKey`, and `LegSummaries` in `cs-domain::pnl`
- **Files:**
  - Create `cs-domain/src/pnl/summary.rs`.
  - Edit `cs-domain/src/trade/composite.rs` to add `PartialOrd, Ord, Hash` to `#[derive(...)]` on `LegPosition` (matching `CallPut`, required for `LegSummaryKey` as a `BTreeMap` key).
  - Edit `cs-domain/src/pnl/mod.rs` and `cs-domain/src/lib.rs` to export `PnlSummary`, `LegSummaryKey`, `LegSummaries`.
- **Behavior & signatures:**
  - `PnlSummary`:
    ```rust
    #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
    pub struct PnlSummary {
        pub count: usize,
        pub total_pnl: Decimal,
        pub avg_pnl: Decimal,
        pub win_rate: f64,
        pub avg_winner: Decimal,
        pub avg_loser: Decimal,
    }
    ```
  - `PnlSummary::from_pnls<I: IntoIterator<Item = Decimal>>(pnls: I) -> Self`: single pass accumulating `count`, `total_pnl`, `winner_count`, `winner_sum` (`> 0`), `loser_count`, `loser_sum` (`< 0`). Break-even trades (`== 0`) increment `count` (denominator of `avg_pnl` and `win_rate`) and neither winner nor loser bucket, matching existing `BacktestResult` semantics. Empty stream returns all zeroes (`count: 0`, `win_rate: 0.0`, `Decimal::ZERO`).
  - `LegSummaryKey` (per `D-S02-1`):
    ```rust
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
    pub struct LegSummaryKey {
        pub leg_index: usize,
        pub position: LegPosition,
        pub option_type: CallPut,
    }
    ```
  - `LegSummaries`:
    ```rust
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct LegSummaries {
        pub by_leg: BTreeMap<LegSummaryKey, PnlSummary>,
        pub trades_with_legs: usize,
        pub total_trades: usize,
    }
    ```
- **Red-phase tests (`cs-domain/src/pnl/summary.rs`):** empty stream, all winners, all losers, mixed with break-even (`0`) trade, exact `Decimal` averages and `win_rate`.

### Step 2 — Extend `LegExecutionRecord` and Align `StructuredTradeResult::is_winner()` in `cs-domain` & `cs-position`
- **Files:**
  - `cs-domain/src/entities/structured_result.rs`
  - `cs-position/src/settlement/structured_trade_impl.rs`
  - `cs-position/src/sizing/unit_risk.rs`
  - `cs-backtest/src/engine/trade_view.rs` (test helper `make_leg` only)
- **Behavior & signatures:**
  - On `LegExecutionRecord`:
    - Add `#[serde(default = "default_leg_qty")] pub qty: NonZeroU32` (per `D-S02-4`; `fn default_leg_qty() -> NonZeroU32 { NonZeroU32::MIN }`).
    - `pub fn gross_pnl(&self) -> PerContract`:
      `let per_share = (self.exit_price.value() - self.entry_price.value()) * self.position.sign_decimal();`
      `PerContract::new(PerShare::new(per_share).to_per_contract().value() * Decimal::from(self.qty.get()))`
    - `pub fn return_pct(&self) -> Option<Decimal>`:
      returns `None` if `self.entry_price.value().is_zero()`, else `Some((self.exit_price.value() - self.entry_price.value()) * self.position.sign_decimal() / self.entry_price.value().abs() * Decimal::from(100))`.
  - On `StructuredTradeResult`:
    - `pub fn net_total_pnl(&self) -> PerContract { self.total_pnl_with_hedge.unwrap_or(self.pnl) }`
    - `pub fn net_hedge_pnl(&self) -> Option<PerContract>`:
      ```rust
      self.hedge_pnl.map(|h| {
          let hedge_cost = self
              .hedge_position
              .as_ref()
              .map(|p| p.total_cost)
              .unwrap_or(Decimal::ZERO);
          PerContract::new(h.value() - hedge_cost)
      })
      ```
    - Update `pub fn is_winner(&self) -> bool { self.success && self.net_total_pnl() > PerContract::ZERO }`.
  - In `cs-position/src/settlement/structured_trade_impl.rs:464`: set `qty: NonZeroU32::MIN` (1 contract per leg entry per `D-S02-2 = A`).
  - In `cs-position/src/sizing/unit_risk.rs:444-455`: scale leg premium sum by `Decimal::from(l.qty.get())`, and add `qty: NonZeroU32::MIN` in test literals at lines 897, 914.
  - In `cs-domain/src/entities/structured_result.rs:462` and `cs-backtest/src/engine/trade_view.rs:204`: add `qty: NonZeroU32::MIN` to test helpers.
- **Red-phase tests (`cs-domain/src/entities/structured_result.rs`):**
  - Hedged `StructuredTradeResult` where `pnl < 0` and `total_pnl_with_hedge > 0` fails `res.is_winner()` before the fix and passes after (and vice versa: `pnl > 0`, `total_pnl_with_hedge < 0` -> `!res.is_winner()`).
  - `LegExecutionRecord`: long/short `gross_pnl()` with `qty = 1` and `qty = 3`; `return_pct()` for long winner, short winner, short loser, and `entry_price == 0` returning `None`; JSON without `"qty"` deserializes with `qty == 1`; JSON with `"qty": 0` fails deserialization (under `D-S02-4 = A`).

### Step 3 — Composable & Decomposable Summaries on `BacktestResult` (`cs-backtest`)
- **Files:**
  - `cs-backtest/src/engine/backtest_use_case/results.rs`
  - `cs-backtest/src/engine/backtest_use_case/results_tests.rs`
- **Behavior & signatures:**
  - On `TradeResultMethods`:
    - Add `fn hedge_cost(&self) -> Decimal { Decimal::ZERO }`
    - Add `fn net_hedge_pnl(&self) -> Option<Decimal> { self.hedge_pnl().map(|h| h - self.hedge_cost()) }`
    - Add `fn legs(&self) -> &[LegExecutionRecord] { &[] }`
    - In `impl TradeResultMethods for StructuredTradeResult`: implement `hedge_cost(&self)` (`self.hedge_position.as_ref().map(|p| p.total_cost).unwrap_or(Decimal::ZERO)`) and `legs(&self)` (`&self.legs`).
  - On `BacktestResult<R>`:
    - `pub fn option_summary(&self) -> PnlSummary { PnlSummary::from_pnls(self.results.iter().map(|r| r.pnl())) }`
    - `pub fn hedge_summary(&self) -> Option<PnlSummary>`: returns `None` if `!self.has_hedging()`, else `Some(PnlSummary::from_pnls(self.results.iter().filter_map(|r| r.net_hedge_pnl())))`.
    - `pub fn summary(&self) -> PnlSummary { PnlSummary::from_pnls(self.results.iter().map(|r| r.net_total_pnl())) }`
    - `pub fn leg_summaries(&self) -> LegSummaries`: iterates `self.results`, counts `trades_with_legs` where `!r.legs().is_empty()`, groups each leg's `leg.gross_pnl().value()` by `LegSummaryKey { leg_index, position: leg.position, option_type: leg.option_type }` into `BTreeMap<LegSummaryKey, Vec<Decimal>>`, then folds each into `PnlSummary::from_pnls`.
    - Delegate top-level accessors directly to `self.summary()`:
      - `win_rate(&self) -> f64 { self.summary().win_rate }`
      - `total_pnl(&self) -> Decimal { self.summary().total_pnl }`
      - `avg_pnl(&self) -> Decimal { self.summary().avg_pnl }`
      - `avg_winner(&self) -> Decimal { self.summary().avg_winner }`
      - `avg_loser(&self) -> Decimal { self.summary().avg_loser }`
    - Delete dead private `average_pnl()` helper, delete `BacktestResult::total_pnl_with_hedge()`, and delete `BacktestResult::total_hedge_pnl()` (per locked `D-S02-3 = A`).
- **Red-phase tests (`cs-backtest/src/engine/backtest_use_case/results_tests.rs`):**
  - Hedged trades where option P&L is negative (`-$507.27`), hedge net P&L is positive (`+$739.33 - $1.24 = +$738.09`), total P&L is positive (`+$230.82`) alongside a second hedged trade with opposite signs (`+$200` option, `-$250` gross hedge, `$5` hedge cost, `-$55` total) and an unhedged trade (`-$100`):
    - Before fix: `result.total_pnl()` and `result.avg_pnl()` return option-only totals that disagree with `result.win_rate()` and `summary().total_pnl`.
    - After fix: `option_summary().total_pnl + hedge_summary().unwrap().total_pnl == summary().total_pnl`, every slice has its own consistent `win_rate` / `avg_pnl` / `avg_winner` / `avg_loser`, and top-level `total_pnl()` / `avg_pnl()` / `win_rate()` equal `summary()`.
  - `leg_summaries()` on 2-trade straddle/calendar batch sums to total option gross P&L across trades (`trades_with_legs == 2, total_trades == 2`).
  - Atomic combo-executed trades: (a) batch with one leg-filled trade and one empty-`legs` combo trade reports `trades_with_legs == 1, total_trades == 2` while `option_summary()` and `summary()` still include both trades' combo P&L; (b) combo trade with price improvement where `gross_pnl != sum(leg.gross_pnl())` keeps `option_summary()` / `summary()` on combo P&L and `leg_summaries()` on indicative leg P&L without error.

### Step 4 — Align All Workspace Callers (`cs-backtest`, `cs-cli`, `cs-app`, `cs-python`)
- **Files:**
  - `cs-backtest/src/reporting.rs:117-121`: replace `if self.has_hedging() { self.total_pnl_with_hedge() } else { self.total_pnl() }` with `self.total_pnl()`.
  - `cs-cli/src/output/backtest.rs:35-115`:
    - Call `let summary = result.summary();` once.
    - When `has_hedging`: `"Option P&L"` uses `result.option_summary().total_pnl`, `"Hedge P&L"` uses `result.hedge_summary().map_or(Decimal::ZERO, |h| h.total_pnl)` (per locked `D-S02-3 = A`), `"Total P&L (with hedge)"` uses `summary.total_pnl`, `"Avg P&L per Trade"` uses `summary.avg_pnl`.
    - When unhedged: `"Total P&L"` uses `summary.total_pnl`, `"Avg P&L per Trade"` uses `summary.avg_pnl`.
    - `"Win Rate"`, `"Avg Winner"`, `"Avg Loser"` read from `summary`.
  - `cs-cli/src/output/backtest.rs:331-332` (`display_trading_costs`): change `let net_pnl = result.total_pnl();` to `let net_pnl = result.option_summary().total_pnl;` so option gross − option costs = option net even when hedging is active.
  - `cs-app/examples/run_backtest.rs:45-47`: replace `result.total_pnl_with_hedge()` with `result.total_pnl()`.
  - `cs-python/src/backtest.rs:170-176, 331-333`: read `let summary = result.summary();` once (`summary.win_rate`, `summary.total_pnl`, `summary.avg_pnl`) and update doc comments on `PyBacktestResult`.
- **Tests:** verify `cs-backtest/tests/run_contract_spec.rs` passes unchanged for unhedged trades; run `cs-app` `run_backtest` example end-to-end.

### Step 5 — Architecture Guard in `scripts/check_arch.sh`
- **File:** `scripts/check_arch.sh`
- **Guards to add (production-only `prod_code_check`):**
  - `prod_code_check "no BacktestResult::total_pnl_with_hedge alias" 'pub fn total_pnl_with_hedge\b' cs-backtest/src/engine/backtest_use_case/`
  - `prod_code_check "no inline Avg P&L division in cs-cli" 'Decimal::from\(result\.successful_trades\(\)\)' cs-cli/src/output/`

---

## Strict Scope Boundaries & Non-Goals

The Implementer must **NOT** touch:
- Per-leg allocation of trade-level `trading_costs` (per-leg summaries are gross option P&L).
- Standalone hedge percentage-return metrics (`mean_return`, `std_return`, `per_trade_sharpe`) — no standalone hedge capital basis is defined.
- Unused `BacktestResult` accounting helpers (`capital_weighted_return`, `total_capital_deployed`, `return_on_capital`, `return_basis_coverage` in `results.rs:264-393` — `TRG-11`, assigned to Initiative 02).
- `cs-python` hedging configuration or `TradeResultView` / `PyTradeResult` hedge fields (deferred to Initiative 8).
- `MatrixBacktestResult::summary_for_basis` in `cs-backtest/src/reporting.rs` (already uses `r.net_total_pnl()` consistently).
- Any `CONSTRAINTS.md` thresholds, `warning_baseline.json`, or `PROD_MAX` counts.

---

## Verification & Parity Checklist

1. **Before first edit — record "before" reference runs (all 4 from `CONSTRAINTS.md`):**
   - Demo: `bash scripts/demo_command.sh`
   - Reference config: `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`
   - Attribution, sticky strike (including `jq` totals sum from `CONSTRAINTS.md`)
   - Matrix, all default vehicles
2. **Targeted red → green unit tests:**
   - `cargo test -p cs-domain pnl::summary`
   - `cargo test -p cs-domain structured_result`
   - `cargo test -p cs-position unit_risk`
   - `cargo test -p cs-backtest results_tests`
   - `cargo test -p cs-backtest --test run_contract_spec`
3. **Runtime execution of modified executable artifacts:**
   - `cargo run --no-default-features -p cs-app --example run_backtest`
   - `bash scripts/demo_command.sh` (compare `Results:` against `fixtures/demo_golden.txt`)
4. **Full repository gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=c8425d7c68628163d1a44a9d3ee9705de3092b3d bash scripts/check.sh full`
   - Includes `cargo fmt --all -- --check`, `cs-python` build, `cargo test --workspace`, `cs-cli --features experimental-cli`, `library_examples`, `check_dependencies.py`, `check_public_api.sh`, `check_warning_budget.py`, and `check_arch.sh`.
5. **After edits — re-run all 4 reference runs & compare:**
   - Expected movement (per locked `D-S02-3 = A`): Only `"Hedge P&L"` in `Reference config` and `Attribution, sticky strike` moves by `-hedge_cost`; write a `work/significant-results/2026-12-30-<slug>.md` entry and link it in `work/significant-results/README.md`. All other metrics across all 4 runs must be byte-for-byte identical.

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Claude Code).
- **Tree:** `HEAD` is `c8425d7`, the Base Commit. All changes are uncommitted; nothing was staged.

### Red phase

Run before any production change:

- `cargo test -p cs-backtest results_tests`: `total_and_average_pnl_include_the_hedge` failed, `left: -507.27`, `right: 230.82`.
- `cargo test -p cs-domain structured_result`: `is_winner_judges_the_hedged_total` failed, `assertion failed: res.is_winner()`.
- Both new `check_arch.sh` guards, run with `prod_code_check` against copies of the `HEAD` files, fail: `results.rs:140` and `backtest.rs:92,110`. They pass on the new tree.

The tests for `PnlSummary`, the leg helpers, `qty` serde and the summary slices use new API, so they could not compile before the change. They were written with the code and have no separate red run.

### Files by step

1. `cs-domain/src/pnl/summary.rs` (new), `pnl/mod.rs`, `lib.rs`, `trade/composite.rs`.
2. `cs-domain/src/entities/structured_result.rs`, `structured_result_tests.rs` (new), `cs-position/src/settlement/structured_trade_impl.rs`, `cs-position/src/sizing/unit_risk.rs`, `cs-backtest/src/engine/trade_view.rs` (test helper).
3. `cs-backtest/src/engine/backtest_use_case/results.rs`, `results_tests.rs`.
4. `cs-backtest/src/reporting.rs`, `cs-cli/src/output/backtest.rs`, `cs-app/examples/run_backtest.rs`, `cs-python/src/backtest.rs`.
5. `scripts/check_arch.sh`.

### Verification

- `CARGO_LOCKED=1 CHECK_BASE=c8425d7c68628163d1a44a9d3ee9705de3092b3d bash scripts/check.sh full`: exit 0, `library_examples: ok`, `guard: ok`. Summed over 53 test result lines: 1023 passed, 0 failed, 14 ignored (baseline 15).
- `cargo run --locked -q --no-default-features -p cs-app --example run_backtest`: 1 opportunity, 1 trade, total `-99.00`, average `-99.00`, win rate `0`.
- Reference runs, before the first edit and after the last (`Results:` up to `Sample Trades`, compared with `diff`): Demo, Reference config, Attribution sticky strike and Matrix are identical, and so are the `jq` attribution totals. Reference config shows Option P&L `$66.55`, Hedge P&L `$0.00`, Total `$66.55`; Attribution shows `$60.82`, `$0.00`, `$60.82`.
- Source lines: 87,673 (recorded value 87,055); the growth comes with tests.

### Significant results

[`2026-12-30-hedge-pnl-row-gross-of-costs.md`](../../../significant-results/2026-12-30-hedge-pnl-row-gross-of-costs.md). No reference run moved; the entry is for the bug.

### Checks not run

- A CLI run whose trades actually place hedges with a non-zero cost. No reference run does, and I did not build one. The net `Hedge P&L` row is covered only through `hedge_summary()` unit tests.
- A Python runtime call of `PyBacktestResult` (the crate is built by the full gate; no Python test was run separately).

### Deviations and out-of-scope observations

- **The plan expected a move that did not happen.** It said `Hedge P&L` would move by `-hedge_cost` in the two hedged reference runs. Hedging is enabled there, but the hedge cost is `0` for every trade, so nothing moved.
- **`reporting.rs` needed `.value()` in four places**, two of them inside `MatrixBacktestResult::summary_for_basis`, which the plan listed as not to touch. The new inherent `StructuredTradeResult::net_total_pnl()` returns `PerContract` and takes precedence over the trait method of the same name. Behaviour is unchanged (Matrix run identical). The now unused `TradeResultMethods` import was removed.
- **The `TradeResultMethods` implementation for `StructuredTradeResult` overrides `net_total_pnl` and `net_hedge_pnl`** to call the domain methods, so each rule has one definition for real trades. The trait defaults remain for other implementers.
- **Unit tests of `structured_result.rs` moved to `structured_result_tests.rs`.** The file reached 830 lines against the 750 limit of `check_arch.sh`. The limit is unchanged and the existing tests were moved, not edited, apart from adding `qty` to the leg helper.

---

## Validation Report

- **Verdict:** `PASS`
- **Validator:** Gemini Neon
- **Tree:** Confirmed `HEAD` is `c8425d7c68628163d1a44a9d3ee9705de3092b3d` (Base Commit); all 19 modified and 4 untracked files remain uncommitted and unstaged.

### Audit Checklist

| Check | Result | Evidence |
|---|---|---|
| Owner Decisions (`D2`, `D-S02-1..4`) | PASS | `PnlSummary`, `LegSummaryKey`, `LegSummaries` (`cs-domain/src/pnl/summary.rs:14-76`); `LegExecutionRecord::{qty: NonZeroU32, gross_pnl, return_pct}` (`cs-domain/src/entities/structured_result.rs:28-72`); `StructuredTradeResult::{is_winner, net_total_pnl, net_hedge_pnl}` (`structured_result.rs:188-205`); `BacktestResult::{option_summary, hedge_summary, summary, leg_summaries}` + delegated top-level accessors + deleted `total_hedge_pnl`/`total_pnl_with_hedge` (`cs-backtest/src/engine/backtest_use_case/results.rs:132-255`); `qty = 1` in `structured_trade_impl.rs:472` and scaled in `unit_risk.rs:445-448`; net `Hedge P&L` in `cs-cli/src/output/backtest.rs:73-75`. |
| Spec Rules & Acceptance Invariants | PASS | `PLAN.md` (`D2`), `README.md`, and `S02-align-backtest-result-pnl-semantics.md` invariants hold: option/hedge/total slices are composable and additive (`option + hedge == total`), combo-priced trades with empty `legs` or price improvement work without error, and unhedged runs remain identical. |
| Guards & Tests | PASS | Two production-only `prod_code_check` guards in `scripts/check_arch.sh:257-258` skip `#[cfg(test)]` blocks, strip comments, and fail closed. Zero new `#[ignore]`, `#[allow(..)]`, `todo!()`, `unimplemented!()`, or weakened assertions/baselines. |
| Scope | PASS | All edits stay within approved S02 scope (plus mechanical `.value()` disambiguation in `cs-backtest/src/reporting.rs` and test-file extraction to `structured_result_tests.rs`). Out-of-scope items (`TRG-11` helpers, Python hedging config, per-leg cost allocation) untouched. |
| Parity & Significant Results | PASS | All 4 `CONSTRAINTS.md` reference runs match before/after (zero hedges placed in reference runs). Bug entry [`2026-12-30-hedge-pnl-row-gross-of-costs.md`](../../../significant-results/2026-12-30-hedge-pnl-row-gross-of-costs.md) and its index line in `work/significant-results/README.md` verified against the quoted Q3 2025 audit (`-$5,183.68 + $4,023.98 - (-$1,162.52) = $2.82`) and diff cause. |
| Docs & Links | PASS | `README.md`, `STATUS.md`, `AUDIT-margin-and-pnl-correctness.md`, `S02-align-backtest-result-pnl-semantics.md`, `S02-plan.md`, and `work/significant-results/*` are consistent with `0` broken relative links. |

### `clean-design` Checklist

| Rule | Answer | Evidence (`file:line`) |
|---|---|---|
| R1 | yes | Searched `rg -n "total_pnl_with_hedge\|total_hedge_pnl\|PnlSummary\|LegSummaryKey\|LegSummaries\|average_pnl\(" cs-*/src cs-*/tests cs-*/examples scripts/`. `PnlSummary` defined once (`cs-domain/src/pnl/summary.rs:14-58`); `net_total_pnl`/`net_hedge_pnl` defined once on `StructuredTradeResult` (`cs-domain/src/entities/structured_result.rs:194-205`) and delegated to by `TradeResultMethods` (`cs-backtest/src/engine/backtest_use_case/results.rs:113-118`). |
| R2 | yes | Deleted private `average_pnl()`, `BacktestResult::total_hedge_pnl()`, and `BacktestResult::total_pnl_with_hedge()` (`results.rs`); deleted `if self.has_hedging()` branch in `cs-backtest/src/reporting.rs:117` and inline division in `cs-cli/src/output/backtest.rs:84-114`. |
| R3 | yes | `cs-cli/src/output/backtest.rs:35-99,314`, `cs-app/examples/run_backtest.rs:45-47`, and `cs-python/src/backtest.rs:327-334` only call library summary methods and print/expose values; no inline average or branching math remains. |
| R4 | yes | `cs-domain/src/pnl/summary.rs:1-76` depends only on `std`, `rust_decimal`, `serde`; `check_dependencies.py` and `check_public_api.sh` pass with 0 violations. |
| R5 | yes | `LegExecutionRecord::qty` is `NonZeroU32` with `#[serde(default = "default_leg_qty")]` (`structured_result.rs:28-30,51-53`), rejecting `0` at compile time and deserialization (`structured_result_tests.rs:152-162`). Units are explicit (`PerContract`, `PerShare`, `return_pct`). |
| R6 | yes | `return_pct()` returns `None` on zero `entry_price` (`structured_result.rs:64-67`); `hedge_summary()` returns `None` when unhedged (`results.rs:138-141`); `leg_summaries()` reports `(trades_with_legs, total_trades)` (`results.rs:163-170`). |
| R7 | yes | Every added field and method has its stated effect and passing unit coverage (`summary.rs:78-113`, `structured_result_tests.rs:132-181`, `results_tests.rs:314-471`). |
| R8 | yes | `TradeResultMethods` defaults (`results.rs:48-63`) match `StructuredTradeResult` overrides (`results.rs:105-118`), tested on both mock types (`Parts`, `Hedged`) and `StructuredTradeResult`. |
| R9 | yes | `LegSummaryKey` uses closed enums `LegPosition` and `CallPut` (`summary.rs:62-66`); adding `LegExecutionRecord::qty` enforced compile-time updates at every constructor (`structured_trade_impl.rs:472`, `unit_risk.rs:902,920`, `trade_view.rs:210`, `structured_result_tests.rs:197`). |
| R10 | yes | One-sentence jobs: `pnl/summary.rs` aggregates P&L streams into `PnlSummary`/`LegSummaries`; `structured_result.rs` defines trade/leg result records and domain P&L helpers (tests split to `structured_result_tests.rs`); `results.rs` aggregates `BacktestResult` summaries; `structured_trade_impl.rs` settles trades; `unit_risk.rs` builds unit-risk snapshots; `reporting.rs`/`backtest.rs`/`run_backtest.rs` format or expose summaries. |
| R11 | yes | All new items have production callers except `LegExecutionRecord::return_pct()` and `BacktestResult::leg_summaries()` (`LegSummaryKey`, `LegSummaries`), which are explicitly required by owner-locked `D2` (`PLAN.md`, `S02-plan.md`) as public library API for Initiative 01 / Initiative 8. |
| R12 | yes | Red-phase failures recorded for `total_and_average_pnl_include_the_hedge`, `is_winner_judges_the_hedged_total`, and both `check_arch.sh` guards; all checks fail closed and pass deterministically. |

### Independent Verification Re-Run

- **Full repo gate:** `CARGO_LOCKED=1 CHECK_BASE=c8425d7c68628163d1a44a9d3ee9705de3092b3d bash scripts/check.sh full` — **exit 0** (35s): `workspace test totals: 43 suites, 903 passed, 0 failed, 14 ignored (ceiling 15)`; `cs-cli --features experimental-cli`: 115 passed, 0 failed; `library_examples: ok`; `guard: ok`; dependency direction, public API purity, warning budget (0 across all 15 crates), and architecture checks all passed.
- **Targeted unit tests:**
  - `cargo test --locked -p cs-domain pnl::summary`: 3 passed, 0 failed.
  - `cargo test --locked -p cs-domain structured_result`: 8 passed, 0 failed.
  - `cargo test --locked -p cs-position unit_risk`: 4 passed, 0 failed.
  - `cargo test --locked -p cs-backtest results_tests`: 9 passed, 0 failed.
  - `cargo test --locked -p cs-backtest --test run_contract_spec`: passed, 0 failed.
- **Executable artifacts:**
  - `cargo run --locked -q --no-default-features -p cs-app --example run_backtest`: `opportunities: 1`, `trades entered: 1`, `total P&L: -99.00`, `average P&L: -99.00`, `win rate: 0`.
  - `bash scripts/demo_command.sh`: `Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Avg P&L per Trade $-99.00`, `Mean Return (simple) -6.45%` (matches `fixtures/demo_golden.txt`).
- **Market-data reference runs (`CONSTRAINTS.md`):**
  - `Reference config`: `Option P&L $66.55`, `Hedge P&L $0.00`, `Total P&L (with hedge) $66.55`, `Avg P&L per Trade $8.31`, `Win Rate 50.00%` (identical to before).
  - `Attribution, sticky strike`: `Option P&L $60.82`, `Hedge P&L $0.00`, `Total P&L (with hedge) $60.82`, `Avg P&L per Trade $7.60`, `Win Rate 50.00%`; `jq` totals: `total_gamma_pnl -25.5`, `total_gross_delta_pnl 103.8`, `total_hedge_delta_pnl 0`, `total_net_delta_pnl 103.8`, `total_theta_pnl 2597.98`, `total_unexplained -1571.79`, `total_vega_pnl -1043.66` (identical to before).
  - `Matrix, all default vehicles`: 99 opportunities, 91 executed, 8 dropped, all 11 vehicle rows identical to before.
- **End-to-end hedged CLI check (clears Implementer's first "Checks not run" item):**
  - `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel --hedge-strategy time --hedge-interval-hours 1 --hedge-cost-per-share 0.05`
  - Printed `Option P&L $66.55`, `Hedge P&L $-82.59`, `Total P&L (with hedge) $-16.04`, `Avg P&L per Trade $-2.00`, confirming `Option P&L + Hedge P&L == Total P&L (with hedge)` visually to the cent with non-zero hedge costs.
- **Source lines:** 87,095 tracked + 578 untracked = 87,673 (vs. 87,055 recorded; growth is predominantly new unit tests).

### Disposition of Implementer Deviations

1. **No reference-run movement despite plan expectation:** Accepted. Confirmed both hedged reference runs place 0 hedges (`Hedge P&L $0.00`), the bug entry in `work/significant-results/` is accurate, and the extra hedged CLI run above verified non-zero hedge cost end-to-end.
2. **Four `.value()` calls in `cs-backtest/src/reporting.rs` (including two in `MatrixBacktestResult::summary_for_basis`):** Accepted. Necessary type disambiguation because inherent `StructuredTradeResult::net_total_pnl() -> PerContract` shadows `TradeResultMethods::net_total_pnl() -> Decimal`; zero behavioral change.
3. **`TradeResultMethods for StructuredTradeResult` overrides `net_total_pnl` / `net_hedge_pnl`:** Accepted. Reinforces R1 (single owner) while preserving trait defaults for other implementers.
4. **Extraction of `structured_result.rs` unit tests to `structured_result_tests.rs`:** Accepted. Keeps `structured_result.rs` under `check_arch.sh`'s 750-line file cap with existing tests preserved verbatim.

### Checks Still Not Run

- **Python runtime call of `PyBacktestResult`:** Attempted `python3 -c "import cs_rs"`, which returned `ModuleNotFoundError: No module named 'cs_rs'` (no `cs-python/tests/` suite or pre-built editable wheel installed in `/opt/homebrew/bin/python3`; the crate is compiled cleanly against Python 3.13 by `scripts/check.sh full`, and `cs-python/src/backtest.rs` only swaps direct accessors for `result.summary()`).

### Provisional Review Notes Logged

None.
