# Session S02: production `.unwrap()` audit and `PROD_MAX` ceiling reduction

- **Implements Spec:** [`README.md`](../README.md) (Initiative 03: hardened gates and clean-design checks)
- **Plan:** [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-hardened-gates-and-clean-design-checks.md`](../audits/AUDIT-hardened-gates-and-clean-design-checks.md)
- **Findings:** `TRG-08` in [`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md)
- **Depends on:** `S01`
- **State:** Not started

## Goal

Audit all 27 pre-existing production `.unwrap()` sites, replace input-reachable panics with typed errors (and clean up constant/test-fixture sites), and lower `PROD_MAX` in `scripts/check_arch.sh` and `CONSTRAINTS.md` in lockstep.

## Scope

- Input-reachable `.unwrap()` sites in:
  - [`cs-domain/src/datetime.rs:233`](../../../../cs-domain/src/datetime.rs#L233)
  - [`cs-domain/src/value_objects/timing.rs:72,76`](../../../../cs-domain/src/value_objects/timing.rs#L72-L76)
  - [`cs-domain/src/value_objects/fill.rs:145`](../../../../cs-domain/src/value_objects/fill.rs#L145)
  - [`cs-studies/src/minute_aligned_iv_use_case.rs:677-678`](../../../../cs-studies/src/minute_aligned_iv_use_case.rs#L677-L678)
- Test-only fixture module [`cs-domain/src/entities/test_fixtures.rs`](../../../../cs-domain/src/entities/test_fixtures.rs) (6 sites currently counted as production code) and the 15 constant-literal sites across `cs-analytics`, `cs-backtest`, `cs-cli`, `cs-domain`, and `cs-pricing`: audit each site in `S02-plan.md`, gate test fixtures cleanly (`#[cfg(test)]` / `prod_code_check` filter if appropriate), and replace constant `.unwrap()` sites with safe constructors where practical.
- [`scripts/check_arch.sh:267`](../../../../scripts/check_arch.sh#L267) (`PROD_MAX`) and [`CONSTRAINTS.md:24`](../../../../CONSTRAINTS.md#L24): lower the ceiling in lockstep to the exact post-cleanup count.

## Out of scope

- New falling caps for `unwrap_or(0.0)` and `Result<_, String>` (`TRG-09`) — handled in `S03`.
- Converting existing `Result<_, String>` signatures unrelated to the audited `.unwrap()` sites.

## How it is checked

- Red-phase unit tests proving out-of-range / empty / edge inputs return typed errors instead of panicking.
- `bash scripts/check_arch.sh` passes at the lowered `PROD_MAX` and fails if one extra `.unwrap()` is added.
- `CARGO_LOCKED=1 CHECK_BASE=<base commit> bash scripts/check.sh full` passes.
- All four reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) are unchanged.
