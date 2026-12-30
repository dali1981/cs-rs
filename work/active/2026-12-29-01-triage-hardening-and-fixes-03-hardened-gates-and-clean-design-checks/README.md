# Initiative 03: hardened gates and clean-design checks

**Where it came from:** The [triage review of 2026-12-29](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md). See [what the review found and who handles it](../../review/2026-12-29/01-triage-hardening-and-fixes/REVIEW-POINTS.md).

- **State:** `active` (`work/active/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/`, branch `chore/hardened-gates-and-clean-design-checks`) — [`PLAN.md`](PLAN.md), [`STATUS.md`](STATUS.md), [`AUDIT`](audits/AUDIT-hardened-gates-and-clean-design-checks.md), sessions [`S01`](sessions/S01-ci-guard-demo-isolation-and-gitignore.md)–[`S03`](sessions/S03-machine-enforced-clean-design-checks.md)
- **Program:** [`PROGRAM-triage-hardening-and-fixes.md`](../../specs/PROGRAM-triage-hardening-and-fixes.md) — **Initiative 3 of 3**
- **Depends on:** [dead-code-and-cli-cleanup](../../archived/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/README.md) (merged to `main` via PR #25)

## Goal

Make local and CI quality gates fail closed across multi-commit pushes, isolate demo and test environments from host configuration, anchor `.gitignore`, reduce the remaining production `.unwrap()` ceiling, and machine-enforce the first four `clean-design` checks.

## Done when

- `.github/workflows/architecture-fitness.yml` compares the full push range (using `github.event.before` when non-zero, falling back safely) rather than only `HEAD~1`, and a live online CI run with `SIBLING_REPOS_TOKEN` is recorded (owner-triggered once pushed).
- `scripts/check.sh guard` rejects both deleted keys in `scripts/warning_baseline.json` and crate-wide inner `#![allow(...)]` suppressions.
- Demo mode ignores `EARNINGS_DATA_DIR` unless explicitly overridden, and `cs-cli/tests/read_failures_stay_loud.rs` isolates `HOME`/`XDG_CONFIG_HOME` or passes `--no-system-config`.
- `.gitignore` anchors `/results/` and `/data/` at the repo root so nested source folders are never silently ignored.
- All 27 pre-existing production `.unwrap()` sites are audited, input-reachable ones are replaced with typed errors, and `PROD_MAX` in `scripts/check_arch.sh` and `CONSTRAINTS.md` is lowered in lockstep.
- The first four `clean-design` machine checks are active in `scripts/check_arch.sh` / `scripts/check.sh full`:
  1. Falling caps for `unwrap_or(0.0)` and `Result<_, String>` across production code.
  2. No `env::var` or `home_dir` reads outside `cs-app` and `cs-cli` (after cleaning current callers in `cs-data`, `cs-data-finq`, and `cs-python`).
  3. `cargo machete` in `scripts/check.sh full` (after cleaning unused dependencies across affected crates).
  4. Maths-in-entrypoint check extended across all of `cs-cli/src` and `cs-python/src`.
- `scripts/check.sh full` passes with zero weakened baselines and all four reference runs unchanged.

## What it remedies

- Online CI check (`LAY-05`) has no recorded live run and compares only `HEAD~1` on push ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-04-online-ci-check-lay-05-has-no-recorded-live-run-and-compares-only-head1-on-push)).
- `scripts/check.sh guard` misses deleted warning-baseline entries and crate-wide `#![allow(warnings)]` ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-05-scriptschecksh-guard-misses-deleted-warning-baseline-entries-and-crate-wide-allowwarnings)).
- Demo mode reads `EARNINGS_DATA_DIR` from env; `read_failures_stay_loud` test reads user's `system.toml` ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-06-demo-mode-reads-earnings_data_dir-from-env-read_failures_stay_loud-test-reads-users-systemtoml)).
- `.gitignore` rules `data/` and `results/` are unanchored and match nested source folders ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-07-gitignore-rules-data-and-results-are-unanchored-and-match-nested-source-folders)).
- 27 pre-existing production `.unwrap()` calls remain (`PROD_MAX=27`) ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-08-27-pre-existing-production-unwrap-calls-remain-prod_max27)).
- Machine-enforced `clean-design` checks — first four ([triage report](../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-09-machine-enforced-clean-design-checks-first-four), from [clean-design-enforcement.md](../../review/2026-12-29/clean-design-enforcement.md)).

## Open Decisions

1. **How should `cargo machete` be handled in environments where it is not installed (e.g., fresh CI runner)?**
   - **A (Recommended):** Install `cargo-machete` in `.github/workflows/architecture-fitness.yml` (cached or via prebuilt binary) and fail closed in `scripts/check.sh full` when missing.
   - **B:** Run `cargo machete` only when installed locally and enforce it unconditionally in CI.
2. **How should `env::var` / `home_dir` calls in `cs-python` be handled?**
   - **A (Recommended):** Treat `cs-python` as a thin entrypoint alongside `cs-cli` only if it delegates config resolution to `cs-app`, otherwise move all env/home reads into `cs-app` so library crates and FFI bindings stay free of ambient environment reads.
   - **B:** Allow `env::var` in `cs-app`, `cs-cli`, and `cs-python` (all composition roots) while forbidding it in all library crates.
