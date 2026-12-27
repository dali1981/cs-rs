# Initiative: believable gates

- **State:** `input` (proposal; spec, audit and sessions not written yet)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md), initiative 2
- **Starts after:** [`read-failures-stay-loud`](../../active/read-failures-stay-loud/README.md)
- **Author (model):** claude-sonnet-5-6 (Anthropic), via Hermes Agent · 2026-12-27

## Goal

A clean clone builds, CI passes, and a red or green gate can be trusted.

## Still true at `2c3f3bb`

Checked by reading the files, not by building a clean clone.

| Finding | Now |
|---|---|
| LAY-01 | `finq-sdk`, `earnings-rs`, `ib-data-collector` are path dependencies outside the repo, reached through local symlinks. All three source repos are private |
| LAY-02 | `Cargo.lock` is not committed; sibling revisions are not pinned |
| LAY-05 | CI checks out only `cs-rs`; the last runs on `main` failed |
| LAY-06 | `check_arch.sh` still has its own warning count beside `check_warning_budget.py` |
| LAY-07 | `check.sh full` runs no formatting check or guard; `guard` defaults to the base `refactor/design` |
| LAY-14 | `.gitignore` excludes by extension, so new documents and scripts are silently left out |
| PRG-06 | Ad hoc debug binaries remain in `cs-cli/src/bin` |
| PRG-10 | The demo smoke test does not isolate the machine's `system.toml` |

To check in the audit: LAY-03, LAY-08, LAY-09, LAY-17.

## Proposed sessions

| Session | Scope | Findings | Needs decision 1 |
|---|---|---|---|
| S01 | Local gates fail closed: one warning count, `full` checks formatting and guard, sound base ref | LAY-06, 07 | No |
| S02 | Repository hygiene: `.gitignore` by directory, commit `Cargo.lock`, isolate tests from the machine, remove dead binaries | LAY-02, 14 · PRG-06, 10 | No |
| S03 | Clean clone builds | LAY-01, 03, 09, 17 | Yes |
| S04 | CI calls `check.sh full` and passes | LAY-05, 08 | Yes |

## Decisions

1. How CI and a clean clone get the private sibling repos.
   - **Recommended:** git dependencies pinned to a `rev`, and a read-only token in CI. A clone without access to the private repos still cannot build.
   - Demo builds with no access at all: the vendor adapters must also leave the main workspace, because Cargo loads optional dependency manifests. More work.
2. Merge the current branch to `main` first? Recommended: yes, so CI guards the branch people work from.

`earnings-rs` and `ib-data-collector` have uncommitted changes locally; pinning needs those committed and pushed first.
