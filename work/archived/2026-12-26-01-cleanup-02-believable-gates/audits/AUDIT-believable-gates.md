# Audit: believable gates (baseline at `65ca092`)

- **Implements Spec:** [`SPEC-believable-gates.md`](../../../specs/SPEC-believable-gates.md)
- **Home:** [`README.md`](../README.md) · **Plan:** [`PLAN.md`](../PLAN.md) · **Status:** [`STATUS.md`](../STATUS.md)
- **Source reviews:** [`01-workspace-layout-and-crate-architecture.md`](../../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md), [`06-program-library-examples-and-python.md`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md)
- **Baseline commit:** `65ca092` (`fix/trustworthy-results`, right after `read-failures-stay-loud` S01 `3a8cac4`)
- **Date:** 2026-12-27

Read-only audit of all 12 findings in `believable-gates` against current code.

## Findings Verified at `65ca092`

| ID | Severity | Status at `65ca092` | Evidence |
|---|---|---|---|
| `LAY-01` | High | Open | Root `Cargo.toml:43-49` declares `finq-sdk`, `earnings-rs`, and `ib-data-collector` as relative path deps outside the repo (via local symlinks `../finq-rs` and `../trading_project`). `../trading_project/ib-data-collector/Cargo.toml` adds a **4th** private sibling path dep `ib-data = { path = "../ib-data" }`. |
| `LAY-02` | Medium | Open | `.gitignore:3` ignores `Cargo.lock`; neither `Cargo.lock` nor `tools/api-purity/Cargo.lock` is tracked. Sibling revisions are unpinned. (`earnings-rs` uses `polars 0.46` vs workspace `0.41`; alignment deferred out of scope.) |
| `LAY-03` | Medium | Open | Exclusive `full`/`demo` switching lives in `cs-app/src/repository_factory.rs:3-7` (`compile_error!` guards). `cs-python/Cargo.toml:18` forces `cs-app = { features = ["full"] }`. `cs-cli/Cargo.toml:54-56` gates `demo_smoke` behind `required-features = ["demo"]` so `cargo test --workspace` never runs it. (`read_failures_stay_loud` added at lines 58-60 has `required-features = ["full"]`.) |
| `LAY-05` | High | Open | `.github/workflows/architecture-fitness.yml` checks out only `cs-rs` (no sibling auth or checkout). Triggers only on `push: [main]` and `pull_request:`. Last 5 runs on `main` failed on manifest loading. |
| `LAY-06` | High | Open | `scripts/check_arch.sh:172-207` re-implements warning counting inline, ignores `cargo check` exit code, counts summary/dep warning lines, and prints `SKIP` if `python3` is missing. `scripts/check_warning_budget.py` already parses cargo JSON and fails closed on build error, but `check.sh` never calls it. |
| `LAY-07` | Medium | Open | `scripts/check.sh:60-65` `full()` omits `fmt_check`, `clippy_domain`, `guard`, and ignored-test ceiling check. `BASE` defaults to `refactor/design` (`:10`) with errors swallowed (`2>/dev/null`, `\|\| true`). `guard()` (`:67-90`) misses untracked `.rs` files and scans all file types (triggering false positives on markdown review prose). `changed_crates()` (`:12-15`) ignores root `Cargo.toml`, `Cargo.lock`, `fixtures/*`, and `configs/*`. |
| `LAY-08` | Medium | Open | CI duplicates a stale subset of `check_arch.sh` in inline bash (`arch-guards`) and omits `polars`/investment-layer checks, formatting, `cs-domain` clippy, and `experimental-cli` tests. `experimental_cli_tests()` in `scripts/check.sh:22-27` only runs when `cs-cli` changed. |
| `LAY-09` | Low | Partly improved, open | `scripts/check_dependencies.py` enforces 126 forbidden edges plus ADR-0013 vendor ownership and `cs-app`-only wiring (9 unit tests in `scripts/test_check_dependencies.py`), but remains a deny-list that skips missing crates (`SKIP`) and does not structurally ban `clap`/`polars`. |
| `LAY-14` | Medium | Open | `.gitignore` ignores by extension (`*.py`, `*.md`, `*.toml`, `*.json`, `*.txt`, `*.csv`, `*.parquet`, `*.png`, `docs/*`, `scripts/*`, `Cargo.lock`). Silently ignores `scripts/install_cs_rust.sh`, `work/archived/2026-12-23-01-signals-03-hypothesis-mechanism-first-validation/{PLAN,STATUS,audits,sessions}`, `work/review/2026-12-27/trustworthy-results-closing-review.md`, `work/research/`, `plans/`, `research/`, `.agents/`, `skills/`, and `notebooks/hypothesis_mechanism/Pre-Earnings IV Ramp Strategy.md`. |
| `LAY-17` | Low | Open | Root `Cargo.toml:19-22` sets `rust-version = "1.75"` and `license = "MIT"`, but no member inherits `license`/`authors`/`rust-version`, there is no `LICENSE` or `rust-toolchain.toml`, and `rust-version = "1.75"` is false (see Discovery 5). `scripts/check.sh:9` hardcodes `/opt/homebrew/bin/python3.13`. |
| `PRG-06` | Medium | Open | `cs-cli/src/bin/` contains 6 ad hoc/debug binaries (`debug_idxx.rs`, `test_load_idxx.rs`, `test_earnings.rs`, `test_ib_chain_schema.rs`, `view_atm_iv.rs`, `plot_atm_iv.rs`). `cs-cli/Cargo.toml:87` depends unconditionally on `plotters` (used only by `plot_atm_iv.rs`). `CONSTRAINTS.md:20` notes two bins do not build and excludes them via `--lib --bin cs`. |
| `PRG-10` | Medium | Open | `BacktestConfigBuilder::without_system_config()` (`cs-cli/src/config/builder.rs:64-68`) is `#[cfg(test)]`-only, so integration test `cs-cli/tests/demo_smoke.rs` cannot bypass `~/.config/cs/system.toml` and does not isolate `HOME`/`XDG_CONFIG_HOME` or clear `FINQ_DATA_DIR`/`IB_DATA_DIR`/`EARNINGS_DATA_DIR`. |

