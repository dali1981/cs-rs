# S02 Plan: Extract One Step-Driven Causal `Portfolio` and Shared Sizing/P&L Core

- **Session Card:** [`S02-extract-step-driven-portfolio-core.md`](S02-extract-step-driven-portfolio-core.md)
- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) (R2)
- **State:** `Committed`
- **Target Branch:** `refactor/sizing-and-allocation-architecture`
- **Base Commit:** `f5fbc8da61014e7ec9a7780830bc41fbe9928675`
- **Numbers Move:** None expected (zero changes to the default 1-contract engine, `fixtures/demo_golden.txt`, or the 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md); all existing `RiskTargetSimulator` and `PortfolioAllocator` behaviors remain bit-identical). **Update:** The 4 reference runs did not move. `risk-sweep --policy bpr-capped` did move, by an owner decision: see the [significant result](../../../significant-results/2026-12-30-bpr-capped-leftover-buying-power-unused.md).
- **Role Tracker:**
  - **Planner:** Gemini Neon (High) — 2026-12-30
  - **Implementer:** Claude Sonnet 5.6, 2026-12-30
  - **Validator:** Gemini Neon (High) — 2026-12-30

---

## Owner Decisions

### Spec-Level Decisions (Locked 2026-12-30 in [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md))

| ID | Topic | Locked Choice | Status |
|---|---|---|---|
| **D1** | Engine vs. portfolio/sizing boundary (ADR-0014) | **Path 2 (Unified Causal Engine):** One step-driven, strictly causal `Portfolio` (`settle_exits`, `size_entries`, `open_or_settle_position`, `book_daily_marks`, `record_eod`) serves both offline sweeps (`RiskTargetSimulator`, `PortfolioAllocator`) and chronological engine execution (S04). Risk targeting and multi-strategy weighted allocation are allocation policies driving the same `Portfolio`. | Locked |
| **D2** | Naming: retire `"investment"`, `"PortfolioLedger"`, and `"sleeve"` | **Workspace-wide plain naming (`portfolio` / `evaluation` / `cs-portfolio-math` / `strategy`):** Workspace-wide rename executes in S03. New S02 files and internal symbols already use final S03 names (`state.rs` with `Portfolio`, `batch_sizing.rs`, `pnl.rs`, `strategy_id`, `StrategyLedgerStats`, never `"sleeve"`). | Locked |
| **D3** | Ex-post vs. entry-only hygiene flags | **Confirm & separate:** Causal sizing and `Portfolio` strictly call `entry_hygiene_flags_for_snapshot` and `compute_entry_min_capital_floor` (zero ex-post look-ahead). | Locked |
| **D4** | Cost-stress scaling in shared `pnl` helpers | **Single `scale_trade_pnl` helper:** Consolidate into one shared `pnl::scale_trade_pnl` supporting both `Option<&CostStressSpec>` and `Option<&dyn TradingCostCalculator>` + `cost_contexts` (propagating `CostModel` errors). `PortfolioAllocator` continues pre-applying `apply_cost_stress_to_snapshot` upfront and passes `cost_stress: None` to `Portfolio`. | Locked |

### Session-Local Decisions (Locked by Owner 2026-12-30 — "approved with recommendations")

| ID | Topic | Decision | Status |
|---|---|---|---|
| **D-S02-1** | `Portfolio` ownership model: owned (lifetime-free) vs. borrowed `OpenPosition<'a>` | **A (Owned, lifetime-free `Portfolio`):** `OpenPosition` stores only the fields actually read after entry (`strategy_id`, `exit_time`, `contracts`, `capital_committed`, `risk_committed: Option<f64>`, `scaled_net_pnl`, `cum_mtm_booked`, `daily_marks: Option<Vec<DailyMarkSnapshot>>`, `mark_cursor`), cloning `daily_marks` only when `can_use_marks` is true. Directly S04-ready and live-ready per ADR-0014. | Locked |
| **D-S02-2** | Visibility of new S02 modules (`state.rs`, `batch_sizing.rs`, `pnl.rs`) inside `cs-backtest/src/investment/` | **A (`pub(crate) mod` only in S02):** Keep `state`, `batch_sizing`, and `pnl` crate-private (`pub(crate)`) in S02 since every production caller in S02 lives inside `cs-backtest`. Preserves `cs-backtest`'s public API unchanged in S02, satisfies `clean-design` R11 ("Nothing without a caller"), and avoids extra public-API rename churn in S03; S04/S05 widens `Portfolio` visibility once `cs-app`/`cs-cli` call it. | Locked |
| **D-S02-3** | Timing of `scripts/check_arch.sh` single-definition & `unwrap_or(0.0)` ceiling updates | **A (Defer `check_arch.sh` edits to S05 per `PLAN.md` / SPEC R5):** Verify single definitions in S02 via `rg` and unit tests; add the permanent `check_arch.sh` guards on the final `portfolio/` + `evaluation/` paths (and tighten the `unwrap_or(0.0)` ceiling in `CONSTRAINTS.md` / `check_arch.sh`) in S05 so guard paths do not churn in S03. S02 naturally drops production `unwrap_or(0.0)` from 6 to 2 (passing existing `PROD_MAX=6`). | Locked |

---

## Finding Provenance & Phase 0 Discovery

### Provenance Table

| Item / Finding | Origin | Crate / Module | Live Status (Verified 2026-12-30 at `f5fbc8d`) |
|---|---|---|---|
| **`APP-17` — Two parallel capital ledgers** | [`05-application-layer-usecases-and-data-adapters.md#L359`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L359) & [`AUDIT-sizing-and-allocation-architecture.md`](../audits/AUDIT-sizing-and-allocation-architecture.md) F1 | `cs-backtest/src/investment/{risk_target,portfolio_allocator}.rs` | Confirmed live: `RiskTargetSimulator::simulate` (`risk_target.rs:154-498`) and `simulate_unified_ledger` (`portfolio_allocator.rs:1144-1635`) both duplicate event calendar assembly, exits-before-entries, zero-duration settlement, causal history, MTM booking, EOD curve points, and output sorting. |
| **`APP-17` — Duplicate simultaneous batch sizers** | [`05-application-layer-usecases-and-data-adapters.md#L359`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L359) & Audit F2 | `cs-backtest/src/investment/{risk_target,portfolio_allocator}.rs` | Confirmed live: `size_simultaneous_batch` (`risk_target.rs:697-903`) and `size_sleeve_batch` (`portfolio_allocator.rs:1637-1745`) duplicate `EqualSharePreAllocate` (Pass 1 + Pass 2 cheapest-`min_capital` water-filling) and sequential `Alphabetical`/`EntryScoreDesc`. |
| **`APP-17` — Duplicate `scale_trade_pnl` & `unit_net_pnl` / `unit_gross_pnl`** | [`05-application-layer-usecases-and-data-adapters.md#L359`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L359) & Audit F2 | `cs-backtest/src/investment/{risk_target,portfolio_allocator,pure_signal}.rs` | Confirmed live: `scale_trade_pnl` exists twice (`risk_target.rs:933-982` with `CostStressSpec` + `TradingCostCalculator`; `portfolio_allocator.rs:1120-1135` without), plus `scale_unit_pnl_for_history` (`risk_target.rs:905-931`), plus 4 copies of `unit_net_pnl`/`unit_gross_pnl` (`pure_signal.rs:354-371`, `portfolio_allocator.rs:1112-1131`, `risk_target.rs:909-918,941-950`). |
| **`APP-17` — Triple `can_use_marks` & duplicate MTM/series-mode helpers** | [`05-application-layer-usecases-and-data-adapters.md#L359`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L359) & Audit F2 | `cs-backtest/src/investment/{risk_target,portfolio_allocator,pure_signal}.rs` | Confirmed live: 3 byte-identical `can_use_marks` copies (`risk_target.rs:181-190`, `portfolio_allocator.rs:1094-1105`, `pure_signal.rs:470-481`), 3 identical `unit_daily_mtm` formulas (`risk_target.rs:422-426`, `portfolio_allocator.rs:1537-1541`, `pure_signal.rs:514-518`), and 2 identical `CalendarSeriesMode` classifiers (`risk_target.rs:193-208`, `pure_signal.rs:486-505`). |

### Exact `file:line` Inventory

