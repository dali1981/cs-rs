# PLAN: hardened gates and clean-design checks

- **Initiative:** [`README.md`](README.md) (`work/archived/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/`)
- **Program:** [`PROGRAM-triage-hardening-and-fixes.md`](../../specs/PROGRAM-triage-hardening-and-fixes.md) (Initiative 3 of 3)
- **Audit:** [`audits/AUDIT-hardened-gates-and-clean-design-checks.md`](audits/AUDIT-hardened-gates-and-clean-design-checks.md)
- **Status:** [`STATUS.md`](STATUS.md)

## Decisions

1. **`D1` (`S03`) — `cargo machete` in CI and `scripts/check.sh full` (`TRG-09`):** **A (Locked)** — Install `cargo-machete` in `.github/workflows/architecture-fitness.yml` (prebuilt binary) and fail closed in `scripts/check.sh full` when `cargo-machete` is missing.
2. **`D2` (`S03`) — `env::var` / `home_dir` boundary outside `cs-app` and `cs-cli` (`TRG-09`):** **A (Locked, verified on `main`)** — `cs-python/src` already has zero `env::var` or `home_dir` calls (delegating to `cs-app`). Move `demo_fixtures_dir()` (`DEMO_FIXTURES_DIR`, the sole remaining production `env::var` outside `cs-app`/`cs-cli`) from `cs-data/src/demo_repos.rs` into `cs-app`, pass the resolved path into `Demo*Repository::from_dir(...)`, and forbid `env::var` and `home_dir` in production code across every crate outside `cs-app` and `cs-cli`.

## Sessions (in order)

| Session | Card | Findings | Goal | Depends on |
|---|---|---|---|---|
| `S01` | [`S01-ci-guard-demo-isolation-and-gitignore.md`](sessions/S01-ci-guard-demo-isolation-and-gitignore.md) | `TRG-04`, `TRG-05`, `TRG-06`, `TRG-07` | Make CI and local `guard` fail closed across multi-commit pushes, isolate demo mode and `read_failures_stay_loud` from host env/config, and anchor `.gitignore`. | None |
| `S02` | [`S02-prod-unwrap-audit-and-ceiling-reduction.md`](sessions/S02-prod-unwrap-audit-and-ceiling-reduction.md) | `TRG-08` | Audit all 27 pre-existing production `.unwrap()` sites, eliminate input-reachable panics with typed errors (and clean up constant/test-fixture sites), and lower `PROD_MAX` in lockstep. | `S01` |
| `S03` | [`S03-machine-enforced-clean-design-checks.md`](sessions/S03-machine-enforced-clean-design-checks.md) | `TRG-09` | Clean remaining live violations and activate the first four machine-enforced `clean-design` checks in `scripts/check_arch.sh`, `scripts/check.sh full`, and CI. | `S02` |

## Why in this order

1. **`S01` first:** Hardens the CI range check, local `guard`, test/demo isolation, and `.gitignore` before modifying source code or adding new architecture caps.
2. **`S02` second:** Audits and lowers the existing `.unwrap()` `PROD_MAX` ceiling so `scripts/check_arch.sh` and `CONSTRAINTS.md` are settled before adding new falling caps.
3. **`S03` third:** Cleans the remaining `env::var` and `cargo machete` violations on top of the hardened gates and locks in all four machine-enforced `clean-design` checks in one clean pass.
