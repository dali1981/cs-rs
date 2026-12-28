# S06: attribution pricing model and load invariants

- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (R6, R7, R8)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `STR-08`, `DOM-04`
- **Numbers Move:** Yes (`D3` — attribution on non-`StickyMoneyness` runs) · **Decisions:** `D3` · **Status:** Not started

## Architectural Shift

Propagate the run's configured `PricingModel` into position attribution instead of hard-coding `StickyMoneyness`. Close load-time and construction invariant bypasses so invalid `Strike` and `TimingConfig` values fail on deserialization and empty-leg `StructuredTrade::new` reports a dedicated no-legs error instead of `InvalidOptionType`.

## Boundaries & Non-Goals

- Keep `StructuredTrade` fields as-is (every construction already routes through `new`).
- Keep `HedgingEngine` provider dispatch and rehedge schedule unchanged.
- Preserve exact existing TOML/JSON wire keys for `Strike` and `TimingConfig`.

## Design Questions / Risks (Settle at Phase 1)

- Check all `SnapshotValuator` / `snapshot_collector` call sites to ensure every path receives the run's `PricingModel`.
- Confirm whether any stored test fixtures or configs hold invalid `Strike` or `TimingConfig` values that will legitimately start failing on load, and verify error messages name the offending field/value.

## Acceptance Invariants

- Deserializing a zero/negative `Strike` or out-of-range `TimingConfig` (e.g., `entry_hour: 24`) fails on load and names the field; empty-leg `StructuredTrade::new` returns a dedicated no-legs error.
- Attribution on a `StickyStrike` run values positions using `StickyStrike`.
- Before/after attribution deltas and final `R1`–`R8` audit are recorded in [`STATUS.md`](../STATUS.md); quality gates pass per [`PLAN.md`](../PLAN.md).
