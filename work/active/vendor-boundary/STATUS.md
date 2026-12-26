# Status: vendor boundary

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../specs/SPEC-vendor-boundary.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md)

| Session | Dev | Review | Verification | Status |
|---|---|---|---|---|
| S01 | | | | Not started |
| S02 | | | | Not started |
| S03 | | | | Not started, needs a decision on finq-rs |
| S04 | | | | Not started, blocked by S03 |
| S05 | | | | Not started, blocked by S04 |

## Baseline (`3486ffb`, 2026-12-26)

- `scripts/check.sh fast` and `full`: pass, 0 warnings in ten crates.
- `cargo test --workspace`: 762 pass, 0 fail, 16 ignored.

## Open decisions

1. `~/finq-rs` has 31 modified, uncommitted files, including `finq-core` and `finq-sdk`. cs-rs builds against that working tree. They need to be committed or set aside before S03.
