# Actionable Execution Plan: Axes & Strategy Abstraction Refactor (P6–P10)

- **Implements Spec:** [`SPEC-axes-and-strategy-abstraction.md`](../../specs/SPEC-axes-and-strategy-abstraction.md)
- **Based on Audit:** [`AUDIT-2026-11-28-axes-and-defects.md`](audits/AUDIT-2026-11-28-axes-and-defects.md)
- **Starting Point:** Branch `refactor/cs-backtest` at `3c7ac21` (post-P5)

---

## Sequencing Rationale

Each phase is independently shippable, preserves the frozen demo golden (`fixtures/demo_golden.txt`), and passes `scripts/check.sh task` before moving to the next:

1. **P6 (Clean the terrain first):** Delete dead code, dissolve all four `*helpers*` files into real types, drop unused `polars` from `cs-analytics`, and strip `cs-pricing` wildcard re-exports from `cs-backtest`. Doing this *before* crate extraction ensures zero legacy noise gets carried into new crates and makes actual import edges honest.
2. **P7 (Lift the heart — Strategy):** Create `cs-strategy`, move strike selection + rules out of `cs-pricing` and pure strategy definitions + timing out of `cs-backtest`, reconcile unused `cs_domain::strategy::TradeStrategy` and `PositionSpec`. After P7, a reader can open `cs-strategy/src/` and see every options strategy cleanly without pricing models, fill policies, hedging, or backtest config.
3. **P8 (Lift Position Mechanics):** Create `cs-position` for path-dependent hedging (`HedgingSimulator`, `DeltaProvider`s), PnL/cost settlement, BPR timelines, and Greek attribution. After P8, PnL and hedging are reusable library components independent of backtesting.
4. **P9 (Slim `cs-backtest` & unify `campaign/`):** Reduce `cs-backtest` to a pure runner taking injected `OptionsStrategy`, `TradePricer`, and `cs-position` collaborators; eliminate the duplicate `TradeExecutor` hedging/simulation path in `campaign/`.
5. **P10 (Seal Library vs. Program & enforce rules):** Clean up `cs-cli` as the composition root, separate `cs-studies` computation from Parquet writing, extend `scripts/check_dependencies.py` and `scripts/check_arch.sh` to enforce zero `*helpers*` modules and exact DAG edges, and refresh `docs/architecture/bounded-context-map.md`.

---

## Phase-by-Phase Summary

### Phase P6 — Purge `*helpers*`, Dead Code, Unused `polars`, and Leaky Re-Exports
- **Session:** [`S01-purge-helpers-dead-code-and-polars.md`](sessions/S01-purge-helpers-dead-code-and-polars.md)
- **Targets:**
  - `cs-pricing/src/greeks_helpers.rs` → delete 6 dead functions; move `leg_time_to_expiry` to `cs-domain` (`OptionLeg::time_to_expiry` / `TradingTimestamp::time_to_market_close_expiry`); delete file.
  - `cs-backtest/src/hedging/hedging_executor.rs` → delete uncalled `apply_hedging` module.
  - `cs-backtest/src/engine/backtest_use_case_helpers.rs` → rename to `cs-backtest/src/engine/trade_simulator.rs`.
  - `cs-backtest/src/engine/execution/helpers.rs` → replace `error_to_failure_reason` with `impl From<&ExecutionError> for FailureReason`; move `calculate_pnl_attribution` onto `CompositePricing::attribute_pnl`; move `run_batch` into `engine/batch.rs`; delete `helpers.rs`.
  - `cs-backtest/src/engine/execution/cost_helpers.rs` → move `ToTradingContext` into `cs-pricing`; move cost application onto `TradingCostCalculator` / `CostSettler`; delete `cost_helpers.rs`.
  - `cs-analytics/Cargo.toml` → remove unused `polars` dependency.
  - `cs-backtest/src/lib.rs` → remove `pub use cs_pricing::{...}` facade; update callers in `cs-cli` and `cs-python` to import pricing types directly from `cs-pricing`.
