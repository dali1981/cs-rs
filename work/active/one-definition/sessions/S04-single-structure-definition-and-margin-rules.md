# S04: single structure definition and margin rules

- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (R4, R8)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `STR-06`, `STR-09`, `DOM-09`, `DOM-04`
- **Numbers Move:** No · **Decisions:** `D-S04-1`, `D-S04-2` (both `A`) · **Status:** Done · **Plan:** [`S04-plan.md`](S04-plan.md)

## Architectural Shift

Make `StructureKind` the sole structure identity across domain, strategy, position, and trading costs (retiring `TradeType`), and derive canonical vehicle ID listing and parsing from one table. Unify duplicated short-strangle margin and entry static-arbitrage rules onto one shared owner each, removing silent `_ => None` capital fallthroughs in settlement.

## Boundaries & Non-Goals

- Keep the closed `StructureKind` enum (no `dyn Trait` rewrite).
- Keep all 26 canonical vehicle IDs and their order unchanged.
- Preserve existing serialized and displayed strings in saved outputs.

## Design Questions / Risks (Settle at Phase 1)

- Audit every `TradeType` serialization, display, and match site in Phase 0 — check specifically whether callers rely on `TradeType::{Single, Custom}` or on `"calendar_spread"` / `"vertical_spread"` wire strings vs. `StructureKind`'s `"calendar"` / `"vertical"`, and pin output strings before swapping.
- Confirm malformed straddle legs still return `None` explicitly after removing `_ => None`, and document in the margin module which capital figure is authoritative for each report.

## Acceptance Invariants

- Single vehicle table round-trips all 26 IDs in unchanged order.
- Settlement and `RegTOptionEngine` produce identical short-strangle margin from one shared formula; entry static-arb logic has one shared owner.
- `TradeType` and the duplicate vehicle ID list are guarded out by `scripts/check_arch.sh`; full parity and quality gates pass per [`PLAN.md`](../PLAN.md).
