# S04 Plan: Wire Causal `Portfolio` Directly into the Trading Engine (Path 2)

- **Session Card:** [`S04-wire-portfolio-into-engine.md`](S04-wire-portfolio-into-engine.md)
- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) (R4)
- **State:** `Committed`
- **Target Branch:** `refactor/sizing-and-allocation-architecture`
- **Base Commit:** `25b10853032445adeefa254ca57aef58a7338136`
- **Pre-existing Planner Doc Edits:** Added a 1-bullet downstream reminder in [`S05-cli-wiring-guards-and-doc-closeout.md`](S05-cli-wiring-guards-and-doc-closeout.md) so S05 surfaces `unresolved_exits` / `trades_unresolved_exit` in `cs-app` / `cs-cli` and artifacts (`D-S04-4`).
- **Numbers Move:** None expected (1-contract `BacktestUseCase::execute` and `execute_vehicle_matrix`, `fixtures/demo_golden.txt`, and all 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) stay bit-identical; `execute_portfolio` / `execute_signal_portfolio` are new opt-in chronological execution modes).
- **Role Tracker:**
  - **Planner:** Gemini Neon (High) — 2026-12-31
  - **Implementer:** Claude Sonnet 5.6 — 2026-12-31
  - **Validator:** Gemini Neon (High) — 2026-12-31 (Pass 1: `NEEDS FIXES`; Pass 2: `PASS`)

---

## Owner Decisions

### Spec-Level Decisions (Locked 2026-12-30 in [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md))

| ID | Topic | Locked Choice | Status |
|---|---|---|---|
| **D1** | Engine vs. portfolio/sizing boundary (ADR-0014) | **Path 2 (Unified Causal Engine):** One trading engine (backtest = historical feed, live = live feed). Wire the step-driven causal `Portfolio` directly into `cs-backtest/src/engine/` for chronological portfolio execution, while offline sweeps (`risk-sweep`, `allocate`) drive the exact same `Portfolio` on cached snapshots. | Locked |
| **D2** | Naming | Plain workspace naming (`cs-portfolio-math`, `cs-domain::portfolio`, `cs-backtest::{portfolio,evaluation}`, `strategy` types) — completed in S03. | Locked |
| **D3** | Ex-post vs. entry-only hygiene flags | Offline `SignalEvaluator` uses ex-post `hygiene_flags_for_snapshot`; causal `Portfolio` uses strictly entry-observable `entry_hygiene_flags_for_snapshot`. | Locked |
| **D4** | Cost-stress scaling in shared `pnl` helpers | Single `scale_trade_pnl` helper in `cs-backtest/src/portfolio/pnl.rs` propagating `CostModel` errors loudly. | Locked |

### Session-Local Decisions (Locked by Owner 2026-12-31)

Owner reply verbatim: *"2 a and b. 3. do not chase parity. gear towards what makes sense and is reusable and simple and correct. 4. depends: if entry dont oopen position. is exit: record and dont ignore. include in all downstream workflow. 1. ok with recommendation."*

| ID | Topic | Locked Decision | Status |
|---|---|---|---|
| **D-S04-1** | `CausalRollingVol` history when a clean entry candidate sizes to `q == 0` | **Option A:** When `matches!(unit_risk_measure, UnitRiskMeasure::CausalRollingVol { .. })` and a clean candidate sizes to `q == 0`, simulate its 1-contract shadow lifecycle to register its `ClosedUnitReturn` in `Portfolio::pending_history` (released at `exit_time`) without opening a position, mutating equity/BPR, or adding to `sized_trades`. Under `BsStressLoss` and `MaxLossOrMargin`, skip lifecycle simulation completely for `q == 0` (zero exit IO). | Locked |
| **D-S04-2** | Public API shape of `BacktestUseCase::execute_portfolio` | **Options A + B:** Expose BOTH: (1) the unified chronological API `BacktestUseCase::execute_portfolio(&self, strategies: &[PortfolioStrategyStream], config: &PortfolioExecutionConfig) -> Result<PortfolioBacktestResult, BacktestError>` supporting both `SingleStrategy` and `WeightedAllocation` (`rebalance_history`) through one chronological loop; AND (2) the ergonomic single-strategy entry point `BacktestUseCase::execute_signal_portfolio(&self, signal: &SignalSpec, vehicles: &[VehicleSpec], initial_equity: Decimal, config: &RiskTargetConfig) -> Result<PortfolioBacktestResult, BacktestError>` constructing a validated single-strategy stream + `PortfolioExecutionConfig::from_risk_target` and executing the exact same chronological engine path. | Locked |
| **D-S04-3** | Entry-time initial hedge margin (`entry_hedge_cap`) when delta hedging is enabled | **Pure, simple, reusable entry option margin (do not chase parity):** Keep `entry_snapshot_from_prepared` pure and synchronous — compute `entry_initial_margin` from entry option margin (`capital_required_per_contract`) with `entry_hedge_cap = 0` and do **not** modify `cs-position/src/hedging/engine.rs` or run an async hedging pre-pass before sizing. Engine-vs-Replay parity holds cleanly on unhedged and delta-neutral entries without contorting hedging just to chase Replay parity on non-zero entry-hedge margin. | Locked |
| **D-S04-4** | Non-fatal entry vs. exit failures | **Distinguish entry vs. exit; record exit failures through all downstream workflows:** (1) **Entry-phase failure** (missing market data, rule rejection, entry pricing/validation drop): record in `dropped_events`, never enter `Portfolio`, do not open a position. (2) **Exit-phase failure after `q > 0`** (missing exit quote, hedge failure during holding period): do **not** ignore it and do **not** fabricate `$0` P&L as a settled `SizedTradeRecord`. Hold the position in `Portfolio` as an unresolved open position reserving `capital_committed` and `risk_committed` until `scheduled_exit_time` (preventing double-spent BPR across overlapping entries), then release BPR at `scheduled_exit_time` with zero fabricated P&L; keep the `SizingDecision` in `decisions`; record an explicit `UnresolvedExitRecord` in `Portfolio::unresolved_exits` and `PortfolioBacktestResult::unresolved_exits`; and propagate `trades_unresolved_exit: usize` on `StrategyLedgerStats`, `StrategyAttribution` (`#[serde(default)]`), and `RiskResponsePoint` (`#[serde(default)]`) so every downstream workflow (metrics, attributions, serialization, and S05 CLI/app reporting) carries it explicitly. Fatal `ReadFailure` always aborts immediately (`Err(BacktestError::DataRead(rf))`). | Locked |

---

## Finding Provenance & Phase 0 Discovery

### Provenance Table

| Item / Finding | Origin | Crate / Module | Live Status (Verified 2026-12-31 at `25b1085`) |
|---|---|---|---|
| **F6 — Engine Architecture Gap (Path 2 / `D1`)** | [`AUDIT-sizing-and-allocation-architecture.md`](../audits/AUDIT-sizing-and-allocation-architecture.md) §2 F6; [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) §3 R4; [`ADR-0014`](../../../../docs/adr/0014-unified-engine-and-portfolio-boundary.md) | `cs-backtest/src/engine/matrix/event_execution.rs`, `cs-backtest/src/engine/matrix/mod.rs`, `cs-backtest/src/portfolio/state.rs` | Confirmed live: `EventExecutionContext::execute_event_across_vehicles` (`event_execution.rs:42-336`) couples entry preparation & pricing directly to `simulate_and_finalize_trade`; `BacktestUseCase` has no chronological portfolio execution mode; `Portfolio::size_entries` still accepts full `&TradeUnitSnapshot` (which carries exit-derived fields). |
| **Entry-only causality type boundary** | Phase 0 audit of `cs-backtest/src/portfolio/{state,batch_sizing}.rs` and `cs-position/src/sizing/{unit_risk,position_sizer}.rs` | `cs-domain/src/portfolio/common.rs`, `cs-position/src/sizing/`, `cs-backtest/src/portfolio/` | Confirmed live: `size_entries`, `size_simultaneous_batch`, `entry_hygiene_flags_for_snapshot`, `compute_entry_min_capital_floor`, `UnitRiskEstimator::estimate_from_snapshot`, and `PositionSizer::decide` only read 15 strictly entry-observable fields, yet accept `&TradeUnitSnapshot`. Introducing `EntryUnitSnapshot` enforces entry-only causality at compile time without fake zero-P&L snapshots. |
| **Entry option margin & BS stress-loss single ownership** | Phase 0 audit of `cs-position/src/settlement/structured_trade_impl.rs:64` & `cs-position/src/sizing/unit_risk.rs:365,482-534` | `cs-position/src/settlement/`, `cs-position/src/sizing/` | Confirmed live: `capital_required_per_contract` is private in `structured_trade_impl.rs`; `entry_opt_margin` and `compute_bs_stress_from_result` live only inside `unit_snapshot_from_structured_result`. Sharing them via `pub(crate)` helpers gives one pure, synchronous owner for entry option margin and BS stress loss (`D-S04-3`). |
| **Downstream unresolved-exit propagation (`D-S04-4`)** | Phase 0 audit of `StrategyAttribution` (`cs-domain/src/portfolio/allocation.rs:196`), `RiskResponsePoint` (`cs-domain/src/portfolio/risk_target.rs:326`), `allocator.rs:588`, `metrics.rs:173` | `cs-domain/src/portfolio/`, `cs-backtest/src/portfolio/`, `cs-backtest/src/engine/` | Confirmed live: each struct has exactly ONE constructor in the workspace (`allocator.rs:588` and `metrics.rs:173`). Adding `UnresolvedExitRecord` (in `cs-domain::portfolio::risk_target`) and `#[serde(default)] pub trades_unresolved_exit: usize` on `StrategyAttribution` and `RiskResponsePoint` propagates unresolved exits cleanly to all downstream consumers with zero breaking serde changes. |
| **Shared `RebalanceWeightRecord` equity stamping & `StrategyAttribution` builder** | Phase 0 audit of `cs-backtest/src/portfolio/allocator.rs:549-560,582-598` | `cs-backtest/src/portfolio/{allocator,weights,metrics}.rs` | Confirmed live: `run_portfolio_ledger` stamps live equity into `rebalance_history` on first visit and builds `Vec<StrategyAttribution>` from `out.strategy_stats`. Extracting both into `weights.rs` and `metrics.rs` lets `execute_portfolio` reuse them with zero duplication (`clean-design` R1). |
| **Repo guard caps verified** | `CONSTRAINTS.md` & `scripts/check_arch.sh` | Workspace-wide | Verified live: production `Result<_, String>` count is **`72 / 72`** (at exact cap — new validation in S04 MUST return a typed error, never `Result<_, String>`); production `.unwrap()` is `0`; `cs-backtest/src/engine/{backtest_use_case,runner,matrix}/*.rs` files must each stay `<= 600` LOC; `cs-domain/src/lib.rs` must have zero `pub use portfolio::*`; `cs-domain/src/portfolio/common.rs` must stay acyclic (zero references to `pure_signal`, `risk_target`, `allocation`). |

### Exact `file:line` Inventory & Verified Caller Counts (at `25b1085`)

1. **`cs-domain/src/portfolio/`:**
   - `common.rs` (507 LOC): Add `EntrySnapshotError` (typed `thiserror::Error` — adds 0 `Result<_, String>` lines), `EntryUnitSnapshot` with `validate(&self) -> Result<(), EntrySnapshotError>`, and `TradeUnitSnapshot::to_entry_snapshot(&self) -> EntryUnitSnapshot`.
   - `risk_target.rs` (494 LOC): Add `UnresolvedExitRecord` (`strategy_id`, `trade_id`, `symbol`, `vehicle_id`, `entry_time`, `scheduled_exit_time`, `decision: SizingDecision`, `capital_committed: Decimal`, `reason: String`, `details: Option<String>`, `phase: String`) and add `#[serde(default)] pub trades_unresolved_exit: usize` to `RiskResponsePoint` (`:326`).
   - `allocation.rs` (330 LOC): Add `#[serde(default)] pub trades_unresolved_exit: usize` to `StrategyAttribution` (`:196`).
   - `mod.rs` (28 LOC): Re-export `EntrySnapshotError`, `EntryUnitSnapshot`, and `UnresolvedExitRecord`. (Keep `cs-domain/src/lib.rs` untouched and `common → pure_signal → risk_target → allocation` strictly acyclic.)
