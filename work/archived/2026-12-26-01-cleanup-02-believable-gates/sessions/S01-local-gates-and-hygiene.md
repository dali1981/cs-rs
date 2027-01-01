# S01: local gates, dependency allow-list, repo hygiene, and `.ipynb` conversion

- **Implements Spec:** [`SPEC-believable-gates.md`](../../../specs/SPEC-believable-gates.md) (R1, R2, R3)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-believable-gates.md`](../audits/AUDIT-believable-gates.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `LAY-06`, `LAY-07`, `LAY-09`, `LAY-14`, `LAY-17`, `PRG-06` + notebook `.ipynb` → `.py` conversion

## Red-Phase Proofs (Record Before Editing)

1. `LAY-06`: demonstrate that `scripts/check_arch.sh`'s inline warning counter ignores `cargo check` exit failure (e.g., temporary syntax error or unit test of the logic — clean up immediately).
2. `LAY-07`: demonstrate that an untracked `.rs` file containing `#[allow(dead_code)]` passes old `scripts/check.sh guard` (clean up after recording), and that `CHECK_BASE=nonexistent-ref bash scripts/check.sh guard` exits 0 instead of failing closed.
3. `LAY-09`: demonstrate in `scripts/test_check_dependencies.py` that an unlisted workspace crate, a stale allow-list entry, a disallowed internal edge, or a banned external dep (`clap`/`polars`) passes the old deny-list.
4. `PRG-06`: record `cargo test -p cs-cli --features experimental-cli --no-run` failing on `debug_idxx` / `test_load_idxx`.

## Implementation Steps

1. **Single fail-closed warning gate & `.ipynb` ban (`scripts/check_arch.sh`, `LAY-06`, R3):**
   - Replace section 4's inline `cargo check` counter and `SKIP` branch with `python3 scripts/check_warning_budget.py || overall_fail=1` (fail closed if `python3` is missing).
   - Add a gate failing if any tracked (`git ls-files '*.ipynb'`) or untracked non-ignored (`git ls-files --others --exclude-standard -- '*.ipynb'`) `.ipynb` file exists.

2. **Close `scripts/check.sh` holes (`LAY-07`, `LAY-17`):**
   - Replace hardcoded `/opt/homebrew/bin/python3.13` with cross-platform auto-detection: honor `PYO3_PYTHON` if set, otherwise pick the first executable among `python3.13`, `python3.12`, `python3.11`, `python3` whose version is `< 3.14`; fail clearly if none is found.
   - Default `BASE` to `${CHECK_BASE:-}`, falling back to `origin/main` then `main`; verify with `git rev-parse --verify "$BASE"` and fail closed if unresolved (remove silent `2>/dev/null` / `|| true`).
   - In `guard()`: scan tracked diffs scoped to `*.rs` (`git diff HEAD -- '*.rs'` and `git diff "$BASE"...HEAD -- '*.rs'`), scan untracked non-ignored `*.rs` files (`git ls-files --others --exclude-standard -- '*.rs'`), and keep the `scripts/warning_baseline.json` ratchet check.
   - In `changed_crates()`: treat edits to root `Cargo.toml`, `Cargo.lock`, `fixtures/*`, or `configs/*` as all workspace crates.
   - In `full()`: run `fmt_check`, `python3 scripts/test_check_dependencies.py`, `cargo test --manifest-path tools/api-purity/Cargo.toml`, `bash scripts/check_arch.sh`, `cargo test --workspace --no-fail-fast`, unconditional `cargo test -q -p cs-cli --features experimental-cli`, `demo_golden`, `cargo clippy -q -p cs-domain -- -D warnings` (no `--offline` so CI works), ignored-test ceiling check against `CONSTRAINTS.md` (updated to actual current count, 15 today — verify exact count), and `guard`.

