# S03: close the finq-sdk gaps (finq-rs repo)

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../../specs/SPEC-vendor-boundary.md) (R2, R6)
- **Status:** Done (`finq-rs` `main` `96c55d2`, merged locally; not pushed)

## Scope

1. A files-only constructor that needs no API key. (`Finq::from_flatfiles(data_dir)` in `crates/finq-sdk/src/client.rs`, `#[derive(Clone)]` on `Finq`.)
2. `options()` and `stocks()` return "no data" only when there is none; read and parse failures keep their cause. (`options::{bars, chain_df, contract_bars}`, `stocks::{bars, bars_df, all_bars_for_date}`, plus `row.len() < 6` schema guard in `finq-flatfiles/src/readers/stock_bar.rs`.)
3. Tests for both, including a corrupt parquet file. (`crates/finq-sdk/tests/flatfiles_sdk.rs`, 10 integration tests.)
4. Re-export from `finq-sdk` whatever the adapter needs, such as `Timeframe`. (`TimeSpan`, `Timeframe`, `ValidationError`, `FlatfileError`, `ClientError`, `WebSocketError` alongside existing re-exports.)

## Verification

- `finq-rs` `main` commits: `2828eb1` (`style: format workspace with rustfmt`), `e3bc2bd` (`chore: fix rustc 1.97 build and pre-existing test/doctest compilation`), `96c55d2` (`feat(sdk): add files-only constructor and preserve flatfile errors`).
- `cargo fmt --all -- --check`: pass.
- `cargo test --workspace` on `finq-rs` `main` (`96c55d2`): pass (`finq-core`: 5, `finq-flatfiles`: 3, `finq-rest`: 5 + 6 doctests, `finq-sdk`: 10 integration + 1 doctest).
- `cargo clippy -p finq-sdk -p finq-flatfiles -p finq-cli --all-targets`: 0 warnings in `finq-sdk`.
- `cs-rs` `scripts/check.sh fast`: pass (5/5 gate tests, 57/57 dependency checks, 91 `cs-domain` files clean).
- `cs-rs` `cargo test -p cs-data --no-fail-fast`: pass (24 unit + 9 `asof_entry_time_spec` + 1 `within_adapter_contract`, 8 ignored).

## Constraints

Work in a separate finq-rs worktree and follow that repo's own conventions (to be read before starting). cs-rs reaches finq-rs through the `../finq-rs` link to the main checkout, so this takes effect for cs-rs only once it is merged there.
