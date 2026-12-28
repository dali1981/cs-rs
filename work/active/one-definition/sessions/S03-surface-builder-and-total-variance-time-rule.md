# S03: surface builder and total-variance time rule

- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (R3, R8)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `PRC-08`, `PRC-09`, `PRC-11`
- **Numbers Move:** Yes (`D2` — strike/moneyness/delta surface IVs & expiry-day lookups) · **Decisions:** `D2` · **Status:** Not started

## Architectural Shift

Unify the two remaining option-bar-to-surface-point loops onto one shared bar-conversion path, and give `SpreadPricer::price_leg` a cohesive request parameter instead of nine positional arguments. Standardize cross-expiry interpolation and time-to-expiry across strike, moneyness, and delta surfaces to linear total variance measured to market close.

## Boundaries & Non-Goals

- Keep `build_iv_surface` and `build_iv_surface_with_spots` public signatures stable.
- Do not redesign quote, calibration, and model-pricing layers (deferred to its own spec).
- Preserve flat nearest-expiry extrapolation on single-expiry or missing-wing surfaces.

## Design Questions / Risks (Settle at Phase 1)

- Run in two distinct logical stages: behavior-preserving extraction (shared bar-to-point helper + leg request struct, verified at parity) before the math shift (total variance + market-close time rule), so every numerical delta is cleanly attributable to `D2`.
- Guard expiry-day lookups so pre-close lookups return `Some`, `tte <= 0` returns `None`, and variance is never divided by zero time.

## Acceptance Invariants

- One bar-to-surface-point implementation serves both builders; `price_leg` accepts a single named request value.
- Strike, moneyness, and delta surfaces agree between two flat expiries under linear total variance; `tte <= 0` returns `None`; pre-close expiry-day lookups return `Some`; single-expiry surfaces stay flat.
- Before/after parity delta and root cause are recorded in [`STATUS.md`](../STATUS.md); quality gates pass per [`PLAN.md`](../PLAN.md).
