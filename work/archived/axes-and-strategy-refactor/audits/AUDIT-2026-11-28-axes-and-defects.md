# Audit: Architectural Axes, Strategy Fragmentation, Helpers & Defects

- **Date:** 2026-11-28
- **Branch / Commit:** `refactor/cs-backtest` @ `3c7ac21` (post-P5)
- **Target Spec:** [`SPEC-axes-and-strategy-abstraction.md`](../../../specs/SPEC-axes-and-strategy-abstraction.md)

---

## Executive Summary

P0–P5 succeeded in cleaning the foundation (`cs-domain` has 0 internal deps & 0 API purity violations; `cs-data` isolates storage/broker adapters; `cs-studies` decoupled Polars research scripts from `cs-backtest`). However, **10 concrete architectural defects** remain across the middle and upper layers.

---

## Defect Inventory

### D-01: Strategy Definition is Fragmented Across 3 Crates and Tangled with Backtest Plumbing
- **Severity:** High (core architectural axis missing)
- **Evidence:**
  - Instrument structs live in `cs-domain/src/entities.rs` (flat 1,100+ line file mixed with `EarningsEvent` and `CostSummary`).
  - Strike selection (`ATMStrategy`, `DeltaStrategy`, `SymmetricMultiLegSelector`, `StrikeSelector`) and entry rule evaluation (`RuleEvaluator`) live in `cs-pricing/src/strike_selection/` and `cs-pricing/src/rules/`.
  - Executable strategies live in `cs-backtest/src/engine/trade_strategy.rs` and `cs-backtest/src/engine/trade_strategy/strategies.rs`.
  - Every concrete strategy struct holds `TimingStrategy`, `PricingModel`, `FillPolicy`, and `RuleEvaluator`, is constructed from `&BacktestConfig`, and inherits `TradeStrategy::execute_trade` → `execute_common` (758-line file executing market-data prep, fill-policy windowing, entry pricing, hedging simulation, cost application, BPR, and attribution).
  - Per-trade entry validation and gross PnL calculation live separately in `cs-backtest/src/engine/execution/*_impl.rs`.
- **Impact:** Impossible to read or test "what are our strategies?" independently of pricing assumptions, fill policies, hedging, or backtest orchestration.

### D-02: Unused / Colliding Strategy Types in `cs-domain`
- **Severity:** Medium
- **Evidence:**
  - `cs-domain/src/strategy/config.rs` defines `pub struct TradeStrategy`, `TradeStructureConfig`, and `TradeFilters`. Repo-wide `rg` confirms **zero production callers** outside `cs-domain` itself.
  - Its name collides directly with `cs_backtest::engine::trade_strategy::TradeStrategy` (the active trait).
  - `cs-domain/src/config/position_spec.rs` defines a third overlapping hierarchy (`PositionSpec`, `PositionStructure`, `StrikeSelection`), alongside `cs-domain/src/strategy/types.rs::TradeStructure` and `cs-backtest/src/config::SpreadType`.

### D-03: `cs-pricing/src/greeks_helpers.rs` Contains 6/7 Dead Functions and Violates No-Helpers Design
- **Severity:** Medium
- **Evidence:**
  - `rg` across `cs-*/src`:
    - `compute_straddle_greeks`: 0 production callers (unit tests only)
    - `compute_spread_net_greeks`: 0 production callers (unit tests only)
    - `compute_iron_butterfly_net_greeks`: 0 production callers (unit tests only)
    - `compute_calendar_straddle_net_greeks`: 0 production callers (unit tests only)
    - `compute_iv_change`: 0 production callers (unit tests only)
    - `average_iv`: 0 production callers (unit tests only)
    - `leg_time_to_expiry`: 4-line forwarding wrapper around `TradingTimestamp::from_datetime_utc(at).time_to_expiry(...)`; called from `post_trade/attribution/greeks_computer.rs` and `hedging/delta_providers/`.
  - Furthermore, `cs-backtest/src/lib.rs` lines 28 & 79–82 re-export all 6 dead functions straight into `cs-backtest`'s public API.

