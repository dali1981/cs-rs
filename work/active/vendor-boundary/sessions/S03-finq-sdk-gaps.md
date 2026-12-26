# S03: close the finq-sdk gaps (finq-rs repo)

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../../specs/SPEC-vendor-boundary.md) (R2, R6)
- **Status:** Not started. Needs the uncommitted work in `~/finq-rs` resolved first.

## Scope

1. A files-only constructor that needs no API key.
2. `options()` and `stocks()` return "no data" only when there is none; read and parse failures keep their cause.
3. Tests for both, including a corrupt parquet file.
4. Re-export from `finq-sdk` whatever the adapter needs, such as `Timeframe`.

## Constraints

Work in a separate finq-rs worktree and follow that repo's own conventions (to be read before starting). cs-rs reaches finq-rs through the `../finq-rs` link to the main checkout, so this takes effect for cs-rs only once it is merged there.