1. **Shared P&L & mark helpers to extract into `cs-backtest/src/investment/pnl.rs`:**
   - `can_use_marks`: `risk_target.rs:181-190` (closure), `portfolio_allocator.rs:1094-1105` (free fn), `pure_signal.rs:470-481` (closure) → 1 `pnl::can_use_marks`.
   - `classify_series_mode`: `risk_target.rs:193-208`, `pure_signal.rs:486-505` → 1 `pnl::classify_series_mode`.
   - `unit_net_pnl`: `pure_signal.rs:354-360`, `portfolio_allocator.rs:1112-1118`, `risk_target.rs:909-913,941-945` → 1 `pnl::unit_net_pnl`.
   - `unit_gross_pnl`: `pure_signal.rs:365-371` (`unit_base_pnl_for_cost_ladder`), `portfolio_allocator.rs:1127-1131`, `risk_target.rs:914-918,946-950` → 1 `pnl::unit_gross_pnl`.
   - `unit_daily_mtm`: `risk_target.rs:422-426`, `portfolio_allocator.rs:1537-1541`, `pure_signal.rs:514-518` → 1 `pnl::unit_daily_mtm`.
   - `scale_trade_pnl`: `risk_target.rs:905-931` (`scale_unit_pnl_for_history`, which is simply `contracts = 1` with no calculator) + `risk_target.rs:933-982` (`scale_trade_pnl`) + `portfolio_allocator.rs:1120-1135` (`scale_trade_pnl`) → 1 `pnl::scale_trade_pnl` returning `Result<ScaledTradePnl, InvestmentError>`.

2. **Shared batch sizer to extract into `cs-backtest/src/investment/batch_sizing.rs`:**
   - `risk_target.rs:685-903` (`BatchSizingContext`, `size_simultaneous_batch`) + `risk_target.rs:984-1002` (`policy_limits`, also called by `summarize_response_point` at `risk_target.rs:1135`).
   - `portfolio_allocator.rs:1367-1435` (entry preparation + `ZeroAllocationWeight` short-circuit) + `portfolio_allocator.rs:1637-1745` (`size_sleeve_batch`).
   - **Verified equivalence detail:** `risk_target.rs:815` retries `SkipReason::InsufficientBpr | SkipReason::MinLotExceedsRiskBudget` in Pass 2, whereas `portfolio_allocator.rs:1671` only retried `InsufficientBpr`. Under `TargetAnnualizedVol` (`available_risk_budget = None`), `PositionSizer::decide` computes `q_risk` independently of `available_bpr`, so retrying `MinLotExceedsRiskBudget` when `available_risk_budget.is_none()` is a mathematical no-op. Gating `MinLotExceedsRiskBudget` retries on `has_rem_risk` (`rem_risk.is_some_and(|r| r > 0.0)`) is 100% behaviorally identical for both callers and avoids redundant calls.

3. **Step-driven causal `Portfolio` to extract into `cs-backtest/src/investment/state.rs`:**
   - Replaces `OpenPosition<'a>` (`risk_target.rs:112-121`) + `OpenPortfolioPosition<'a>` (`portfolio_allocator.rs:216-226`) + `SleeveLedgerStats` (`portfolio_allocator.rs:1137-1142`) with one owned `OpenPosition` (carrying both `strategy_id`, `exit_time`, `risk_committed: Option<f64>`, and optional `daily_marks: Option<Vec<DailyMarkSnapshot>>`) and `StrategyLedgerStats`.
   - Replaces event calendar assembly (`risk_target.rs:210-258`, `portfolio_allocator.rs:1161-1197`) with one `SnapshotSchedule<'a>`.
   - Replaces the full ledger loops (`risk_target.rs:241-485`, `portfolio_allocator.rs:1199-1607`) with `Portfolio` + its 5 step methods (`settle_exits`, `size_entries`, `open_or_settle_position`, `book_daily_marks`, `record_eod`) composed by `step_day`.
   - **Verified permutation-symmetry equivalence:** Separating read-only `size_entries(&self, ...)` (which sizes **all** strategies at timestamp `ts` before mutating `equity`, `open_positions`, or `closed_by_strategy`) from `open_or_settle_position(&mut self, ...)` makes multi-strategy zero-duration settlement (`exit_time == ts`) **structurally permutation-symmetric** by construction — identical to `portfolio_allocator.rs`'s deferred `batch_zero_dur_pnl` and `risk_target.rs`'s single-strategy settlement, with zero deferred-accumulator state that a caller could forget to flush.
   - **Verified S01 error-context preservation:** `risk_target.rs:2040` asserts `NumericOverflow { context: "total_avail_bpr" }`; `portfolio_allocator.rs:2378` asserts `NumericOverflow { context: "strategy_avail_bpr" }`; `risk_target.rs:2063` asserts `CostModel(_)` on `q == 0` causal history under `cost_stress`. All three error paths and exact context strings are preserved in `Portfolio`.

4. **Verified workspace caller footprint (unchanged public API in S02):**
   - `rg "cs_backtest::investment"` across `cs-app/`, `cs-cli/`, `cs-python/`: callers only import `PureSignalEvaluator`, `RiskTargetConfig`, `RiskTargetSimulator`, `PortfolioAllocator`, `PortfolioAllocatorConfig`, `SleeveInput`, `InvestmentError`, and `pure_signal` helpers from `cs_backtest::investment`. Zero external callers break in S02.
   - Existing production `unwrap_or(0.0)` lines across workspace: 6 total today (`portfolio_allocator.rs:797,1281,1302,1333`, `risk_target.rs:361`, `cs-domain/src/hedging/metrics.rs:94`). Consolidating into `state.rs` removes 4 of the 6 (`risk_target.rs:361` becomes `risk_committed: Option<f64>`, `portfolio_allocator.rs:1281,1302,1333` disappear cleanly via `Decimal::ZERO` BPR summation and direct iteration).

---

## Design (`clean-design` Six-Question Check)

1. **Modules (R3, R10):**
   - `cs-backtest/src/investment/pnl.rs` *(new, `pub(crate)`)*: Single owner of mark eligibility (`can_use_marks`), calendar series mode classification (`classify_series_mode`), unit net/gross/daily-MTM P&L extraction, and contract-scaled P&L with optional `CostStressSpec` or `TradingCostCalculator` (`scale_trade_pnl`).
   - `cs-backtest/src/investment/batch_sizing.rs` *(new, `pub(crate)`)*: Single owner of simultaneous-entry candidate preparation (strictly entry-observable hygiene + unit risk), `EntryOrdering` batch sizing (`EqualSharePreAllocate` with cheapest-`min_capital` water-filling, `Alphabetical`, `EntryScoreDesc`), `ZeroWeight` skip emission, and `policy_limits`.
   - `cs-backtest/src/investment/state.rs` *(new, `pub(crate)`)*: Single owner of the step-driven, strictly causal `Portfolio` state machine (`settle_exits`, `size_entries`, `open_or_settle_position`, `book_daily_marks`, `record_eod`, `step_day`, `into_output`) and chronological `SnapshotSchedule`.
   - `cs-backtest/src/investment/mod.rs` *(edited)*: Declares `pub(crate) mod batch_sizing; pub(crate) mod pnl; pub(crate) mod state;`; public exports unchanged.
   - `cs-backtest/src/investment/risk_target.rs` *(edited)*: Keeps `RiskTargetConfig`, `RiskSimulationOutput`, `RiskTargetSimulator` (2D sweep + bisection + summary), delegating `simulate()` directly to `Portfolio` + `SnapshotSchedule` + `pnl::classify_series_mode` + `batch_sizing::policy_limits`; deletes local `OpenPosition`, `BatchSizingContext`, `size_simultaneous_batch`, `scale_unit_pnl_for_history`, `scale_trade_pnl`, `can_use_marks`, and `policy_limits`. (God-file split into `risk_sweep.rs` + `bisection.rs` stays in S03 per `PLAN.md`.)
   - `cs-backtest/src/investment/portfolio_allocator.rs` *(edited)*: Keeps screening, alignment, dependence, weight optimization, `apply_cost_stress_to_snapshot`, and realized metrics, delegating ledger execution directly to `Portfolio` + `SnapshotSchedule`; deletes `OpenPortfolioPosition`, `SleeveLedgerStats`, `simulate_unified_ledger`, `size_sleeve_batch`, `can_use_marks`, `unit_pnl`, and `scale_trade_pnl`. (God-file split and `"sleeve"` → `"strategy"` rename stay in S03 per `PLAN.md`.)
   - `cs-backtest/src/investment/pure_signal.rs` *(edited)*: Replaces its local `unit_net_pnl`, `unit_base_pnl_for_cost_ladder`, `can_use_marks`, `unit_daily_mtm` inline logic, and `series_mode` classifier with calls to `super::pnl`. (Split stays in S03.)

