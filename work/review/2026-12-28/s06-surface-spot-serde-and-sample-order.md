# Provisional: minute-aligned surface spot, `StructuredTrade` serde bypass, and `--no-parallel` sample order

**State:** Done. Obs. 1 (`surface_spot` documented/pinned; redesign deferred to [pricing-data-calibration-decoupling.md](../2026-12-27/pricing-data-calibration-decoupling.md)) and Obs. 2 (`StructuredTrade` private fields & serde `TryFrom`) done in [S02](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S02-trade-invariants-and-typed-units.md); Obs. 3 (the order of `Sample Trades`) done in [S04](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S04-engine-split-parallel-and-hedging-ports.md).

- **Status:** Provisional (out-of-scope observations from [`one-definition/sessions/S06-plan.md`](../../archived/2026-12-26-01-cleanup-04-one-definition/sessions/S06-plan.md) implementation & validation)
- **Date:** 2026-12-28
- **Related Finding / Spec:** `STR-08`, `DOM-04`, [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md) (R6, R7)

## Observations

1. **Minute-aligned IV surface carries `latest_spot`, not the snapshot spot (`cs-pricing/src/iv_surface_builder.rs`):**
   - `build_iv_surface_minute_aligned` sets `surface.spot_price()` to the spot at the latest option print in the chain (`latest_spot`), rather than the equity spot at the requested snapshot timestamp.
   - When all option bars in a chain share one print minute, every point's `spot_at_bar` equals `surface.spot_price()`, so `StickyStrike` and `StickyMoneyness` agree at lookup time even if equity spot moved between that print minute and the snapshot timestamp.
   - Whether `build_iv_surface_minute_aligned` should store the snapshot timestamp's spot on the surface is a pricing-semantics decision outside S06.

2. **`StructuredTrade` derives `Deserialize` directly with public fields (`cs-domain/src/entities/structured_trade.rs`):**
   - While `StructuredTrade::new` now rejects empty legs with `ValidationError::NoLegs`, `StructuredTrade` still derives `Deserialize` directly over public fields, so deserializing JSON directly into `StructuredTrade` can bypass `new` and construct a zero-leg trade.
   - Privatizing `StructuredTrade` fields (or routing `Deserialize` through `TryFrom`) was explicitly out of scope for `SPEC-one-definition.md` and can be grouped with the broader `StructuredTrade` invariant follow-up in [`s04-structured-trade-leg-validation-and-malformed-put-straddle.md`](s04-structured-trade-leg-validation-and-malformed-put-straddle.md).

3. **Non-deterministic `Sample Trades` ordering under `--no-parallel`:**
   - Two identical `cs backtest ... --no-parallel` runs produce identical aggregate metrics, P&L, and attribution totals, but print `Sample Trades` in different symbol order (observed during both S06 implementation and validation).
   - Sorting results deterministically (e.g., by `(entry_time, symbol)`) would make CLI output and JSON diffs reproducible across runs.
