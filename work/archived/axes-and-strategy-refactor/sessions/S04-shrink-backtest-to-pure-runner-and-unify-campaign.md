# Session S04 (P9): Shrink `cs-backtest` to Pure Runner & Unify `campaign/`

- **Implements Spec:** [`SPEC-axes-and-strategy-abstraction.md`](../../../specs/SPEC-axes-and-strategy-abstraction.md) — §2 (Invariants 4, 5), §7
- **Addresses Audit Defects:** D-01, D-07, D-10
- **Depends On:** [S03](S03-separate-position-mechanics-hedging-and-pnl.md)
- **Status:** Done

## Objective

Reduce `cs-backtest` to a pure, composable **simulation runner**: it loads events/data via ports, steps through sessions, asks an injected `OptionsStrategy` what to trade, prices via an injected `TradePricer`, delegates hedging/settlement/BPR/attribution to `cs-position`, and aggregates `BacktestResult` / `RunOutput`. Simultaneously eliminate the duplicate execution/hedging pipeline in `campaign/`.

## Concrete Tasks

1. **Introduce explicit DI into `BacktestRunner` / `BacktestUseCase`:**
   - Separate the runner (`BacktestRunner`) from monolithic `BacktestConfig` construction:
     - Inject `options_repo`, `equity_repo`, `earnings_repo`
     - Inject `strategy: impl OptionsStrategy` (or `StrategyCatalog`), `selector: Box<dyn StrikeSelector>`
     - Inject `pricer` (with `PricingModel` + `FillPolicy`)
     - Inject optional `hedging_engine` / `hedge_config`, `cost_calculator`, `margin_config`, `attribution_config`
   - Move trade lifecycle orchestration (`prepare` → `rules` → `select_trade` → `validate_structure` → `price_entry` → `validate_entry` → `hedge/exit` → `settle` → `costs` → `bpr` → `attribution`) into `BacktestRunner` / `TradeSimulator` instead of a default method on a strategy trait.
   - Delete obsolete `cs-backtest/src/engine/trade_strategy.rs` and `strategies.rs`.
2. **Unify `cs-backtest/src/campaign/` onto `cs-strategy` and `cs-position`:**
   - Remove the private duplicate `TradeExecutor::apply_hedging` in `cs-backtest/src/campaign/trade_executor.rs` and delegate to `cs_position::hedging::HedgingEngine`.
   - Reuse `cs_position::attribution::PositionAttributionCalculator` and `cs_position::settlement` in `TradeExecutor`.
   - Route trade creation through `cs-strategy`'s selection/factory abstractions rather than bespoke campaign glue.
3. **Update `cs-cli` and `cs-python` wiring:**
   - Update `cs-cli/src/factory/use_case_factory.rs` and `cs-cli/src/commands/backtest.rs` to compose `OptionsStrategy`, `StrikeSelector`, `TradePricer`, `cs-position` services, and `BacktestRunner` explicitly.
   - Update `cs-python/src/backtest.rs` to compose the same clean pipeline.

## Acceptance Criteria & Verification

- `cs-backtest/src/` contains only the simulation runner (`engine/`), run contract (`run_contract.rs`), session/campaign runner (`campaign/`), and thin execution config (`config/`).
- Zero strategy definitions, zero delta providers, zero attribution/BPR calculators, and zero duplicate `apply_hedging` methods remain in `cs-backtest`.
- `scripts/check.sh full` passes (all workspace tests + `cs-cli --features experimental-cli` 77 tests + `cs-python` build + `demo_smoke` golden match).
