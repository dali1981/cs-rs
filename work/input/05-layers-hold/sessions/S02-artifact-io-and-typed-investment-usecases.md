# S02: Library artifact I/O and typed investment use cases

- **Implements Spec:** [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md) (R2, R7; `D1 = cs-data` approved)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-layers-hold.md`](../audits/AUDIT-layers-hold.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `PRG-01` · `LAY-13` · `APP-19`
- **Depends on:** S01
- **Status:** Planned

## Scope

1. Split `cs-cli/src/output/{structured_df.rs,investment_io.rs}` cleanly along the dependency boundary (`D1 = cs-data`):
   - Flat record structs (`StructuredMatrixRow`, `DailyMarkRow`, `MatrixDropRow`, etc.) live in `cs-domain` (alongside existing `TradeUnitSnapshot`, `PureSignalReport`, `RiskResponseCurve`).
   - Row construction from `MatrixBacktestResult` + `cs-position::sizing` moves to `cs-backtest` (zero `polars`).
   - Parquet & JSON reading/writing (`save_matrix_result`, `read_matrix_snapshots`, investment report writers) moves to `cs-data` (preserving `"cs-data": {"cs-domain"}` in `scripts/check_dependencies.py` and removing `polars` from `cs-cli` if no other caller remains).
2. Add an explicit `schema_version` column to matrix artifacts, deduplicate shared Parquet/JSON row-mapping logic in `read_matrix_snapshots`, and keep legacy unversioned read compatibility if needed.
3. Introduce typed `InvestmentError` (`thiserror`) across `PureSignalEvaluator`, `RiskTargetSimulator`, and `PortfolioAllocator` (`cs-backtest/src/investment/`), replacing `Result<_, String>`, and move `RiskTargetConfig` defaults (`min_capital_floor`, `HedgeCapitalBasis::PeakMargin`) onto `RiskTargetConfig::default()`.
4. Leave `cs-cli/src/output/` with formatting/printing only.

## Red-Phase First

- Add a `check_arch.sh` guard forbidding `StructuredMatrixRow` / `read_matrix_snapshots` definitions in `cs-cli/src/`.
- Add round-trip matrix artifact tests verifying `schema_version` and typed `InvestmentError` variants on invalid inputs.

## Acceptance

- `CARGO_LOCKED=1 CHECK_BASE=<branch-base> bash scripts/check.sh full` exits `0`.
- `fixtures/demo_golden.txt` SHA-256 and `configs/reference.toml` baseline match [`../STATUS.md`](../STATUS.md).
