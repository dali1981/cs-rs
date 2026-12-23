# Audit: Strategy ↔ Vehicle Coupling in `cs-rs`

- **Date:** 2026-12-23
- **Related Spec:** [`SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md`](../../../specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md)

## Point-in-Time Findings

1. **`OptionsStrategy` & `StrategyCatalog` hardcode payoff structures:** `cs-strategy/src/strategy.rs` and `cs-strategy/src/strategies/catalog.rs` bundle `TimingStrategy`, `RuleEvaluator`, and concrete spread types (`CalendarSpread`, `LongStraddle`, `ShortIronButterfly`, etc.). `Butterfly`, `Strangle`, `Condor`, and `IronCondor` exist in `cs-pricing`/`cs-position` but are not wired into `StrategyCatalog` or `cs backtest`.
2. **Missing vertical spreads:** No `VerticalSpread` entity/builder exists anywhere in `cs-domain` or `cs-strategy`, preventing clean directional/skew decomposition against butterflies and calendars.
3. **Incompatible result schemas:** `CalendarSpreadResult`, `StraddleResult`, `IronButterflyResult`, and `CalendarStraddleResult` expose different field names (`entry_cost` vs `entry_debit` vs `entry_credit`, per-share vs per-contract Greeks), forcing downstream Python scripts (`audit_lib.py`, `strategy_pattern_lib.py`) to branch per spread type and silently drop non-calendar IV fields.
4. **Fixed-dollar wing snapping & asymmetric `max_loss`:** `cs-strategy/src/strategies/iron_butterfly.rs` takes fixed `wing_width: Decimal`, causing `$10` wings to span `0.4%` on `$2,400` stocks vs `11%` on `$90` stocks. `cs-position/src/settlement/iron_butterfly_impl.rs` computes `max_loss` from `long_call - short_call` only (ignoring wider snapped lower wings).
5. **No shared-snapshot multi-vehicle execution:** Each strategy run independently loads market data and builds surfaces, and there is no tidy Parquet DataFrame export combining events, organic surface features, and paired vehicles.
