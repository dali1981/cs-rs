# S04: finq adapter on finq-sdk

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../../specs/SPEC-vendor-boundary.md) (R2, R6)
- **Status:** Done

## Scope

1. Tests first: a corrupt file yields a read or parse error, not `NotFound`, for options and equity.
2. `FinqOptionsRepository` and `FinqEquityRepository` use `finq-sdk` only.
3. `cs-data` drops `finq-core` and `finq-flatfiles`.
4. Tighten the gate to allow `finq-sdk` alone.
5. Keep the path layout assumed by `asof_entry_time_spec.rs` in one test helper (VEN-07).

## Acceptance

`within_adapter_contract.rs` and `asof_entry_time_spec.rs` keep their assertions and pass. Demo golden unchanged.

Real-data parity is not covered by the fixtures. Compare one backtest on local finq data before and after, and record it in `STATUS.md`.

## Verification

- Tests first (red phase): `cs-data/tests/finq_error_contract.rs` failed on `options_corrupt_file_returns_read_or_parse_error_not_not_found` (`NotFound`); `scripts/test_check_dependencies.py` failed on `test_adapter_crate_non_sdk_finq_dependencies_fail` (`0 != 4`).
- Green phase: `python3 scripts/test_check_dependencies.py` (6/6), `python3 scripts/check_dependencies.py` (57/57, R1 + R2), `cargo test -p cs-data --no-fail-fast` (24 unit, 9 `asof_entry_time_spec`, 4 `finq_error_contract`, 1 `within_adapter_contract`), `cargo check --no-default-features --features demo -p cs-data` (0 warnings).
- Real-data parity on `~/polygon/data` and `~/trading_project/nasdaq_earnings/data` (recorded in `STATUS.md`): identical `dropped_events`, `run_config`, `total_opportunities`, all 8 trade objects (sorted), and every summary metric row.
- `asof_entry_time_spec.rs` and `within_adapter_contract.rs` keep their assertions and share `cs-data/tests/common/mod.rs::finq_flatfile_path`.
- `CHECK_BASE=d1a83eb scripts/check.sh task` and `full`: pass (0 warnings in all 10 crates, 767 workspace tests + 2 `demo_smoke` passed, 0 failed, 16 ignored, `demo_golden.txt` unchanged, `guard: ok`).
