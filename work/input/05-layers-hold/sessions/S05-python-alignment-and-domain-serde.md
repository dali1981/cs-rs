# S05: Python binding alignment and domain serde hygiene

- **Implements Spec:** [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md) (R5, R7; `D2 = A`, `D3 = B` approved)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-layers-hold.md`](../audits/AUDIT-layers-hold.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `PRG-12` · `DOM-13` · `LAY-10`
- **Depends on:** S04
- **Status:** Planned

## Scope

1. Route `cs-python` through the `cs-app` run facade (removing inline `HOME/trading_project/nasdaq_earnings/data` paths, `PyBacktestResult` recomputed stats, and binding-side cost-ladder construction in `cs-python/src/investment.rs`), align default entry/exit times to `10:00/15:45` strictly as user-overridable defaults with clean `#[pyo3(name = ...)]` exports (`D2 = A`), and add `cs-python/pyproject.toml`.
2. Clean domain serde (`DOM-13`, `D3 = B` clean break): turn `DeltaComputation` `_marker: ()` fields (`cs-domain/src/hedging/mod.rs:800-842`) into unit variants and add consistent `rename_all` on `HedgeStrategy` (no legacy serde aliases).
3. Clean `cs-domain/src/lib.rs` glob re-exports where safe and pin single `YEAR_DAYS` / `CONTRACT_MULTIPLIER` invariants (`LAY-10`).

## Red-Phase First

- Add serde round-trip & backward-compatibility tests for `DeltaComputation` and `HedgeStrategy`.
- Verify `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked -p cs-python` and `cs-python` unit tests.

## Acceptance

- `CARGO_LOCKED=1 CHECK_BASE=<branch-base> bash scripts/check.sh full` exits `0`.
- `fixtures/demo_golden.txt` SHA-256 and `configs/reference.toml` baseline match [`../STATUS.md`](../STATUS.md).