- **Outcome:** Zero `*helpers*` files across the workspace; `cs-analytics` is 100% Polars-free; `cs-backtest` no longer pretends to own `cs-pricing`.

### Phase P7 — Extract Pure Strategy Axis (`cs-strategy`)
- **Session:** [`S02-extract-pure-strategy-axis.md`](sessions/S02-extract-pure-strategy-axis.md)
- **Targets:**
  - Create workspace crate `cs-strategy` (depends on `cs-domain`, `cs-analytics`; optionally `MarketSnapshot` lifted to `cs-analytics` or `cs-domain`-compatible snapshot so `cs-strategy` has **zero** dependency on `cs-pricing`).
  - Move `strike_selection/` (`StrikeSelector`, `ATMStrategy`, `DeltaStrategy`, `SymmetricMultiLegSelector`) and `trade_factory_impl.rs` from `cs-pricing` → `cs-strategy`.
  - Move `rules/evaluator.rs` (`RuleEvaluator`) from `cs-pricing` → `cs-strategy`.
  - Move `timing_strategy.rs` (`TimingStrategy`) from `cs-backtest` → `cs-strategy` (keep rehedge schedule generation separate in hedging/position).
  - Define pure `trait OptionsStrategy` and concrete strategy structs (`CalendarSpreadStrategy`, `CalendarStraddleStrategy`, `ShortIronButterflyStrategy`, `LongIronButterflyStrategy`, `LongStraddleStrategy`, `ShortStraddleStrategy`, `PostEarningsStraddleStrategy`) in `cs-strategy/src/strategies/` — completely free of `PricingModel`, `FillPolicy`, `HedgeConfig`, `MarginConfig`, `BacktestConfig`, and repositories.
  - Reconcile `cs-domain/src/strategy/config.rs` (remove unused `struct TradeStrategy` name collision) and `cs-domain/src/config/position_spec.rs`.
  - Split `cs-domain/src/entities.rs` if helpful or clearly separate market-data entities (`EarningsEvent`) from trade structures (`CalendarSpread`, `LongStraddle`, etc.).
- **Outcome:** `cs-pricing` is **Valuation only** (surfaces, IV validation, HV, leg/composite pricers). `cs-strategy` is **pure Strategy only**.

### Phase P8 — Extract Position Mechanics (`cs-position`)
- **Session:** [`S03-separate-position-mechanics-hedging-and-pnl.md`](sessions/S03-separate-position-mechanics-hedging-and-pnl.md)
- **Targets:**
  - Create workspace crate `cs-position` (depends on `cs-domain`, `cs-analytics`, `cs-pricing`).
  - Move `hedging/` (`hedging_simulator.rs` → `HedgingEngine`, `delta_providers/`, rehedge schedule generator) from `cs-backtest` → `cs-position/src/hedging/`.
  - Decouple entry/exit trade valuation from path-dependent delta hedging so `HedgingEngine` can hedge any open `CompositeTrade` given `(entry_time, exit_time, entry_context, repos)`.
  - Move `post_trade/` (`attribution/`, `bpr.rs`, `hedging_analytics.rs`) from `cs-backtest` → `cs-position/src/analytics/` and `cs-position/src/margin/`.
  - Move per-trade result/PnL settlement (`CompositePricing` → `TradeResult` + cost application + Greek attribution) into `cs-position/src/settlement/` (decoupled from backtest orchestration).
- **Outcome:** PnL settlement, trading costs, dynamic delta hedging, BPR timelines, and Greek attribution are reusable library modules usable in backtests, campaigns, live tools, or notebooks.

