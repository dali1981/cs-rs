# Status: believable gates

- **Implements Spec:** [`SPEC-believable-gates.md`](../../specs/SPEC-believable-gates.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-believable-gates.md`](audits/AUDIT-believable-gates.md)
- **Branch:** `chore/believable-gates` (from `65ca092`; not merged to `main`)

| Session | Scope | Dev | Pro Validator | Commit | Status |
|---|---|---|---|---|---|
| [S01](sessions/S01-local-gates-and-hygiene.md) | Local gates, allow-list, `.gitignore`, `.ipynb` → `.py`, dead bins, metadata | Done (`39` suites, `882` pass, `0` fail, `15` ignored; `17` dep tests; `5` api-purity; `105` experimental-cli; `2` demo_smoke; `0` `.ipynb`; `0` broken links) | **PASS** (Pro) | `53b4dcc` | Done |
| [S02](sessions/S02-additive-features-and-hermetic-demo.md) | Additive features, runtime demo, `--no-system-config`, hermetic `demo_smoke` | Done (`40` suites, `888` pass, `0` fail, `15` ignored; 4/4 feature matrices + partial subsets + hostile `system.toml` test) | **PASS** (Pro) | `abae2fe` | Done |
| [S03](sessions/S03-pinned-clean-clone-and-ci.md) | Pinned sibling repos, lockfiles, `/tmp` clean clone, single-entrypoint CI | Done (4 sibling repos pinned, both lockfiles tracked, `/tmp/cs-rs-clean-verify` `--locked` proof PASS in 5m9s, `cargo fmt --all` clean, single-entrypoint CI YAML valid, `0` broken links) | **PASS** (Pro) | `8ee867c` | Done |

## Pinned Sibling Revisions (S03)

| Repository | Branch | Exact Pinned `rev` | Note |
|---|---|---|---|
| `dali1981/finq-rs` | `origin/main` | `1c126aa816ec661b0e8f93527dfede81653ce890` | Moved from `96c55d2`: an unreadable folder now errors with the reason |
| `dali1981/ib-data` | `origin/main` | `225911188e2c504134da8fc00d638c8c7ed658c0` | Reverted 13 pure-`rustfmt` files; pinned inside `ib-data-collector` |
| `dali1981/ib-data-collector` | `origin/master` | `cb7acfcf479abd95e6e25c9e944ce977af733923` | Reverted 26 pure-`rustfmt` files; clean warning fixes (`5ff3499`) + pinned `ib-data` (`cb7acfc`) |
| `dali1981/earnings-rs` | `origin/master` | `9b48c9f7e0799f6d2fcd92a5380a7185fd673488` | Initial commit (`.gitignore` excludes `/target`, `.claude/`, `specs`; `ethnum` updated to `1.5.3`; `15` unit + `2` doc tests pass) |

## Clean-Clone `/tmp` Verification Proof (S03)

Executed from a fresh clone `/tmp/cs-rs-clean-verify` (detached tree commit `d56238c` matching `8ee867c`) with **zero sibling symlinks** (`/tmp/finq-rs` and `/tmp/trading_project` absent), empty `HOME=/tmp/cs-rs-clean-home`, unset `FINQ_DATA_DIR`/`IB_DATA_DIR`/`EARNINGS_DATA_DIR`, `CARGO_NET_GIT_FETCH_WITH_CLI=true`, and `CARGO_LOCKED=1` (cleaned up on exit):

1. `CHECK_BASE=65ca092 bash scripts/check.sh full` — **PASS** (`cargo fmt --all -- --check`, `17` dep unit tests, `5` `api-purity` tests, `check_arch.sh` 5/5 sections with `92` domain files clean / `0` warnings across all `14` crates / `0` `.ipynb`, workspace tests: `40` suites / `888` passed / `0` failed / `15` ignored [ceiling `15`], `experimental-cli` all targets `110` passed, `demo_smoke` `3` passed, `cs-domain` clippy `-D warnings` clean, `guard: ok`).
2. `cargo test --locked --no-default-features -p cs-cli --test demo_smoke` — **PASS** (`3` passed, `0` failed; `fixtures/demo_golden.txt` byte-identical).
3. `cargo check --locked --workspace --all-features` — **PASS**.
4. `cargo test --locked --manifest-path tools/api-purity/Cargo.toml` — **PASS** (`5` passed).

## Follow-ups (Post-Handover)

- [ ] **Owner:** Mint a GitHub fine-grained PAT scoped to **Contents: Read-only** on these 4 private repositories:
  - `dali1981/finq-rs`
  - `dali1981/earnings-rs`
  - `dali1981/ib-data`
  - `dali1981/ib-data-collector`
  Save it as repository Actions secret **`SIBLING_REPOS_TOKEN`** in `dali1981/cs-rs`. (**Never** upload a personal `gho_` OAuth token.)
- [ ] **Owner / follow-up:** Trigger `workflow_dispatch` on `chore/believable-gates` (or open a PR) after adding `SIBLING_REPOS_TOKEN` and record the live green GitHub Actions run ID/URL here.
