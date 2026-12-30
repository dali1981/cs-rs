# S03: split `cs-domain` god files

- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R3)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-nothing-stale.md`](../audits/AUDIT-nothing-stale.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `DOM-08`
- **Status:** Done ([S03-plan](S03-plan.md))
- **Depends on:** [S01](S01-dead-code-deps-and-stubs.md), [S02](S02-trade-invariants-and-typed-units.md)

## Goal

Split the three remaining `cs-domain` god files (`hedging/mod.rs`, `value_objects.rs`, and `entities/structured_trade.rs`) into cohesive single-purpose submodules (`clean-design` R10) with zero behavior change.

## Scope

- Split `cs-domain/src/hedging/mod.rs` (1,462L) into focused submodules (e.g., types/config, trigger/state, costs/accounting, tests) with `mod.rs` as a thin module root.
- Split `cs-domain/src/value_objects.rs` (1,284L) into cohesive submodules under `cs-domain/src/value_objects/` (joining the 4 existing submodules there).
- Split `cs-domain/src/entities/structured_trade.rs` (1,265L) into focused submodules (e.g., definition/invariants, builders/constructors, serde, tests).
- Preserve existing public re-exports cleanly (without glob `pub use *`) so downstream crates stay green.

## Out of Scope

- Changing domain behavior, formulas, or serialization format.
- Splitting `cs-backtest` files (S04 / Initiative 07).
- Splitting `cs-domain` into multiple crates (`LAY-10` remainder is outside this initiative).

## How It Is Checked

- Mechanical/structural check: no remaining god file above target size in `cs-domain/src/{hedging,value_objects,entities}/`, zero glob re-exports (`tools/api-purity`).
- Full gate: `scripts/check.sh full`.
- Reference runs: zero number movement expected.
