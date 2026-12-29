# Initiative: believable gates

**Where it came from:** The [codebase review of 2026-12-26](../../review/2026-12-26/01-cleanup/00-INDEX.md). See [what the review found and who handles it](../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md).

- **State:** `archived` — S01–S03 Complete on `chore/believable-gates` (post-handover owner PAT + live CI follow-up remains open in `STATUS.md` and `REVIEW-POINTS.md`)
- **Branch:** `chore/believable-gates` (cut from `65ca092` on `fix/trustworthy-results`, right after `read-failures-stay-loud` S01)
- **Implements Spec:** [`SPEC-believable-gates.md`](../../specs/SPEC-believable-gates.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md), initiative 2
- **Starts after:** [`read-failures-stay-loud`](../../archived/2026-12-26-01-cleanup-01b-read-failures-stay-loud/README.md) (S01 committed `3a8cac4` / `65ca092`)
- **Audit:** [`audits/AUDIT-believable-gates.md`](audits/AUDIT-believable-gates.md)
- **Plan:** [`PLAN.md`](PLAN.md) · **Status:** [`STATUS.md`](STATUS.md)

## Goal

A clean clone builds, CI runs the same entrypoint as local development, and every red or green gate fails closed and can be trusted.

## Locked Decisions (Owner, 2026-12-27)

| ID | Topic | Decision |
|---|---|---|
| D1 / A3 | Sibling repos & CI auth (`LAY-01`, `LAY-02`, `LAY-05`) | Pin all 4 private repos (`finq-rs`, `earnings-rs`, `ib-data`, `ib-data-collector`) via HTTPS `git` + exact `rev`, commit `Cargo.lock` + `tools/api-purity/Cargo.lock`, and authenticate CI via read-only `secrets.SIBLING_REPOS_TOKEN`. In S03, inspect/revert accidental `rustfmt`-only noise in `ib-data` and `ib-data-collector`, switch `ib-data-collector`'s `ib-data` dep to `rev = "2259111"`, commit/push `earnings-rs` (excluding `.claude/` and `target/`) and `ib-data-collector`. |
| Security | Personal token boundary | **Never** upload the owner's personal `gho_` OAuth token to GitHub Actions secrets. Minting the read-only fine-grained PAT (`Contents: Read-only` on the 4 sibling repos) as `SIBLING_REPOS_TOKEN` and running live `workflow_dispatch` CI is logged under Follow-ups in [`STATUS.md`](STATUS.md). |
| D2 | Branching | Branch `chore/believable-gates` directly from `fix/trustworthy-results` (`65ca092`). |
| D3 / A2 | `.gitignore` & tracking (`LAY-14`) | Ignore `.env`, `target/`, `output/` (covers 347 MB under `notebooks/**/output/`), `results/`, `data/`, `mlruns/`, `__pycache__/`, `.venv/`, `.claude/`, `.vscode/`, `.idea/`, `.DS_Store`, `skills/`. Track `.env.example`, `.agents/`, `plans/`, `research/`, `scripts/install_cs_rust.sh`, `work/*`, `notebooks/**/*.md`, `Cargo.lock`, `tools/api-purity/Cargo.lock`. Delete stale local `err.txt`. |
| A1 | Notebooks | Convert all 7 tracked `.ipynb` files (`interactive_iv_viewer.ipynb` → `notebooks/interactive_iv_viewer.py` and `notebooks/01`–`05*.ipynb` → `.py` `# %%` interactive scripts), delete the `.ipynb` files, update references, and add a `scripts/check_arch.sh` gate banning `.ipynb` files. |
| D4 | CLI bins & metadata (`PRG-06`, `LAY-17`) | Delete all 6 binaries in `cs-cli/src/bin/` and drop `plotters` from `cs-cli/Cargo.toml`. Add MIT `LICENSE`, `rust-toolchain.toml`, inherit `license`/`authors` in all 14 member manifests, and remove false `rust-version = "1.75"`. |
| A5 | Additive features & demo (`LAY-03`, `PRG-10`) | Minimal additive features (`finq`, `ib`, `earnings`, `full`; demo always compiled via `cs-data`, zero `compile_error!` guards). Select demo at runtime via `--data-source demo` (auto-defaulting earnings to demo fixtures unless overridden) + `--no-system-config`. Do not over-invest in demo polish. |
| A4 | CI triggers (`LAY-05`, `LAY-08`) | `push: [main]`, `pull_request:`, and `workflow_dispatch:`. |

## Sessions

| Session | Scope | Findings | Spec Rules | Status |
|---|---|---|---|---|
| [S01](sessions/S01-local-gates-and-hygiene.md) | Fail-closed local gates, dependency allow-list, `.gitignore`, `.ipynb` → `.py`, dead bins, metadata | `LAY-06, 07, 09, 14, 17` · `PRG-06` | R1, R2, R3 | Done (`53b4dcc`, Pro PASS) |
| [S02](sessions/S02-additive-features-and-hermetic-demo.md) | Additive Cargo features, runtime demo dispatch, `--no-system-config`, hermetic `demo_smoke` | `LAY-03` · `PRG-10` | R4 | Done (`abae2fe`, Pro PASS) |
| [S03](sessions/S03-pinned-clean-clone-and-ci.md) | Push/pin 4 private sibling repos, commit lockfiles, clean-clone `/tmp` proof, single-entrypoint CI | `LAY-01, 02, 05, 08` | R5, R6 | Done (`8ee867c`, Pro PASS) |