3. **Allow-list dependency gate (`scripts/check_dependencies.py`, `scripts/test_check_dependencies.py`, `LAY-09`):**
   - Replace the 126-pair `FORBIDDEN` list with explicit 14-crate `ALLOWED_INTERNAL_DEPS` matching the matrix in [`AUDIT-believable-gates.md`](../audits/AUDIT-believable-gates.md).
   - Fail closed on unlisted workspace crates, stale allow-list entries (zero `SKIP`), or disallowed direct/transitive internal edges.
   - Add structural `FORBIDDEN_EXTERNAL_DEPS`: `clap` forbidden in all crates except `cs-cli`; `polars` forbidden in `cs-domain`, `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-data-ib`, `cs-data-earnings`, `cs-python`, and normal/build deps of `cs-app` (dev-dep `polars` in `cs-app` allowed).
   - Keep ADR-0013 per-vendor owner and `cs-app`-wiring checks intact.
   - Add unit tests covering every failure mode.

4. **Delete dead/ad hoc CLI binaries (`PRG-06`):**
   - Remove `cs-cli/src/bin/{debug_idxx,test_load_idxx,test_earnings,test_ib_chain_schema,view_atm_iv,plot_atm_iv}.rs`.
   - Remove their 6 `[[bin]]` entries and `plotters` from `cs-cli/Cargo.toml`.
   - Update `CONSTRAINTS.md` and `docs/execution_paths.md` to drop the broken-bin exception.

5. **Convert all 7 `.ipynb` files to `# %%` Python scripts (R3):**
   - Convert `./interactive_iv_viewer.ipynb` → `notebooks/interactive_iv_viewer.py` and `notebooks/01`–`05*.ipynb` → matching `.py` `# %%` interactive scripts (stripping all embedded PNG/output blobs, preserving code & markdown cells as `# %%` / `# %% [markdown]`).
   - `git rm` all 7 `.ipynb` files.
   - Verify syntax with `python3 -m py_compile` on every converted script.
   - Update references in `notebooks/README.md`, `notebooks/06`–`09_*.py`, and `work/archived/2026-11-30-01-backtest-pricing-selection-and-pnl-attribution/README.md`.

6. **Truthful workspace metadata & directory `.gitignore` (`LAY-17`, `LAY-14`):**
   - Add MIT `LICENSE` and `rust-toolchain.toml` (`channel = "stable"`, `components = ["rustfmt", "clippy"]`).
   - Inherit `license.workspace = true` and `authors.workspace = true` across all 14 member `Cargo.toml` files.
   - Remove false `rust-version = "1.75"` from root `Cargo.toml`.
   - Rewrite `.gitignore` to directory/artifact ignores only: `.env`, `target/`, `output/` (global — catches all 347 MB under `notebooks/**/output/`), `results/`, `data/`, `mlruns/`, `__pycache__/`, `*.py[cod]`, `.venv/`, `venv/`, `.claude/`, `.vscode/`, `.idea/`, `.ipynb_checkpoints/`, `*.swp`, `*.swo`, `*~`, `.DS_Store`, `Thumbs.db`, `*-E`, `skills/`, `campaign_results*/`, `*_test/`, `*_test_*/`, `*_output/`, `test_*/`, plus `Cargo.lock` temporarily until S03 commits the git-pinned lockfiles (`.env.example` stays tracked).
   - Delete stale local `err.txt`.
   - Run secret scan on newly exposed files, then stage `.agents/`, `plans/`, `research/`, `scripts/install_cs_rust.sh`, `work/archived/2026-12-23-01-signals-03-hypothesis-mechanism-first-validation/*`, `work/review/2026-12-27/trustworthy-results-closing-review.md`, `work/research/`, and `notebooks/hypothesis_mechanism/Pre-Earnings IV Ramp Strategy.md`.

## Acceptance & Pro Validator Gate

Dispatch a **read-only Pro-model validator** (`Model: "pro"`) verifying:
- Red→green proof recorded for `LAY-06`, `LAY-07`, `LAY-09`, and `PRG-06`.
- `git status` / staged diff contains zero `.env`, zero `skills/`, zero `output/` artifacts (check `du`/file sizes of staged files), and zero secrets.
- Zero `.ipynb` files exist; all 7 converted `.py` scripts pass `python3 -m py_compile`; zero broken relative links in updated docs.
- `cargo test -p cs-cli --features experimental-cli` compiles **all** targets (no `--lib --bin cs`).
- `scripts/check.sh full` passes with `CHECK_BASE=65ca092` (record exact test/ignored counts).
- Loop until validator returns **PASS**, then commit on `chore/believable-gates` and update `../STATUS.md`.
