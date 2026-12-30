# S02: `StructuredTrade` invariants, serde validation, and typed money units

- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R2)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-nothing-stale.md`](../audits/AUDIT-nothing-stale.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings / Handoffs:** `DOM-04` (remainder), `DOM-06` (`D1 = A`), plus [`s02-deferred-conversions-and-newtypes.md`](../../../review/2026-12-28/s02-deferred-conversions-and-newtypes.md), [`s04-structured-trade-leg-validation-and-malformed-put-straddle.md`](../../../review/2026-12-28/s04-structured-trade-leg-validation-and-malformed-put-straddle.md), and [`s06-surface-spot-serde-and-sample-order.md`](../../../review/2026-12-28/s06-surface-spot-serde-and-sample-order.md)
- **Depends on:** [S01](S01-dead-code-deps-and-stubs.md)
- **Status:** Done · [`S02-plan.md`](S02-plan.md)

## Goal

Enforce per-`StructureKind` leg invariants on `StructuredTrade` across both `new()` and `Deserialize`, introduce `PerShare` and `PerContract` money newtypes, remove dead `occ_ticker()`/`SpotPrice::to_f64()` helpers, and replace remaining silent `.unwrap_or(0.0)` conversion sites.

## Scope

- **`StructuredTrade` validation & serde (`s04`, `s06`):**
  - Add per-`StructureKind` leg count, option right, and expiry invariants in `StructuredTrade::new` (rejecting malformed inputs such as a two-put short straddle).
  - Route `Deserialize` for `StructuredTrade` through `StructuredTrade::new` (no public-field deserialization bypass; `clean-design` R5).
  - Verify `surface_spot = latest_spot?` in `cs-pricing/src/iv_surface_builder.rs` (`s06`) and fix or document if valid.
- **`DOM-06` unit newtypes & conversions (`D1 = A`, `s02`):**
  - Introduce `PerShare` and `PerContract` newtypes (with explicit ×100 conversion methods) at the pricing/position/backtest boundaries where per-share and per-contract values cross.
  - Delete dead `OptionLeg::occ_ticker()` and `SpotPrice::to_f64()`.
  - Audit the remaining non-pricing `.unwrap_or(0.0)` / `.unwrap_or(0)` conversion sites from `s02` and replace silent zero fallbacks with checked/explicit handling.

## Out of Scope

- `Shares`, `Ratio`, and `Symbol` newtypes (deferred per `D1 = A` unless trivial).
- Splitting `cs-domain` god files (S03).
- Changing `cs-backtest/src/engine/` or `investment/` layout (S04 / Initiative 07).

## How It Is Checked

- Red-phase tests:
  - Malformed two-put short straddle fails in both `StructuredTrade::new` and `serde_json::from_str::<StructuredTrade>`.
  - `PerShare` ↔ `PerContract` conversion tests and checked conversion failure tests.
- Full gate: `scripts/check.sh full`.
- Reference runs: zero number movement expected (flag any shift as a significant result).
