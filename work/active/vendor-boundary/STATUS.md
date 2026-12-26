# Status: vendor boundary

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../specs/SPEC-vendor-boundary.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md)

| Session | Dev  | Review | Verification                                              | Status                                   |
| ------- | ---- | ------ | --------------------------------------------------------- | ---------------------------------------- |
| S01     | Done |        | `full` pass; `task` fails at `guard` only (see S01 notes) | Implemented, not committed               |
| S02     |      |        |                                                           | Not started                              |
| S03     |      |        |                                                           | Not started, needs a decision on finq-rs |
| S04     |      |        |                                                           | Not started, blocked by S03              |
| S05     |      |        |                                                           | Not started, blocked by S04              |

## Baseline (`3486ffb`, 2026-12-26)

- `scripts/check.sh fast` and `full`: pass, 0 warnings in ten crates.
- `cargo test --workspace`: 762 pass, 0 fail, 16 ignored.

## S01 notes

- `CHECK_BASE=3486ffb scripts/check.sh full`: pass. Workspace tests: 763 pass, 0 fail, 16 ignored. Demo golden unchanged.
- `CHECK_BASE=3486ffb scripts/check.sh task`: every step before `guard` passes. `guard` matches the text of the "No new ... stubs" rule in the committed `PLAN.md`. `CHECK_BASE=HEAD scripts/check.sh guard` passes.
- No `finq-*` crate is referenced in the seven crates. The word `finq` remains in `DataSourceConfig`, `FINQ_DATA_DIR` and the `cs-data` adapter names, which belong to S05.

## Open decisions

1. `~/finq-rs` has 31 modified, uncommitted files, including `finq-core` and `finq-sdk`. cs-rs builds against that working tree. They need to be committed or set aside before S03.
