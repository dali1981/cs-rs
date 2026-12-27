# S01: one expiry per event

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R3, R4)
- **Findings:** STR-02
- **Status:** In Progress

## Scope

1. Choose the single-expiry date once per event and pass it to every single-expiry vehicle.
2. Decide what `--selection delta` does for vehicles that ignore it: apply it or reject.

## Acceptance

- Each finding has a test that failed before its fix, or a note that it did not reproduce.
- A test with 4-day and 11-day expiries gives every vehicle the same `front_expiry`.
