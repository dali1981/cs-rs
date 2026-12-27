# Session S01 (P6): Purge `*helpers*`, Dead Code, Unused `polars`, and Leaky Re-Exports

- **Implements Spec:** [`SPEC-axes-and-strategy-abstraction.md`](../../../specs/SPEC-axes-and-strategy-abstraction.md) — §2 (Invariants 1, 6), §6
- **Addresses Audit Defects:** D-03, D-04, D-05, D-08, D-09
- **Status:** Done

## Objective

Eliminate all script-style `*helpers*` modules, remove dead code (`greeks_helpers` 6/7 functions, `hedging_executor.rs`), drop the unused `polars` dependency from `cs-analytics`, and remove the `cs-pricing` re-export facade from `cs-backtest/src/lib.rs` so crate boundaries are honest before extracting `cs-strategy` (S02) and `cs-position` (S03).

## Concrete Tasks

1. **Eliminate `cs-pricing/src/greeks_helpers.rs`:**
   - Add `TradingTimestamp::years_to_market_close(&self, expiration: NaiveDate) -> f64` (or `OptionLeg::time_to_expiry(&self, at: DateTime<Utc>) -> f64`) in `cs-domain`.
   - Update all 4 call sites of `leg_time_to_expiry` (`post_trade/attribution/greeks_computer.rs`, `hedging/delta_providers/common.rs`, `historical_average_iv.rs`, `current_market_iv.rs`) to call the domain method directly.
   - Keep the `analytics_and_domain_use_the_same_year` test in `cs-pricing/src/lib.rs` (or `cs-pricing/src/iv_surface_builder.rs`).
   - Delete the 6 uncalled functions (`compute_straddle_greeks`, `compute_spread_net_greeks`, `compute_iron_butterfly_net_greeks`, `compute_calendar_straddle_net_greeks`, `compute_iv_change`, `average_iv`) and remove `cs-pricing/src/greeks_helpers.rs`.
2. **Delete dead `cs-backtest/src/hedging/hedging_executor.rs`:**
   - Verify via `rg` zero callers outside `hedging_executor.rs`; remove module declaration and re-export from `cs-backtest/src/hedging/mod.rs` and `cs-backtest/src/lib.rs`.
3. **Rename `cs-backtest/src/engine/backtest_use_case_helpers.rs` → `trade_simulator.rs`:**
   - Update internal imports (`crate::engine::trade_simulator::{PrepareError, TradeSimulator}`).
4. **Dissolve `cs-backtest/src/engine/execution/helpers.rs`:**
   - Implement `impl From<&ExecutionError> for FailureReason` in `execution/types.rs` (delete `error_to_failure_reason`).
   - Move `calculate_pnl_attribution` / `optional_pnl_attribution` onto a method on `CompositePricing` (or a dedicated `LegAttributionCalculator` struct in `post_trade/attribution/`).
   - Move `run_batch` to `engine/batch.rs` (as `BatchExecutor::run` or clean module `batch`).
   - Delete `execution/helpers.rs`.
5. **Dissolve `cs-backtest/src/engine/execution/cost_helpers.rs`:**
   - Move `trait ToTradingContext` and its impls next to `CompositePricing` and `multi_leg_pricer` structs in `cs-pricing`.
   - Add `TradingCostCalculator::apply_to_result(...)` (or `CostSettler` struct) so callers invoke a typed service instead of a free helper function.
   - Delete `execution/cost_helpers.rs`.
6. **Drop unused `polars` from `cs-analytics/Cargo.toml`:**
   - Remove `polars = { workspace = true }` from `cs-analytics/Cargo.toml`.
7. **Remove `cs-pricing` re-export facade from `cs-backtest/src/lib.rs`:**
   - Remove `pub use cs_pricing::{...}` and the re-exported pricer/helper/validator symbols from `cs-backtest/src/lib.rs`.
   - Update `cs-backtest` internals, `cs-cli`, `cs-python`, and integration tests to import `cs_pricing::*` directly.

## Acceptance Criteria & Verification

- `find cs-* -name "*helper*"` prints nothing.
- `rg "polars" cs-analytics/Cargo.toml` prints nothing.
- `rg "pub use cs_pricing" cs-backtest/src/lib.rs` prints nothing.
- `scripts/check.sh task` passes (including `cs-cli --features experimental-cli` and `demo_smoke` golden match).
- `python3 scripts/check_dependencies.py && bash scripts/check_public_api.sh && python3 scripts/check_warning_budget.py` all exit `0`.
