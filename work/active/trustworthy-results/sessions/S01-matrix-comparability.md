# S01: one expiry per event

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R3, R4)
- **Findings:** STR-02
- **Status:** Done (see [`STATUS.md`](../STATUS.md))

## Scope

1. Replace `min_straddle_dte` and per-kind expiry selection with structure-agnostic per-slot expiry rules (`ExpiryRule` / `ExpirySchedule`) and declarative `LegSpec` recipes resolved once per event so every vehicle bound to a slot gets the exact same expiration.
2. Option 2A: reject `--selection delta` (and unused `vol_model = svi` / `--target-delta` under ATM) on vehicles that do not support delta strike selection; delete dead ATM-fallback methods from `DeltaStrategy`.

## Acceptance

- Each finding has a test that failed before its fix, or a note that it did not reproduce.
- A test with 4-day and 11-day expiries gives every vehicle the same `front_expiry`.
