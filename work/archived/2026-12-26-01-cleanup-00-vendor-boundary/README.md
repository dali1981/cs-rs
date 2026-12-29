# Initiative: vendor boundary

**Where it came from:** The [codebase review of 2026-12-26](../../review/2026-12-26/01-cleanup/00-INDEX.md), its [vendor report](../../review/2026-12-26/01-cleanup/08-vendor-boundary.md). See [what the review found and who handles it](../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md).

- **State:** `archived` (S01–S05 implemented and reviewed 2026-12-27; not yet merged to `main`)
- **Closed:** tag `vendor-boundary-2026-12-27` in `cs-rs` and `finq-rs`; `finq-rs` `main` pushed (`96c55d2`)
- **Known gap:** `cs-data-ib` still reports read failures as `NotFound` (R6, `APP-08`)
- **Branch:** `refactor/vendor-boundary`, from `3486ffb`
- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../specs/SPEC-vendor-boundary.md)
- **Audit:** [`audits/AUDIT-vendor-boundary.md`](audits/AUDIT-vendor-boundary.md)
- **Plan:** [`PLAN.md`](PLAN.md) · **Status:** [`STATUS.md`](STATUS.md)
- **Author:** Mohamed-Ali Ben Hamouda

## Goal

Keep vendor libraries in adapter crates, reach finq only through `finq-sdk`, and make a vendor swap a local change.

## Sessions

| Session | Repo | Scope |
|---|---|---|
| [S01](sessions/S01-domain-option-right.md) | cs-rs | Replace `finq_core::OptionType` with `CallPut` |
| [S02](sessions/S02-vendor-gate.md) | cs-rs | Gate vendor dependencies; ADR-0013 |
| [S03](sessions/S03-finq-sdk-gaps.md) | **finq-rs** | Files-only client, distinct errors |
| [S04](sessions/S04-adapter-on-finq-sdk.md) | cs-rs | Move the finq adapter to `finq-sdk` |
| [S05](sessions/S05-adapter-crates.md) | cs-rs | One adapter crate per vendor |

S01 and S02 need nothing outside this repo. S03 to S05 depend on finq-rs.