2. **`cs-position/src/settlement/structured_trade_impl.rs:64`:**
   - Promote `fn capital_required_per_contract(...)` to `pub(crate) fn capital_required_per_contract(...)`.
   - *(Note: `cs-position/src/hedging/engine.rs` is NOT modified per `D-S04-3`.)*
3. **`cs-position/src/sizing/unit_risk.rs`, `position_sizer.rs`, `mod.rs`:**
   - Verified workspace callers of `compute_entry_min_capital_floor`, `entry_hygiene_flags_for_snapshot`, `UnitRiskEstimator::estimate_from_snapshot`, and `PositionSizer::decide`:
     - `cs-position/src/sizing/unit_risk.rs:62,149-150,230,302,318` (+ unit tests)
     - `cs-position/src/sizing/position_sizer.rs:58` (+ unit tests)
     - `cs-backtest/src/portfolio/batch_sizing.rs:140-148,187`
     - `cs-backtest/src/artifacts.rs:190`
     - `cs-backtest/src/evaluation/signal_tests.rs:548`
   - Update all four functions to take `&EntryUnitSnapshot` (retaining exact ADR-0014 names, zero 1-line forwarding wrappers).
   - Extract shared internal helpers `format_trade_id`, `compute_entry_option_margin`, and `compute_bs_stress_from_leg_inputs` used by both `unit_snapshot_from_structured_result` and new pure, synchronous, infallible `pub fn entry_snapshot_from_prepared(input: PreparedEntrySnapshotInput<'_>) -> EntryUnitSnapshot` (setting `entry_initial_margin = compute_entry_option_margin(...)` per `D-S04-3`).
   - Export `PreparedEntrySnapshotInput` and `entry_snapshot_from_prepared` from `cs-position/src/sizing/mod.rs`.
4. **`cs-backtest/src/portfolio/`:**
   - `batch_sizing.rs:73-79,124-287`: `size_simultaneous_batch(batch: &[&EntryUnitSnapshot], params)` returns `Vec<SizedEntry>` (owning `trade_id: String` instead of borrowing `&TradeUnitSnapshot`).
   - `schedule.rs:11-98`: precompute `EntryUnitSnapshot`s per entry timestamp alongside `&TradeUnitSnapshot`s so `Portfolio::step_day` passes `&EntryUnitSnapshot` to `size_entries` and `&TradeUnitSnapshot` to `open_or_settle_position`.
   - `state.rs`:
     - `PlannedStrategyEntry` drops its `'a` lifetime (owns `strategy_id: String` + `sized: SizedEntry`).
     - `StrategyLedgerStats` adds `pub trades_unresolved_exit: usize`.
     - `PortfolioRunOutput` adds `pub unresolved_exits: Vec<UnresolvedExitRecord>`.
     - `OpenPosition` distinguishes resolved vs. unresolved settlement via `settlement: PositionSettlement` (`Resolved { scaled_net_pnl, cum_mtm_booked, daily_marks, mark_cursor }` vs. `UnresolvedExit` — reserves `capital_committed` and `risk_committed` until `scheduled_exit_time`, then releases BPR at `settle_exits` without fabricating `$0` P&L or booking daily marks!).
     - `Portfolio::size_entries` takes `&BTreeMap<String, Vec<&EntryUnitSnapshot>>`, returning `Result<Vec<PlannedStrategyEntry>, PortfolioError>`.
     - `Portfolio::open_or_settle_position(ts, planned, snap: &TradeUnitSnapshot, cost_override)` verifies `snap.trade_id == planned.sized.trade_id`, opens/settles `q > 0`, and records causal `ClosedUnitReturn` into `pending_history` (storing `(strategy_id, snap.exit_time, history)`) or `closed_by_strategy` (for zero-duration).
     - `Portfolio::record_skipped_entry(ts, planned)` records a `q == 0` skip without requiring a `TradeUnitSnapshot` (fails closed with `PortfolioError::InvalidInput` if `final_contracts > 0`).
     - `Portfolio::record_unresolved_exit(ts, planned, details: UnresolvedExitInput)` *(per `D-S04-4`)*: verifies `check_clock(ts)`, known `strategy_id`, `final_contracts > 0`, unique `trade_id`, and `unit_min_capital`; computes `capital_committed = c_min * q`; inserts an `OpenPosition` with `PositionSettlement::UnresolvedExit` (unless `scheduled_exit_time == ts`, in which case BPR is immediately free with zero fabricated P&L); pushes `UnresolvedExitRecord` to `self.unresolved_exits`; increments `strategy_stats.trades_unresolved_exit`; pushes `decision` to `self.decisions`; updates `last_event_ts = Some(ts)`. Never pushes a fake `$0` row into `sized_trades`, and never pushes a fake `0.0` return into `pending_history`/`closed_by_strategy`!
     - `Portfolio::settle_exits` rejects `exit_time > ts` on both `open_positions` and `pending_history`.
     - Add `Portfolio::next_exit_time(&self) -> Option<DateTime<Utc>>` and `Portfolio::settle_due_exits(&mut self, ts: DateTime<Utc>) -> Result<(), PortfolioError>`.
     - `Portfolio::into_output` sorts `unresolved_exits` canonically by `(entry_time, trade_id)` alongside `decisions` and `sized_trades`.
   - `weights.rs:240-246`: make `active_rebalance_index` `pub(crate)` and add `pub(crate) fn stamp_rebalance_equity(record: &mut RebalanceWeightRecord, equity: Decimal) -> Result<(), PortfolioError>` (reused by `allocator.rs:552-560` and `engine/portfolio_execution.rs`).
   - `metrics.rs:16,113`: make `compute_realized_metrics` and `summarize_response_point` `pub(crate)`; update `summarize_response_point` to accept `unresolved_exits: usize` (`trades_executed` counts cleanly settled executed trades = `decisions_with_contracts - unresolved_exits`, and populates `trades_unresolved_exit: unresolved_exits` on `RiskResponsePoint`!); extract `pub(crate) fn build_strategy_attributions(...)` populating `trades_unresolved_exit: st.trades_unresolved_exit` on `StrategyAttribution` (reused by `allocator.rs:582-598` and `engine/portfolio_execution.rs`).
   - `mod.rs:3-14`: make `metrics`, `state`, `weights` `pub(crate)`.
5. **`cs-backtest/src/engine/`:**
   - `backtest_use_case/mod.rs:57-79,270-281`: add `Portfolio(#[from] crate::portfolio::PortfolioError)` to `BacktestError` (verified 0 exhaustive matches workspace-wide) and add `pub fn strategy(&self) -> &cs_strategy::ComposedStrategy`.
   - `matrix/mod.rs:76-120`: extract `pub(crate) fn validate_vehicle_execution(&self, vehicles: &[VehicleSpec]) -> Result<(), BacktestError>` (shared by `execute_structured_vehicles` and `execute_portfolio`).
   - `matrix/event_execution.rs:28-336`: promote `EventExecutionContext` to `pub(crate)` and split `execute_event_across_vehicles` into `prepare_event_entries(&self, tradable) -> Result<PreparedEventEntries, ReadFailure>` and `simulate_prepared_entry(&self, candidate: PreparedEntryCandidate) -> Result<TradeExecutionOutcome<StructuredTradeResult>, ReadFailure>`, with `execute_event_across_vehicles` calling those exact two methods in sequence.
   - `portfolio_execution.rs` *(new, ~320–420 LOC)*: `PortfolioStrategyStream`, `PortfolioAllocationMode`, `PortfolioExecutionConfig`, `PortfolioBacktestResult`, `BacktestUseCase::execute_portfolio`, and `BacktestUseCase::execute_signal_portfolio`.
   - `engine/mod.rs` & `cs-backtest/src/lib.rs`: export `PortfolioAllocationMode`, `PortfolioBacktestResult`, `PortfolioExecutionConfig`, `PortfolioStrategyStream`, and re-export `cs_domain::portfolio::UnresolvedExitRecord` (or keep it on `cs_domain::portfolio`).
6. **Honest Parity & Accounting Notes:**
   - `simulate_with_hedging_prepriced` (`cs-position/src/hedging/engine.rs:326,408`) always preserves `sim.entry_time == entry_time` and `sim.exit_time == exit_time`, so `trade_id` and `hold_trading_days` computed at entry time match `unit_snapshot_from_structured_result`.
   - Opportunity accounting invariant on `PortfolioBacktestResult`:
     - `total_opportunities == dropped_events.len() + decisions.len()` (every opportunity either failed at entry prep OR reached `Portfolio` and got a `SizingDecision`).
     - `decisions.iter().filter(|d| d.final_contracts > 0).count() == sized_trades.len() + unresolved_exits.len()` (every sized `q > 0` trade either exited cleanly into `sized_trades` OR is recorded explicitly in `unresolved_exits`).
   - On complete unhedged (or delta-neutral hedged) fixtures, `execute_portfolio` / `execute_signal_portfolio` and `execute_vehicle_matrix` → `unit_snapshot_from_structured_result` → `Portfolio` produce bit-identical `decisions`, `sized_trades`, `equity_curve`, `final_equity`, `summary`, and `series_mode`. On hedged entries with non-zero initial hedge shares at `entry_time`, Engine intentionally uses pure entry option margin (`D-S04-3`) rather than chasing Replay's post-hoc `entry_hedge_cap`.

---

## Design (`clean-design` Six-Question Check)

1. **Modules (R3, R10):**
   - `cs-domain/src/portfolio/{common,risk_target,allocation}.rs`: Defines the strictly entry-observable snapshot (`EntryUnitSnapshot` + `EntrySnapshotError`), the explicit unresolved-exit record (`UnresolvedExitRecord`), and downstream unresolved-exit counts (`trades_unresolved_exit` on `StrategyAttribution` & `RiskResponsePoint`).
   - `cs-position/src/settlement/structured_trade_impl.rs`: Shares `capital_required_per_contract` within `cs-position` so entry option margin has one owner.
   - `cs-position/src/sizing/{unit_risk,position_sizer}.rs`: Computes entry-observable option margin, BS stress loss, hygiene, and discrete integer sizing exclusively from `EntryUnitSnapshot` (pure, synchronous, reusable by live feeds).
   - `cs-backtest/src/portfolio/{batch_sizing,schedule,state,weights,metrics}.rs`: Owns the single step-driven causal `Portfolio` ledger (including unresolved-exit BPR reservation/tracking), batch sizer, rebalance equity stamping, and attribution/summary builders for both offline replay and chronological engine execution.
   - `cs-backtest/src/engine/matrix/event_execution.rs`: Owns one event's entry preparation (`prepare_event_entries`) and single-candidate lifecycle simulation (`simulate_prepared_entry`), shared by `execute()`, `execute_vehicle_matrix()`, and `execute_portfolio()`.
   - `cs-backtest/src/engine/portfolio_execution.rs` *(new)*: Orchestrates chronological event-time stepping across single- or multi-strategy streams by driving `EventExecutionContext`, `Portfolio`, and post-sizing trade lifecycle simulation.
   - Zero calculations, policy defaults, or file formats added to any CLI, script, or notebook entry point (R3).

2. **Boundaries and Dependency Direction (R3, R4):**
   - Crate graph unchanged (zero new dependencies in any `Cargo.toml`): `cs-domain` ← `cs-analytics` ← `cs-pricing` ← `cs-position` ← `cs-backtest`.
   - Inside `cs-backtest`: `engine/portfolio_execution.rs` imports `crate::portfolio::{state, metrics, weights, pnl, error}` and `crate::engine::matrix::event_execution`. `portfolio/` NEVER imports `engine/` (strictly acyclic).
   - Inside `cs-domain/src/portfolio/`: `common.rs` remains the acyclic leaf (`common → pure_signal → risk_target → allocation`), with no root `pub use portfolio::*` in `cs-domain/src/lib.rs`.
   - Zero vendor, storage, env-var, or UI types anywhere in the touched crates (R4).

