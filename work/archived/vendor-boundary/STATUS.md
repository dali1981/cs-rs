# Status: vendor boundary

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../specs/SPEC-vendor-boundary.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md)

| Session | Dev  | Review | Verification                                              | Status                                   |
| ------- | ---- | ------ | --------------------------------------------------------- | ---------------------------------------- |
| S01     | Done |        | `full` pass; `task` fails at `guard` only (see S01 notes) | Done |
| S02     | Done |        | `test_check_dependencies.py` + `check_dependencies.py` (tightened in S04–S05) | Done |
| S03     | Done |        | `finq-rs` `main` (`96c55d2`): `fmt`/`test`/`clippy` pass; `cs-rs` `fast` + `cs-data` pass | Merged locally in `~/finq-rs` (not pushed) |
| S04     | Done |        | `task` + `full` pass (767 workspace + 2 `demo_smoke`); parity exact | Done                                     |
| S05     | Done |        | `task` + `full` pass (774 workspace + 91 exp-cli + 2 `demo_smoke`); 128/128 dep rules; 4 new arch guards; parity exact | Done (+ `EarningsSourceConfig` follow-up) |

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

## S05 notes

- Resolved the open design point by adding a dedicated shared composition crate `cs-app` (between `{cs-backtest, cs-studies, cs-data, cs-data-finq, cs-data-ib, cs-data-earnings}` and `{cs-cli, cs-python}`), avoiding cycles in `cs-data`, keeping `cs-domain`/`cs-backtest`/`cs-studies` pure, and keeping `cs-python` independent of `cs-cli`.
- Split `cs-data` into vendor-free `cs-data` (demo, custom-file/Parquet earnings, shared `option_bar_conversions` and non-vendor mappers) plus `cs-data-finq` (`finq-sdk` only), `cs-data-ib` (`ib-data-collector` only), and `cs-data-earnings` (`earnings-rs` only, with `normalize_earnings_event` and the 7 migrated `earnings_rs` mapper tests). Moved tests/examples with `git mv`.
- Moved `DataSourceConfig` out of `cs-domain` (and removed it from `cs-backtest`) into `cs-app/src/data_source.rs` with `for_data_dir`, `resolve`, `resolve_with_ib_env`, and `describe_dir_source`. Moved `RunInput`/`RunOutput` to `cs-app/src/run_contract.rs` alongside `RecordedRunConfig` (flattening `data_source` at top level of `run_config` JSON).
- Erased repository generics on `BacktestUseCase`, `GenerateIvTimeSeriesUseCase`, and `MinuteAlignedIvUseCase` (`Arc<dyn ...>` with `new`/`with_bs_config`/`from_shared`), removed `BacktestUseCaseEnum` and `cs-cli/src/factory/`, and rewired both `cs-cli` (including experimental bins and tests) and `cs-python` solely through `cs-app`.
- Red-phase checks: `python3 scripts/test_check_dependencies.py` failed with 3 failures and 2 errors across 9 tests before updating `scripts/check_dependencies.py`.
- Tightened `scripts/check_dependencies.py` to 126 forbidden-edge rules across 14 crates, per-vendor ownership (`VENDOR_ADAPTER_OWNERS`), `finq-sdk`-only rule, and `cs-app`-only wiring (`check_vendor_adapter_wiring`). Updated `scripts/check.sh`, `scripts/check_arch.sh`, `scripts/warning_baseline.json` (all 14 crates at 0), ADR-0013, `bounded-context-map.md`, `run_contract.md`, `ARCHITECTURE_AND_RUN_SPEC.md`, `execution_paths.md`, `CONSTRAINTS.md`, `README.md`, and `SPEC-vendor-boundary.md`.
- Real-data parity (local `~/polygon/data` + `~/trading_project/nasdaq_earnings/data`), matching S04 (`ea6e295`):
  - Command: `NO_COLOR=1 cargo run -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel --output /tmp/s05_parity.json`
  - Result: 1 session, 9 opportunities, 8 trades entered (`GM`, `GOOGL`, `IBM`, `INTC`, `KO`, `NOW`, `TSLA`, `TXN`), 1 dropped (`SAP`: `SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Profit Factor `0.85`, total basis `$2131.37`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`.
  - JSON schema verified: `run_config.data_source` = `{"data_dir": "/Users/mohamedali/polygon/data", "provider": "finq"}` at top level (no nested `config` key).
- Verification: `python3 scripts/test_check_dependencies.py` (9/9), `python3 scripts/check_dependencies.py` (128/128), `bash scripts/check_public_api.sh` (90 files clean), `python3 scripts/check_warning_budget.py` (0 warnings across all 14 crates), `cargo test --no-default-features --features demo -p cs-app` (5/5), `cargo check --examples -p cs-data-ib -p cs-data-earnings`, `cargo check -p cs-cli --features experimental-cli --bin test_earnings --bin test_ib_chain_schema` (0 warnings), `cargo check -p cs-python` (0 warnings), `CHECK_BASE=ea6e295 scripts/check.sh task` (`guard: ok`), `CHECK_BASE=ea6e295 scripts/check.sh full` (772 workspace passed, 0 failed, 16 ignored; 90 `experimental-cli` passed; 2 `demo_smoke` passed; `fixtures/demo_golden.txt` unchanged).

## S05 follow-up: `EarningsProvider` & `EarningsSourceConfig` (`VEN-03` completion, 2026-12-27)

- Caught an oversight in the original `VEN-03` audit: `cs-domain/src/config/earnings_source.rs` (`EarningsProvider`, `EarningsSourceConfig`, `EARNINGS_DATA_DIR`, `~/trading_project/nasdaq_earnings/data`, also noted in `DOM-11` and `LAY-12`) stayed in `cs-domain` and was re-exported by `cs-backtest` after the initial S05 pass.
- Moved `EarningsProvider` and `EarningsSourceConfig` into `cs-app/src/earnings_source.rs` (deriving `PartialEq, Eq`, adding 2 unit tests), deleted `cs-domain/src/config/earnings_source.rs`, and removed both from `cs-domain`, `cs-backtest` (`BacktestConfig`, `CampaignConfig`, `compose_*_dependencies` taking explicit `earnings_source_label: impl Into<String>`).
- Decoupled `cs-data-earnings` from `cs-domain::EarningsProvider` by introducing adapter-local `EarningsRsProvider`, mapped in `cs-app/src/repository_factory.rs` (under `feature = "full"`, keeping `cs-app` vendor-free and demo-compatible).
- Moved `earnings_source` onto `RecordedRunConfig` beside `data_source` (preserving top-level JSON layout and adding a serde round-trip assertion). Updated `UseCaseFactory`, `cs-cli` (including `BacktestConfigBuilder::build_raw_config`, `CampaignConfigBuilder::build`, `test_earnings`, `command_mapper`, plus fixing the stale TradingView comment in `campaign_builder.rs` and adding 1 test), and `cs-python`.
- Added four `strip_comments_check` rules in `scripts/check_arch.sh` forbidding `EarningsSourceConfig` and `EarningsProvider` in `cs-domain/src/` and `cs-backtest/src/`. Synchronized `docs/` (`adr/0013`, `bounded-context-map.md`, `ARCHITECTURE_AND_RUN_SPEC.md`, `execution_paths.md`, `domain-migration-checklist.md`, `canonical-domain-vocabulary.md`) and `work/` (`SPEC-vendor-boundary.md`, `SPEC-live-paper-trading-and-historical-replay.md`, `AUDIT-vendor-boundary.md`, `S01`/`S02`/`S05`, `STATUS.md`, `work/README.md`, `work/review/00..08`).
- Verification: `rg -n "EarningsSourceConfig|EarningsProvider" cs-domain/src/ cs-backtest/src/` (only 2 doc comments, zero code references); `cargo fmt` across 14 crates; `python3 scripts/test_check_dependencies.py` (9/9); `python3 scripts/check_dependencies.py` (128/128); `bash scripts/check_public_api.sh` (89 files clean); `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check_arch.sh` and `PYO3_PYTHON=/opt/homebrew/bin/python3.13 python3 scripts/check_warning_budget.py` (all pass, 0 warnings across all 14 crates); `cargo clippy -q -p cs-domain --offline -- -D warnings` (clean); `cargo test --no-default-features --features demo -p cs-app` (7/7); `cargo check --examples -p cs-data-ib -p cs-data-earnings` (clean); `cargo check -p cs-cli --features experimental-cli --bin test_earnings --bin test_ib_chain_schema` (clean); `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check -p cs-python` (clean); `cargo test --workspace --no-fail-fast` (774 passed, 0 failed, 16 ignored); `cargo test -p cs-cli --features experimental-cli --lib --bin cs` (91 passed, 0 failed, 0 ignored); `demo_smoke` (2 passed, 0 failed); `CHECK_BASE=HEAD scripts/check.sh guard` (`guard: ok`).

## Open decisions

1. ~~`~/finq-rs` has 31 modified, uncommitted files, including `finq-core` and `finq-sdk`.~~ Resolved: committed as pure `rustfmt` (`2828eb1`) on `~/finq-rs` `main` prior to S03 (`96c55d2`).

## Closing review (2026-12-27)

- Author (model): claude-sonnet-5-6 (Anthropic), via Hermes Agent (same model as the initiative's author, so not an independent review).
- `CHECK_BASE=3486ffb scripts/check.sh full`: exit 0; 867 passed, 0 failed, 16 ignored (all test runs in the script).
- Real-data parity was not re-run.
- Left open: merge of `refactor/vendor-boundary` into `main`; `cs-data-ib` read errors (`APP-08`, carried to `trustworthy-results`); CI cannot build without sibling repos (`LAY-05`, program initiative 2).
