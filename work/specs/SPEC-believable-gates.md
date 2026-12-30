# SPEC: believable gates

- **Status:** Implemented (`S01`–`S03`), archived in [`work/archived/2026-12-26-01-cleanup-02-believable-gates/`](../archived/2026-12-26-01-cleanup-02-believable-gates/README.md)
- **Initiative:** [`work/archived/2026-12-26-01-cleanup-02-believable-gates/`](../archived/2026-12-26-01-cleanup-02-believable-gates/README.md)
- **Program:** [`PROGRAM-review-remediation.md`](PROGRAM-review-remediation.md), initiative 2
- **Source reviews:** [`01-workspace-layout-and-crate-architecture.md`](../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md), [`06-program-library-examples-and-python.md`](../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md)
- **Date:** 2026-12-27

A clean clone builds, CI runs the same checks as local development, and every red or green gate fails closed and can be trusted.

## Rules

1. **R1 — Fail-closed local gates (`LAY-06`, `LAY-07`).**
   - Warning budget has one implementation (`scripts/check_warning_budget.py`), called by `scripts/check_arch.sh`. It fails closed if a crate fails to build or if `python3` is missing.
   - `scripts/check.sh full` runs formatting, dependency-checker unit tests and check, `tools/api-purity` tests and check, `scripts/check_arch.sh` (including vocabulary checks, the `.ipynb` ban, and the warning budget), whole-workspace tests, unconditional `experimental-cli` tests, `demo_smoke`, `cs-domain` clippy (`-D warnings`), the ignored-test ceiling check, and `guard`.
   - `guard` fails closed when `CHECK_BASE` does not resolve (defaulting to `origin/main`, then `main`), checks `scripts/warning_baseline.json` for raised limits, and scans both tracked diffs (`-- '*.rs'`) and untracked non-ignored `*.rs` files (`git ls-files --others --exclude-standard -- '*.rs'`). Scoping suppression scans to `*.rs` prevents markdown review prose from triggering false positives.
   - `changed_crates` treats changes to root `Cargo.toml`, `Cargo.lock`, `fixtures/*`, or `configs/*` as all workspace crates.
   - Python `<3.14` discovery for `PYO3_PYTHON` is cross-platform (env override, then `python3.13`, `python3.12`, `python3.11`, `python3` verified `< 3.14`), failing clearly if none is found.

2. **R2 — Strict dependency allow-list (`LAY-09`).**
   - `scripts/check_dependencies.py` enforces an explicit 14-crate internal allow-list (`ALLOWED_INTERNAL_DEPS`) and fails closed on any unlisted workspace member, stale allow-list entry (zero `SKIP`), or disallowed direct/transitive internal edge.
   - Structural external bans (`FORBIDDEN_EXTERNAL_DEPS`) enforce `clap` only in `cs-cli` and forbid `polars` in pure crates (`cs-domain`, `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-data-ib`, `cs-data-earnings`, `cs-python`, and non-dev deps of `cs-app`).
   - ADR-0013 per-vendor ownership (`finq-sdk` → `cs-data-finq`, `ib-data-collector` → `cs-data-ib`, `earnings-rs` → `cs-data-earnings`) and `cs-app`-only adapter wiring remain enforced.
   - Every failure mode is covered by unit tests in `scripts/test_check_dependencies.py`.

3. **R3 — Opt-out repo hygiene, no `.ipynb`, and truthful metadata (`LAY-14`, `LAY-17`, `PRG-06`).**
   - `.gitignore` ignores only build/output/cache/tooling directories and `.env` (`target/`, `output/`, `results/`, `data/`, `mlruns/`, `__pycache__/`, `.venv/`, `.claude/`, `.vscode/`, `.idea/`, `.DS_Store`, `skills/`), never blanket source or doc extensions (`*.py`, `*.md`, `*.toml`, `*.json`, `*.txt`, `*.csv`, `*.parquet`, `*.png`, `docs/*`, `scripts/*`). `.env` stays ignored; `.env.example` stays tracked.
   - Zero `.ipynb` files exist in the repository (all 7 converted to `# %%` Python scripts under `notebooks/`), enforced by `scripts/check_arch.sh`.
   - Zero dead or ad hoc binaries remain in `cs-cli/src/bin/` and `plotters` is removed from `cs-cli/Cargo.toml`, so `cargo test -p cs-cli --features experimental-cli` compiles all targets without `--lib --bin cs`.
   - Root ships MIT `LICENSE` and `rust-toolchain.toml` (`channel = "stable"`, `components = ["rustfmt", "clippy"]`), all 14 member manifests inherit `license.workspace = true` and `authors.workspace = true`, and the false `rust-version = "1.75"` field is removed.

4. **R4 — Additive features and hermetic demo (`LAY-03`, `PRG-10`).**
   - Cargo features on `cs-app`, `cs-cli`, and `cs-python` are additive: `finq`, `ib`, `earnings`, `full = ["finq", "ib", "earnings"]`, `default = ["full"]`. Demo repositories are always compiled from `cs-data` with zero `compile_error!` guards.
   - `--no-default-features`, default (`full`), and `--all-features` all build and pass their checks.
   - Demo is selected at runtime via `--data-source demo` (auto-defaulting earnings to demo fixtures unless explicit earnings flags are given) and `--no-system-config`.
   - `demo_smoke` runs both inside `cargo test --workspace` and under `--no-default-features`, isolated from `HOME`, `XDG_CONFIG_HOME`, `system.toml`, env data dirs, and local `~/polygon/data`. A regression test confirms a hostile `system.toml` cannot change demo output, and `fixtures/demo_golden.txt` stays byte-identical.

5. **R5 — Self-contained pinned clean clone (`LAY-01`, `LAY-02`).**
   - Zero relative path dependencies point outside the repository (neither in `cs-rs` nor in `ib-data-collector`).
   - All 4 private sibling repos (`dali1981/finq-rs`, `dali1981/earnings-rs`, `dali1981/ib-data-collector`, and `dali1981/ib-data` inside `ib-data-collector`) are pinned via HTTPS `git` URL + exact `rev`.
   - Both `Cargo.lock` and `tools/api-purity/Cargo.lock` are committed.
   - A clean clone in `/tmp` with zero sibling symlinks and an empty `HOME` builds and passes `scripts/check.sh full` with `--locked`.

6. **R6 — Single-entrypoint CI (`LAY-05`, `LAY-08`).**
   - `.github/workflows/architecture-fitness.yml` triggers on `push: [main]`, `pull_request:`, and `workflow_dispatch:`.
   - CI checks out with `fetch-depth: 0`, requires `secrets.SIBLING_REPOS_TOKEN` (failing fast with clear instructions if unset; never using a personal broad OAuth token), sets `CARGO_NET_GIT_FETCH_WITH_CLI=true`, deletes the drifted inline `arch-guards` bash block, and runs `scripts/check.sh full`, `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`, and `cargo check --locked --workspace --all-features`.

## Out of scope

- Unused dependency cleanup (`LAY-04`).
- Broader root clutter and documentation drift (`LAY-15`, `LAY-16`) beyond files modified by `believable-gates`.
- Aligning `polars` `0.41` vs `0.46` inside `earnings-rs`.
- Merging execution paths (program initiative 3).
- Minting the read-only fine-grained GitHub PAT (`SIBLING_REPOS_TOKEN`) and running live `workflow_dispatch` CI verification — tracked as an owner follow-up in [`STATUS.md`](../archived/2026-12-26-01-cleanup-02-believable-gates/STATUS.md).
