# Session S03 (P8): Separate Position Mechanics (`cs-position`) — Hedging, Settlement, Costs, BPR & Attribution

- **Implements Spec:** [`SPEC-axes-and-strategy-abstraction.md`](../../../specs/SPEC-axes-and-strategy-abstraction.md) — §3, §5
- **Addresses Audit Defects:** D-06
- **Depends On:** [S02](S02-extract-pure-strategy-axis.md)
- **Status:** Done

## Objective

Extract all position-level financial mechanics—path-dependent delta hedging, delta providers, PnL & cost settlement, BPR timelines, and Greek attribution—out of `cs-backtest` into a composable **`cs-position`** library crate so that PnL and hedging can be run anywhere (backtests, campaigns, live position tools, notebooks).

## Concrete Tasks

1. **Create `cs-position` workspace crate:**
   - Register `"cs-position"` in root `Cargo.toml` `[workspace.members]` and `[workspace.dependencies]`.
   - Dependencies: `cs-domain`, `cs-analytics`, `cs-pricing` (zero dependency on `cs-strategy`, `cs-backtest`, `cs-data`, `cs-studies`, `polars`).
2. **Move and decouple Hedging (`cs-position/src/hedging/`):**
   - Move `cs-backtest/src/hedging/delta_providers/` → `cs-position/src/hedging/delta_providers/`.
   - Move `rehedge_times` schedule generation (split off `TimingStrategy` in S02) into `cs-position/src/hedging/schedule.rs` (`RehedgeSchedule`).
   - Refactor `hedging_simulator.rs` into a cohesive `HedgingEngine` struct in `cs-position/src/hedging/engine.rs` that:
     - Exposes a pure hedging trajectory method `simulate_hedge_path(&trade, entry_ctx, entry_time, exit_time, hedge_config, repos)` independent of trade exit pricing, AND
     - Provides `simulate_position_with_hedging(...)` for callers that want entry→rehedges→exit in one pass.
3. **Move Post-Trade Analytics & Margin (`cs-position/src/attribution/`, `cs-position/src/margin/`):**
   - Move `cs-backtest/src/post_trade/attribution/` (`GreeksComputer`, `SnapshotCollector`, `PositionAttributionCalculator`) → `cs-position/src/attribution/`.
   - Move `cs-backtest/src/post_trade/bpr.rs` (`BprTimelineBuilder`, `BprPricingContext`, `HasBprTimeline`) → `cs-position/src/margin/bpr.rs`.
   - Move `cs-backtest/src/post_trade/hedging_analytics.rs` (`HedgingComparison`, `HedgingStats`) → `cs-position/src/hedging/analytics.rs`.
4. **Move Trade Settlement & Cost Application (`cs-position/src/settlement/`):**
   - Move per-instrument entry validation + gross PnL / result construction (`ExecutableTrade` split into `TradeSettlement` / `SettleableTrade`) and cost settlement (`CostSettler`) out of `cs-backtest/src/engine/execution/` into `cs-position/src/settlement/`.
   - Ensure gross PnL, net-of-cost PnL, hedge PnL, and leg Greek attribution are all computed cleanly through `cs-position` types.
5. **Update `scripts/check_dependencies.py`:**
   - Enforce `cs-position` forbidden edges (cannot reach `cs-data`, `cs-strategy`, `cs-backtest`, `cs-studies`, `cs-cli`, `cs-python`, `polars`).

## Acceptance Criteria & Verification

- `cs-backtest` no longer contains `hedging/` or `post_trade/` directories.
- A unit/integration test inside `cs-position` computes PnL + trading costs + delta hedging + Greek attribution on a position using mock repos with **zero** import of `cs-backtest`.
- `scripts/check.sh task` passes; `fixtures/demo_golden.txt` matches byte-for-byte.
- `python3 scripts/check_dependencies.py` passes with 0 violations.
