# ADR-0012: Pure Strategy and Position Axes; I/O-Free Studies

Status: Accepted; implemented 2026-11-28 (SPEC-AXES-001, P6–P10)
Date: 2026-11-28

## Context

Prior to this refactor, `cs-backtest` coupled four orthogonal axes in the same crate and modules:
1. **Strategy** (entry/exit timing, trade selection, market rules) was mixed with pricing models, fill policies, and hedge/margin/backtest configuration.
2. **Pricing** (`cs-pricing`) hosted strategy selection/rules and re-exported them through `cs-backtest`.
3. **Position Mechanics** (delta hedging, settlement, margin/BPR, PnL attribution) lived inside `cs-backtest` alongside campaign execution, with duplicated hedge simulation logic.
4. **Studies** (`cs-studies`) depended on `polars` to serialize Parquet files directly from study use cases.

## Decision

Separate the workspace into pure, composable library axes and thin program entrypoints:

1. **`cs-strategy` (Pure Strategy Axis):** Depends only on `cs-domain` and `cs-analytics`, with **zero** dependency on `cs-pricing`, `cs-data`, `cs-position`, or `cs-backtest`. Owns `MarketSnapshot`, `selection/`, `rules/`, `timing`, and `strategies/`.
2. **`cs-pricing` (Pure Valuation Axis):** Depends only on `cs-domain` and `cs-analytics`. Owns option/strategy pricing, volatility surfaces, and Greeks—no strategy selection or rule evaluation.
3. **`cs-position` (Pure Position Mechanics Axis):** Depends on `cs-domain`, `cs-analytics`, and `cs-pricing`. Owns `hedging/` (`HedgingEngine::simulate_hedge_path`), `settlement/`, `margin/`, and `attribution/`. Both `cs-backtest` single-session execution and `campaign/` execution share `cs-position` rather than duplicating hedge loops.
4. **`cs-studies` (I/O-Free Research Axis):** Depends on `cs-domain`, `cs-analytics`, and `cs-pricing` (zero `polars` dependency). Parquet serialization of study outputs lives in `cs-cli/src/output/atm_iv.rs`.
5. **`cs-backtest` (Pure DI Runner):** Composes `cs-strategy`, `cs-pricing`, `cs-position`, and `cs-domain` via `BacktestDependencies` and `BacktestUseCase::new`, without re-exporting `cs-pricing` or owning helper/facade modules.

## Consequences

- Dependency direction is enforced across all 10 crates by `scripts/check_dependencies.py` (56 forbidden-edge rules) and `scripts/check_arch.sh`.
- `cs-strategy`, `cs-position`, `cs-pricing`, and `cs-studies` can be tested and reused by `cs-backtest`, `cs-cli`, and `cs-python` without pulling in CLI (`clap`) or DataFrame/Parquet I/O (`polars`).
