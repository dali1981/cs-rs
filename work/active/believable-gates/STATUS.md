# Status: believable gates

- **Implements Spec:** [`SPEC-believable-gates.md`](../../specs/SPEC-believable-gates.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-believable-gates.md`](audits/AUDIT-believable-gates.md)
- **Branch:** `chore/believable-gates` (from `65ca092`)

| Session | Scope | Dev | Pro Validator | Commit | Status |
|---|---|---|---|---|---|
| [S01](sessions/S01-local-gates-and-hygiene.md) | Local gates, allow-list, `.gitignore`, `.ipynb` → `.py`, dead bins, metadata | Done (`39` suites, `882` pass, `0` fail, `15` ignored; `17` dep tests; `5` api-purity; `105` experimental-cli; `2` demo_smoke; `0` `.ipynb`; `0` broken links) | **PASS** (Pro) | `53b4dcc` | Done |
| [S02](sessions/S02-additive-features-and-hermetic-demo.md) | Additive features, runtime demo, `--no-system-config`, hermetic `demo_smoke` | Done (`40` suites, `888` pass, `0` fail, `15` ignored; 4/4 feature matrices + partial subsets + hostile `system.toml` test) | **PASS** (Pro) | `abae2fe` | Done |
| [S03](sessions/S03-pinned-clean-clone-and-ci.md) | Pinned sibling repos, lockfiles, `/tmp` clean clone, single-entrypoint CI | Pending | Pending | — | Pending |

## Follow-ups (Post-Handover)

- [ ] **Owner:** Mint a GitHub fine-grained PAT scoped to **Contents: Read-only** on these 4 private repositories:
  - `dali1981/finq-rs`
  - `dali1981/earnings-rs`
  - `dali1981/ib-data`
  - `dali1981/ib-data-collector`
  Save it as repository Actions secret **`SIBLING_REPOS_TOKEN`** in `dali1981/cs-rs`. (**Never** upload a personal `gho_` OAuth token.)
- [ ] **Owner / follow-up:** Trigger `workflow_dispatch` on `chore/believable-gates` (or open a PR) after adding `SIBLING_REPOS_TOKEN` and record the live green GitHub Actions run ID/URL here.
