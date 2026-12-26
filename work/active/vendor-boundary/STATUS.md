# Status: vendor boundary

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../specs/SPEC-vendor-boundary.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md)

| Session | Dev  | Review | Verification                                              | Status                                   |
| ------- | ---- | ------ | --------------------------------------------------------- | ---------------------------------------- |
| S01     | Done |        | `full` pass; `task` fails at `guard` only (see S01 notes) | Implemented, not committed               |
| S02     |      |        |                                                           | Not started                              |
| S03     | Done |        | `finq-rs` `main` (`96c55d2`): `fmt`/`test`/`clippy` pass; `cs-rs` `fast` + `cs-data` pass | Merged locally in `~/finq-rs` (not pushed) |
| S04     | Done |        | `task` + `full` pass (767 workspace + 2 `demo_smoke`); parity exact | Done                                     |
| S05     |      |        |                                                           | Ready (unblocked by S04)                 |

## Baseline (`3486ffb`, 2026-12-26)

- `scripts/check.sh fast` and `full`: pass, 0 warnings in ten crates.
- `cargo test --workspace`: 762 pass, 0 fail, 16 ignored.

## S01 notes

- `CHECK_BASE=3486ffb scripts/check.sh full`: pass. Workspace tests: 763 pass, 0 fail, 16 ignored. Demo golden unchanged.
- `CHECK_BASE=3486ffb scripts/check.sh task`: every step before `guard` passes. `guard` matches the text of the "No new ... stubs" rule in the committed `PLAN.md`. `CHECK_BASE=HEAD scripts/check.sh guard` passes.
- No `finq-*` crate is referenced in the seven crates. The word `finq` remains in `DataSourceConfig`, `FINQ_DATA_DIR` and the `cs-data` adapter names, which belong to S05.

## S03 notes

- Committed the 31 pure-`rustfmt` files on `~/finq-rs` `main` (`2828eb1`), branched worktree `/Users/mohamedali/worktrees/finq-rs/s03-finq-sdk-gaps`, fixed `rustc 1.97` (`ethnum 1.5.3`) and 3 pre-existing test/doctest compile errors (`e3bc2bd`), implemented `Finq::from_flatfiles`, error preservation in `options()`/`stocks()`, `row.len() < 6` schema guard in `stock_bar.rs`, facade re-exports, and 10 integration tests in `crates/finq-sdk/tests/flatfiles_sdk.rs` (`96c55d2`).
- Fast-forward merged into `~/finq-rs` `main` (`96c55d2`, no push), removed temporary worktree and branch.
- `cargo test --manifest-path /Users/mohamedali/finq-rs/Cargo.toml --workspace`: pass (`finq-core`: 5, `finq-flatfiles`: 3, `finq-rest`: 5 + 6 doctests, `finq-sdk`: 10 integration + 1 doctest). `cargo fmt --all -- --check`: pass. `cargo clippy -p finq-sdk -p finq-flatfiles -p finq-cli --all-targets`: 0 warnings in `finq-sdk`.
- `cs-rs`: `scripts/check.sh fast` pass (5/5 gate tests, 57/57 dep checks, 91 `cs-domain` files clean); `cargo test -p cs-data --no-fail-fast` pass (24 unit, 9 `asof_entry_time_spec`, 1 `within_adapter_contract`, 8 ignored).

## S04 notes

- Switched `FinqOptionsRepository` and `FinqEquityRepository` to `finq-sdk` only (`Finq::from_flatfiles(data_dir)`), added `cs-data/src/finq_error.rs` to preserve distinct `NotFound` vs `Polars`/`Parse`/`Io` errors (ADR-0004, R6), dropped `finq-core`/`finq-flatfiles` from `cs-data/Cargo.toml` and `finq-core`/`finq-flatfiles`/`finq-rest`/`finq-websocket` from root `Cargo.toml`, and tightened `scripts/check_dependencies.py` to enforce R2 (`finq-sdk` alone among `finq-*`).
- Centralized the finq flatfile fixture layout in `cs-data/tests/common/mod.rs::finq_flatfile_path` (VEN-07); `asof_entry_time_spec.rs` and `within_adapter_contract.rs` keep all assertions unchanged.
- Red-phase checks confirmed `finq_error_contract::options_corrupt_file_returns_read_or_parse_error_not_not_found` and `test_check_dependencies::test_adapter_crate_non_sdk_finq_dependencies_fail` both failed before implementation.
- Real-data parity (local `~/polygon/data` + `~/trading_project/nasdaq_earnings/data`), comparing `d1a83eb` before vs `finq-sdk` after:
  - Command: `NO_COLOR=1 cargo run -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel --output <json>`
  - Result: 1 session, 9 opportunities, 8 trades entered (`GM`, `GOOGL`, `IBM`, `INTC`, `KO`, `NOW`, `TSLA`, `TXN`), 1 dropped (`SAP`: `SELECTION_FAILED`, insufficient expirations), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Profit Factor `0.85`, total basis `$2131.37`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`.
  - Parity diff: JSON `dropped_events`, `run_config`, and `total_opportunities` matched identically; all 8 trade objects in `results` matched identically when sorted (`sorted_equal: True`). Stdout `Results:`, `Basis Metrics:`, `Normalized PnL Metrics:`, and `Dropped Events:` matched verbatim; only `Sample Trades:` display order differed due to non-deterministic iteration order (also observed across unmodified baseline runs).
- Verification: `CHECK_BASE=d1a83eb scripts/check.sh task` (`guard: ok`, 0 warnings in all 10 crates) and `CHECK_BASE=d1a83eb scripts/check.sh full` (767 workspace passed, 0 failed, 16 ignored; `demo_smoke` 2/2 passed; `fixtures/demo_golden.txt` unchanged); `python3 scripts/test_check_dependencies.py` (6/6), `python3 scripts/check_dependencies.py` (57/57, R1 + R2), `cargo test -p cs-data --no-fail-fast` (24 unit + 9 `asof_entry_time_spec` + 4 `finq_error_contract` + 1 `within_adapter_contract`, 8 ignored), `cargo check --no-default-features --features demo -p cs-data` (0 warnings).

## Open decisions

1. ~~`~/finq-rs` has 31 modified, uncommitted files, including `finq-core` and `finq-sdk`.~~ Resolved: committed as pure `rustfmt` (`2828eb1`) on `~/finq-rs` `main` prior to S03 (`96c55d2`).
