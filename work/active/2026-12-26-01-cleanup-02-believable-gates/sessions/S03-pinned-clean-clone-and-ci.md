# S03: pinned clean-clone build and single-entrypoint CI

- **Implements Spec:** [`SPEC-believable-gates.md`](../../../specs/SPEC-believable-gates.md) (R5, R6)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-believable-gates.md`](../audits/AUDIT-believable-gates.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `LAY-01`, `LAY-02`, `LAY-05`, `LAY-08`

**Security rule:** **Never** upload the owner's personal `gho_` OAuth token to GitHub Actions secrets. Use existing local SSH/`gh` auth for sibling repo pushes and the local `/tmp` clean-clone build; log creating the read-only fine-grained PAT (`SIBLING_REPOS_TOKEN`) and running live `workflow_dispatch` CI under Follow-ups in [`../STATUS.md`](../STATUS.md).

## Implementation Steps

1. **Prepare & push private sibling repos (using existing local SSH/`gh` auth):**
   - Inspect **full** diffs in `../trading_project/ib-data` and `../trading_project/ib-data-collector` first (`git diff -w`) to confirm whether all changes are pure `rustfmt` noise. If any real semantic edit exists, stop and inspect carefully before reverting. Revert only confirmed pure-`rustfmt` noise.
   - In `../trading_project/ib-data-collector/Cargo.toml`, replace `ib-data = { path = "../ib-data" }` with `ib-data = { git = "https://github.com/dali1981/ib-data.git", rev = "2259111" }`. Verify `cargo check` passes, commit, and push `master` to `origin` (`dali1981/ib-data-collector`). Record pushed SHA.
   - In `../trading_project/earnings-rs`, ensure `.gitignore` ignores `/target` and `.claude/` (and any stray non-source local artifacts like `specs` only if appropriate — inspect before staging), make initial commit, and push to `origin` (`dali1981/earnings-rs`). Record pushed SHA.
   - Confirm `../finq-rs` remains clean at `96c55d2` (`origin/main`).

2. **Pin root `Cargo.toml` & commit lockfiles (`LAY-01`, `LAY-02`):**
   - Replace the 3 `path = "../..."` entries in root `Cargo.toml` with HTTPS `git` + pinned `rev`:
     - `finq-sdk = { git = "https://github.com/dali1981/finq-rs.git", rev = "96c55d2..." }` (full 40-char SHA)
     - `earnings-rs = { git = "https://github.com/dali1981/earnings-rs.git", rev = "<full-sha>" }`
     - `ib-data-collector = { git = "https://github.com/dali1981/ib-data-collector.git", rev = "<full-sha>" }`
   - Remove `Cargo.lock` from `.gitignore`.
   - Regenerate `Cargo.lock` (verify `tools/api-purity/Cargo.lock` is current too), then track and commit both lockfiles.
   - Check whether `cargo fmt --all -- --check` now succeeds (since `ib-data` is no longer a local path dep). If it passes cleanly, simplify `fmt_check()` in `scripts/check.sh` and update `CONSTRAINTS.md`.
   - Document the optional local `.cargo/config.toml` `[patch."https://github.com/dali1981/..."]` workflow in `README.md` for simultaneous sibling edits.

3. **Rewrite `.github/workflows/architecture-fitness.yml` (`LAY-05`, `LAY-08`):**
   - Triggers: `push: branches: [main]`, `pull_request:`, `workflow_dispatch:`.
   - Single-entrypoint workflow using `actions/checkout@v4` with `fetch-depth: 0`, `dtolnay/rust-toolchain@stable` (with `rustfmt`, `clippy`), `Swatinem/rust-cache@v2`, and `actions/setup-python@v5` (`python-version: "3.13"`).
   - Auth step fails fast with clear setup instructions if `secrets.SIBLING_REPOS_TOKEN` is unset, configures `git config --global url."https://x-access-token:${TOKEN}@github.com/dali1981/".insteadOf "https://github.com/dali1981/"`, and sets `CARGO_NET_GIT_FETCH_WITH_CLI=true`.
   - Delete the drifted inline `arch-guards` bash block.
   - Set `CHECK_BASE` cleanly (PR base SHA when present, else `HEAD~1`), then run:
     1. `bash scripts/check.sh full`
     2. `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`
     3. `cargo check --locked --workspace --all-features`

4. **Real clean-clone verification in `/tmp`:**
   - Clone `chore/believable-gates` into `/tmp/cs-rs-clean-verify` (no `../finq-rs` or `../trading_project` symlinks, isolated empty `HOME` except git/SSH auth needed for `CARGO_NET_GIT_FETCH_WITH_CLI=true`).
   - Run `bash scripts/check.sh full`, `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`, and `cargo check --locked --workspace --all-features`.
   - Remove `/tmp/cs-rs-clean-verify` after recording results.

## Acceptance & Pro Validator Gate

Dispatch a **read-only Pro-model validator** (`Model: "pro"`) verifying:
- Zero `path = "../` references remain in `cs-rs/Cargo.toml` or `../trading_project/ib-data-collector/Cargo.toml`.
- `git ls-files Cargo.lock tools/api-purity/Cargo.lock` lists both lockfiles.
- Clean-clone `/tmp` verification succeeded with `--locked` and zero sibling symlinks.
- `.github/workflows/architecture-fitness.yml` is valid YAML, triggers on `push: [main]`, `pull_request:`, and `workflow_dispatch:`, calls `scripts/check.sh full` with zero duplicated inline guards, fails fast if `SIBLING_REPOS_TOKEN` is missing, and never exposes any personal token.
- Zero broken relative markdown links across `work/` and `docs/`.
- `../STATUS.md` clearly tracks `SIBLING_REPOS_TOKEN` PAT creation + live `workflow_dispatch` green run under Follow-ups.
- Loop until validator returns **PASS**, commit on `chore/believable-gates`, update `../STATUS.md`, and present the final handover summary to the owner (do not merge to `main`).