2. **Boundaries and dependency direction (R3, R4):**
   - Zero `Cargo.toml` or crate-graph changes; all edits stay strictly inside `cs-backtest/src/investment/`.
   - Internal dependency direction within `cs-backtest/src/investment/` is strictly acyclic:
     - `error` ← `pnl`
     - `error` ← `batch_sizing`
     - `error`, `pnl`, `batch_sizing` ← `state`
     - `error`, `pnl`, `batch_sizing`, `state` ← `risk_target`
     - `error`, `pnl`, `state`, `pure_signal` ← `portfolio_allocator`
     - `error`, `pnl` ← `pure_signal`
   - Zero vendor, storage, filesystem, env, or CLI dependencies enter any new module.

3. **Interfaces (R5, R7, R8, R11):**
   - **`pnl.rs` (`pub(crate)`):**
     - `pub(crate) struct ScaledTradePnl { pub gross: Decimal, pub costs: Decimal, pub net: Decimal }` (USD total for `contracts` lots).
     - `pub(crate) struct TradeCostOverride<'a> { pub cost_stress: Option<&'a CostStressSpec>, pub cost_calculator: Option<&'a dyn TradingCostCalculator>, pub cost_contexts: Option<&'a BTreeMap<String, (TradingContext, TradingContext)>> }` with `pub(crate) const NONE: TradeCostOverride<'static>`.
     - `pub(crate) fn can_use_marks(snap: &TradeUnitSnapshot, include_hedge_pnl: bool) -> bool` — callers: `state.rs`, `pure_signal.rs`, `pnl::classify_series_mode`.
     - `pub(crate) fn classify_series_mode<'a>(snaps: impl IntoIterator<Item = &'a TradeUnitSnapshot>, include_hedge_pnl: bool) -> CalendarSeriesMode` — callers: `risk_target.rs`, `pure_signal.rs`.
     - `pub(crate) fn unit_net_pnl(snap: &TradeUnitSnapshot, include_hedge_pnl: bool) -> Decimal` — callers: `pnl::scale_trade_pnl`, `pnl::unit_gross_pnl`, `pure_signal.rs`.
     - `pub(crate) fn unit_gross_pnl(snap: &TradeUnitSnapshot, include_hedge_pnl: bool) -> Decimal` — callers: `pnl::scale_trade_pnl`, `pure_signal.rs`.
     - `pub(crate) fn unit_daily_mtm(mark: &DailyMarkSnapshot, include_hedge_pnl: bool) -> Decimal` — callers: `state.rs`, `pure_signal.rs`.
     - `pub(crate) fn scale_trade_pnl(snap: &TradeUnitSnapshot, contracts: u32, include_hedge_pnl: bool, cost_override: &TradeCostOverride<'_>) -> Result<ScaledTradePnl, InvestmentError>` — callers: `state.rs` (for `q >= 1` opened trades and `contracts = 1` causal unit-return history).
   - **`batch_sizing.rs` (`pub(crate)`):**
     - `pub(crate) struct PolicyLimits { pub max_bpr_utilization: f64, pub max_open_risk_pct: Option<f64>, pub assumed_pairwise_corr: f64 }`.
     - `pub(crate) fn policy_limits(policy: &RiskTargetPolicy) -> PolicyLimits` — callers: `state.rs`, `risk_target.rs`.
     - `pub(crate) enum StrategyBudget<'a> { ZeroWeight { allocated_equity: Decimal }, Active { equity: Decimal, available_bpr: Decimal, available_risk_budget: Option<f64>, policy: &'a RiskTargetPolicy, assumed_pairwise_corr: f64 } }`.
     - `pub(crate) struct BatchSizingParams<'a> { pub budget: StrategyBudget<'a>, pub open_count: usize, pub unit_risk_measure: UnitRiskMeasure, pub entry_ordering: EntryOrdering, pub min_capital_floor: Decimal, pub risk_estimator: &'a UnitRiskEstimator, pub sizer: &'a PositionSizer, pub closed_unit_returns: &'a [ClosedUnitReturn] }`.
     - `pub(crate) struct SizedEntry<'a> { pub snapshot: &'a TradeUnitSnapshot, pub decision: SizingDecision, pub risk_estimate: Option<UnitRiskEstimate>, pub unit_min_capital: Option<Decimal>, pub is_entry_clean: bool }`.
     - `pub(crate) fn size_simultaneous_batch<'a>(batch: &[&'a TradeUnitSnapshot], params: BatchSizingParams<'_>) -> Vec<SizedEntry<'a>>` — caller: `state.rs`. (Canonically sorts its own copy by `(symbol, trade_id)` before preparing/sizing.)
   - **`state.rs` (`pub(crate)`):**
     - `pub(crate) struct PortfolioConfig { pub unit_risk_measure: UnitRiskMeasure, pub entry_ordering: EntryOrdering, pub min_capital_floor: Decimal, pub include_hedge_pnl: bool, pub risk_free_rate: f64, pub cost_stress: Option<CostStressSpec> }` with `validate(&self) -> Result<(), InvestmentError>`.
     - `pub(crate) enum EntryBudgetPolicy<'a> { SingleStrategy { policy: &'a RiskTargetPolicy }, WeightedAllocation { active_rebalance: Option<&'a RebalanceWeightRecord>, target_ann_vol: f64, max_bpr_utilization: f64, max_single_trade_bpr_pct: f64, stress_to_sigma_divisor: f64, assumed_pairwise_corr: f64, max_contracts_per_trade: Option<u32> } }`.
     - `pub(crate) struct PlannedStrategyEntry<'a> { pub strategy_id: String, pub sized: SizedEntry<'a> }`.
     - `pub(crate) struct StrategyLedgerStats { pub realized_pnl: Decimal, pub trades_executed: usize, pub trades_skipped_min_lot: usize, pub trades_skipped_bpr: usize }`.
     - `pub(crate) struct PortfolioRunOutput { pub final_equity: Decimal, pub equity_curve: Vec<EquityCurvePoint>, pub sized_trades: Vec<SizedTradeRecord>, pub decisions: Vec<SizingDecision>, pub strategy_stats: BTreeMap<String, StrategyLedgerStats> }`.
     - `pub(crate) struct SnapshotSchedule<'a>` with `from_single_strategy`, `from_strategy_streams`, `dates`, `timestamps_on`, `exits_at`, `entries_at`, `is_single_day`.
     - `pub(crate) struct Portfolio` (owned, lifetime-free per `D-S02-1 = A`):
       - `new(initial_equity: Decimal, strategy_ids: &[&str], config: PortfolioConfig) -> Result<Self, InvestmentError>`
       - `equity(&self) -> Decimal`
       - `settle_exits(&mut self, ts: DateTime<Utc>, exiting_ids: &[String]) -> Result<(), InvestmentError>`
       - `size_entries<'a>(&self, ts: DateTime<Utc>, strategy_batches: &BTreeMap<String, Vec<&'a TradeUnitSnapshot>>, budget_policy: &EntryBudgetPolicy<'_>) -> Result<Vec<PlannedStrategyEntry<'a>>, InvestmentError>`
       - `open_or_settle_position(&mut self, ts: DateTime<Utc>, planned: PlannedStrategyEntry<'_>, cost_override: &TradeCostOverride<'_>) -> Result<(), InvestmentError>`
       - `book_daily_marks(&mut self, date: NaiveDate)`
       - `record_eod(&mut self, date: NaiveDate, force_record: bool) -> Result<(), InvestmentError>`
       - `step_day(&mut self, schedule: &SnapshotSchedule<'_>, date: NaiveDate, budget_policy: &EntryBudgetPolicy<'_>, cost_override: &TradeCostOverride<'_>) -> Result<(), InvestmentError>`
       - `into_output(self) -> PortfolioRunOutput`
     - Every new item is `pub(crate)` and called by production code in `risk_target.rs`, `portfolio_allocator.rs`, or `pure_signal.rs` (zero speculative public APIs, R11).