3. **Interfaces (R5, R7, R8, R11):**
   - `EntryUnitSnapshot` (`cs-domain::portfolio`): typed fields with explicit units (`spot_at_entry: f64`, `entry_initial_margin: Option<Decimal>` USD/contract, `theoretical_max_loss: Option<Decimal>` USD/contract, `ex_ante_stress_loss: Option<f64>` USD/contract, `hold_trading_days: u32`); validated via `EntryUnitSnapshot::validate() -> Result<(), EntrySnapshotError>`. Production callers: `cs-position::sizing`, `cs-backtest::portfolio::{batch_sizing,schedule,state}`, `cs-backtest::engine::portfolio_execution`, `cs-backtest::artifacts`.
   - `UnresolvedExitRecord` (`cs-domain::portfolio`): explicit record of a sized (`q > 0`) position whose lifecycle/exit failed; carried on `PortfolioRunOutput`, `PortfolioBacktestResult`, and counted via `trades_unresolved_exit` on `StrategyAttribution` & `RiskResponsePoint`.
   - `entry_snapshot_from_prepared(input: PreparedEntrySnapshotInput<'_>) -> EntryUnitSnapshot` (`cs-position::sizing`): pure, synchronous entry snapshot builder. Production caller: `cs-backtest::engine::portfolio_execution`.
   - `Portfolio` step API (`size_entries`, `open_or_settle_position`, `record_skipped_entry`, `record_unresolved_exit`, `next_exit_time`, `settle_due_exits`, `book_daily_marks`, `record_eod`). Production callers: `RiskTargetSimulator`, `PortfolioAllocator`, and `BacktestUseCase::execute_portfolio`.
   - `BacktestUseCase::execute_portfolio(&self, strategies: &[PortfolioStrategyStream], config: &PortfolioExecutionConfig) -> Result<PortfolioBacktestResult, BacktestError>`, `BacktestUseCase::execute_signal_portfolio(&self, signal: &SignalSpec, vehicles: &[VehicleSpec], initial_equity: Decimal, config: &RiskTargetConfig) -> Result<PortfolioBacktestResult, BacktestError>`, and `BacktestUseCase::strategy(&self) -> &ComposedStrategy`. Callers: `cs-backtest/tests/portfolio_engine_parity_spec.rs` in S04 and `cs-app` / `cs-cli` in S05 (every option validated up front and actively executed — R7).

4. **Error Handling (R6):**
   - `BacktestError::Portfolio(#[from] PortfolioError)` propagates all portfolio/config/numeric-overflow/cost-model errors loudly with typed variants (zero `Result<_, String>` added; keeps workspace count at `72`).
   - `EntryUnitSnapshot::validate()` returns typed `Result<(), EntrySnapshotError>`.
   - `PortfolioExecutionConfig::validate(strategies)` fails closed before any repository IO on empty/duplicate `strategy_id`, `initial_equity <= 0`, `SingleStrategy` with `!= 1` strategy, incompatible `(policy, unit_risk_measure)`, invalid `cost_stress`, unsorted `rebalance_history`, unknown strategy in weights, or negative/non-finite weights.
   - `ReadFailure` during entry preparation or post-sizing lifecycle simulation aborts immediately as `Err(BacktestError::DataRead(rf))`.
   - Non-fatal entry failures are recorded in `dropped_events` without opening any position.
   - Non-fatal exit failures on `q > 0` positions are recorded explicitly in `Portfolio::unresolved_exits` / `PortfolioBacktestResult::unresolved_exits` (holding BPR until `scheduled_exit_time`, preserving `decision`, incrementing `trades_unresolved_exit` on `StrategyAttribution` & `RiskResponsePoint`, never fabricating `$0` P&L or silently ignoring them).
   - `Portfolio::record_skipped_entry` fails closed if `final_contracts > 0`; `Portfolio::record_unresolved_exit` fails closed if `final_contracts == 0`; `Portfolio::settle_exits` fails closed if called before `exit_time` on either `open_positions` or `pending_history`.

5. **Reuse and Removal (R1, R2, R9):**
   - Searched workspace with `rg` for `entry_hygiene_flags_for_snapshot`, `compute_entry_min_capital_floor`, `estimate_from_snapshot`, `PositionSizer`, `capital_required_per_contract`, `BacktestError`, `StrategyAttribution`, `RiskResponsePoint`, and `RebalanceWeightRecord`.
   - **Reused (one owner per concept):**
     - `capital_required_per_contract` (shared between `StructuredTrade::to_result` and `entry_snapshot_from_prepared`).
     - `format_trade_id`, `compute_entry_option_margin`, `compute_bs_stress_from_leg_inputs` (shared between `unit_snapshot_from_structured_result` and `entry_snapshot_from_prepared`).
     - `EventExecutionContext::{prepare_event_entries, simulate_prepared_entry}` (shared across `execute`, `execute_vehicle_matrix`, and `execute_portfolio`).
     - `BacktestUseCase::validate_vehicle_execution` (shared between `execute_structured_vehicles` and `execute_portfolio`).
     - `Portfolio`, `size_simultaneous_batch`, `stamp_rebalance_equity`, `build_strategy_attributions`, `compute_realized_metrics`, `summarize_response_point` (shared across `RiskTargetSimulator`, `PortfolioAllocator`, and `execute_portfolio`).
   - **Replaced in-place (R2):**
     - Monolithic `execute_event_across_vehicles` replaced by calling `prepare_event_entries` + `simulate_prepared_entry`.
     - Inline rebalance equity stamping and attribution loops in `allocator.rs` replaced by calling `stamp_rebalance_equity` and `build_strategy_attributions`.
     - `&TradeUnitSnapshot` parameters on entry-only sizing functions replaced in-place by `&EntryUnitSnapshot` (no parallel duplicate API).
   - Exhaustive `PositionSettlement` enum (`Resolved` vs. `UnresolvedExit`) in `Portfolio` with no catch-all branch (R9).

6. **Tests and Checks (R12):**
   - Red-phase tests written before implementation:
     1. `cs-backtest/tests/portfolio_engine_parity_spec.rs`: proves bit-identical Engine-vs-Replay parity via both `execute_signal_portfolio` and `execute_portfolio` (single-strategy across `BprCapped`, `FixedFractionalRisk`, `TargetAnnualizedVol` × `BsStressLoss` & `CausalRollingVol`, daily MTM marks on/off, simultaneous entries, multi-day overlapping holds, zero-duration trades; multi-strategy `WeightedAllocation` parity + zero-duration permutation symmetry), plus causality & fail-closed checks (exits-before-entries, `q == 0` skips perform zero exit fetches under `BsStressLoss`/`MaxLossOrMargin`, dropped leading/trailing entry events do not pad equity curve or open positions, exit-phase drop on `q > 0` reserves BPR until `scheduled_exit_time`, releases BPR without fabricated `$0` P&L, preserves `decision`, records `UnresolvedExitRecord`, populates `trades_unresolved_exit` on both `attributions` and `summary`, and satisfies exact opportunity accounting; fatal `ReadFailure` aborts loudly; invalid configs fail closed before IO).
     2. Unit test in `cs-position/src/sizing/unit_risk.rs` verifying `entry_snapshot_from_prepared(...) == unit_snapshot_from_structured_result(...).to_entry_snapshot()` across long debit, short defined-risk credit, short undefined-risk, and 0DTE unhedged structures.
     3. Unit tests in `cs-backtest/src/portfolio/state_tests.rs` verifying `record_skipped_entry` (including rejecting `final_contracts > 0`), `record_unresolved_exit` (including BPR lock/release, zero fabricated P&L, `trades_unresolved_exit` increment, and rejecting `final_contracts == 0`), `next_exit_time`, and `settle_due_exits` (including premature-release rejection on `pending_history`).
   - All existing architecture checks (`scripts/check_arch.sh`, `scripts/check_dependencies.py`, `scripts/check_public_api.sh`, `scripts/check_warning_budget.py`, `<= 600` LOC engine file guard, `<= 72` `Result<_, String>` cap, `0` `.unwrap()` cap) must stay green.

---

## Implementation Plan (Logical Steps)

### Step 1 — Add `EntryUnitSnapshot`, `EntrySnapshotError`, `UnresolvedExitRecord` & `trades_unresolved_exit` in `cs-domain`
- **Files:**
  - `cs-domain/src/portfolio/common.rs`
  - `cs-domain/src/portfolio/risk_target.rs`
  - `cs-domain/src/portfolio/allocation.rs`
  - `cs-domain/src/portfolio/mod.rs`
- **Changes:**
  - In `common.rs`:
    - Add `#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)] #[error("{0}")] pub struct EntrySnapshotError(pub String);`.
    - Add `#[derive(Debug, Clone, PartialEq)] pub struct EntryUnitSnapshot` with strictly entry-observable fields (`trade_id`, `symbol`, `entry_time`, `exit_time`, `entry_date`, `exit_date`, `hold_trading_days`, `n_legs`, `spot_at_entry`, `entry_initial_margin`, `theoretical_max_loss`, `entry_static_arb_violation`, `is_0dte_exit`, `ex_ante_stress_loss`, `entry_score`).
    - Add `EntryUnitSnapshot::validate(&self) -> Result<(), EntrySnapshotError>` and `TradeUnitSnapshot::to_entry_snapshot(&self) -> EntryUnitSnapshot`.
  - In `risk_target.rs`:
    - Add `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] pub struct UnresolvedExitRecord` (`strategy_id`, `trade_id`, `symbol`, `vehicle_id`, `entry_time`, `scheduled_exit_time`, `decision: SizingDecision`, `capital_committed: Decimal`, `reason: String`, `details: Option<String>`, `phase: String`).
    - Add `#[serde(default)] pub trades_unresolved_exit: usize` to `RiskResponsePoint`.
  - In `allocation.rs`:
    - Add `#[serde(default)] pub trades_unresolved_exit: usize` to `StrategyAttribution`.
  - In `mod.rs`: re-export `EntrySnapshotError`, `EntryUnitSnapshot`, and `UnresolvedExitRecord` (keeping `cs-domain/src/lib.rs` untouched and `common.rs` acyclic).
- **Red-phase test:** unit test in `cs-domain/src/portfolio/common.rs` asserting `TradeUnitSnapshot::to_entry_snapshot()` validates cleanly and `EntryUnitSnapshot::validate()` rejects every malformed field.

### Step 2 — Share Pure Entry Option Margin & BS Stress Loss in `cs-position`
- **Files:**
  - `cs-position/src/settlement/structured_trade_impl.rs`
  - `cs-position/src/sizing/unit_risk.rs`
  - `cs-position/src/sizing/position_sizer.rs`
  - `cs-position/src/sizing/mod.rs`
  - `cs-backtest/src/artifacts.rs` (`:190` caller update)
  - `cs-backtest/src/evaluation/signal_tests.rs` (`:548` test update)
