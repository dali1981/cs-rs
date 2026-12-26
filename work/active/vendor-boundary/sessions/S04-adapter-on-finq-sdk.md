# S04: finq adapter on finq-sdk

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../../specs/SPEC-vendor-boundary.md) (R2, R6)
- **Status:** Blocked by S03

## Scope

1. Tests first: a corrupt file yields a read or parse error, not `NotFound`, for options and equity.
2. `FinqOptionsRepository` and `FinqEquityRepository` use `finq-sdk` only.
3. `cs-data` drops `finq-core` and `finq-flatfiles`.
4. Tighten the gate to allow `finq-sdk` alone.
5. Keep the path layout assumed by `asof_entry_time_spec.rs` in one test helper (VEN-07).

## Acceptance

`within_adapter_contract.rs` and `asof_entry_time_spec.rs` keep their assertions and pass. Demo golden unchanged.

Real-data parity is not covered by the fixtures. Compare one backtest on local finq data before and after, and record it in `STATUS.md`.