## Six Critical Audit Discoveries

1. **Four private sibling repos, not three (`LAY-01`).**
   `../trading_project/ib-data-collector/Cargo.toml` depends on `ib-data = { path = "../ib-data" }`. State inspected locally:
   - `dali1981/finq-rs` (`../finq-rs`): clean & pushed (`main` @ `96c55d2`, tag `vendor-boundary-2026-12-27`). Ready to pin.
   - `dali1981/earnings-rs` (`../trading_project/earnings-rs`): **0 commits yet** (unborn `master`, empty remote); `.gitignore` currently lists only `/target` (must also exclude `.claude/` before initial commit).
   - `dali1981/ib-data` (`../trading_project/ib-data`): `main` @ `2259111` (pushed) + 13 modified tracked files (diff preview looks like `rustfmt`; confirm zero semantic edits in S03 before reverting) + missing declared `src/bin/ib-data.rs` (cause of `cargo fmt --all` failure).
   - `dali1981/ib-data-collector` (`../trading_project/ib-data-collector`): local `master` @ `fbf2c36` (empty remote, no upstream tracking) + 29 modified tracked files (28 excluding whitespace; confirm zero semantic edits in S03 before reverting) + `ib-data = { path = "../ib-data" }`.

2. **`validate_data_presence` breaks demo on any clean machine (`PRG-10`, `LAY-03`).**
   `cs-cli/src/config/validation.rs:309-328` verifies that `~/polygon/data` and `~/trading_project/nasdaq_earnings/data` exist and are non-empty **even in `demo` builds**. `demo_smoke` only passes locally because those directories exist on this Mac; on Ubuntu CI or an empty `HOME` it fails immediately.