- **Changes:**
  - In `structured_trade_impl.rs`: make `capital_required_per_contract` `pub(crate)`. *(Do NOT modify `cs-position/src/hedging/engine.rs` per `D-S04-3`.)*
  - In `unit_risk.rs`:
    - Extract shared private helpers:
      - `format_trade_id(signal_name, vehicle_id, symbol, entry_time, exit_time) -> String`
      - `compute_entry_option_margin(entry_net_cost: Decimal, theoretical_max_loss: Option<Decimal>, engine_capital: Option<Decimal>) -> Option<Decimal>`
      - `compute_bs_stress_from_leg_inputs(spot_at_entry, atm_iv_front, entry_time, exit_time, hold_trading_days, risk_free_rate, legs: &[StressLegInput], max_loss: Option<PerContract>) -> Option<f64>`
    - Refactor `unit_snapshot_from_structured_result` to call all three shared helpers (zero behavior change for existing replay/artifact callers).
    - Add `pub struct PreparedEntrySnapshotInput<'a>` and pure, synchronous, infallible `pub fn entry_snapshot_from_prepared(input: PreparedEntrySnapshotInput<'_>) -> EntryUnitSnapshot` calling `capital_required_per_contract` and the exact same three shared helpers (with `entry_initial_margin = compute_entry_option_margin(...).filter(|m| *m > Decimal::ZERO)` per `D-S04-3`, zero `Result<_, String>`).
    - Update `compute_entry_min_capital_floor`, `entry_hygiene_flags_for_snapshot`, `UnitRiskEstimator::estimate_from_snapshot`, and `PositionSizer::decide` to accept `&EntryUnitSnapshot`. Update `UnitRiskEstimator::estimate_from_result`, `cs-backtest/src/artifacts.rs:190`, `cs-backtest/src/evaluation/signal_tests.rs:548`, and unit tests accordingly.
  - Export `PreparedEntrySnapshotInput` and `entry_snapshot_from_prepared` in `cs-position/src/sizing/mod.rs`.
- **Red-phase test:** unit test in `cs-position/src/sizing/unit_risk.rs` verifying `entry_snapshot_from_prepared(...) == unit_snapshot_from_structured_result(...).to_entry_snapshot()` across long debit straddle, short credit iron butterfly, short undefined-risk straddle, and 0DTE exit structures.

### Step 3 — Upgrade `Portfolio` Step API for Entry-Only Sizing, Unresolved Exits & Engine Driving
- **Files:**
  - `cs-backtest/src/portfolio/batch_sizing.rs`
  - `cs-backtest/src/portfolio/schedule.rs`
  - `cs-backtest/src/portfolio/state.rs`
  - `cs-backtest/src/portfolio/state_tests.rs`
  - `cs-backtest/src/portfolio/weights.rs`
  - `cs-backtest/src/portfolio/metrics.rs`
  - `cs-backtest/src/portfolio/risk_sweep.rs`
  - `cs-backtest/src/portfolio/allocator.rs`
  - `cs-backtest/src/portfolio/mod.rs`
- **Changes:**
  - `batch_sizing.rs`: update `size_simultaneous_batch(batch: &[&EntryUnitSnapshot], params)` to return `Vec<SizedEntry>` (with `trade_id: String`).
  - `schedule.rs`: precompute `EntryUnitSnapshot`s inside `SnapshotSchedule` so `entries_at(ts)` provides `&EntryUnitSnapshot` batches for `size_entries` and lookup to `&TradeUnitSnapshot` for `open_or_settle_position`.
  - `state.rs`:
    - `PlannedStrategyEntry` drops `'a` lifetime (owns `strategy_id: String` + `sized: SizedEntry`).
    - `StrategyLedgerStats` adds `pub trades_unresolved_exit: usize`.
    - `PortfolioRunOutput` adds `pub unresolved_exits: Vec<UnresolvedExitRecord>`.
    - Introduce `enum PositionSettlement { Resolved { scaled_net_pnl: Decimal, cum_mtm_booked: Decimal, daily_marks: Option<Vec<DailyMarkSnapshot>>, mark_cursor: usize }, UnresolvedExit }` on `OpenPosition`.
    - `Portfolio::size_entries` accepts `&BTreeMap<String, Vec<&EntryUnitSnapshot>>`, returning `Result<Vec<PlannedStrategyEntry>, PortfolioError>`.
    - `Portfolio::open_or_settle_position(ts, planned, snap: &TradeUnitSnapshot, cost_override)` verifies `snap.trade_id == planned.sized.trade_id`, opens/settles `q > 0` with `PositionSettlement::Resolved { ... }`, and records causal `ClosedUnitReturn` into `pending_history` (`(strategy_id, snap.exit_time, history)`) or `closed_by_strategy` (zero-duration).
    - Add `Portfolio::record_skipped_entry(ts, planned)` (fails closed if `final_contracts > 0`).
    - Add `pub(crate) struct UnresolvedExitInput` (`symbol`, `vehicle_id`, `scheduled_exit_time`, `reason`, `details`, `phase`) and `Portfolio::record_unresolved_exit(&mut self, ts, planned, input: UnresolvedExitInput) -> Result<(), PortfolioError>` *(per `D-S04-4`)*:
      - Fails closed on clock regression, unknown `strategy_id`, `final_contracts == 0`, duplicate open `trade_id`, missing `unit_min_capital`, or `scheduled_exit_time < ts`.
      - Computes `capital_committed = c_min * Decimal::from(q)`.
      - If `scheduled_exit_time > ts`, inserts `OpenPosition` with `PositionSettlement::UnresolvedExit` (reserving `capital_committed` and `risk_committed` until `scheduled_exit_time`).
      - Pushes `UnresolvedExitRecord` into `self.unresolved_exits`, increments `strategy_stats.trades_unresolved_exit`, pushes `decision` into `self.decisions`, updates `last_event_ts = Some(ts)`. Never mutates `equity`, never pushes into `sized_trades`, never pushes into `pending_history`/`closed_by_strategy`.
    - In `settle_exits`: check `exit_time <= ts` on both `open_positions` and `pending_history`; when removing an `OpenPosition`, match `PositionSettlement` exhaustively (`Resolved` settles `scaled_net_pnl - cum_mtm_booked` into `equity` and `strategy_stats.realized_pnl`; `UnresolvedExit` simply releases the open position and its reserved BPR with zero fabricated P&L).
    - In `book_daily_marks`: match `PositionSettlement` exhaustively (`Resolved` books marks as before; `UnresolvedExit` is a no-op).
    - Add `Portfolio::next_exit_time(&self) -> Option<DateTime<Utc>>` and `Portfolio::settle_due_exits(&mut self, ts: DateTime<Utc>) -> Result<(), PortfolioError>`.
    - In `into_output`: sort `unresolved_exits` canonically by `(entry_time, trade_id)` alongside `decisions` and `sized_trades`.
  - `weights.rs` & `metrics.rs` & `risk_sweep.rs` & `allocator.rs`:
    - Extract `pub(crate) fn stamp_rebalance_equity(record: &mut RebalanceWeightRecord, equity: Decimal) -> Result<(), PortfolioError>` and make `active_rebalance_index` `pub(crate)` in `weights.rs`.
    - Make `compute_realized_metrics` and `summarize_response_point` `pub(crate)` in `metrics.rs`; pass `unresolved_exits: usize` to `summarize_response_point` (setting `trades_executed = executed_decisions.len().saturating_sub(unresolved_exits)` and `trades_unresolved_exit: unresolved_exits`); extract `pub(crate) fn build_strategy_attributions(...)` propagating `trades_unresolved_exit: st.trades_unresolved_exit`.
    - Update `risk_sweep.rs` (`summarize_response_point(..., unresolved_exits.len())`) and `allocator.rs` (`stamp_rebalance_equity`, `build_strategy_attributions`).
  - `portfolio/mod.rs`: make `metrics`, `state`, `weights` `pub(crate)`.
- **Red-phase tests:** add tests in `state_tests.rs` for `record_skipped_entry` (including rejecting `final_contracts > 0`), `record_unresolved_exit` (verifying BPR reservation across `[entry_time, scheduled_exit_time)`, clean BPR release at `scheduled_exit_time` with zero fabricated P&L, `decision` + `unresolved_exits` + `strategy_stats.trades_unresolved_exit` population, and rejecting `final_contracts == 0`), `next_exit_time`, and `settle_due_exits` (including premature `pending_history` release rejection). Confirm all existing `risk_sweep_tests` and `allocator_tests` remain green.

### Step 4 — Decouple Entry Preparation from Lifecycle Simulation in `cs-backtest/src/engine/matrix/`
- **Files:**
  - `cs-backtest/src/engine/matrix/event_execution.rs`
  - `cs-backtest/src/engine/matrix/mod.rs`
  - `cs-backtest/src/engine/backtest_use_case/mod.rs`
- **Changes:**
  - In `backtest_use_case/mod.rs`:
    - Add `Portfolio(#[from] crate::portfolio::PortfolioError)` to `BacktestError`.
    - Add `pub fn strategy(&self) -> &cs_strategy::ComposedStrategy`.
  - In `matrix/mod.rs`:
    - Extract `pub(crate) fn validate_vehicle_execution(&self, vehicles: &[VehicleSpec]) -> Result<(), BacktestError>` and call it from `execute_structured_vehicles`.
  - In `matrix/event_execution.rs`:
    - Make `EventExecutionContext` `pub(crate)`.
    - Define `pub(crate) struct PreparedEntryCandidate` (`vehicle_id`, `event`, `entry_time`, `exit_time`, `data: Arc<PreparedData>`, `trade: StructuredTrade`, `entry_pricing: CompositePricing`, `entry_surface_time`, `surface_features`) and `pub(crate) struct PreparedEventEntries` (`candidates`, `dropped`).
    - Implement `EventExecutionContext::prepare_event_entries(&self, tradable: TradableEvent) -> Result<PreparedEventEntries, ReadFailure>` (strictly `<= entry_time`) and `EventExecutionContext::simulate_prepared_entry(&self, candidate: PreparedEntryCandidate) -> Result<TradeExecutionOutcome<StructuredTradeResult>, ReadFailure>`.
    - Update `execute_event_across_vehicles` to delegate to `prepare_event_entries` followed by `simulate_prepared_entry` per candidate, keeping exact ordering and zero behavior change for `execute()` and `execute_vehicle_matrix()`.
    - Verify `event_execution.rs` remains `<= 600` LOC.
- **Verification:** all existing `cs-backtest` matrix/runner/lifecycle tests pass identically before Step 5.

### Step 5 — Implement Chronological `BacktestUseCase::execute_portfolio` & `execute_signal_portfolio` + Parity & Causality Suite
- **Files:**
  - `cs-backtest/src/engine/portfolio_execution.rs` *(new, target ~350–440 LOC)*
  - `cs-backtest/src/engine/mod.rs`
  - `cs-backtest/src/lib.rs`
  - `cs-backtest/tests/portfolio_engine_parity_spec.rs` *(new)*