4. **Error handling (R6):**
   - `Portfolio::new` validates `initial_equity > 0`, non-empty & unique `strategy_ids`, `config.validate()`, and `UnitRiskEstimator::new(config.risk_free_rate)` — invalid portfolios cannot be constructed (R5).
   - Monotonic event clock: `settle_exits`, `size_entries`, and `open_or_settle_position` reject `ts < self.last_event_ts` with `InvestmentError::InvalidInput`. `settle_exits` also rejects settling an open position whose `exit_time > ts` with `InvestmentError::InvalidInput`.
   - Unknown `strategy_id` in `size_entries` or `open_or_settle_position` returns `InvestmentError::InvalidInput` (eliminates the old `.expect("sleeve stats initialized")` panic in `portfolio_allocator.rs:1615`).
   - Duplicate open `trade_id` in `open_or_settle_position` returns `InvestmentError::DuplicateTradeId`.
   - `EntryBudgetPolicy::SingleStrategy` rejects `strategy_batches.len() > 1` with `InvestmentError::InvalidInput`, and calls `validate_policy_and_risk_measure` so incompatible policy/risk-measure pairs cannot slip through direct `Portfolio` calls.
   - All `f64 <-> Decimal` conversions use `money_f64`, `decimal_from_f64`, and `checked_mul`, preserving exact S01 overflow contexts (`"total_avail_bpr"`, `"strategy_avail_bpr"`, `"strategy_weight"`, `"strategy_equity"`).
   - `pnl::scale_trade_pnl` propagates `CostModel` errors on both `q >= 1` trades and `q = 1` causal history (including when `q == 0`).
   - `risk_committed` on `OpenPosition` is `Option<f64>` (never silently substituting `0.0` for missing risk estimates).

5. **Reuse and removal (R1, R2, R9):**
   - Searched workspace with `rg "can_use_marks|unit_net_pnl|unit_pnl|unit_base_pnl|scale_trade_pnl|scale_unit_pnl_for_history|size_simultaneous_batch|size_sleeve_batch|simulate_unified_ledger"` across all crates and `scripts/`.
   - **Reused:** `cs_position::sizing::{PositionSizer, UnitRiskEstimator, entry_hygiene_flags_for_snapshot, compute_entry_min_capital_floor, stress_round_trip_cost_for_contracts, scale_trading_costs_with_calculator, validate_policy_and_risk_measure}`, `cs_backtest::investment::error::{InvestmentError, money_f64, decimal_from_f64}`, `cs_domain::TradingCalendar`.
   - **Deleted in S02 (R2):**
     - `portfolio_allocator.rs`: `OpenPortfolioPosition`, `SleeveLedgerStats`, `simulate_unified_ledger`, `size_sleeve_batch`, `can_use_marks`, `unit_pnl`, `scale_trade_pnl`.
     - `risk_target.rs`: `OpenPosition`, `BatchSizingContext`, `size_simultaneous_batch`, `scale_unit_pnl_for_history`, `scale_trade_pnl`, `can_use_marks` closure, `policy_limits`, inline ledger & event-calendar loop in `simulate()`.
     - `pure_signal.rs`: `unit_net_pnl`, `unit_base_pnl_for_cost_ladder`, `can_use_marks` closure.
   - **Exhaustive handling (R9):** `StrategyBudget`, `EntryBudgetPolicy`, `EntryOrdering`, and `RiskTargetPolicy` are matched exhaustively with zero catch-all `_ =>` arms.

6. **Tests and checks (R12):**
   - Red-phase unit tests written first for `pnl.rs`, `batch_sizing.rs`, and `state.rs` (direct step-by-step `Portfolio` scenarios) + `rg` single-definition checks (failing before old copies are removed, passing after).
   - All existing `risk_target` (15 tests) and `portfolio_allocator` (8 tests) and `pure_signal` tests must pass unchanged.
   - Permanent `scripts/check_arch.sh` guards for single `can_use_marks`/`scale_trade_pnl` definitions and `Decimal::try_from(...).unwrap_or` are scheduled on the final `portfolio/` + `evaluation/` paths in S05 per `SPEC` R5 (`D-S02-3`).

---

## Implementation Plan (Logical Steps)

### Step 1 — Baseline Reference Runs (Before First Edit)
- Run all 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) and save outputs as the "before" baseline for comparison at the end.

