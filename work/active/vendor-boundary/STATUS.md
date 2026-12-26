# Status: vendor boundary

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../specs/SPEC-vendor-boundary.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md)

| Session | Dev  | Review | Verification                                              | Status                                   |
| ------- | ---- | ------ | --------------------------------------------------------- | ---------------------------------------- |
| S01     | Done |        | `full` pass; `task` fails at `guard` only (see S01 notes) | Implemented, not committed               |
| S02     |      |        |                                                           | Not started                              |
| S03     | Done |        | `finq-rs` `main` (`96c55d2`): `fmt`/`test`/`clippy` pass; `cs-rs` `fast` + `cs-data` pass | Merged locally in `~/finq-rs` (not pushed) |
| S04     |      |        |                                                           | Ready (unblocked by S03)                 |
| S05     |      |        |                                                           | Not started, blocked by S04              |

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

## Open decisions

1. ~~`~/finq-rs` has 31 modified, uncommitted files, including `finq-core` and `finq-sdk`.~~ Resolved: committed as pure `rustfmt` (`2828eb1`) on `~/finq-rs` `main` prior to S03 (`96c55d2`).
