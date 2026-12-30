# Session S03: machine-enforced `clean-design` checks (first four)

- **Implements Spec:** [`README.md`](../README.md) (Initiative 03: hardened gates and clean-design checks)
- **Plan:** [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-hardened-gates-and-clean-design-checks.md`](../audits/AUDIT-hardened-gates-and-clean-design-checks.md)
- **Findings:** `TRG-09` in [`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md) (from [`clean-design-enforcement.md`](../../../review/2026-12-29/clean-design-enforcement.md))
- **Depends on:** `S02`
- **State:** Not started

## Goal

Clean the remaining live violations and activate the first four machine-enforced `clean-design` checks in `scripts/check_arch.sh`, `scripts/check.sh full`, and CI.

## Scope

1. **Falling caps for `unwrap_or(0.0)` and `Result<_, String>` (R6):**
   - Add `PROD_MAX` falling caps in [`scripts/check_arch.sh`](../../../../scripts/check_arch.sh) and record both caps in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) (measured on `main` at `6` for `unwrap_or(0.0)` and `73` for `Result<_, String>`; re-verify exact post-`S02` counts).
2. **No `env::var` or `home_dir` reads outside `cs-app` and `cs-cli` (R4, `D2 = A`):**
   - Move `demo_fixtures_dir()` (`std::env::var("DEMO_FIXTURES_DIR")`) from [`cs-data/src/demo_repos.rs:26-33`](../../../../cs-data/src/demo_repos.rs#L26-L33) into `cs-app`, pass the resolved path into `Demo*Repository::from_dir(...)` from `cs-app/src/repository_factory.rs`, and remove `env::var` from `cs-data`.
   - Add a `prod_code_check` in [`scripts/check_arch.sh`](../../../../scripts/check_arch.sh) forbidding `env::var` and `home_dir` in production code across all crates outside `cs-app` and `cs-cli`.
3. **`cargo machete` in `scripts/check.sh full` and CI (R11, `D1 = A`):**
   - Remove the two unused dependencies reported by `cargo machete`: `proc-macro2` in [`tools/api-purity/Cargo.toml`](../../../../tools/api-purity/Cargo.toml) and `async-trait` in [`cs-studies/Cargo.toml`](../../../../cs-studies/Cargo.toml).
   - Add `cargo machete` (failing closed if missing) to `full()` in [`scripts/check.sh`](../../../../scripts/check.sh) and install `cargo-machete` in [`.github/workflows/architecture-fitness.yml`](../../../../.github/workflows/architecture-fitness.yml).
   - Record the rule in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md).
4. **Maths-in-entrypoint check across all of `cs-cli/src` and `cs-python/src` (R3):**
   - Extend the `cs-cli/src/output/` maths check in [`scripts/check_arch.sh:308`](../../../../scripts/check_arch.sh#L308) across all of `cs-cli/src` and `cs-python/src` (matching helper calls / inline statistical formulas without false-positiving on DTO field names).

## Out of scope

- Driving `unwrap_or(0.0)` or `Result<_, String>` counts to zero (this session locks the falling caps).
- Remaining `clean-design-enforcement.md` ideas beyond the first four (file-size caps, `wildcard_enum_match_arm`, `api-purity` constructor checks, etc.).

## How it is checked

- Negative probes verifying each of the 4 new checks fails when a violation is introduced (and passes cleanly on the repo).
- `cargo machete` exits `0` across the workspace and `tools/api-purity`.
- `CARGO_LOCKED=1 CHECK_BASE=<base commit> bash scripts/check.sh full` passes.
- All four reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) are unchanged.