### D-04: Three Additional `*helpers*` Modules Persist in `cs-backtest`
- **Severity:** Medium
- **Evidence:**
  - `cs-backtest/src/engine/backtest_use_case_helpers.rs` (245 lines): Misnamed; actually defines `struct TradeSimulator` and `enum PrepareError`.
  - `cs-backtest/src/engine/execution/helpers.rs` (253 lines): Grab-bag mixing `run_batch` (async concurrency), `error_to_failure_reason` (should be `From<&ExecutionError> for FailureReason`), and `calculate_pnl_attribution` / `optional_pnl_attribution`.
  - `cs-backtest/src/engine/execution/cost_helpers.rs` (117 lines): Defines `trait ToTradingContext` (for `cs-pricing` types!) and procedural `apply_costs_to_result`.

### D-05: Dead `hedging_executor.rs` Module in `cs-backtest`
- **Severity:** Medium
- **Evidence:**
  - `cs-backtest/src/hedging/hedging_executor.rs` (351 lines) defines `pub async fn apply_hedging(...)`.
  - Repo-wide `rg` confirms **zero callers** outside its own doc comments; `cs-backtest/src/campaign/trade_executor.rs` defines its own private `apply_hedging` method instead.

### D-06: Position Mechanics (Hedging, PnL Settlement, Costs, BPR, Attribution) Trapped in `cs-backtest`
- **Severity:** High
- **Evidence:**
  - `cs-backtest/src/hedging/` (`hedging_simulator.rs`, `delta_providers/`) fuses trade entry/exit valuation with path-dependent hedging (`simulate_with_hedging_prepriced`).
  - `cs-backtest/src/post_trade/` (`attribution/`, `bpr.rs`, `hedging_analytics.rs`) and `cs-backtest/src/engine/execution/*_impl.rs` own gross PnL, leg attribution, BPR timelines, and cost application.
- **Impact:** Cannot reuse hedging, PnL calculation, BPR, or attribution outside `cs-backtest` (e.g., live monitoring, standalone position replay, or Python notebooks).

### D-07: Dual Competing Execution Paths (`engine/` vs. `campaign/`) in `cs-backtest`
- **Severity:** High
- **Evidence:**
  - Path A: `BacktestUseCase` → `StrategyDispatch` (`TradeStrategy`) → `execute_common` → `simulate_with_hedging_prepriced`.
  - Path B: `CampaignUseCase` → `SessionExecutor` → `TradeExecutor` → `TradeSimulator::run` + private `TradeExecutor::apply_hedging`.
- **Impact:** Bug fixes and policy changes must be made twice; `campaign/` bypasses `TradeStrategy` entirely.

### D-08: Unused `polars` Dependency in `cs-analytics/Cargo.toml`
- **Severity:** Low–Medium (build time & layer purity)
- **Evidence:**
  - `cs-analytics/Cargo.toml` declares `polars = { workspace = true }`.
  - `rg -n "polars" cs-analytics/src/` returns **0 matches**.

### D-09: `cs-backtest/src/lib.rs` Re-Exports Almost All of `cs-pricing`
- **Severity:** Medium
- **Evidence:**
  - `cs-backtest/src/lib.rs` lines 27–30 and 68–97 re-export `composite_pricer`, `greeks_helpers`, `historical_volatility`, `iv_surface_builder`, `iv_validation`, `market_snapshot`, `multi_leg_pricer`, `rules`, `spread_pricer`, `strike_selection`, and `trade_factory_impl`.
- **Impact:** Hides the P2 `cs-pricing` extraction; callers continue importing pricing and strategy primitives via `cs_backtest::*`, blurring crate boundaries.

### D-10: Library vs. Program Boundary Blurred & Architecture Docs Stale
- **Severity:** Medium
- **Evidence:**
  - `BacktestUseCase` accepts a monolithic `BacktestConfig` and constructs its own strategies, selectors, pricers, and evaluators internally instead of receiving composed library objects from `cs-cli`.
  - `cs-studies` embeds Parquet file persistence (`save_to_parquet`) inside its use-case structs.
  - `docs/architecture/bounded-context-map.md` still reflects the pre-P2/P3/P4 crate layout (listing `infrastructure/*` in `cs-domain` and `spread_pricer.rs` / `atm_iv_use_case.rs` in `cs-backtest`).