### Phase P9 — Shrink `cs-backtest` to Pure Runner & Unify `campaign/`
- **Session:** [`S04-shrink-backtest-to-pure-runner-and-unify-campaign.md`](sessions/S04-shrink-backtest-to-pure-runner-and-unify-campaign.md)
- **Targets:**
  - Refactor `cs-backtest/src/engine/backtest_use_case.rs` so `BacktestRunner` / `BacktestUseCase` accepts **injected** collaborators (`strategy`, `selector`, `pricer`, optional `hedging_engine`, `cost_calculator`, `margin_config`, `attribution_config`) rather than constructing everything internally from a monolithic `BacktestConfig`.
  - Remove `execute_common` from any strategy trait — trade lifecycle orchestration belongs in `BacktestRunner` / `TradeSimulator`, not on `OptionsStrategy`.
  - Audit `cs-backtest/src/campaign/` (`CampaignUseCase`, `SessionExecutor`, `TradeExecutor`): replace `TradeExecutor`'s private duplicate `apply_hedging` and inline attribution with `cs-position`'s `HedgingEngine` and `PositionAttributionCalculator`, and consume `cs-strategy` directly.
- **Outcome:** `cs-backtest` is purely the data-stepping / session-loop simulation harness; zero duplicated hedging/execution code between `engine/` and `campaign/`.

### Phase P10 — Lock Library vs. Program Boundaries, `cs-studies` I/O & Docs
- **Session:** [`S05-enforce-library-vs-program-boundaries-and-docs.md`](sessions/S05-enforce-library-vs-program-boundaries-and-docs.md)
- **Targets:**
  - Make `cs-cli` (`factory/` + `commands/`) the single explicit composition root assembling: `cs-data` repos + `cs-strategy` strategy/selector/rules + `cs-pricing` pricer + `cs-position` hedging/settlement + `cs-backtest` runner.
  - Separate `cs-studies` pure study computation from Parquet writing (`save_to_parquet` in an explicit writer module / CLI command layer) and document `cs-studies` as offline empirical study pipelines.
  - Update `scripts/check_dependencies.py` with the full 10-crate forbidden-edge matrix (including `cs-strategy` and `cs-position`).
  - Extend `scripts/check_arch.sh` with deterministic checks:
    - Zero files matching `*_helpers.rs` or `helpers.rs` in `cs-*/src/`.
    - Zero `pub use cs_pricing::` re-exports in `cs-backtest/src/lib.rs`.
    - Zero `PricingModel`/`FillPolicy`/`HedgeConfig`/`BacktestConfig` references inside `cs-strategy/src/`.
    - Zero `polars` dependency in `cs-domain`, `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`.
  - Update `CONSTRAINTS.md`, `scripts/warning_baseline.json`, and `docs/architecture/bounded-context-map.md` to reflect the actual post-P10 workspace.
  - Move this initiative from `work/active/` → `work/archived/`.

---

## Decision Points to Confirm Before Moving to `work/active/`

1. **Crate granularity for Position Mechanics (P8):** Single crate `cs-position` (hedging + settlement + BPR + attribution) vs. two crates (`cs-hedging` + `cs-accounting`)? *Recommendation: single `cs-position` crate with `hedging/`, `settlement/`, `margin/`, `attribution/` submodules — cohesive, avoids tiny crates, and completely outside `cs-backtest`.*
2. **`cs-strategy` zero-dep on `cs-pricing` (P7):** Should we lift `MarketSnapshot` (`PreparedData`) so `cs-strategy` depends *only* on `cs-domain` + `cs-analytics` (strictly blind to `cs-pricing`)? *Recommendation: Yes — guarantees by compiler that strategies can never import `PricingModel`, `FillPolicy`, or `CompositePricer`.*
3. **`campaign/` disposition (P9):** Unify `campaign/` onto `cs-strategy` + `cs-position` (keeping `experimental-cli` feature green), or archive `campaign/` if unused? *Recommendation: Unify onto `cs-position` & `cs-strategy` so `CONSTRAINTS.md`'s 77 experimental-cli tests stay green with zero duplicated hedging code.*