- **Changes:**
  - In `portfolio_execution.rs`:
    - Define public types (re-exported from `engine/mod.rs` and `cs-backtest/src/lib.rs`):
      - `PortfolioStrategyStream` (with `from_signal`, `from_composed`)
      - `PortfolioAllocationMode` (`SingleStrategy { policy }`, `WeightedAllocation { rebalance_history, target_ann_vol, max_bpr_utilization, max_single_trade_bpr_pct, stress_to_sigma_divisor, assumed_pairwise_corr, max_contracts_per_trade }`)
      - `PortfolioExecutionConfig` (with `validate(strategies)` and `from_risk_target(initial_equity, &RiskTargetConfig)`)
      - `PortfolioBacktestResult` (`initial_equity`, `final_equity`, `equity_curve`, `sized_trades`, `decisions`, `unresolved_exits`, `attributions`, `realized_metrics`, `series_mode`, `summary: Option<RiskResponsePoint>`, `executed_results: Vec<StructuredTradeResult>`, `dropped_events: Vec<(String, TradeGenerationError)>`, `total_opportunities: usize`, plus `pub fn has_unresolved_exits(&self) -> bool`)
    - Implement `BacktestUseCase::execute_portfolio(&self, strategies: &[PortfolioStrategyStream], config: &PortfolioExecutionConfig) -> Result<PortfolioBacktestResult, BacktestError>`:
      1. Fail-closed validation of `strategies`, `config`, and every stream's vehicles (`validate_vehicle_execution`) before any data IO.
      2. Load & filter events per strategy stream (`load_and_filter_events`) into chronological `entries_by_ts: BTreeMap<DateTime<Utc>, Vec<(usize, TradableEvent)>>`, accumulating `total_opportunities`.
      3. Initialize `Portfolio::new(config.initial_equity, &strategy_ids, PortfolioConfig { ... })?` and per-stream `EventExecutionContext`.
      4. Chronological clock loop (`while next_entry_ts.is_some() || next_exit_ts.is_some()`):
         - Pick `ts = min(next_entry_ts, next_exit_ts)` and `date = et_date(ts)`.
         - If `next_exit_ts == Some(ts)`: flush EOD for `current_day` and intermediate trading days up to `date`, then call `portfolio.settle_due_exits(ts)?` **strictly before** any entries at `ts`.
         - If `next_entry_ts == Some(ts)`: pop events at `ts`, run `prepare_event_entries`, record entry-phase drops in `dropped_events` (do NOT open any position), build & validate `EntryUnitSnapshot`s via pure `entry_snapshot_from_prepared` (`D-S04-3`). If no candidates survived entry prep, do **not** advance `current_day` / flush gap days. Otherwise:
           - Flush prior EOD & intermediate trading days up to `date`; update `current_day`, `touched_event_dates`, `max_active_exit_date`.
           - If `WeightedAllocation`, stamp live equity on first arrival at active rebalance window via `stamp_rebalance_equity`.
           - Call `portfolio.size_entries(ts, &entry_batches, &budget_policy)?`.
           - For each `planned` entry:
             - `let q = planned.sized.decision.final_contracts;`
             - `let needs_shadow_history = q == 0 && planned.sized.is_entry_clean && matches!(config.unit_risk_measure, UnitRiskMeasure::CausalRollingVol { .. });`
             - If `q > 0 || needs_shadow_history`:
               - Run `simulate_prepared_entry(candidate).await?` (fatal `ReadFailure` aborts immediately).
               - On `TradeExecutionOutcome::Executed(result)`: convert via `unit_snapshot_from_structured_result`, update `(with_marks, without_marks)`, call `portfolio.open_or_settle_position(ts, planned, &snap, &cost_override)?`, and push `result` to `executed_results` when `q > 0`.
               - On `TradeExecutionOutcome::Dropped(err)`:
                 - If `q > 0` *(exit-phase failure per `D-S04-4`)*: call `portfolio.record_unresolved_exit(ts, planned, UnresolvedExitInput { ... })?` (reserving BPR until `scheduled_exit_time`, keeping `decision`, recording `UnresolvedExitRecord`, incrementing `trades_unresolved_exit`, never ignoring it and never fabricating `$0` P&L!).
                 - If `q == 0` (shadow history failed at exit): call `portfolio.record_skipped_entry(ts, planned)?` (never fabricating `0.0` rolling-vol return).
             - Else (`q == 0`, not `CausalRollingVol` shadow):
               - Call `portfolio.record_skipped_entry(ts, planned)?` (zero exit IO).
      5. Flush EOD through `max_active_exit_date`, finalize `Portfolio::into_output()`, compute `realized_metrics`, `attributions`, `series_mode`, and `summary` (for `SingleStrategy`, passing `out.unresolved_exits.len()`), and return `PortfolioBacktestResult`.
    - Implement `BacktestUseCase::execute_signal_portfolio(&self, signal: &SignalSpec, vehicles: &[VehicleSpec], initial_equity: Decimal, config: &RiskTargetConfig) -> Result<PortfolioBacktestResult, BacktestError>` *(per `D-S04-2` Options A + B)* constructing a single `PortfolioStrategyStream::from_signal("strategy", signal.clone(), vehicles.to_vec())` + `PortfolioExecutionConfig::from_risk_target(initial_equity, config)` and invoking `self.execute_portfolio(...)`.
- **Red-phase integration tests (`cs-backtest/tests/portfolio_engine_parity_spec.rs`):**
  1. **Single-strategy Engine-vs-Replay parity (`execute_signal_portfolio` & `execute_portfolio`):** across `BprCapped`, `FixedFractionalRisk`, and `TargetAnnualizedVol` (with `BsStressLoss` AND `CausalRollingVol`), both with `capture_daily_marks = false` and `capture_daily_marks = true`, on an in-memory multi-day fixture containing overlapping holds, simultaneous entries at identical timestamps, and a zero-duration trade: assert `decisions`, `sized_trades`, `equity_curve`, `final_equity`, `summary`, `series_mode`, and `unresolved_exits.is_empty()` match `execute_vehicle_matrix` → `unit_snapshot_from_structured_result` → `RiskTargetSimulator::simulate`!
  2. **Multi-strategy `WeightedAllocation` Engine-vs-Replay parity & permutation symmetry:** two strategies (`straddle-short` + `iron-butterfly-short`) across a rebalance boundary with simultaneous entries and a zero-duration trade; assert exact parity with `Portfolio` replay and verify zero-duration P&L never leaks into same-timestamp sizing.
  3. **Chronological causality, entry vs. exit failure semantics (`D-S04-4`), & efficiency checks:**
     - Exits-before-entries at identical timestamps (exit frees BPR & equity for same-timestamp entry).
     - Skipped trade (`q == 0`) under `BsStressLoss` / `MaxLossOrMargin` performs **zero** exit-timestamp repository fetches (verified via atomic fetch counter) and leaves equity/BPR untouched.
     - Entry-phase drops (`NO_MARKET_DATA` on leading/trailing/mid events): recorded in `dropped_events`, never open a position, never appear in `decisions` or `unresolved_exits`, and do not pad `equity_curve` with spurious flat days.
     - Exit-phase drop on a `q > 0` trade (missing exit quote while entry succeeded):
       - NOT silently dropped and NOT entered into `sized_trades` with `$0` P&L;
       - BPR stays reserved across overlapping entries until `scheduled_exit_time`, then releases cleanly at `scheduled_exit_time` with equity unchanged;
       - `decisions` retains the `final_contracts > 0` decision;
       - `unresolved_exits` contains the `UnresolvedExitRecord` with exact `trade_id`, `capital_committed`, `reason`, `phase`;
       - `attributions[0].trades_unresolved_exit == 1` and `summary.unwrap().trades_unresolved_exit == 1` (while `summary.trades_executed` excludes the unresolved trade);
       - exact opportunity accounting holds: `total_opportunities == dropped_events.len() + decisions.len()` and `decisions.filter(q > 0).count() == sized_trades.len() + unresolved_exits.len()`.
     - Fatal `RepositoryError::Storage` / `ReadFailure` aborts loudly with `Err(BacktestError::DataRead(_))`.
     - Invalid configurations fail closed before any repository fetch.

---

## Strict Scope Boundaries & Non-Goals

The Implementer MUST NOT touch:
- `cs-position/src/hedging/engine.rs` (entry option margin only per `D-S04-3`).
- `cs-app/`, `cs-cli/`, or `cs-data/` (portfolio backtest CLI/app/artifact wiring belongs strictly to S05, which now has an explicit reminder to surface `unresolved_exits` and `trades_unresolved_exit`).
- `scripts/check_arch.sh` new S05 regression guards (`Decimal::try_from(...).unwrap_or`, single `can_use_marks` / `scale_trade_pnl` guards — S05).
- `README.md`, `docs/architecture/bounded-context-map.md`, `docs/execution_paths.md`, `REVIEW-POINTS.md`, or `work/review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md` (S05 closeout).
- Live broker order routing or live feed ingestion adapters (`SPEC-live-paper-trading-and-historical-replay.md`).
- `cs-python/` bindings or `.pyi` stubs (Initiative 8).
- Default 1-contract `BacktestUseCase::execute` / `execute_vehicle_matrix` behavior, `fixtures/demo_golden.txt`, or any of the 4 reference runs in `CONSTRAINTS.md`.
- Any warning baseline, `Result<_, String>` cap (`<= 72`), `unwrap_or(0.0)` cap (`<= 6`), or `.unwrap()` cap (`0`) in `CONSTRAINTS.md` / `scripts/check_arch.sh`.

---

## Verification & Parity Checklist

1. **Targeted unit & integration tests (Red before Green):**
   - `cargo test -p cs-domain --lib portfolio::common`
   - `cargo test -p cs-position --lib sizing`
   - `cargo test -p cs-backtest --lib portfolio`
   - `cargo test -p cs-backtest --lib engine::matrix`
   - `cargo test -p cs-backtest --test portfolio_engine_parity_spec`
2. **Full workspace & architecture gate (`CONSTRAINTS.md`):**
   - `CARGO_LOCKED=1 CHECK_BASE=25b10853032445adeefa254ca57aef58a7338136 bash scripts/check.sh full`
   - Must verify: `cargo fmt --all -- --check`, `scripts/check.sh guard`, `scripts/check_arch.sh` (including `<= 600` LOC engine files, `<= 72` `Result<_, String>`, `0` `.unwrap()`), `scripts/check_dependencies.py`, `scripts/test_check_dependencies.py`, `scripts/check_public_api.sh`, `scripts/check_warning_budget.py`, `cargo machete`, `cargo clippy -p cs-domain -- -D warnings`, `cargo test --workspace --no-fail-fast`, `cargo test -p cs-cli --features experimental-cli`, `library_examples`, and `demo_smoke`.
3. **Reference Runs (`CONSTRAINTS.md` — run before first edit and after last edit; zero movement expected on every counted number):**
   - **Demo:** `bash scripts/demo_command.sh` (exact match with `fixtures/demo_golden.txt`).
   - **Reference config:** `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`.
   - **Attribution, sticky strike:** `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel --pricing-model sticky-strike --attribution --output "$OUT"` + `jq` totals.
   - **Matrix, all default vehicles:** `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- matrix --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`.
   - **Expected number movement:** None.

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Claude Code), 2026-12-31.
- **HEAD == Base Commit & Uncommitted Confirmation:** `HEAD` is `25b10853032445adeefa254ca57aef58a7338136`. All changes are uncommitted; nothing was staged.
- **Reference Runs (Before):** all four ran with exit code 0 before the first edit. Attribution totals: gamma `-25.5`, gross delta `103.8`, hedge delta `0`, net delta `103.8`, theta `2597.98`, unexplained `-1571.79`, vega `-1043.66`.
- **Red-Phase Failure Outputs:**
  - Step 1: `error[E0422]: cannot find struct, variant or union type `EntryUnitSnapshot` in this scope`.
  - Step 2: `error[E0422]: ... PreparedEntrySnapshotInput` and `error[E0425]: cannot find function `entry_snapshot_from_prepared``.
  - **Steps 3 and 5 did not get a red run.** The `state_tests.rs` tests were written and then implemented against without running them first, and the engine tests were written after the engine code. They use APIs that do not exist at the base commit, so they could only have failed to compile there. Two of them did fail once while being written, both on a wrong expected skip label (below), not on a code defect.
  - Step 4 is a refactor with no new test; the existing matrix and runner tests are its check.
- **Files Modified (Grouped by Step):**
  - Step 1: `cs-domain/src/portfolio/{common,risk_target,allocation,mod}.rs`. `TradeUnitSnapshot::validate` now delegates the shared checks to `EntryUnitSnapshot::validate`, so each rule has one owner.
  - Step 2: `cs-position/src/settlement/structured_trade_impl.rs` (visibility only), `cs-position/src/sizing/{unit_risk,position_sizer,mod}.rs`, `cs-backtest/src/artifacts.rs`, `cs-backtest/src/evaluation/signal_tests.rs`.
  - Step 3: `cs-backtest/src/portfolio/{batch_sizing,schedule,state,state_tests,weights,metrics,metrics_tests,risk_sweep,allocator,mod}.rs`.
  - Step 4: `cs-backtest/src/engine/matrix/{event_execution,mod,fixtures_tests}.rs`, `cs-backtest/src/engine/backtest_use_case/mod.rs`.
  - Step 5: new `cs-backtest/src/engine/portfolio_execution/{mod,config,clock,tests}.rs`, `cs-backtest/src/engine/mod.rs`, `cs-backtest/src/lib.rs`.