### Step 2 — Extract Shared P&L & Mark Helpers (`cs-backtest/src/investment/pnl.rs`)
- **Create:** `cs-backtest/src/investment/pnl.rs` (`pub(crate) mod pnl;` in `cs-backtest/src/investment/mod.rs`).
- **Red-phase tests first:** Add unit tests in `pnl.rs` covering:
  - `can_use_marks` (empty/missing marks, `include_hedge_pnl = true`, `include_hedge_pnl = false` with/without `option_daily_mtm_pnl` and with/without nonzero hedge P&L).
  - `classify_series_mode` (`DailyMtm`, `CohortRealized`, `Mixed`, empty → `CohortRealized`).
  - `unit_net_pnl`, `unit_gross_pnl`, `unit_daily_mtm` with `include_hedge_pnl = true/false`.
  - `scale_trade_pnl`: default linear scaling, `CostStressSpec` scaling (including `CostModel` error when `gross_leg_premium_entry` is `None` and `half_spread_pct > 0`), and `TradingCostCalculator` scaling with `cost_contexts` (verifying `cost_stress` takes precedence over `cost_calculator` and hedged trades don't double-count hedge costs).
- **Implement:** `ScaledTradePnl`, `TradeCostOverride`, `can_use_marks`, `classify_series_mode`, `unit_net_pnl`, `unit_gross_pnl`, `unit_daily_mtm`, `scale_trade_pnl`.
- **Rewire `pure_signal.rs` immediately:** Replace `unit_net_pnl` (`:354`), `unit_base_pnl_for_cost_ladder` (`:365`), `can_use_marks` closure (`:470`), `series_mode` match (`:486-505`), and inline `unit_daily_mtm` (`:514-518`) with calls to `super::pnl::*`. Delete the old copies in `pure_signal.rs`.

### Step 3 — Extract Shared Simultaneous Batch Sizer (`cs-backtest/src/investment/batch_sizing.rs`)
- **Create:** `cs-backtest/src/investment/batch_sizing.rs` (`pub(crate) mod batch_sizing;` in `cs-backtest/src/investment/mod.rs`).
- **Red-phase tests first:** Add unit tests in `batch_sizing.rs` covering:
  - `StrategyBudget::ZeroWeight` emits `ZeroAllocationWeight` for clean entries and `HygieneExcluded` for dirty entries while still returning `unit_min_capital` and `is_entry_clean` for causal history.
  - `EqualSharePreAllocate` Pass 1 + Pass 2 cheapest-`min_capital` water-filling across both BPR and `available_risk_budget` (`Some` and `None`), plus input-row permutation symmetry.
  - `Alphabetical` (canonically sorted by `(symbol, trade_id)` even when caller passes unsorted input) and `EntryScoreDesc` ordering.
  - `policy_limits` across all three `RiskTargetPolicy` variants.
- **Implement:** `PolicyLimits`, `policy_limits`, `StrategyBudget`, `BatchSizingParams`, `SizedEntry`, and `size_simultaneous_batch` (strictly entry-observable via `entry_hygiene_flags_for_snapshot` and `compute_entry_min_capital_floor`; Pass 2 retries `InsufficientBpr` and, when `has_rem_risk`, `MinLotExceedsRiskBudget`).

### Step 4 — Extract Step-Driven Causal `Portfolio` & `SnapshotSchedule` (`cs-backtest/src/investment/state.rs`)
- **Create:** `cs-backtest/src/investment/state.rs` (`pub(crate) mod state;` in `cs-backtest/src/investment/mod.rs`).
- **Red-phase tests first:** Add direct step-by-step unit tests in `state.rs` driving `Portfolio` through `settle_exits` → `size_entries` → `open_or_settle_position` → `book_daily_marks` → `record_eod`:
  1. **Exits-before-entries at identical `ts`:** an exiting position frees BPR and realizes equity at `ts`, allowing a simultaneous entry at the exact same `ts` to size using the freed BPR and updated equity.
  2. **Multi-strategy simultaneous zero-duration permutation symmetry:** two strategies enter at the same `ts`; one has a zero-duration trade (`exit_time == ts`) with huge positive/negative P&L; `size_entries` sizes both strategies against identical pre-entry equity before `open_or_settle_position` settles the zero-duration P&L, yielding identical decisions regardless of strategy order.
  3. **Daily MTM booking & exit telescoping:** multi-day open position books daily MTM marks (updating `equity`, `strategy_stats.realized_pnl`, `peak_equity`, `drawdown_pct`, `bpr_used`) and settles exact residual `scaled_net_pnl - cum_mtm_booked` at `settle_exits`.
  4. **Causal history on skipped trades (`q == 0`):** a clean trade skipped due to low equity still enters `pending_history` and promotes to `closed_by_strategy` on `settle_exits` without mutating `equity` or `open_positions` (and propagates `CostModel` errors under `cost_stress`).
  5. **Fail-loud invariants:** `Portfolio::new` rejects `initial_equity <= 0`, empty/duplicate `strategy_ids`, invalid config; `settle_exits` / `size_entries` / `open_or_settle_position` reject non-monotonic timestamps (`ts < last_event_ts`), premature exit (`pos.exit_time > ts`), unknown `strategy_id`, duplicate open `trade_id`, and `SingleStrategy` with `> 1` strategy batch.
- **Implement:**
  - `PortfolioConfig` (with `validate`), `EntryBudgetPolicy`, `PlannedStrategyEntry`, `StrategyLedgerStats`, `PortfolioRunOutput`, owned `OpenPosition`, `SnapshotSchedule`, and `Portfolio` with `new`, `equity`, `settle_exits`, `size_entries`, `open_or_settle_position`, `book_daily_marks`, `record_eod`, `step_day`, and `into_output`.
  - In `EntryBudgetPolicy::SingleStrategy`: compute `bpr_used` as exact `Decimal`, `open_risk_used = open_positions.values().filter_map(|p| p.risk_committed).sum()`, `total_avail_bpr = decimal_from_f64(..., "total_avail_bpr")?`, `total_avail_risk`, validate policy vs `unit_risk_measure`, and delegate to `batch_sizing::size_simultaneous_batch`.
  - In `EntryBudgetPolicy::WeightedAllocation`: compute `global_bpr_used` and per-strategy `strategy_bpr_used` as exact `Decimal` (converted once via `money_f64`), compute proportional `pool_scale`, compute `strategy_equity = self.equity.checked_mul(decimal_from_f64(w_s, "strategy_weight")?)?`, `strategy_avail_bpr = decimal_from_f64(raw_rem * pool_scale, "strategy_avail_bpr")?`, compute C4 vol overlay `strategy_target_vol` and m3 `strategy_single_bpr_pct`, construct `StrategyBudget::ZeroWeight` vs `StrategyBudget::Active`, and delegate to `batch_sizing::size_simultaneous_batch`.

### Step 5 — Rewire `RiskTargetSimulator::simulate` & Delete Duplicate Ledger Code (`cs-backtest/src/investment/risk_target.rs`)
- Replace the body of `RiskTargetSimulator::simulate` (`risk_target.rs:175-485`) with:
  - `series_mode = pnl::classify_series_mode(snapshots.iter(), config.include_hedge_pnl)`
  - `Portfolio::new(initial_equity, &[SINGLE_STRATEGY_ID], PortfolioConfig { ... })?`
  - `SnapshotSchedule::from_single_strategy(SINGLE_STRATEGY_ID, snapshots)`
  - `EntryBudgetPolicy::SingleStrategy { policy: &config.policy }` and `TradeCostOverride { cost_stress: config.cost_stress.as_ref(), cost_calculator: self.cost_calculator.as_deref(), cost_contexts: self.cost_contexts.as_ref() }`
  - `for &date in schedule.dates() { portfolio.step_day(&schedule, date, &budget, &cost_override)?; }`
  - `let out = portfolio.into_output();` → `summarize_response_point(...)`.
- Update `summarize_response_point` (`risk_target.rs:1135`) to call `super::batch_sizing::policy_limits(policy).max_bpr_utilization`.
- Delete local `OpenPosition`, `BatchSizingContext`, `size_simultaneous_batch`, `scale_unit_pnl_for_history`, `scale_trade_pnl`, `can_use_marks` closure, `policy_limits`, and now-unused imports.
- Verify all existing `risk_target` tests pass without modification.

### Step 6 — Rewire `PortfolioAllocator::allocate` & Delete `simulate_unified_ledger` (`cs-backtest/src/investment/portfolio_allocator.rs`)
- Replace the call to `simulate_unified_ledger` (`portfolio_allocator.rs:489-495`) with a thin helper `run_portfolio_ledger` (or inline ~40 lines) that:
  - Constructs `Portfolio::new(initial_equity, &strategy_id_refs, PortfolioConfig { unit_risk_measure: config.unit_risk_measure, entry_ordering: config.entry_ordering, min_capital_floor: config.pure_signal_config.min_capital_floor, include_hedge_pnl: config.include_hedge_pnl, risk_free_rate: config.risk_free_rate, cost_stress: None })?` (D4: snapshots already cost-stressed upfront via `apply_cost_stress_to_snapshot`).
  - Builds `SnapshotSchedule::from_strategy_streams(...)`.
  - Iterates `for &date in schedule.dates()`:
    - Stamps `rebalance_history[idx].weights` `allocated_equity` on first visit to `idx` using `portfolio.equity().checked_mul(decimal_from_f64(sw.weight, "rebalance_strategy_weight")?)?`.
    - Builds `EntryBudgetPolicy::WeightedAllocation { active_rebalance, ... }`.
    - Calls `portfolio.step_day(&schedule, date, &budget, &TradeCostOverride::NONE)?`.
  - Calls `let out = portfolio.into_output();` and maps `out.strategy_stats` into `Vec<SleeveAttribution>` (without `.expect(...)`, returning typed `InvalidInput` if missing).
- Delete `OpenPortfolioPosition`, `SleeveLedgerStats`, `simulate_unified_ledger`, `size_sleeve_batch`, `can_use_marks`, `unit_pnl`, `scale_trade_pnl`, and now-unused imports.
- Verify all existing `portfolio_allocator` tests pass without modification.

### Step 7 — Single-Definition Audit, Full Verification Gate & Reference Runs
- Run `rg` single-definition checks across `cs-backtest/src/`.
- Run `CARGO_LOCKED=1 CHECK_BASE=f5fbc8da61014e7ec9a7780830bc41fbe9928675 bash scripts/check.sh full`.
- Re-run all 4 reference runs from [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) and confirm bit-for-bit equality with the Step 1 baseline.
- Update session/initiative docs (`S02-extract-step-driven-portfolio-core.md`, `STATUS.md`, `README.md`, `S02-plan.md` `## Implementation Report`) uncommitted.

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT rename** `cs-investment-math`, `cs-domain::investment`, `cs-backtest/src/investment/`, `InvestmentError`, `PureSignalEvaluator`, or `"sleeve"` public types in S02 (all workspace-wide renames belong to S03).
- **Do NOT split** the remaining non-ledger code in `portfolio_allocator.rs` (screening, alignment, dependence, weights, metrics), `risk_target.rs` (2D sweep, bisection, summary), or `pure_signal.rs` (calendar book, cost stress) in S02 (`APP-18` god-file split belongs to S03).
- **Do NOT touch** `cs-backtest/src/engine/` (Path 2 chronological engine wiring belongs to S04).
- **Do NOT touch** `cs-app`, `cs-cli`, `cs-python`, `cs-domain`, `cs-position`, or `scripts/check_arch.sh` (`D-S02-3 = A` defers guard updates to S05).
- **Do NOT modify** `fixtures/demo_golden.txt` or any test expectations in existing `risk_target` / `portfolio_allocator` / `pure_signal` tests.

---

## Verification & Parity Checklist

1. **Targeted unit tests (new + existing):**
   ```bash
   cargo test --locked -p cs-backtest investment::
   ```
   - New red→green unit tests in `pnl::tests`, `batch_sizing::tests`, and `state::tests` pass.
   - All existing `risk_target::tests` (15), `portfolio_allocator::tests` (8), `pure_signal::tests`, and `error::tests` pass unchanged.
2. **Single-definition `rg` checks (`APP-17`):**
   ```bash
   rg -n "fn can_use_marks|let can_use_marks" cs-backtest/src/
   rg -n "fn scale_trade_pnl|fn scale_unit_pnl_for_history" cs-backtest/src/
   rg -n "fn unit_net_pnl|fn unit_pnl|fn unit_base_pnl" cs-backtest/src/
   rg -n "fn size_simultaneous_batch|fn size_sleeve_batch" cs-backtest/src/
   rg -n "fn simulate_unified_ledger" cs-backtest/src/
   ```
   - Expected: exactly 1 match for `can_use_marks` (`pnl.rs`), 1 for `scale_trade_pnl` (`pnl.rs`, 0 for `scale_unit_pnl_for_history`), 1 for `unit_net_pnl` (`pnl.rs`, 0 for `unit_pnl`/`unit_base_pnl`), 1 for `size_simultaneous_batch` (`batch_sizing.rs`, 0 for `size_sleeve_batch`), 0 for `simulate_unified_ledger`.
3. **Executable artifacts:**
   - S02 adds/rewrites no standalone scripts, notebooks, or CLI commands; the 3 hermetic library examples (`price_and_greeks`, `run_backtest`, `run_matrix_and_evaluate`) and `demo_smoke` execute end-to-end inside `scripts/check.sh full`.
4. **Full repository gate:**
   ```bash
   CARGO_LOCKED=1 CHECK_BASE=f5fbc8da61014e7ec9a7780830bc41fbe9928675 bash scripts/check.sh full
   ```
   - `cargo fmt --all -- --check`, `cargo machete`, dependency checks & tests, `api-purity` tests, `check_arch.sh` (0 warnings across all 15 crates, 0 `.unwrap()`, `unwrap_or(0.0) <= 6`), full workspace tests (0 fail, ignored `<= 15`), `experimental-cli`, `demo_smoke`, 3 library examples, `cs-domain` clippy `-D warnings`, and `guard` all pass.
5. **Reference runs ([`CONSTRAINTS.md`](../../../../CONSTRAINTS.md)):**
   - `Demo` (`bash scripts/demo_command.sh`) — **expected movement: none** (exact match to `fixtures/demo_golden.txt`).
   - `Reference config` (`backtest $REF`) — **expected movement: none**.
   - `Attribution, sticky strike` (`backtest $REF --pricing-model sticky-strike --attribution` + `jq`) — **expected movement: none**.
   - `Matrix, all default vehicles` (`matrix $REF`) — **expected movement: none**.

---

## Implementation Report

**Implementer:** Claude Sonnet 5.6, 2026-12-30. `HEAD` equals the Base Commit `f5fbc8d`; every change is uncommitted.

### One deviation from the plan's claim, decided by the owner

The plan (provenance item 2, step 3) says that retrying `MinLotExceedsRiskBudget` only when risk budget remains behaves identically for both callers. **It does not.** Under `BprCapped` a trade that lacks only buying power carries that label, and the old risk simulator retried it. The new test showed this.

Asked during implementation, the owner chose **"Follow the plan's rule"** over keeping the old behaviour. The code follows it, so under `BprCapped` the second pass no longer retries anything. This contradicts this plan's "Numbers Move: none". Entry: [`2026-12-30-bpr-capped-leftover-buying-power-unused.md`](../../../significant-results/2026-12-30-bpr-capped-leftover-buying-power-unused.md) (417 of 528 sweep grid points move).

The session card and `PLAN.md` still say that no numbers move.

### Red phase

The tests of `pnl.rs`, `batch_sizing.rs` and `state.rs` were written first. `cargo test --locked -q -p cs-backtest investment::` failed to compile, with errors such as `cannot find function scale_trade_pnl`, `cannot find type Portfolio` and `cannot find type StrategyBudget`. This shows the items did not exist; it does not show a behaviour failing.

On the first green run two new tests failed: the second-pass test (above, `left: [("a", 0), ("b", 2)]`) and a cost-stress test that asked for an error at zero contracts, which was a mistake in the test (now one contract).

### Files

- Shared P&L and marks: new `investment/pnl.rs`; old copies removed from `pure_signal.rs`.
- Batch sizer: new `investment/batch_sizing.rs`.
- Ledger and schedule: new `investment/state.rs`.
- Callers: `risk_target.rs`, `portfolio_allocator.rs` (`simulate_unified_ledger` is replaced by `run_portfolio_ledger`), `mod.rs`.
- Existing tests: assertions unchanged. Three test modules gained `use` lines that they used to receive through `use super::*`.
- Docs: `STATUS.md`, the session card, this plan, the significant-result entry and its index line.

### Verification

- `cargo test --locked -p cs-backtest investment::`: 46 passed.
- Single-definition `rg` checks: one definition each of `can_use_marks`, `scale_trade_pnl`, `unit_net_pnl`, `size_simultaneous_batch`; none of `size_sleeve_batch`, `simulate_unified_ledger`. (`unit_pnl_respects_the_hedge_switch` is a test name that matches the `unit_pnl` pattern.)
- `CARGO_LOCKED=1 CHECK_BASE=f5fbc8da61014e7ec9a7780830bc41fbe9928675 bash scripts/check.sh full`: exit 0; 1058 tests passed, 0 failed, 14 ignored.
- Reference runs, before and after: Demo (equal to `fixtures/demo_golden.txt`), Reference config and Matrix identical from `Results:` down; Attribution identical except the output path, and its `jq` totals identical.
- Extra parity against a build of `f5fbc8d` on one real matrix (the reference runs do not call the changed code): `evaluate`, all `fixed-fractional` and `target-vol` sweeps (hedged and `--option-only`) and 40 `allocate` runs (5 policies, 2 cadences, 2 equities, hedged and option-only; 1424 trades) identical as sorted JSON. `target-vol` with `max-loss` is rejected by both builds. `bpr-capped` sweeps differ (above).

### Significant results

[`2026-12-30-bpr-capped-leftover-buying-power-unused.md`](../../../significant-results/2026-12-30-bpr-capped-leftover-buying-power-unused.md)

### Checks not run

None.

### Out-of-scope observations

- The sizer labels a buying-power shortfall under `BprCapped` as `MinLotExceedsRiskBudget`, so `skip_rate_min_lot_pct` and `binding_regime` report a risk limit where the limit is capital. It predates this session.
- The second-pass test with `Some` risk budget under `BprCapped` is a combination that no production caller builds.
- `WeightedAllocation` now sums buying power as `Decimal` before converting to `f64` (as the plan says); no difference showed in the 40 `allocate` runs.

### Fix pass after `NEEDS FIXES` (2026-12-30)

**Implementer:** Claude Sonnet 5.6. `HEAD` still equals the Base Commit; everything is uncommitted.

- **Blocking 1:** `PortfolioConfig.cost_stress` is removed. `open_or_settle_position` now rejects a malformed `TradeCostOverride.cost_stress`.
- **Blocking 2:** both budget policies go through `validate_budget_policy` (bounds and risk-measure pairing). The same-instant test now uses `BsStressLoss`.
- **Blocking 3:** the second lookup and its `unwrap_or(0.0)` are gone. Only the 2 earlier sites remain.
- **Blocking 4:** `README.md`, `STATUS.md`, the session card and this header are updated.
- **Test improvement:** the synthetic second-pass test is replaced by a `FixedFractionalRisk` test (both retry reasons, input order) and a `BprCapped` non-retry test.
- **Red phase:** `invalid_portfolios_and_out_of_order_events_fail` failed on the invalid `SingleStrategy` policy before the fix. The two sizing tests passed at once because they pin existing behaviour.
- **Verification:** `investment::` 47 passed. `scripts/check.sh full` exit 0, 1059 passed, 0 failed, 14 ignored. The 4 reference runs equal the recorded "before". Against the outputs saved by the first pass: 40 of 40 `allocate` runs (they need `--target-vol 0.15 --diagnostic-all`), 8 sweeps and `evaluate` are identical as sorted JSON.
- **Checks not run:** none.

---

## Validation Report

- **Validator:** Gemini Neon (High) — 2026-12-30 (Pass 2 re-validation after fix pass)
- **Verdict:** `PASS`
- **Git / Uncommitted Status:** Confirmed `HEAD` equals `Base Commit` (`f5fbc8da61014e7ec9a7780830bc41fbe9928675`) on branch `refactor/sizing-and-allocation-architecture`, and all changes remain uncommitted (`8` modified files + `6` untracked files).

### Resolution of Pass 1 Blocking Issues & Non-Blocking Improvement

1. **Blocking 1 (`PortfolioConfig.cost_stress` dead field — R1/R7/R11) — Resolved:** Removed `cost_stress` from `PortfolioConfig` ([`state.rs:24-30`](../../../../cs-backtest/src/investment/state.rs#L24-L30)), `PortfolioConfig::validate`, `risk_target.rs`, `portfolio_allocator.rs`, and `state.rs` tests. `TradeCostOverride` ([`pnl.rs:24-27`](../../../../cs-backtest/src/investment/pnl.rs#L24-L27)) is now the single owner of cost overrides, and `open_or_settle_position` ([`state.rs:519-526`](../../../../cs-backtest/src/investment/state.rs#L519-L526)) rejects malformed `CostStressSpec` values with `InvestmentError::InvalidConfig` (pinned by [`state.rs:990-1012`](../../../../cs-backtest/src/investment/state.rs#L990-L1012)).
2. **Blocking 2 (Unvalidated `EntryBudgetPolicy` — R5/R8) — Resolved:** Both `EntryBudgetPolicy::SingleStrategy` ([`state.rs:460`](../../../../cs-backtest/src/investment/state.rs#L460)) and `EntryBudgetPolicy::WeightedAllocation` ([`state.rs:344-352`](../../../../cs-backtest/src/investment/state.rs#L344-L352)) now call `validate_budget_policy` ([`state.rs:444-448`](../../../../cs-backtest/src/investment/state.rs#L444-L448)), enforcing both `policy.validate()` and `validate_policy_and_risk_measure`. `same_instant_strategies_size_before_any_zero_duration_pnl` ([`state.rs:860-863`](../../../../cs-backtest/src/investment/state.rs#L860-L863)) now uses `UnitRiskMeasure::BsStressLoss`, and negative tests in [`state.rs:956-988`](../../../../cs-backtest/src/investment/state.rs#L956-L988) cover invalid `SingleStrategy` policies, invalid `WeightedAllocation` parameters, and incompatible `MaxLossOrMargin`.
3. **Blocking 3 (Unnecessary `.unwrap_or(0.0)` in `state.rs` — R6) — Resolved:** Replaced the redundant map lookup + `.unwrap_or(0.0)` with a pre-sized `Vec` zipped directly with `strategy_batches` ([`state.rs:370-389`](../../../../cs-backtest/src/investment/state.rs#L370-L389)). Workspace production `unwrap_or(0.0)` is now down from `6` to the `2` pre-existing sites (`portfolio_allocator.rs:781` and `cs-domain/src/hedging/metrics.rs:94`).
4. **Blocking 4 (Initiative doc sync) — Resolved:** [`STATUS.md`](../STATUS.md#L7) links [`2026-12-30-bpr-capped-leftover-buying-power-unused.md`](../../../significant-results/2026-12-30-bpr-capped-leftover-buying-power-unused.md); [`README.md`](../README.md#L5) reflects `S02 implemented (uncommitted, awaiting validation)`; [`S02-extract-step-driven-portfolio-core.md`](S02-extract-step-driven-portfolio-core.md#L40) and [`S02-plan.md`](S02-plan.md#L8) record the owner-decided `bpr-capped` movement and link the significant-result entry. Zero broken relative links across all initiative, significant-result, and review-note docs.
5. **Non-Blocking Improvement (Realistic Pass 2 test coverage) — Resolved:** [`batch_sizing.rs:394-441`](../../../../cs-backtest/src/investment/batch_sizing.rs#L394-L441) replaces the synthetic `BprCapped`+risk test with a `FixedFractionalRisk` cheapest-`min_capital` water-filling & input-order symmetry test (covering both `InsufficientBpr` and `MinLotExceedsRiskBudget`) plus a dedicated `BprCapped` non-retry pin.

### Audit Checklist

- **Owner Decisions (`D1`–`D4`, `D-S02-1`–`D-S02-3`):** All 7 locked decisions implemented faithfully (`Portfolio` owned/lifetime-free in `pub(crate) mod state`, single `pnl::scale_trade_pnl`, strictly entry-only hygiene/margin in `batch_sizing.rs`, final S03 plain names inside new modules, `check_arch.sh` guard updates deferred to S05 while production `unwrap_or(0.0)` dropped from `6` to `2`).
- **Spec Rules (`SPEC-sizing-and-allocation-architecture.md` R2) & Single Definitions:** Verified via `rg` across `cs-backtest/src/`: exactly `1` definition each of `can_use_marks` (`pnl.rs:39`), `scale_trade_pnl` (`pnl.rs:99`), `unit_net_pnl` (`pnl.rs:74`), and `size_simultaneous_batch` (`batch_sizing.rs:125`); `0` occurrences of `scale_unit_pnl_for_history`, `unit_pnl` (except test fn name `unit_pnl_respects_the_hedge_switch`), `unit_base_pnl`, `size_sleeve_batch`, and `simulate_unified_ledger`.
- **Guards / Existing Tests / Scope:** Zero new suppressions/skips/stubs (`guard: ok`). Existing assertions in `risk_target.rs`, `portfolio_allocator.rs`, and `pure_signal.rs` are untouched. Scope strictly held to `cs-backtest/src/investment/` and `work/`.
- **Parity & Significant Results:** All 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) independently re-run and confirmed identical to `f5fbc8d`. Significant-result entry [`2026-12-30-bpr-capped-leftover-buying-power-unused.md`](../../../significant-results/2026-12-30-bpr-capped-leftover-buying-power-unused.md) and its index line in [`work/significant-results/README.md`](../../../significant-results/README.md) confirmed accurate (numbers and cause independently reproduced in Pass 1; Pass 2 edits touch no valid-run math).
- **Docs & Links:** Zero broken relative markdown links verified across all 8 modified/created docs.

### `clean-design` Checklist

| Rule | Answer | Evidence (`file:line`) |
|---|---|---|
| R1 | **yes** | Every extracted concept has a single definition (`rg` across `cs-backtest/src/`): `can_use_marks` ([`pnl.rs:39`](../../../../cs-backtest/src/investment/pnl.rs#L39)), `classify_series_mode` ([`pnl.rs:54`](../../../../cs-backtest/src/investment/pnl.rs#L54)), `unit_net_pnl` ([`pnl.rs:74`](../../../../cs-backtest/src/investment/pnl.rs#L74)), `unit_gross_pnl` ([`pnl.rs:83`](../../../../cs-backtest/src/investment/pnl.rs#L83)), `unit_daily_mtm` ([`pnl.rs:91`](../../../../cs-backtest/src/investment/pnl.rs#L91)), `scale_trade_pnl` ([`pnl.rs:99`](../../../../cs-backtest/src/investment/pnl.rs#L99)), `TradeCostOverride` ([`pnl.rs:24-27`](../../../../cs-backtest/src/investment/pnl.rs#L24-L27)), `policy_limits` ([`batch_sizing.rs:21`](../../../../cs-backtest/src/investment/batch_sizing.rs#L21)), `size_simultaneous_batch` ([`batch_sizing.rs:125`](../../../../cs-backtest/src/investment/batch_sizing.rs#L125)), `Portfolio` ([`state.rs:195`](../../../../cs-backtest/src/investment/state.rs#L195)). |
| R2 | **yes** | All replaced duplicates deleted in the same change: `OpenPortfolioPosition`, `SleeveLedgerStats`, `simulate_unified_ledger`, `size_sleeve_batch`, `can_use_marks`, `unit_pnl`, `scale_trade_pnl` removed from `portfolio_allocator.rs`; `OpenPosition`, `BatchSizingContext`, `size_simultaneous_batch`, `scale_unit_pnl_for_history`, `scale_trade_pnl`, `can_use_marks`, `policy_limits` removed from `risk_target.rs`; `unit_net_pnl`, `unit_base_pnl_for_cost_ladder`, `can_use_marks`, inline MTM/series-mode removed from `pure_signal.rs`. |
| R3 | **n/a** | No CLI, binding, script, or notebook entry points changed. |
| R4 | **yes** | Zero `Cargo.toml` changes; new modules [`pnl.rs`](../../../../cs-backtest/src/investment/pnl.rs), [`batch_sizing.rs`](../../../../cs-backtest/src/investment/batch_sizing.rs), and [`state.rs`](../../../../cs-backtest/src/investment/state.rs) depend only inward on `cs_domain`, `cs_position`, `rust_decimal`, `chrono`, and sibling `error`/`pnl`/`batch_sizing` (acyclic); `check_dependencies.py` passes `4/4`. |
| R5 | **yes** | `Portfolio::new` ([`state.rs:211-248`](../../../../cs-backtest/src/investment/state.rs#L211-L248)) validates initial equity, non-empty unique strategy IDs, `PortfolioConfig::validate` ([`state.rs:32-49`](../../../../cs-backtest/src/investment/state.rs#L32-L49)), and `UnitRiskEstimator::new`; `size_entries` validates both `SingleStrategy` ([`state.rs:460`](../../../../cs-backtest/src/investment/state.rs#L460)) and `WeightedAllocation` ([`state.rs:344-352`](../../../../cs-backtest/src/investment/state.rs#L344-L352)) via `validate_budget_policy` ([`state.rs:444-448`](../../../../cs-backtest/src/investment/state.rs#L444-L448)); `open_or_settle_position` validates `TradeCostOverride.cost_stress` ([`state.rs:519-526`](../../../../cs-backtest/src/investment/state.rs#L519-L526)); units are explicit in types/names (`Decimal` USD, `contracts: u32`, `_pct`, `_ann_vol`). |
| R6 | **yes** | Zero `.unwrap_or(0.0)` in new production code (`state.rs:370-389` zips `raw_rem` directly; workspace production `unwrap_or(0.0)` is `2`, both pre-existing); monotonic clock, premature exit, unknown strategy, duplicate open trade ID, invalid policy/config, numeric overflow (`money_f64`/`decimal_from_f64`/`checked_mul`), and `CostModel` errors (including `q == 0` causal history) propagate as typed `InvestmentError`; `risk_committed` is `Option<f64>` ([`state.rs:94`](../../../../cs-backtest/src/investment/state.rs#L94)). |
| R7 | **yes** | Dead `PortfolioConfig.cost_stress` removed; every field on `PortfolioConfig` ([`state.rs:24-30`](../../../../cs-backtest/src/investment/state.rs#L24-L30)), `TradeCostOverride` ([`pnl.rs:24-27`](../../../../cs-backtest/src/investment/pnl.rs#L24-L27)), `EntryBudgetPolicy` ([`state.rs:53-65`](../../../../cs-backtest/src/investment/state.rs#L53-L65)), and `BatchSizingParams` ([`batch_sizing.rs:60-69`](../../../../cs-backtest/src/investment/batch_sizing.rs#L60-L69)) has its stated effect or fails validation. |
| R8 | **yes** | Both `EntryBudgetPolicy::SingleStrategy` ([`state.rs:460`](../../../../cs-backtest/src/investment/state.rs#L460)) and `EntryBudgetPolicy::WeightedAllocation` ([`state.rs:344-352`](../../../../cs-backtest/src/investment/state.rs#L344-L352)) enforce the same `validate_budget_policy` contract and drive the same `size_simultaneous_batch` and `Portfolio` lifecycle methods. |
| R9 | **yes** | Exhaustive matching with zero catch-all `_ =>` arms on `RiskTargetPolicy` ([`batch_sizing.rs:21-40`](../../../../cs-backtest/src/investment/batch_sizing.rs#L21-L40)), `StrategyBudget` ([`batch_sizing.rs:157-293`](../../../../cs-backtest/src/investment/batch_sizing.rs#L157-L293)), `EntryOrdering` ([`batch_sizing.rs:208-292`](../../../../cs-backtest/src/investment/batch_sizing.rs#L208-L292)), `EntryBudgetPolicy` ([`state.rs:334-441`](../../../../cs-backtest/src/investment/state.rs#L334-L441)), and `SkipReason` ([`state.rs:604-613`](../../../../cs-backtest/src/investment/state.rs#L604-L613)). |
| R10 | **yes** | `pnl.rs`: unit/scaled trade P&L and daily-mark eligibility; `batch_sizing.rs`: simultaneous-entry candidate preparation and ordering-based lot sizing; `state.rs`: step-driven causal `Portfolio` ledger and chronological `SnapshotSchedule`. (Remaining god-file splits in `risk_target.rs`, `portfolio_allocator.rs`, and `pure_signal.rs` are assigned to S03.) |
| R11 | **yes** | All new modules (`batch_sizing`, `pnl`, `state`) are `pub(crate)` ([`mod.rs:3-9`](../../../../cs-backtest/src/investment/mod.rs#L3-L9)); every new item has a production caller in `risk_target.rs`, `portfolio_allocator.rs`, `pure_signal.rs`, or `state.rs`; `cargo machete` reports zero unused dependencies. |
| R12 | **yes** | New unit tests for `pnl`, `batch_sizing` (including realistic `FixedFractionalRisk` cheapest-first Pass 2 water-filling and `BprCapped` non-retry pin), and `state` (including invalid policy/cost-stress negative tests, red-phase verified before fix) pass (`47 passed`), and `scripts/check.sh full` fails closed and passes. |

### Independent Verification Re-Run (Pass 2)

- `cargo test --locked -p cs-backtest investment::`: **47 passed, 0 failed, 0 ignored**.
- Single-definition `rg` audit across `cs-backtest/src/`: confirmed 1 definition each for `can_use_marks` (`pnl.rs:39`), `scale_trade_pnl` (`pnl.rs:99`), `unit_net_pnl` (`pnl.rs:74`), `size_simultaneous_batch` (`batch_sizing.rs:125`); 0 for `scale_unit_pnl_for_history`, `size_sleeve_batch`, `simulate_unified_ledger`.
- Production `unwrap_or(0.0)` grep across `cs-backtest/src/` & `cs-domain/src/`: **2 pre-existing sites only** (`cs-backtest/src/investment/portfolio_allocator.rs:781`, `cs-domain/src/hedging/metrics.rs:94`).
- Relative markdown link check across all 8 modified/created docs: `BROKEN: []`.
- `CARGO_LOCKED=1 CHECK_BASE=f5fbc8da61014e7ec9a7780830bc41fbe9928675 bash scripts/check.sh full`: **exit 0** — `cargo fmt --check`, `cargo machete`, `test_check_dependencies.py` (17/17), `api-purity` (5/5), `check_arch.sh` (0 warnings across all 15 crates including `cs-python`, 0 `.unwrap()`, `unwrap_or(0.0) <= 6`), workspace tests (**43 suites, 934 passed, 0 failed, 14 ignored**, ceiling 15), `experimental-cli` (116 passed), `demo_smoke` (4 passed), `library_examples: ok`, `cs-domain` clippy `-D warnings`, `guard: ok`.
- **Reference Runs (Independently Re-Run in Pass 2, Zero Movement vs. `f5fbc8d`):**
  - **Demo (`bash scripts/demo_command.sh`):** exact match to `fixtures/demo_golden.txt` (`Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return -6.45%`, `total_basis $1536.00 (1/1)`, `Mean Daily Return -1.1043%`).
  - **Reference config (`configs/reference.toml`, 2025-07-21..2025-07-25, 10 symbols):** `Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Total P&L (with hedge) $66.55`, `Mean Return -11.00%`, `Std Dev 93.70%`, `Sharpe -0.12`, `Profit Factor 1.11`, `total_basis $1969.85 (8/8)`, `Daily-Normalized Sharpe -1.37`, `Mean Daily Return -4.1027%`.
  - **Attribution, sticky strike:** `Total P&L (with hedge) $60.82`, `Mean Return -11.27%`, `Std Dev 93.49%`, `Sharpe -0.12`, `Profit Factor 1.10`, `total_basis $1974.70 (8/8)`, `Daily-Normalized Sharpe -1.43`, `Mean Daily Return -4.2822%`; `jq` totals: `total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`.
  - **Matrix, all default vehicles (11 vehicles):** `Opportunities: 99 | Executed: 91 | Dropped: 8`; all 11 vehicle totals unchanged (`straddle-long $-3034.08`, `straddle-short $3016.00`, `strangle-long $-1268.29`, `strangle-short $1268.29`, `butterfly-call-long $897.90`, `iron-butterfly-short $824.38`, `vertical-call-long $-1301.84`, `vertical-put-long $453.22`, `calendar-call $66.55`, `calendar-put $-23.91`, `calendar-straddle $1036.34`).

### Disposition of Implementer Deviations & Out-of-Scope Observations

1. **Owner-decided `BprCapped` Pass 2 rule change (`batch_sizing.rs:254-264`):** **Accepted** — owner explicitly chose "Follow the plan's rule" during implementation, significant-result entry accurately records the shift and root cause, and all initiative docs are synced.
2. **`BprCapped` mislabels buying-power shortfalls as `MinLotExceedsRiskBudget` in `cs-position/src/sizing/position_sizer.rs:190-198`:** **Approved as out of scope** — tracked in open provisional note below.
3. **`WeightedAllocation` summing BPR as `Decimal` before converting to `f64`:** **Approved** — matches plan Step 4 and eliminates drift.

### Checks Still Not Run

None.

### Provisional Review Notes Logged

- [`work/review/2026-12-30/bpr-capped-skip-reason-mislabeled-as-risk-budget.md`](../../../review/2026-12-30/bpr-capped-skip-reason-mislabeled-as-risk-budget.md) (`**State:** Open`) — tracks the pre-existing `cs-position/src/sizing/position_sizer.rs:190-198` bug where `BprCapped` labels buying-power shortfalls as `SkipReason::MinLotExceedsRiskBudget`.