3. **347 MB of notebook output artifacts sit inside `notebooks/` (`LAY-14`).**
   `notebooks/output/` (3.4M), `notebooks/hypothesis_mechanism/output/` (163M), and `notebooks/signal_risk_allocation/output/` (181M). Switching `.gitignore` from extension bans to directory rules **must** ignore `output/` globally (not just `/output/`) so those never get staged.

4. **Seven tracked `.ipynb` files (~3.7 MB with embedded PNGs).**
   - `./interactive_iv_viewer.ipynb` (19K)
   - `./notebooks/01_pre_earnings_calendar_audit.ipynb` (1.4M)
   - `./notebooks/01_pre_earnings_calendar_audit_v2.ipynb` (564K)
   - `./notebooks/02_cross_earnings_calendar_audit.ipynb` (519K)
   - `./notebooks/03_pre_earnings_straddle_audit.ipynb` (532K)
   - `./notebooks/04_pre_earnings_iron_butterfly_audit.ipynb` (539K)
   - `./notebooks/05_iron_butterfly_max_loss_study.ipynb` (157K)
   References to update on conversion: `notebooks/README.md`, `notebooks/06_stock_pattern_pre_calendar.py`, `notebooks/07_stock_pattern_cross_calendar.py`, `notebooks/08_stock_pattern_pre_straddle.py`, `notebooks/09_stock_pattern_pre_iron_butterfly.py`, and `work/archived/2026-11-30-01-backtest-pricing-selection-and-pnl-attribution/README.md` (`docs/adr/0007-iv-caps-are-config-file-settings.md` is a historical record mentioning `*.ipynb`).

5. **False `rust-version = "1.75"` and hardcoded macOS Python path (`LAY-17`, `LAY-07`).**
   `cs-data/src/demo_repos.rs:442` uses `Option::is_none_or` (stabilized in Rust 1.82); local toolchain is `rustc 1.97.1`. `scripts/check.sh:9` hardcodes `/opt/homebrew/bin/python3.13`, which does not exist on Ubuntu CI.

6. **`guard()` false positive on markdown prose (`LAY-07`).**
   `scripts/check.sh:67-90` diffs all tracked files, so quoting `#[allow(` or `#[ignore]` inside markdown docs fails `guard` (observed in `trustworthy-results` S06 closing review). Suppression scans must be scoped to `*.rs`.

## Baseline 14-Crate Internal Dependency Matrix (`LAY-09`)

Extracted from `cs-*/Cargo.toml` at `65ca092`:

| Crate | Allowed Internal Deps |
|---|---|
| `cs-domain` | *(none)* |
| `cs-analytics` | *(none)* |
| `cs-data` | `cs-domain` |
| `cs-data-finq` | `cs-domain`, `cs-data` |
| `cs-data-ib` | `cs-domain` |
| `cs-data-earnings` | `cs-domain` |
| `cs-pricing` | `cs-domain`, `cs-analytics` |
| `cs-strategy` | `cs-domain`, `cs-analytics` |
| `cs-position` | `cs-domain`, `cs-analytics`, `cs-pricing` |
| `cs-studies` | `cs-domain`, `cs-analytics`, `cs-pricing` |
| `cs-backtest` | `cs-domain`, `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position` |
| `cs-app` | `cs-domain`, `cs-backtest`, `cs-studies`, `cs-data`, `cs-data-finq` (opt), `cs-data-ib` (opt), `cs-data-earnings` (opt) |
| `cs-cli` | `cs-analytics`, `cs-domain`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-app` |
| `cs-python` | `cs-analytics`, `cs-domain`, `cs-backtest`, `cs-app` |

External bans at `65ca092`:
- `clap`: allowed only in `cs-cli`.
- `polars`: allowed in `cs-data`, `cs-data-finq`, `cs-cli`, and `cs-app` **`[dev-dependencies]` only**; forbidden in `cs-domain`, `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-data-ib`, `cs-data-earnings`, `cs-python`, and normal/build deps of `cs-app`.
