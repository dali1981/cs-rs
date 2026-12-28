# S05: per-structure entry rules and single timing owner

- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (R5, R8)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `STR-07`, `DOM-07`
- **Numbers Move:** Yes (`cs matrix` per-vehicle floors/caps; `cs backtest` parity holds) · **Decisions:** `D4`, `D5` · **Status:** Not started

## Architectural Shift

Decouple entry validation from `BacktestConfig::spread` so every trade resolves its minimum entry-cost floor (per `D5`) and any structure-dependent execution presets (including IV caps) from its own `StructureKind`. Make `TradingPeriodSpec` the sole owner of trade timing by retiring dead `SignalSpec.timing`, `TimingStrategy`, and `TradeTiming`.

## Boundaries & Non-Goals

- Per `D4`, leave `OptionsDataRepository` splitting and `TradeResult` mutation cleanup to Initiative #5 (`layers-hold`).
- Per `D5`, add no new `MinEntryCost` config keys.
- Preserve single-spread `cs backtest` behavior identically.

## Design Questions / Risks (Settle at Phase 1)

- Inspect `build_execution_config` and all `for_*` presets in Phase 0 so every spread-dependent parameter (not only `min_entry_cost`, e.g., IV cap) resolves cleanly by `StructureKind`.
- Confirm nothing outside dead `SignalSpec.timing` reads `cs-strategy/src/timing.rs` before removing it.

## Acceptance Invariants

- A mixed-vehicle `cs matrix` run with a high `calendar` floor and zero `straddle` floor drops only calendar vehicles while trading straddles.
- `SignalSpec` carries no unused timing field and `TradeTiming` is deleted.
- `cs backtest` parity holds; before/after `cs matrix` reference-window deltas are recorded in [`STATUS.md`](../STATUS.md); quality gates pass per [`PLAN.md`](../PLAN.md).
