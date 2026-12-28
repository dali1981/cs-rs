# S01: delete dead second definitions

- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (R1, R8)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `DOM-09`, `DOM-07`, `STR-09`, `PRC-08`, `PRC-11`, `PRC-13`
- **Numbers Move:** No · **Decisions:** None · **Status:** Done (`f660ae3`)

## Architectural Shift

Remove dead second definitions of concepts that already have a live owner: unused multi-leg, strategy, and hedging types in `cs-domain`, the duplicate `SpreadPricer::build_iv_surface` and unused `PricingError` variants in `cs-pricing`, and the unused `calculate_pnl_attribution` in `cs-analytics`. Lock each retired name out in `scripts/check_arch.sh` so subsequent consolidation sessions only touch live code.

## Boundaries & Non-Goals

- Keep `GenericHedgeState` and `iv_surface_builder::build_iv_surface` intact.
- Do not touch live `StructureKind` or `TradeType` (deferred to `S04`).
- Leave general dead-code cleanup unrelated to duplicate definitions to Initiative #6 (`nothing-stale`).

## Design Questions / Risks (Settle at Phase 1)

- Re-verify every item listed in [`AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) still has zero production callers; skip and note any symbol that gained a live user.
- Confirm the replacement error variant for the `PricingError::NoData` test stub in `daily_marks.rs`.
- Confirm word-boundary guard regexes in `scripts/check_arch.sh` do not false-positive on `GenericHedgeState` or the surviving surface builder.

## Acceptance Invariants

- New `check_arch.sh` guards fail before deletion and pass after.
- Zero dead duplicate definitions listed for `S01` remain in production code.
- Full parity (`fixtures/demo_golden.txt` and `configs/reference.toml`) and quality gates pass per [`PLAN.md`](../PLAN.md).
