# Provisional Note: 27 pre-existing production `.unwrap()` calls

**State:** Done in [S02](../../archived/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/sessions/S02-plan.md) (all 27 lines removed, `PROD_MAX` is 0).

- **Date:** 2026-12-28
- **Origin:** `layers-hold` S02 addendum (added `PROD_MAX=27` production `.unwrap()` cap in `CONSTRAINTS.md` and `scripts/check_arch.sh`)
- **Target Initiative:** Initiative #6 (`nothing-stale`) in [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md)
- **Status:** Provisional backlog item (non-normative)

## What

`scripts/check_arch.sh` now caps production `.unwrap()` lines at `PROD_MAX=27` (excluding `#[cfg(test)]` blocks and `tests.rs` files). Those 27 pre-existing lines remain in production code.

## Consequences

- Some of the 27 sites can panic on caller-supplied input rather than returning a typed error (for example, `cs-domain/src/value_objects.rs:143,147` on an out-of-range configured hour).
- Any future commit that removes one of these sites should lower `PROD_MAX` in `scripts/check_arch.sh` and update the cap in `CONSTRAINTS.md` in the same commit.

## Options

- Audit the 27 sites in Initiative #6, replacing input-reachable `.unwrap()` calls with typed errors and constant-only ones with safe constructors, driving `PROD_MAX` toward `0`.
