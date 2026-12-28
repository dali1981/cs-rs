# Audit: one definition per concept

- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md)
- **Home:** [`README.md`](../README.md) · **Plan:** [`PLAN.md`](../PLAN.md) · **Status:** [`STATUS.md`](../STATUS.md)
- **Baseline:** `0917d9c` (`refactor/one-execution-path`) · 2026-12-28
- **Method:** `grep` and reading. Nothing was executed, so behaviour claims need the failing test in their session first.

| Finding | State | Evidence now | Session |
|---|---|---|---|
| `PRC-08` | Open | `SpreadPricer::build_iv_surface` (`spread_pricer.rs:693`) has no caller. `iv_surface_builder.rs` still has two per-bar loops (`:20`, `:132`), each with its own `BSConfig::default()` and 16:00. **S01: `SpreadPricer` copy deleted (`f660ae3`).** | S01, S03 |
| `PRC-09` | Open | `iv_surface.rs:213` interpolates IV in √T; `iv_model.rs:173` copies it; `delta_surface.rs:163` uses total variance. `delta_surface.rs:93` and `iv_model.rs` count whole days. | S03 |
| `PRC-11` | Partly | Trait and multi-pricers gone (initiative 3). File is 783 lines; `price_leg` takes 9 arguments; `PricingError::{NoData, MissingColumn, Polars}` remain (`NoData` has one test-stub caller in `cs-position/src/attribution/daily_marks.rs`). **S01: unused `PricingError` variants deleted (`f660ae3`).** | S01, S03 |
| `PRC-13` | Open | `0.05` in `selection/atm.rs`, `selection/delta.rs`, `hedging/engine.rs` (5), `attribution/`, `iv_model.rs:255`, `black_scholes.rs:28`, `portfolio_allocator.rs:85`; two named constants (`surface_features.rs:8`, `structured_df.rs:17`). Two distinct IV bound ranges each keep one home: solver bounds in `BSConfig` (`0.0001..5.0`) vs. surface acceptance bounds in `IVValidator::default` (`0.01..5.0`). Silent numeric fallback sites (`unwrap_or(0.0/0.5/1.0)`): `iv_surface.rs:27,198,204`, `delta_surface.rs:45,56`, and `iv_model.rs:272`. `calculate_pnl_attribution` has no caller. **S01: spread attribution deleted (`f660ae3`).** | S01, S02 |
| `STR-06` | Partly | `CANONICAL_VEHICLE_IDS` (`vehicle.rs:26`) sits beside `lookup_canonical_vehicle`. `structured_trade_impl.rs:114-185` has a `_ => None` on premiums and re-states margin formulas. | S04 |
| `STR-07` | Open | `compose.rs:232` picks the floor from `config.spread` (alongside `build_execution_config` presets, including IV caps, in `compose.rs`); `cs matrix` leaves it at the default `Calendar` (`args/matrix.rs:274`), so every vehicle gets calendar thresholds. `SignalSpec.timing` and `TimingStrategy` (`cs-strategy/src/timing.rs`) have no runtime reader. | S05 |
| `STR-08` | Open | Rate literals above; `valuation.rs:81` and `snapshot_collector.rs:348` hard-code `StickyMoneyness`. | S02, S06 |
| `STR-09` | Partly | `HedgeState` unused. Strangle margin written in `structured_trade_impl.rs:132` and `bpr/mod.rs:419`. Static arb written in `structured_trade_impl.rs:189` and `sizing/unit_risk.rs:337`. **S01: `HedgeState` already gone (`1b67bfe`); guard added (`f660ae3`).** | S01, S04 |
| `DOM-04` | Partly | Legacy entities gone. `Strike` and `TimingConfig` still derive `Deserialize` unchecked; `StructuredTrade::new` reports no legs as `InvalidOptionType`. | S06 |
| `DOM-06` | Open | `From<Strike> for f64` substitutes `0.0`. Newtypes: see D1. | S02 |
| `DOM-07` | Partly | `TradeFactory`, `RollableTrade` gone. `TradeTiming` unused outside `cs-domain` and the `cs-strategy` enum. Rest: see D4. **S01: `TradeTiming` deleted (`f660ae3`).** | S01, S05 |
| `DOM-09` | Partly | `MultiLegStrategyType`, `MultiLegStrategyConfig`, the domain `SpreadType`/`DistanceSpec`, `TradeStructure` and `FailedTrade` have no user. `TradeType` (`cs-domain/src/trading_costs/context.rs:52`) mirrors `StructureKind` one to one, plus `Single` and `Custom` (`#[default]`) variants and `CalendarSpread`/`VerticalSpread` snake_case names differing from `StructureKind`'s `Calendar`/`Vertical`. **S01: dead multi-leg and strategy types deleted (`f660ae3`).** | S01, S04 |
