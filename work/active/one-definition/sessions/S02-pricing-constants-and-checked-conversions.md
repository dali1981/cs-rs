# S02: pricing constants and checked conversions

- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (R2, R6 rate, R8)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `PRC-13`, `STR-08`, `DOM-06`
- **Numbers Move:** No · **Decisions:** `D1` · **Status:** Done (`c849c21`)

## Architectural Shift

Establish a single source of truth for pricing defaults — risk-free rate in `cs-analytics`, market close in `cs-pricing`, solver bounds in `BSConfig`, and surface acceptance bounds in `IVValidator`. Replace silent `unwrap_or(0.0/0.5/1.0)` numeric conversion fallbacks in surface, model, and strike code with explicit `Option` or checked propagation so failed conversions are never masked as fabricated numbers.

## Boundaries & Non-Goals

- Per `D1`, do not introduce money/unit newtypes (`PerShare`, `PerContract`, etc. — deferred to Initiative #6).
- Do not introduce an injected `PricingConfig`; module constants suffice because nothing overrides these values today.
- Keep solver bounds (`0.0001..5.0`) and surface acceptance bounds (`0.01..5.0`) distinct — they enforce two different rules, each in one home.

## Design Questions / Risks (Settle at Phase 1)

- Confirm at Phase 0 whether `Decimal -> f64` conversion on a validated `Strike` can fail for any constructible value; if impossible, document that honestly in [`STATUS.md`](../STATUS.md) instead of inventing a contrived test.
- Ensure `check_arch.sh` guards on production `cs-*/src` do not reject legitimate test literals.

## Acceptance Invariants

- Exactly one canonical definition each exists for risk-free rate, market close, solver bounds, and surface bounds, enforced by `scripts/check_arch.sh`.
- Zero silent `0.0`, `0.5`, or `1.0` conversion substitutes remain in surface, model, or strike paths (unrepresentable inputs yield `None` / skipped point).
- Full parity (`fixtures/demo_golden.txt` and `configs/reference.toml`) and quality gates pass per [`PLAN.md`](../PLAN.md).
