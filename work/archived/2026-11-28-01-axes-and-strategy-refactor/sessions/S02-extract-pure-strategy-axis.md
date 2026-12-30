# Session S02 (P7): Extract Pure Strategy Axis (`cs-strategy`)

- **Implements Spec:** [`SPEC-axes-and-strategy-abstraction.md`](../../../specs/SPEC-axes-and-strategy-abstraction.md) — §3, §4
- **Addresses Audit Defects:** D-01, D-02
- **Depends On:** [S01](S01-purge-helpers-dead-code-and-polars.md)
- **Status:** Done

## Objective

Create a dedicated, pure **`cs-strategy`** crate so that every options strategy (what structure to trade, when to enter/exit, how to select strikes/expirations, and what entry rules apply) can be read, tested, and composed in one place—with **zero** reference to `PricingModel`, `FillPolicy`, `HedgeConfig`, `MarginConfig`, `TradingCostConfig`, `BacktestConfig`, or simulation loops.

## Concrete Tasks

1. **Decouple `MarketSnapshot` (`PreparedData`) so `cs-strategy` does not depend on `cs-pricing`:**
   - Evaluate lifting `MarketSnapshot { spot: SpotPrice, surface: IVSurface, chain: Vec<OptionBar> }` (currently `cs_pricing::market_snapshot::PreparedData`) into a small shared module or accepting `(spot: &SpotPrice, surface: &IVSurface)` directly in `RuleEvaluator` and `StrategyContext`.
   - Confirm `cs-strategy/Cargo.toml` depends **only** on `cs-domain` and `cs-analytics` (zero dependency on `cs-pricing`, `cs-data`, `cs-backtest`, `polars`).
2. **Create `cs-strategy` workspace crate:**
   - Register `"cs-strategy"` in root `Cargo.toml` `[workspace.members]` and `[workspace.dependencies]`.
   - Organize cleanly:
     - `cs-strategy/src/strategy.rs` — `OptionsStrategy` trait, `StrategyContext`, `StrategyRejection`, `EntryMetrics`.
     - `cs-strategy/src/strategies/` — one small, readable file (or cohesive module) per pure strategy:
       - `calendar_spread.rs` (`CalendarSpreadStrategy`)
       - `calendar_straddle.rs` (`CalendarStraddleStrategy`)
       - `iron_butterfly.rs` (`ShortIronButterflyStrategy`, `LongIronButterflyStrategy`)
       - `straddle.rs` (`LongStraddleStrategy`, `ShortStraddleStrategy`, `PostEarningsStraddleStrategy`)
       - `catalog.rs` (`StrategyCatalog` / enum dispatch, constructed from pure strategy params — NOT `&BacktestConfig`)
     - `cs-strategy/src/selection/` — move `StrikeSelector`, `ATMStrategy`, `DeltaStrategy`, `DeltaScanMode`, `SymmetricMultiLegSelector`, and `DefaultTradeFactory` out of `cs-pricing`.
     - `cs-strategy/src/rules/` — move `RuleEvaluator` out of `cs-pricing`.
     - `cs-strategy/src/timing.rs` — move `TimingStrategy` (entry/exit/lookahead only; split `rehedge_times` out to hedging/position) from `cs-backtest`.
3. **Reconcile duplicate strategy types in `cs-domain`:**
   - Delete unused `cs-domain/src/strategy/config.rs::TradeStrategy` (resolves the name collision) and audit/consolidate `TradeStructureConfig`, `TradeStructure`, and `PositionSpec` so there is one canonical strategy vocabulary.
   - Ensure `cs-domain` remains 0-internal-deps and 0 API-purity violations.
4. **Slim `cs-pricing` to Valuation only:**
   - After moving `strike_selection/`, `rules/`, and `trade_factory_impl.rs` to `cs-strategy`, `cs-pricing` contains *only*: `iv_surface_builder`, `iv_validation`, `historical_volatility`, `market_snapshot`, `spread_pricer`, `composite_pricer`, `multi_leg_pricer`.
5. **Update `cs-backtest` to consume `cs-strategy::OptionsStrategy`:**
   - Replace the old `cs-backtest/src/engine/trade_strategy/` strategy structs with thin adapters (to be dissolved completely in S04) that combine an `OptionsStrategy` + `TradePricer`.
   - Update `scripts/check_dependencies.py` with `cs-strategy` rules.

## Acceptance Criteria & Verification

- Opening `cs-strategy/src/strategies/` shows every options strategy clearly in ~30–50 lines each with **zero** imports of `PricingModel`, `FillPolicy`, `HedgeConfig`, `MarginConfig`, `BacktestConfig`, or repositories.
- `cs-pricing` has zero strike-selection or rule-evaluation modules.
- `scripts/check.sh task` passes; `fixtures/demo_golden.txt` matches byte-for-byte.
- `python3 scripts/check_dependencies.py` confirms `cs-strategy` has zero path to `cs-pricing`, `cs-data`, `cs-backtest`, `cs-studies`, `cs-cli`.
