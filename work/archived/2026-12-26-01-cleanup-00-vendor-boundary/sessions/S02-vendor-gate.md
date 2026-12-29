# S02: gate vendor dependencies

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../../specs/SPEC-vendor-boundary.md) (R1, R5)
- **Status:** Done (see [`STATUS.md`](../STATUS.md); tightened further in S04 and S05)

## Scope

1. Tests first: `scripts/test_check_dependencies.py` (`unittest`) feeds a pure function fake `cargo metadata` output. It covers a vendor dependency in an inner crate, one in `cs-data`, and a dev or optional dependency. Add with `git add -f`.
2. In `scripts/check_dependencies.py`, fail when a workspace crate other than an adapter has a **direct** dependency on `finq-*`, `earnings-rs` or `ib-data-collector`.
3. Run the test from `scripts/check.sh fast` and the CI `dep-direction` job.
4. Add `docs/adr/0013-vendors-only-at-the-boundary.md`, update `docs/architecture/bounded-context-map.md`, and add the rule to `CONSTRAINTS.md`.

## Acceptance

- The test fails before the rule exists and passes after.
- Adding `finq-core` to `cs-domain` temporarily makes `check.sh fast` fail.

R2 (only `finq-sdk`) is added to the gate in S04, when the code satisfies it.
