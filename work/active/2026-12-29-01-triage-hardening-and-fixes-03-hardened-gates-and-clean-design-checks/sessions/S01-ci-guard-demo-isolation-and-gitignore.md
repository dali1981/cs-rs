# Session S01: CI push range, guard blind spots, demo/test isolation, and `.gitignore`

- **Implements Spec:** [`README.md`](../README.md) (Initiative 03: hardened gates and clean-design checks)
- **Plan:** [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-hardened-gates-and-clean-design-checks.md`](../audits/AUDIT-hardened-gates-and-clean-design-checks.md)
- **Findings:** `TRG-04`, `TRG-05`, `TRG-06`, `TRG-07` in [`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md)
- **Depends on:** None
- **State:** Not started

## Goal

Make CI and local `guard` fail closed across multi-commit pushes, isolate demo mode and `read_failures_stay_loud` from host env/config, and anchor `.gitignore`.

## Scope

- [`.github/workflows/architecture-fitness.yml`](../../../../.github/workflows/architecture-fitness.yml#L51-L63): resolve `CHECK_BASE` from `github.event.before` on push when non-zero and valid (falling back safely to `HEAD~1` / `HEAD`), so multi-commit pushes check the entire push range. *(Note: the live online CI run with `SIBLING_REPOS_TOKEN` is owner-triggered once pushed.)*
- [`scripts/check.sh`](../../../../scripts/check.sh#L225-L280) (`guard`): extend the suppression regex to reject crate-wide inner `#![allow(` attributes alongside `#[allow(`, and reject keys deleted from `scripts/warning_baseline.json` relative to `$BASE` or `HEAD`.
- [`cs-cli/src/args/common_run.rs`](../../../../cs-cli/src/args/common_run.rs#L31-L34) and [`cs-cli/src/config/builder.rs`](../../../../cs-cli/src/config/builder.rs#L174-L187): ensure `--data-source demo` selects `EarningsSourceConfig::Demo` even when `EARNINGS_DATA_DIR` is set in the environment, unless explicitly overridden on the CLI (`--earnings-file`, `--earnings-source`, or explicit `--earnings-dir`).
- [`cs-cli/tests/read_failures_stay_loud.rs`](../../../../cs-cli/tests/read_failures_stay_loud.rs): pass `--no-system-config` (and/or isolate `HOME`/`XDG_CONFIG_HOME`) on all CLI invocations so host `system.toml` cannot affect the test.
- [`.gitignore`](../../../../.gitignore#L37-L38): anchor `/results/` and `/data/` at the repository root.

## Out of scope

- Auditing production `.unwrap()` calls (`TRG-08`) — handled in `S02`.
- Machine-enforced `clean-design` checks (`TRG-09`) — handled in `S03`.
- Any change to backtest pricing, selection, or P&L calculations.

## How it is checked

- Red-phase tests proving: (a) `--data-source demo` ignores ambient `EARNINGS_DATA_DIR` unless explicitly overridden, and (b) `read_failures_stay_loud` passes with a hostile `XDG_CONFIG_HOME`/`HOME`.
- Negative probes verifying `scripts/check.sh guard` fails on an added `#![allow(warnings)]` and on a deleted key in `scripts/warning_baseline.json`.
- `CARGO_LOCKED=1 CHECK_BASE=<base commit> bash scripts/check.sh full` passes.
- All four reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) are unchanged.