- **Verification & Gate Outputs:**
  - `CARGO_LOCKED=1 CHECK_BASE=25b10853032445adeefa254ca57aef58a7338136 bash scripts/check.sh full`: exit 0. 1074 passed, 0 failed, 14 ignored (baseline 15). Guard, architecture caps (`.unwrap()` 0, `Result<_, String>` within 72, `unwrap_or(0.0)` within 6), library examples and `demo_smoke` passed. One linker warning about the size of `__eh_frame` appears; the warning budget check passed.
  - `cargo test -p cs-backtest --lib portfolio_execution`: 6 passed.
- **Reference Runs (After & Diff vs. Before):** all four exit 0. The `Results:` sections of demo, reference config, attribution and matrix, and the attribution totals, are identical to "before". No numbers moved.
- **Significant Result Entries Written:** none.
- **Checks Not Run:**
  - No end-to-end run of portfolio execution on real market data: no entry point calls it until S05. It is exercised only on the synthetic in-memory market.
- **Deviations / Out-of-Scope Observations:**
  1. The parity suite is in `cs-backtest/src/engine/portfolio_execution/tests.rs`, not `cs-backtest/tests/portfolio_engine_parity_spec.rs`: the weighted parity check needs the crate-private `Portfolio`, and this reuses the matrix tests' synthetic market. `make_use_case_over` was added to `fixtures_tests.rs`, and `portfolio::schedule` became `pub(crate)`.
  2. `portfolio_execution` is a directory of three modules, not one file (one file was 635 lines).
  3. `PortfolioBacktestResult` has one field the plan did not list, `rebalance_history`. Without it the planned live-equity stamping would have no observable effect.
  4. A clean candidate that sizes to zero is simulated only under `CausalRollingVol` (as planned). Consequence: `series_mode` is classified over simulated trades only, so under the other risk measures it can differ from replay if a skipped trade's marks availability differs from the executed ones.
  5. `summary.trades_executed` excludes unresolved trades, while `mean_contracts` averages over every sized decision, including unresolved ones.
  6. A skip with no capital left is labelled `MinLotExceedsRiskBudget` under `BprCapped`, not `InsufficientBpr` (the sizer's existing behaviour, unchanged).
  7. `PortfolioStrategyStream::from_composed` and `BacktestUseCase::strategy()` have no production caller until S05.
  8. Events that share a timestamp are prepared one at a time (`shortcut:` comment in `mod.rs`); the `parallel` setting does not apply to portfolio runs. S05 should reject or document it.

---

### Fix Pass 1 (answers Validation Pass 1)

Claude Sonnet 5.6, 2026-12-31. `HEAD` is still `25b10853032445adeefa254ca57aef58a7338136`; everything is uncommitted.

- **Blocking Issue 1 (zero-duration):** added `zero_duration_trades_match_replay` (alone, and mixed with multi-day holds) and `zero_duration_trades_do_not_depend_on_stream_order` (both stream orders against one replay), both with a non-zero `CostStressSpec`. No production code changed for them, so they had no red run: the behaviour was already correct.
- **Blocking Issue 2 (duplicate weight):** red before the fix: `duplicate id: Ok(PortfolioBacktestResult { ..` (the run was accepted). `PortfolioExecutionConfig::validate` now rejects a second weight for one strategy inside a record. `bad_weights_vehicles_and_margin_rates_read_nothing` also covers unsorted history, unknown strategy, negative and NaN weight, empty vehicles, negative and NaN margin rate; those were already rejected.
- **Blocking Issue 3 (file size, public surface):** `tests.rs` is now `tests/{mod,parity,semantics}.rs` (258, 295, 299 lines). New `cs-backtest/tests/portfolio_engine_parity_spec.rs` calls the public types, `strategy()`, `from_composed`, `execute_portfolio` and `execute_signal_portfolio` from outside the crate, on an empty event list; parity stays inside the crate.
- **Verification:** `check.sh full` (same command as above) exit 0, 1078 passed, 0 failed, 14 ignored. The four reference runs exit 0; the reference config, attribution and matrix figures and the `jq` attribution totals match the figures in Validation Pass 1. No significant result.
- **Checks not run:** end-to-end portfolio execution on real market data (no entry point until S05).

---

## Validation Report

### Pass 1 (2026-12-31)

- **Validator:** Gemini Neon (High) — 2026-12-31
- **Verdict:** `NEEDS FIXES`
- **HEAD / Working Tree Check:** Confirmed `HEAD == 25b10853032445adeefa254ca57aef58a7338136` on branch `refactor/sizing-and-allocation-architecture`; all S04 edits are uncommitted (`30` modified files + `cs-backtest/src/engine/portfolio_execution/` + `S04-plan.md`).

#### Audit Checklist

| Area | Status | Evidence |
|---|---|---|
| **Owner Decisions (`D1`–`D4`, `D-S04-1`–`D-S04-4`)** | **Pass** | `D-S04-1`: `book_entry` (`cs-backtest/src/engine/portfolio_execution/mod.rs:116-125`) simulates `q == 0` clean candidates only under `CausalRollingVol`, and skips exit IO under `BsStressLoss`/`MaxLossOrMargin`. `D-S04-2`: both `BacktestUseCase::execute_portfolio` (`mod.rs:170`) and `BacktestUseCase::execute_signal_portfolio` (`mod.rs:341`) exist and run the exact same chronological loop. `D-S04-3`: `entry_snapshot_from_prepared` (`cs-position/src/sizing/unit_risk.rs:495`) is pure and synchronous with entry option margin only; `cs-position/src/hedging/engine.rs` untouched. `D-S04-4`: entry drops go to `dropped_events`; exit drops on `q > 0` call `Portfolio::record_unresolved_exit` (`cs-backtest/src/portfolio/state.rs:662`), holding BPR until `scheduled_exit_time`, releasing with zero fabricated P&L, preserving `decision`, populating `UnresolvedExitRecord` and `trades_unresolved_exit` on `StrategyAttribution` & `RiskResponsePoint`. |
| **Spec Rules (`SPEC` R4) & Session Card** | **Partial (Blocking Issue 1)** | Chronological stepping, entry/exit decoupling, entry-only `EntryUnitSnapshot` causality, and unhedged Engine-vs-Replay parity across policies/marks/rebalance work cleanly, **but** the required engine-level zero-duration trade parity test and multi-strategy zero-duration permutation-symmetry test were omitted and parked in `Checks Not Run` without an external blocker. |
| **Guards, Tests & Caps** | **Partial (Blocking Issues 1–3)** | All repo gates (`check.sh full`, `check_arch.sh`, `check_dependencies.py`, `check_public_api.sh`, `check_warning_budget.py`, `cargo machete`, `guard`, `clippy -p cs-domain -D warnings`) pass with 0 new suppressions, 0 `.unwrap()`, `<= 72` `Result<_, String>`, `<= 6` `unwrap_or(0.0)`. However, duplicate `strategy_id` in one `RebalanceWeightRecord` is not rejected in `PortfolioExecutionConfig::validate`, `WeightedAllocation` invalid-config cases lack negative tests, `portfolio_execution/tests.rs` is already 646 LOC (`> 600` LOC engine convention), and no external-crate test verifies `cs_backtest`'s public re-exports. |
| **Scope Boundaries** | **Pass** | Zero edits in `cs-position/src/hedging/engine.rs`, `cs-app/`, `cs-cli/`, `cs-data/`, `cs-python/`, `scripts/`, `fixtures/`, or root docs. |
| **Parity & Reference Runs** | **Pass** | All 4 reference runs in `CONSTRAINTS.md` independently re-run and verified bit-identical to S03 baseline and Implementer's "before". |
| **Significant Results** | **Pass** | None moved; none required. |
| **Initiative Docs & Links** | **Pass** | `README.md`, `STATUS.md`, `S04-wire-portfolio-into-engine.md`, `S04-plan.md`, and `S05-cli-wiring-guards-and-doc-closeout.md` are consistent with zero broken relative links (`ALL_LINKS_OK`). |

#### `clean-design` Checklist (R1–R12)

| Rule | Verdict | Evidence (`file:line`) |
|---|---|---|
| **R1** | **yes** | `rg` confirmed single definitions for `EntryUnitSnapshot` / `EntrySnapshotError` (`cs-domain/src/portfolio/common.rs:182,187`), `UnresolvedExitRecord` (`cs-domain/src/portfolio/risk_target.rs:290`), `capital_required_per_contract` (`cs-position/src/settlement/structured_trade_impl.rs:65`), `format_trade_id`/`holding_period`/`compute_entry_option_margin`/`compute_bs_stress_from_leg_inputs`/`entry_snapshot_from_prepared` (`cs-position/src/sizing/unit_risk.rs:371,386,397,450,495`), `stamp_rebalance_equity` (`cs-backtest/src/portfolio/weights.rs:242`), and `build_strategy_attributions` (`cs-backtest/src/portfolio/metrics.rs:205`). `TradeUnitSnapshot::validate` delegates shared checks to `EntryUnitSnapshot::validate` (`common.rs:345`). |
| **R2** | **yes** | `&TradeUnitSnapshot` replaced in-place by `&EntryUnitSnapshot` across `unit_risk.rs`, `position_sizer.rs`, `batch_sizing.rs`, and `state.rs`; monolithic `execute_event_across_vehicles` replaced by calling `prepare_event_entries` + `simulate_prepared_entry` (`event_execution.rs:319-339`); inline loops in `allocator.rs:554,571` removed. |
| **R3** | **n/a** | No CLI, Python, script, or notebook entry points touched; all logic lives in library crates. |
| **R4** | **yes** | Zero `Cargo.toml` changes; `check_dependencies.py` (4/4) and `check_public_api.sh` (89 files) pass; `cs-domain/src/portfolio/common.rs` stays acyclic; `cs-backtest/src/portfolio/` never imports `engine/`. |
| **R5** | **no** | `EntryUnitSnapshot::validate` (`common.rs:211-274`) and `PortfolioExecutionConfig::validate` (`config.rs:101-189`) validate most invariants before IO, **but** `PortfolioExecutionConfig::validate` (`config.rs:160-170`) fails to reject duplicate `strategy_id` entries inside one `RebalanceWeightRecord`, allowing `Portfolio::size_entries` (`state.rs:306-315`) to silently overwrite `weight_map` while summing duplicates into `sum_w` (Blocking Issue 2). |
| **R6** | **yes** | `BacktestError::Portfolio(#[from] PortfolioError)` and `EntrySnapshotError` propagate typed errors; `ReadFailure` aborts immediately (`event_execution.rs:97`, `mod.rs:62,129`); unresolved exits are held and surfaced explicitly via `UnresolvedExitRecord` + `trades_unresolved_exit` (`state.rs:662-719`, `metrics.rs:143,200,225`). |
| **R7** | **yes** | Every field on `PortfolioExecutionConfig`, `PortfolioAllocationMode`, and `PortfolioStrategyStream` is validated and honored; `rebalance_history` returned on `PortfolioBacktestResult` so stamped live equity is observable (`config.rs:222`). |
| **R8** | **yes** | `RiskTargetSimulator`, `PortfolioAllocator`, and `BacktestUseCase::execute_portfolio` all drive the single `Portfolio` state machine; parity tests cover single-strategy and weighted modes (zero-duration engine parity still required per Blocking Issue 1). |
| **R9** | **yes** | `PositionSettlement` (`state.rs:110-120`) and `PortfolioAllocationMode` (`config.rs:51-62`) are matched exhaustively with no catch-all branch. |
| **R10** | **yes** | One-sentence job per new/changed module: `config.rs` (236 LOC: portfolio run inputs, upfront validation, and result contract), `clock.rs` (87 LOC: chronological EOD & rebalance-equity stamping clock), `mod.rs` (347 LOC: chronological event-time loop wiring `EventExecutionContext` to `Portfolio`), `event_execution.rs` (381 LOC: per-event entry prep & candidate lifecycle simulation). *(Note: `portfolio_execution/tests.rs` is 646 LOC — addressed in Blocking Issue 3.)* |
| **R11** | **yes** | `cargo machete` reports 0 unused dependencies; all internal helpers have production callers; public `execute_portfolio` / `execute_signal_portfolio` / `from_composed` / `strategy()` are the owner-approved S04→S05 library surface (`S04-plan.md` Design item 3). |
| **R12** | **no** | Core planned engine-level zero-duration parity and multi-strategy zero-duration permutation-symmetry tests were omitted and parked in `Checks Not Run` with no external blocker (Blocking Issue 1); `WeightedAllocation` invalid-config cases lack negative tests (Blocking Issue 2); red-phase runs were skipped on Steps 3 & 5 (self-reported by Implementer); public re-exports have no external-crate compile test (Blocking Issue 3). |

#### Independent Verification Outputs

- **`CARGO_LOCKED=1 CHECK_BASE=25b10853032445adeefa254ca57aef58a7338136 bash scripts/check.sh full`:** exit `0` (36 s) — `cargo fmt --all -- --check`, `cargo machete` (0 unused), `test_check_dependencies.py` (17/17), `tools/api-purity` (5/5), `check_dependencies.py` (4/4), `check_public_api.sh` (89 files clean), `check_arch.sh` (0 warnings across all 15 crates, 0 `.unwrap()`, `<= 72` `Result<_, String>`, `<= 6` `unwrap_or(0.0)`, 32 Python files compiled), workspace tests (**43 suites, 949 passed, 0 failed, 14 ignored**, ceiling 15), `cs-cli --features experimental-cli` (120 passed, 0 failed), `demo_smoke` (pass), `library_examples: ok`, `cargo clippy -p cs-domain -- -D warnings` (0 warnings), `guard: ok`. *(Total passed across workspace + experimental-cli + api-purity = 1,074.)*
- **Targeted unit suites:**
  - `cargo test --locked -p cs-domain --lib portfolio::common`: 7 passed, 0 failed.
  - `cargo test --locked -p cs-position --lib sizing`: passed, 0 failed.
  - `cargo test --locked -p cs-backtest --lib portfolio`: 54 passed, 0 failed.
  - `cargo test --locked -p cs-backtest --lib engine::matrix`: 13 passed, 0 failed.
  - `cargo test --locked -p cs-backtest --lib engine::portfolio_execution`: 6 passed, 0 failed.
- **Relative markdown link check:** `ALL_LINKS_OK` across all 5 modified/created `work/` docs.

#### Reference Runs Comparison (Independent Re-Run vs. S03 Baseline & Implementer "Before")

- **Demo (`bash scripts/demo_command.sh`):** exit `0`, bit-identical to `fixtures/demo_golden.txt` (`Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return -6.45%`, `total_basis $1536.00 (1/1)`, `Mean Daily Return -1.1043%`).
- **Reference config (`backtest $REF`):** exit `0`, bit-identical (`Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Total P&L (with hedge) $66.55`, `Mean Return -11.00%`, `Std Dev 93.70%`, `Sharpe -0.12`, `Profit Factor 1.11`, `total_basis $1969.85 (8/8)`, `Daily-Normalized Sharpe -1.37`, `Mean Daily Return -4.1027%`).
- **Attribution, sticky strike (`backtest $REF --pricing-model sticky-strike --attribution` + `jq`):** exit `0`, bit-identical (`Total P&L (with hedge) $60.82`, `Mean Return -11.27%`, `Std Dev 93.49%`, `Sharpe -0.12`; `jq`: `total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`).
- **Matrix, all default vehicles (`matrix $REF`):** exit `0`, bit-identical (`Opportunities: 99 | Executed: 91 | Dropped: 8`; all 11 vehicles identical).
- **Significant results:** None.

#### Blocking Issues (Required Fixes Before `PASS`)

1. **Add the planned engine-level zero-duration parity and multi-strategy zero-duration permutation-symmetry tests (`S04-wire-portfolio-into-engine.md`, `S04-plan.md` Step 5, `clean-design` R12):**
   - **Location:** `cs-backtest/src/engine/portfolio_execution/tests.rs` (and/or `cs-backtest/tests/portfolio_engine_parity_spec.rs`).
   - **Why:** Parked under `Checks Not Run` with no external blocker. `TradingPeriodSpec::CrossEarnings { entry_days_before: 0, exit_days_after: 1, entry_time: three_pm(), exit_time: three_pm() }` produces a zero-duration trade (`entry_time == exit_time`) for `EarningsTime::BeforeMarketOpen` and a multi-day trade for `EarningsTime::AfterMarketClose` at the exact same `entry_time` (`cs-domain/src/trading_period/spec.rs:263-306`).
   - **Fix required:**
     - Add engine-level test(s) with a real zero-duration trade (`entry_time == exit_time`) and a non-zero `CostStressSpec` (so zero-duration net P&L is non-zero!):
       1. Prove exact Engine-vs-Replay parity (`decisions`, `sized_trades`, `equity_curve`, `final_equity`, `summary`) when a zero-duration trade is present (both single-day and mixed with multi-day holds).
       2. Prove multi-strategy `WeightedAllocation` Engine-vs-Replay parity AND stream-order permutation symmetry (`[s1, s2]` vs. `[s2, s1]`) when one strategy executes a zero-duration trade at the same `entry_time` as a sibling strategy — asserting both strategies see identical pre-entry `equity_at_entry` and produce identical `decisions`, `sized_trades`, `equity_curve`, and `final_equity` (no zero-duration P&L leakage).
     - Remove this item from `Checks Not Run`.

2. **Reject duplicate `strategy_id` within a single `RebalanceWeightRecord` in `PortfolioExecutionConfig::validate` and add negative tests for `WeightedAllocation` config validation (`clean-design` R5/R12):**
   - **Location:** `cs-backtest/src/engine/portfolio_execution/config.rs:160-170` (which feeds `cs-backtest/src/portfolio/state.rs:306-315`) and `tests.rs:549-592`.
   - **Fix required:**
     - Write a red-phase test first asserting `execute_portfolio` fails closed (`Err(BacktestError::Portfolio(_))`) with zero market reads on duplicate `strategy_id` in one `RebalanceWeightRecord`, unsorted `rebalance_history`, unknown strategy in weights, negative/NaN weight, empty `vehicles`, and negative/NaN `hedge_margin_rate`. Record the exact red-phase failure output (confirming duplicate `strategy_id` fails before the fix).
     - Add a per-record `BTreeSet` duplicate check inside `PortfolioExecutionConfig::validate` (`config.rs:160-170`) and verify all negative tests pass.

3. **Keep every file under `cs-backtest/src/engine/portfolio_execution/` at `<= 600` LOC and compile-test `cs_backtest`'s public re-exports from outside the crate (`clean-design` R10/R12):**
   - **Location:** `cs-backtest/src/engine/portfolio_execution/tests.rs` (currently 646 LOC) and `cs-backtest/tests/portfolio_engine_parity_spec.rs` (planned in `S04-plan.md` Step 5).
   - **Fix required:** Split or move tests that only use public APIs (e.g. single-strategy parity, causality, entry/exit failure semantics, bad-config checks) into `cs-backtest/tests/portfolio_engine_parity_spec.rs` (or split `tests.rs` + add an external-crate test in `cs-backtest/tests/portfolio_engine_parity_spec.rs`) so (a) every `.rs` file under `cs-backtest/src/engine/portfolio_execution/` is `<= 600` LOC (matching `backtest_use_case`, `runner`, `matrix`), and (b) `cs_backtest::{PortfolioAllocationMode, PortfolioBacktestResult, PortfolioExecutionConfig, PortfolioStrategyStream}` and `BacktestUseCase::{execute_portfolio, execute_signal_portfolio, strategy}` are verified from outside the crate.

#### Disposition of Implementer Deviations

1. **Inline `portfolio_execution/tests.rs` instead of `tests/portfolio_engine_parity_spec.rs`:** Partially accepted for weighted replay (needs crate-private `Portfolio`/`SnapshotSchedule`), but public crate-root re-exports and `<= 600` LOC file hygiene require Blocking Issue 3.
2. **Directory split (`portfolio_execution/{mod,config,clock}.rs`):** **Accepted** — clean R10 separation; all three production files are well under 600 LOC (347, 236, 87).
3. **`rebalance_history` added to `PortfolioBacktestResult`:** **Accepted** — makes live-equity stamping observable (R7).
4. **`series_mode` classified over simulated trades only:** **Accepted** — unavoidable causal consequence of `D-S04-1` (zero exit IO for `q == 0` under `BsStressLoss`/`MaxLossOrMargin`).
5. **`summary.trades_executed` excludes unresolved exits while `mean_contracts` averages over all sized decisions:** **Accepted** — mathematically consistent and matches `StrategyAttribution::trades_executed`.
6. **`MinLotExceedsRiskBudget` skip label under `BprCapped`:** **Accepted** — existing `PositionSizer` behavior, unchanged.
7. **`from_composed` and `BacktestUseCase::strategy()` have no production caller until S05:** **Accepted** — owner-approved S04→S05 library-surface phasing (`S04-plan.md` Design item 3).
8. **Same-timestamp events prepared serially (`parallel` does not apply to portfolio runs):** **Accepted for S04** — deterministic; S05 should document or reject `--parallel` in CLI portfolio mode.

#### Checks Still Not Run

- **End-to-end portfolio execution on real market data:** Deferred to S05 by design (`cs-app` / `cs-cli` entry points are out of scope in S04).
- **Engine-level zero-duration trade parity & multi-strategy zero-duration permutation symmetry:** **Blocking Issue 1** (must be implemented and run before `PASS`).

#### Provisional Notes Logged

- None (all observations are either resolved in S04 or already queued in `S05-cli-wiring-guards-and-doc-closeout.md`).

#### Next Step

- Return to Implementer with `/session-execution implement S04` to resolve Blocking Issues 1–3, then re-validate with `/session-execution validate S04`.

---

### Pass 2 (2026-12-31)

- **Validator:** Gemini Neon (High) — 2026-12-31
- **Verdict:** `PASS`
- **HEAD / Working Tree Check:** Confirmed `HEAD == 25b10853032445adeefa254ca57aef58a7338136` on branch `refactor/sizing-and-allocation-architecture`; all S04 edits remain uncommitted (`30` modified files + `cs-backtest/src/engine/portfolio_execution/{clock,config,mod}.rs`, `cs-backtest/src/engine/portfolio_execution/tests/{mod,parity,semantics}.rs`, `cs-backtest/tests/portfolio_engine_parity_spec.rs`, and `S04-plan.md`).

#### Disposition of Pass 1 Blocking Issues

1. **Blocking Issue 1 (Zero-duration parity & multi-strategy permutation symmetry) — Resolved:**
   - Verified `zero_duration_trades_match_replay` (`cs-backtest/src/engine/portfolio_execution/tests/parity.rs:219-256`) tests both single-day zero-duration (`[bmo("AAA", 11)]`) and mixed zero-duration + multi-day holds (`[bmo("AAA", 11), event("BBB", 11), event("CCC", 12)]`) under non-zero `CostStressSpec`, asserting non-zero zero-duration net P&L and exact equality of `decisions`, `sized_trades`, `equity_curve`, `final_equity`, and `summary` vs. `RiskTargetSimulator`.
   - Verified `zero_duration_trades_do_not_depend_on_stream_order` (`parity.rs:259-295`) runs both stream orders (`[s, i]` and `[i, s]`) against a shared zero-duration + multi-day instant with non-zero costs, proving identical pre-entry `equity_at_entry` across all decisions and exact parity with `replay_weighted`.
2. **Blocking Issue 2 (Duplicate `strategy_id` in `RebalanceWeightRecord` + negative `WeightedAllocation` tests) — Resolved:**
   - Verified `PortfolioExecutionConfig::validate` (`cs-backtest/src/engine/portfolio_execution/config.rs:161-175`) tracks `weighted: BTreeSet<&str>` per record and rejects duplicate strategy IDs, unknown strategies, and negative/non-finite weights before any repository IO.
   - Verified `bad_weights_vehicles_and_margin_rates_read_nothing` (`cs-backtest/src/engine/portfolio_execution/tests/semantics.rs:212-299`) covers all 8 invalid-config cases (`duplicate id`, `unsorted`, `unknown strategy`, `negative weight`, `NaN weight`, `no vehicles`, `negative margin`, `NaN margin`) with `market.reads == 0`. Red-phase failure before the fix confirmed in Fix Pass 1 report.
3. **Blocking Issue 3 (`<= 600` LOC engine files + external-crate public surface test) — Resolved:**
   - Verified line counts: `clock.rs` (87), `config.rs` (240), `mod.rs` (347), `tests/mod.rs` (258), `tests/parity.rs` (295), `tests/semantics.rs` (299), `tests/portfolio_engine_parity_spec.rs` (117), `matrix/event_execution.rs` (381) — every file well under 600 LOC.
   - Verified `cs-backtest/tests/portfolio_engine_parity_spec.rs` exercises `cs_backtest::{BacktestUseCase, PortfolioAllocationMode, PortfolioBacktestResult, PortfolioExecutionConfig, PortfolioStrategyStream}` and `BacktestUseCase::{strategy, execute_portfolio, execute_signal_portfolio}` from outside the crate.

#### Audit Checklist

| Area | Status | Evidence |
|---|---|---|
| **Owner Decisions (`D1`–`D4`, `D-S04-1`–`D-S04-4`)** | **Pass** | All 4 spec decisions and all 4 session-local decisions verified across full diff (`portfolio_execution/{mod,config,clock}.rs`, `portfolio/state.rs`, `cs-position/src/sizing/unit_risk.rs`, `cs-domain/src/portfolio/{common,risk_target,allocation}.rs`). |
| **Spec Rules (`SPEC` R4) & Session Card** | **Pass** | Entry prep decoupled from lifecycle simulation (`event_execution.rs:65,277`); chronological `execute_portfolio` & `execute_signal_portfolio` drive causal `Portfolio`; full Engine-vs-Replay parity including zero-duration & permutation symmetry passes (`parity.rs:110-295`). |
| **Guards, Tests & Caps** | **Pass** | Full `scripts/check.sh full` exits `0` (0 new suppressions/skips/unwraps, `<= 72` `Result<_, String>`, `<= 6` `unwrap_or(0.0)`, 0 compiler warnings across all 15 crates, 0 unused deps, 0 public API/dep violations). Direct `rg` on `portfolio_execution/{clock,config,mod}.rs` confirmed 0 `#[allow]`, `#[ignore]`, `todo!`, `unimplemented!`, `.unwrap()`, or `Result<_, String>`. |
| **Scope Boundaries** | **Pass** | Zero edits in `cs-position/src/hedging/engine.rs`, `cs-app/`, `cs-cli/`, `cs-data/`, `cs-python/`, `scripts/`, `fixtures/`, or root docs. |
| **Parity & Reference Runs** | **Pass** | All 4 reference runs in `CONSTRAINTS.md` independently re-run and confirmed bit-identical to S03 baseline and Implementer's "before". |
| **Significant Results** | **Pass** | None moved; none required. |
| **Initiative Docs & Links** | **Pass** | `README.md`, `STATUS.md`, `S04-wire-portfolio-into-engine.md`, `S04-plan.md`, and `S05-cli-wiring-guards-and-doc-closeout.md` consistent with zero broken relative links (`ALL_LINKS_OK 5`). |

#### `clean-design` Checklist (R1–R12)

| Rule | Verdict | Evidence (`file:line`) |
|---|---|---|
| **R1** | **yes** | `rg` confirmed single definitions for `EntryUnitSnapshot` / `EntrySnapshotError` (`cs-domain/src/portfolio/common.rs:182,187`), `UnresolvedExitRecord` (`cs-domain/src/portfolio/risk_target.rs:290`), `capital_required_per_contract` (`cs-position/src/settlement/structured_trade_impl.rs:65`), `compute_entry_option_margin` / `compute_bs_stress_from_leg_inputs` / `entry_snapshot_from_prepared` (`cs-position/src/sizing/unit_risk.rs:397,450,495`), `stamp_rebalance_equity` (`cs-backtest/src/portfolio/weights.rs:242`), and `build_strategy_attributions` (`cs-backtest/src/portfolio/metrics.rs:205`). `TradeUnitSnapshot::validate` delegates shared checks to `EntryUnitSnapshot::validate` (`common.rs:345`). |
| **R2** | **yes** | `&TradeUnitSnapshot` replaced in-place by `&EntryUnitSnapshot` across `unit_risk.rs`, `position_sizer.rs`, `batch_sizing.rs`, and `state.rs`; monolithic `execute_event_across_vehicles` replaced by calling `prepare_event_entries` + `simulate_prepared_entry` (`event_execution.rs:319-339`); inline loops in `allocator.rs:554,571` removed. |
| **R3** | **n/a** | No CLI, Python, script, or notebook entry points touched; all logic lives in library crates. |
| **R4** | **yes** | Zero `Cargo.toml` changes; `check_dependencies.py` (4/4) and `check_public_api.sh` (89 files) pass; `cs-domain/src/portfolio/common.rs` stays acyclic; `cs-backtest/src/portfolio/` never imports `engine/`. |
| **R5** | **yes** | `EntryUnitSnapshot::validate` (`common.rs:211-274`) and `PortfolioExecutionConfig::validate` (`config.rs:101-193`) fail closed on every malformed input (including duplicate `strategy_id` in a `RebalanceWeightRecord` at `config.rs:161-174`) before any IO; monetary/horizon units are explicit in types and doc comments (`Dollars`, `Dollars per contract`, `hold_trading_days`). |
| **R6** | **yes** | `BacktestError::Portfolio(#[from] PortfolioError)` and `EntrySnapshotError` propagate typed errors; `ReadFailure` aborts immediately (`event_execution.rs:97`, `portfolio_execution/mod.rs:62,129`); unresolved exits reserve BPR until `scheduled_exit_time` and surface explicitly via `UnresolvedExitRecord` + `trades_unresolved_exit` (`state.rs:662-719`, `metrics.rs:143,200,225`). |
| **R7** | **yes** | Every field on `PortfolioExecutionConfig`, `PortfolioAllocationMode`, and `PortfolioStrategyStream` is validated and honored; `rebalance_history` returned on `PortfolioBacktestResult` (`config.rs:226`). |
| **R8** | **yes** | `RiskTargetSimulator`, `PortfolioAllocator`, and `BacktestUseCase::execute_portfolio` all drive the single `Portfolio` state machine and pass the shared parity suite across policies, marks, rebalance boundaries, zero-duration trades, and stream permutations (`parity.rs:110-295`). |
| **R9** | **yes** | `PositionSettlement` (`state.rs:110-120`) and `PortfolioAllocationMode` (`config.rs:51-62`) are matched exhaustively with no catch-all branch. |
| **R10** | **yes** | Every new/changed module has a one-sentence job and stays well under 600 LOC: `config.rs` (240 LOC: inputs, upfront validation, result contract), `clock.rs` (87 LOC: chronological EOD & rebalance-equity clock), `mod.rs` (347 LOC: chronological event-time loop wiring `EventExecutionContext` to `Portfolio`), `tests/{mod,parity,semantics}.rs` (258/295/299 LOC: shared synthetic market, parity suite, causality/validation suite), `tests/portfolio_engine_parity_spec.rs` (117 LOC: external-crate public surface test), `event_execution.rs` (381 LOC: per-event entry prep & candidate simulation). |
| **R11** | **yes** | `cargo machete` reports 0 unused deps; all internal helpers have production callers; public `execute_portfolio` / `execute_signal_portfolio` / `from_composed` / `strategy()` are the owner-approved S04→S05 library surface verified from outside the crate (`portfolio_engine_parity_spec.rs`). |
| **R12** | **yes** | All planned parity, zero-duration, permutation-symmetry, causality, unresolved-exit, negative-config (with red-phase confirmation on duplicate weight), and public-API checks are automated and fail closed, alongside the full repo gate. *(Process note: Steps 3 and initial Step 5 did not have recorded red runs on the first pass; Fix Pass 1's duplicate-weight test failed red before the fix and zero-duration tests verified already-correct code.)* |

#### Independent Verification Outputs

- **`CARGO_LOCKED=1 CHECK_BASE=25b10853032445adeefa254ca57aef58a7338136 bash scripts/check.sh full`:** exit `0` (36 s) — `cargo fmt --all -- --check`, `cargo machete` (0 unused), `test_check_dependencies.py` (17/17), `tools/api-purity` (5/5), `check_dependencies.py` (4/4), `check_public_api.sh` (89 files clean), `check_arch.sh` (0 warnings across all 15 crates, 0 `.unwrap()`, `<= 72` `Result<_, String>`, `<= 6` `unwrap_or(0.0)`, `<= 600` LOC engine files, 32 Python files compiled), workspace tests (**44 suites, 953 passed, 0 failed, 14 ignored**, ceiling 15), `cs-cli --features experimental-cli` (**120 passed, 0 failed**), `demo_smoke` (pass), `library_examples: ok`, `cargo clippy -p cs-domain -- -D warnings` (0 warnings), `guard: ok`. *(Total passed across workspace + experimental-cli + api-purity = 1,078.)*
- **Targeted unit & integration suites:**
  - `cargo test --locked -p cs-domain --lib portfolio::common`: 7 passed, 0 failed.
  - `cargo test --locked -p cs-position --lib sizing`: 8 passed, 0 failed.
  - `cargo test --locked -p cs-backtest --lib portfolio`: 57 passed, 0 failed.
  - `cargo test --locked -p cs-backtest --lib engine::matrix`: 13 passed, 0 failed.
  - `cargo test --locked -p cs-backtest --lib engine::portfolio_execution`: 9 passed, 0 failed.
  - `cargo test --locked -p cs-backtest --test portfolio_engine_parity_spec`: 1 passed, 0 failed.
- **Relative markdown link check:** `ALL_LINKS_OK 5` across all modified/created `work/` docs.

#### Reference Runs Comparison (Independent Re-Run vs. S03 Baseline & Implementer "Before")

- **Demo (`bash scripts/demo_command.sh`):** exit `0`, bit-identical to `fixtures/demo_golden.txt` (`Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return -6.45%`, `total_basis $1536.00 (1/1)`, `Mean Daily Return -1.1043%`).
- **Reference config (`backtest $REF`):** exit `0`, bit-identical (`Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Total P&L (with hedge) $66.55`, `Mean Return -11.00%`, `Std Dev 93.70%`, `Sharpe -0.12`, `Profit Factor 1.11`, `total_basis $1969.85 (8/8)`, `Daily-Normalized Sharpe -1.37`, `Mean Daily Return -4.1027%`).
- **Attribution, sticky strike (`backtest $REF --pricing-model sticky-strike --attribution` + `jq`):** exit `0`, bit-identical (`Total P&L (with hedge) $60.82`, `Mean Return -11.27%`, `Std Dev 93.49%`, `Sharpe -0.12`; `jq`: `total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`).
- **Matrix, all default vehicles (`matrix $REF`):** exit `0`, bit-identical (`Opportunities: 99 | Executed: 91 | Dropped: 8`; all 11 vehicles identical).
- **Significant results:** None.

#### Checks Still Not Run

- **End-to-end portfolio execution on real market data:** Deferred to S05 by design (`cs-app` / `cs-cli` entry points are explicitly out of scope for S04 and wired in S05).

#### Provisional Notes Logged

- None (all observations are either resolved in S04 or already tracked in [`S05-cli-wiring-guards-and-doc-closeout.md`](S05-cli-wiring-guards-and-doc-closeout.md)).

#### Next Step

- Awaiting explicit owner approval to commit all S04 changes as one single commit via `/session-execution commit S04`.
