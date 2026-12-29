# Provisional: `StructuredTrade::new` leg-shape invariants & malformed two-put short straddle capital

**State:** Done in [S02](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S02-trade-invariants-and-typed-units.md).

- **Status:** Provisional (out-of-scope observations from [`one-definition/sessions/S04-plan.md`](../../archived/2026-12-26-01-cleanup-04-one-definition/sessions/S04-plan.md) implementation & validation)
- **Date:** 2026-12-28
- **Related Finding / Spec:** `DOM-04`, [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md) (R7 in S06) / future domain-invariant cleanup

## Observations

1. **Unchecked leg-shape invariants in `StructuredTrade::new` (`cs-domain/src/entities/structured_trade.rs`):**
   - `StructuredTrade::new` currently validates 4-strike ordering/shape for `Condor` / `IronCondor` and rejects empty legs (currently reporting `InvalidOptionType`, tracked for S06 under `DOM-04` / R7), but does **not** validate leg count, option-right pairing, or expiry structure for other `StructureKind` variants (e.g. a `Straddle` with 3 legs or two calls, or a `Calendar` / `CalendarStraddle` whose legs share a single expiry).
   - Today `VehicleSpec` / `vehicle.rs` enforces valid shapes in production (strictly ordered expiry slots and canonical leg templates), so malformed trades can only arise from direct `StructuredTrade::new` callers or deserialized test fixtures.

2. **Malformed two-put "short straddle" capital fallthrough (`cs-position/src/settlement/structured_trade_impl.rs`):**
   - Because two short puts have mathematically bounded downside at `S = 0`, `theoretical_max_loss` is `Some(...)`, so `capital_required_per_contract` returns the bounded-loss capital figure before reaching the `StructureKind::Straddle` arm rather than returning `None`.
   - Enforcing leg-shape invariants at `StructuredTrade::new` (observation 1) would make this state unconstructible at the domain boundary rather than relying on downstream settlement checks.

## Suggested Home

- Empty-legs error variant (`DOM-04` / R7) stays in **S06**.
- Broader per-`StructureKind` leg-count / option-right / expiry validation in `StructuredTrade::new` can be scoped into a follow-up domain-invariants pass (or S06 if the owner opts to expand `DOM-04`).
