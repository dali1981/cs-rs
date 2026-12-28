# S01: Domain ports, infrastructure cleanup, and earnings adapters

- **Implements Spec:** [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md) (R1, R7)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-layers-hold.md`](../audits/AUDIT-layers-hold.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `LAY-12` · `DOM-07` · `DOM-11` · `APP-09` · `APP-10`
- **Status:** Planned

## Scope

1. Remove `RepositoryError::Polars` (and `RepositoryError::Io` if not required by domain callers) in [`cs-domain/src/repositories.rs`](../../../../cs-domain/src/repositories.rs), mapping storage failures to `RepositoryError::Storage(String)`.
2. Gate `cs-domain::testing` behind a `test-support` Cargo feature (`cs-domain/Cargo.toml`) enabled only in downstream `[dev-dependencies]`, and remove `tracing::warn!` from `EarningsTime::parse` (`cs-domain/src/value_objects.rs:184`).
3. Split `OptionsDataRepository` (`cs-domain/src/repositories.rs:213-286`) into cohesive snapshot-chain vs. day/minute-bar ports, move expiration/strike discovery to pure helpers over chains, and simplify `TradeResult` / `TradeResultMethods` around `StructuredTradeResult` (`cs-domain/src/trade/result.rs`, `cs-backtest/src/engine/backtest_use_case.rs`).
4. In earnings adapters (`cs-data/src/{earnings_repo,custom_file_earnings}.rs`, `cs-data-earnings/src/earnings_reader_adapter.rs`), share one Polars row-mapping helper, normalize symbol filtering case-insensitively, and propagate malformed rows instead of `.filter_map(...ok())`.

## Red-Phase First

- Add `check_arch.sh` guards forbidding `RepositoryError::Polars` and `tracing` in `cs-domain/src/value_objects.rs`.
- Add unit tests proving case-insensitive earnings symbol matching and loud error propagation on malformed earnings rows.

## Acceptance

- `CARGO_LOCKED=1 CHECK_BASE=<branch-base> bash scripts/check.sh full` exits `0`.
- `fixtures/demo_golden.txt` SHA-256 and `configs/reference.toml` baseline match [`../STATUS.md`](../STATUS.md).
