# Session S03 Plan: machine-enforced `clean-design` checks (first four)

- **Session Card:** [`S03-machine-enforced-clean-design-checks.md`](S03-machine-enforced-clean-design-checks.md)
- **Implements Spec:** [`README.md`](../README.md) (Initiative 03: hardened gates and clean-design checks)
- **Plan:** [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-hardened-gates-and-clean-design-checks.md`](../audits/AUDIT-hardened-gates-and-clean-design-checks.md)
- **State:** `Committed`
- **Target Branch:** `chore/hardened-gates-and-clean-design-checks`
- **Base Commit:** `2735b8f878aef3a3e41e6b22ad6af3577791c11b`
- **Numbers Move:** None (no changes to pricing, selection, margin, or P&L calculations; moving `demo_fixtures_dir()` from `cs-data` to `cs-app` preserves identical `DEMO_FIXTURES_DIR` / `./fixtures` resolution; all four `CONSTRAINTS.md` reference runs must be identical before and after).
- **Roles:**
  - **Planner:** Gemini Neon (Medium) — 2026-12-30
  - **Implementer:** Claude Sonnet 5.6, 2026-12-30
  - **Validator:** Gemini Neon (Medium) — 2026-12-30

---

## Owner Decisions

Initiative-level decisions already locked in [`PLAN.md`](../PLAN.md):
- **`D1 = A` (Locked):** Install `cargo-machete` in `.github/workflows/architecture-fitness.yml` (prebuilt binary) and fail closed in `scripts/check.sh full` when `cargo-machete` is missing.
- **`D2 = A` (Locked):** Move `demo_fixtures_dir()` (`DEMO_FIXTURES_DIR`) from `cs-data/src/demo_repos.rs` into `cs-app`, pass the resolved path into `Demo*Repository::from_dir(...)`, and forbid `env::var` and `home_dir` in production code across every crate outside `cs-app` and `cs-cli`.

Session-local decisions requiring owner sign-off:

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D-S03-1` | `proc-macro2` in `tools/api-purity/Cargo.toml` (`cargo machete` false positive discovered in Phase 0) | **A:** Keep `proc-macro2 = { version = "1", features = ["span-locations"] }` (required by `node.span().start().line` at `tools/api-purity/src/main.rs:95` — `syn` does not enable `span-locations`, so deleting `proc-macro2` breaks compilation) and declare `[package.metadata.cargo-machete] ignored = ["proc-macro2"]` with an inline comment explaining why. Delete genuinely unused `async-trait` from `cs-studies/Cargo.toml`.<br>**B:** Keep `proc-macro2` without `cargo-machete` metadata ignore by adding a direct type annotation (`let loc: proc_macro2::LineColumn = node.span().start();`) in `tools/api-purity/src/main.rs`. | **A** | **A** (Owner 2026-12-30: `"approved"`) |
| `D-S03-2` | `Demo*Repository::new()` zero-arg constructors in `cs-data/src/demo_repos.rs` (`clean-design` R2, R4, R11) | **A:** Delete `DemoOptionsRepository::new()`, `DemoEquityRepository::new()`, and `DemoEarningsRepository::new()` so `from_dir(&Path)` is the sole constructor. Update `cs-app/src/repository_factory.rs` to call `Demo*Repository::from_dir(&crate::demo_fixtures_dir())`, update the 3 `#[ignore]` unit tests in `cs-data/src/demo_repos.rs` to call `from_dir(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures"))`, and remove `demo_fixtures_dir` from `cs-data/src/lib.rs`.<br>**B:** Keep `Demo*Repository::new()` hard-coded to `Path::new("fixtures")` (no env read). Leaves 3 methods with zero production callers (R11) and creates a trap where `::new()` silently ignores `DEMO_FIXTURES_DIR`. | **A** | **A** (Owner 2026-12-30: `"approved"`) |
| `D-S03-3` | Prebuilt `cargo-machete` installer in `.github/workflows/architecture-fitness.yml` (`D1 = A`) | **A:** Use `taiki-e/install-action@v2` with `tool: cargo-machete@0.9.1` (pinned to match local `0.9.1`, prebuilt binary, fast, SHA-verified).<br>**B:** Download the `bnjbvr/cargo-machete` `v0.9.1` Linux tarball directly via `curl` in a shell step. | **A** | **A** (Owner 2026-12-30: `"approved"`) |

---

## Finding Provenance & Phase 0 Discovery

Finding `TRG-09` originates from [`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-09-machine-enforced-clean-design-checks-first-four) and [`clean-design-enforcement.md`](../../../review/2026-12-29/clean-design-enforcement.md). All four checks were verified read-only at `2735b8f` (post-`S02`):

### 1. Falling caps for `unwrap_or(0.0)` and `Result<_, String>` (R6)

Measured with the exact `prod_code_check` logic from [`scripts/check_arch.sh:219-247`](../../../../scripts/check_arch.sh#L219-L247):

- **`unwrap_or(\s*0\.0\s*)` — 6 production lines** (unchanged from audit):
  - [`cs-backtest/src/investment/portfolio_allocator.rs:797,1270,1291,1316`](../../../../cs-backtest/src/investment/portfolio_allocator.rs#L797) (4 sites)
  - [`cs-backtest/src/investment/risk_target.rs:358`](../../../../cs-backtest/src/investment/risk_target.rs#L358) (1 site)
  - [`cs-domain/src/hedging/metrics.rs:94`](../../../../cs-domain/src/hedging/metrics.rs#L94) (1 site)
- **`Result<.*,\s*String>` — 72 production lines** (**down from 73** in the pre-`S02` audit, because `S02` deleted `TimingConfig::validate() -> Result<(), String>`):
  - `cs-backtest`: 4
  - `cs-cli`: 1
  - `cs-domain`: 39
  - `cs-position`: 20
  - `cs-strategy`: 8
- Existing zero-tolerance checks in [`scripts/check_arch.sh`](../../../../scripts/check_arch.sh) (`cs-backtest/src/investment`, `cs-investment-math/src`, `cs-analytics/src/stress_loss.rs`, `cs-data/src/artifacts/atm_iv.rs`, surface/strike files) stay intact alongside the two new workspace-wide falling caps (`PROD_MAX=6` and `PROD_MAX=72`).

### 2. No `env::var` or `home_dir` reads outside `cs-app` and `cs-cli` (R4, `D2 = A`)

- **Live production scan** across all `cs-*/src` excluding `cs-app/src` and `cs-cli/src` for `\b(env::var(_os)?|env::vars(_os)?|home_dir)\b`:
  - **Exactly 1 hit:** [`cs-data/src/demo_repos.rs:27`](../../../../cs-data/src/demo_repos.rs#L27) (`std::env::var("DEMO_FIXTURES_DIR")` inside `pub fn demo_fixtures_dir() -> PathBuf`).
  - `cs-python/src` has **0** hits.
  - Hits in `cs-data/src/earnings_repo.rs:142`, `cs-data-finq/src/finq_equity_repo.rs:118,132`, and `cs-data-finq/src/finq_options_repo.rs:302,316` are all inside `#[cfg(test)]` (skipped by `prod_code_check`).
- **Complete caller inventory of `demo_fixtures_dir` and `Demo*Repository::new()` across the entire repo:**
  - `demo_fixtures_dir()` definition & re-exports:
    - [`cs-data/src/demo_repos.rs:26-33`](../../../../cs-data/src/demo_repos.rs#L26-L33) (definition — move to `cs-app/src/data_source.rs`)
    - [`cs-data/src/lib.rs:27`](../../../../cs-data/src/lib.rs#L27) (re-export — remove)
    - [`cs-app/src/lib.rs:15`](../../../../cs-app/src/lib.rs#L15) (`pub use cs_data::demo_fixtures_dir;` — replace with `pub use data_source::demo_fixtures_dir;`)
  - `demo_fixtures_dir()` callers:
    - [`cs-cli/src/commands/backtest.rs:77`](../../../../cs-cli/src/commands/backtest.rs#L77) (`cs_app::demo_fixtures_dir()` — **unchanged**)
    - [`cs-cli/src/config/validation.rs:311,323`](../../../../cs-cli/src/config/validation.rs#L311) (`cs_app::demo_fixtures_dir()` — **unchanged**)
    - [`cs-data/src/demo_repos.rs:43,202,287`](../../../../cs-data/src/demo_repos.rs#L43) (inside `Demo*Repository::new()`)
  - `Demo*Repository::new()` callers:
    - [`cs-app/src/repository_factory.rs:37,83,117`](../../../../cs-app/src/repository_factory.rs#L37) (3 production callers — switch to `Demo*Repository::from_dir(&crate::demo_fixtures_dir())`)
    - [`cs-data/src/demo_repos.rs:415,424,433`](../../../../cs-data/src/demo_repos.rs#L415) (3 `#[ignore]` unit tests — switch to `from_dir(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures"))`)
    - Zero other callers anywhere in `cs-*/`, `tools/`, or `scripts/`.
- **Important `prod_code_check` implementation detail:** [`scripts/check_arch.sh:224-228`](../../../../scripts/check_arch.sh#L224-L228) currently matches `!` exclusions against exact file paths (`str(f) in allowed`), not directory prefixes. Extending the exclusion check to `any(str(f) == a or str(f).startswith(a.rstrip("/") + "/") for a in allowed)` allows `!cs-app/src !cs-cli/src` to exclude those two composition-root crates while automatically scanning every other crate, including any future `cs-*/src` crate (R9, R12).

### 3. `cargo machete` in `scripts/check.sh full` and CI (R11, `D1 = A`)

- Local `cargo-machete` is installed at `/Users/mohamedali/.cargo/bin/cargo-machete` (`0.9.1`).
- Running `cargo machete` from the repo root automatically scans both the main workspace and standalone `tools/api-purity/`, exiting `1` with 2 findings:
  1. [`cs-studies/Cargo.toml:14`](../../../../cs-studies/Cargo.toml#L14): `async-trait = { workspace = true }` — **genuinely unused** (`rg -n async_trait cs-studies/` returns 0 hits). Deleting it requires regenerating `Cargo.lock` (`cargo check -p cs-studies` without `--locked`) before running `CARGO_LOCKED=1` gates.
  2. [`tools/api-purity/Cargo.toml:14`](../../../../tools/api-purity/Cargo.toml#L14): `proc-macro2 = { version = "1", features = ["span-locations"] }` — **honest false positive**. `tools/api-purity/src/main.rs:95` calls `node.span().start().line`, which requires `proc-macro2`'s `span-locations` feature. `cargo tree -f "{p} {f}" --manifest-path tools/api-purity/Cargo.toml` confirms `syn` does not enable `span-locations`, so deleting `proc-macro2` breaks compilation of `tools/api-purity`. This is captured in `D-S03-1`.

### 4. Maths-in-entrypoint check across all of `cs-cli/src` and `cs-python/src` (R3)

- [`scripts/check_arch.sh:308`](../../../../scripts/check_arch.sh#L308) currently runs:
  `prod_code_check "no inline BPR Sharpe/std in cs-cli" '(?<!\.)\b(per_trade_sharpe|sample_std)\b' cs-cli/src/output/`
- **False-positive audit on `cs-python/src`:** Running the existing regex verbatim on `cs-python/src` would false-positive on DTO field declarations (`pub per_trade_sharpe: Option<f64>` at `cs-python/src/investment.rs:183,550`), struct field initializers (`per_trade_sharpe: s.per_trade_sharpe` at `:222,566`), and Python dict keys (`"per_trade_sharpe"` at `:265,585`).
- **Verified zero-false-positive pattern across all of `cs-cli/src` and `cs-python/src`:**
  `(?<!\.)\b(per_trade_sharpe|sample_std|sample_variance|annualized_sharpe|compute_win_rate|compute_sharpe|compute_avg_pnl)\s*\(|\.(sqrt|pow[if])\(\)|/\s*\(?\s*\w+\.len\(\)\s+as\s+f64`
  - Verified **0 hits** across all production files in `cs-cli/src` and `cs-python/src`.
  - Catches: free statistical helper definitions and calls (`fn per_trade_sharpe(`, `sample_std(...)`, etc.), inline `.sqrt()` / `.powi()` / `.powf()` calls, and inline `/ <slice>.len() as f64` mean/win-rate divisions (the exact bug that previously lived in `cs-python/src/backtest.rs:170,183`).
  - Does not match DTO fields (`pub per_trade_sharpe:`), struct init LHS, method delegation (`result.per_trade_sharpe()`), or string dict keys.
- Additionally, widen [`scripts/check_arch.sh:255`](../../../../scripts/check_arch.sh#L255) (`Decimal::from(result.successful_trades())`) from `cs-cli/src/output/` to `cs-cli/src cs-python/src` (verified 0 hits).

---

## Design (`clean-design`)

*(Locked with `D1 = A`, `D2 = A`, `D-S03-1 = A`, `D-S03-2 = A`, and `D-S03-3 = A`.)*

1. **Modules (R3, R10):**
   - `cs-app/src/data_source.rs` & `cs-app/src/lib.rs` — Composition-root data-source resolution: owns `demo_fixtures_dir()` alongside `default_finq_data_dir()` and `DataSourceConfig::resolve()`, keeping all runtime env resolution in `cs-app`.
   - `cs-app/src/repository_factory.rs` — Composition-root adapter wiring: resolves `crate::demo_fixtures_dir()` and passes `&Path` into `Demo*Repository::from_dir(...)`.
   - `cs-data/src/demo_repos.rs` & `cs-data/src/lib.rs` — Pure fixture data adapter: loads demo Parquet/CSV files solely from an explicit `&Path` via `from_dir(&Path)`, with zero runtime env reads.
   - `cs-studies/Cargo.toml` & `tools/api-purity/Cargo.toml` — Crate manifests: remove unused `async-trait` from `cs-studies`, and document `proc-macro2`'s `span-locations` feature dependency in `tools/api-purity` via `[package.metadata.cargo-machete]`.
   - `scripts/check_arch.sh`, `scripts/check.sh`, `.github/workflows/architecture-fitness.yml`, `CONSTRAINTS.md` — Machine-enforced quality gates and floor specification: enforce all four `clean-design` checks fail-closed locally and in CI.
2. **Boundaries and dependency direction (R3, R4):**
   - All runtime environment and home-directory reads (`env::var`, `env::var_os`, `env::vars`, `env::vars_os`, `home_dir`) are confined to `cs-app` and `cs-cli`. Library and adapter crates (`cs-data`, `cs-data-*`, `cs-domain`, `cs-analytics`, `cs-investment-math`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-python`) receive resolved paths explicitly.
   - Entrypoint crates (`cs-cli`, `cs-python`) remain free of inline statistical/financial maths; calculations live in library crates.
   - No new crate dependencies are added; one unused dependency (`async-trait` in `cs-studies`) is removed.
3. **Interfaces (R5, R7, R8, R11):**
   - `pub fn demo_fixtures_dir() -> PathBuf` moves from `cs_data` to `cs_app::data_source` and stays re-exported at `cs_app::demo_fixtures_dir` (production callers: `cs-app/src/repository_factory.rs`, `cs-cli/src/commands/backtest.rs:77`, `cs-cli/src/config/validation.rs:311,323`).
   - `DemoOptionsRepository::from_dir(&Path) -> Result<Self, RepositoryError>`, `DemoEquityRepository::from_dir(&Path) -> Result<Self, RepositoryError>`, and `DemoEarningsRepository::from_dir(&Path) -> Result<Self, RepositoryError>` become the sole constructors (production caller: `cs-app/src/repository_factory.rs`).
   - `DemoOptionsRepository::new()`, `DemoEquityRepository::new()`, and `DemoEarningsRepository::new()` are removed (zero production callers once `repository_factory.rs` uses `from_dir`).
4. **Error handling (R6):**
   - `Demo*Repository::from_dir(&Path)` error handling (`RepositoryError::NotFound`, `Storage`, `Parse`) is unchanged; `cs-app/src/repository_factory.rs` preserves the exact `anyhow` error messages.
   - `machete_check()` in `scripts/check.sh` fails closed (exit `1` with clear install message on `stderr`) if `cargo-machete` is not installed.
   - All four new `check_arch.sh` / `check.sh` gates fail closed on violation or unreadable target.
5. **Reuse and removal (R1, R2, R9):**
   - Searched all `cs-*/src`, `tools/`, and `scripts/` for `demo_fixtures_dir`, `Demo*Repository::new`, `env::var*`, `home_dir`, `unwrap_or(0.0)`, `Result<_, String>`, and entrypoint maths patterns.
   - Reuses `prod_code_check` in `scripts/check_arch.sh` (generalized by 1 line so `!dir` excludes directory prefixes, automatically covering any future `cs-*/src` crate).
   - Deletes `cs_data::demo_fixtures_dir`, `Demo*Repository::new()`, and unused `async-trait` in `cs-studies/Cargo.toml`.
6. **Tests and checks (R12):**
   - Red-phase before green-phase for every one of the 4 checks:
     1. Current repo fails `no env::var or home_dir outside cs-app and cs-cli` on `cs-data/src/demo_repos.rs:27` before Step 2.
     2. Current repo fails `cargo machete` (exit `1`) on `cs-studies` and `tools/api-purity` before Step 3.
     3. Negative probes (temporary mutation in a scratch check or temporary edit reverted immediately) prove all 4 checks fail when a violation is introduced:
        - Adding a 7th `unwrap_or(0.0)` or 73rd `Result<_, String>` fails `check_arch.sh`.
        - Adding `std::env::var("X")` or `std::env::home_dir()` in a library crate (e.g. `cs-data`) fails `check_arch.sh`.
        - Adding an unused dep or hiding `cargo-machete` from `PATH` fails `machete_check` / `check.sh full`.
        - Adding `.sqrt()`, `sample_std(...)`, or `/ x.len() as f64` in `cs-cli/src` or `cs-python/src` fails `check_arch.sh`, while existing DTO fields (`pub per_trade_sharpe`) pass.

---

## Implementation Plan (Logical Steps)

### Step 1: Generalize `prod_code_check` directory exclusions & add falling caps for `unwrap_or(0.0)` and `Result<_, String>` (R6)

- **Files:** [`scripts/check_arch.sh`](../../../../scripts/check_arch.sh), [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md)
- **Changes:**
  1. In [`scripts/check_arch.sh:227-228`](../../../../scripts/check_arch.sh#L227-L228) (`prod_code_check`), generalize `!` exclusions so both file paths and directory prefixes are excluded:
     ```python
     def is_allowed(path_str: str) -> bool:
         return any(path_str == a or path_str.startswith(a.rstrip("/") + "/") for a in allowed)
     ```
     and replace `str(f) in allowed` with `is_allowed(str(f))`.
  2. In [`scripts/check_arch.sh`](../../../../scripts/check_arch.sh) section 3 (next to the `no unwrap() in production code` check), add:
     ```bash
     # CONSTRAINTS.md: falling caps for silent-zero fallback and stringly errors (R6)
     PROD_MAX=6  prod_code_check "production unwrap_or(0.0) count <= 6"   'unwrap_or\(\s*0\.0\s*\)'
     PROD_MAX=72 prod_code_check "production Result<_, String> count <= 72" 'Result<.*,\s*String>'
     ```
  3. Record both caps (`<= 6` and `<= 72`) in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) under `## Enforced numbers` (noting exact 2026-12-30 post-`S02` baseline and that counts may only go down).
- **Red-phase check:** Run `PROD_MAX=5` and `PROD_MAX=71` against the current tree and confirm both fail with exact counts (`6` and `72` lines); then verify `PROD_MAX=6` and `PROD_MAX=72` pass.

### Step 2: Move `demo_fixtures_dir()` into `cs-app` & forbid `env::var` / `home_dir` outside `cs-app` and `cs-cli` (R4, `D2 = A`, `D-S03-2`)

- **Red-phase check (before editing Rust):** Add the `prod_code_check` guard in `scripts/check_arch.sh` (or run it standalone) and confirm it **fails** on `cs-data/src/demo_repos.rs:27: std::env::var("DEMO_FIXTURES_DIR")`.
- **Files:**
  - [`cs-app/src/data_source.rs`](../../../../cs-app/src/data_source.rs)
  - [`cs-app/src/lib.rs`](../../../../cs-app/src/lib.rs)
  - [`cs-app/src/repository_factory.rs`](../../../../cs-app/src/repository_factory.rs)
  - [`cs-data/src/demo_repos.rs`](../../../../cs-data/src/demo_repos.rs)
  - [`cs-data/src/lib.rs`](../../../../cs-data/src/lib.rs)
  - [`scripts/check_arch.sh`](../../../../scripts/check_arch.sh)
  - [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md)
- **Changes:**
  1. Move `pub fn demo_fixtures_dir() -> PathBuf` into [`cs-app/src/data_source.rs`](../../../../cs-app/src/data_source.rs) (near `default_finq_data_dir()`), preserving exact `DEMO_FIXTURES_DIR` / `./fixtures` behavior.
  2. In [`cs-app/src/lib.rs:15-16`](../../../../cs-app/src/lib.rs#L15-L16), replace `pub use cs_data::demo_fixtures_dir;` with `pub use data_source::{default_data_dir_path, demo_fixtures_dir, DataSourceConfig};` so `cs_app::demo_fixtures_dir()` stays at the exact same public path for `cs-cli`.
  3. In [`cs-app/src/repository_factory.rs:37,83,117`](../../../../cs-app/src/repository_factory.rs#L37), replace `DemoOptionsRepository::new()`, `DemoEquityRepository::new()`, and `DemoEarningsRepository::new()` with `Demo*Repository::from_dir(&crate::demo_fixtures_dir())`.
  4. In [`cs-data/src/demo_repos.rs`](../../../../cs-data/src/demo_repos.rs):
     - Delete `pub fn demo_fixtures_dir()` (lines 25–33) and remove unused `use std::path::PathBuf;` if no longer needed in non-test code.
     - Per `D-S03-2 = A`, delete `DemoOptionsRepository::new()`, `DemoEquityRepository::new()`, and `DemoEarningsRepository::new()`.
     - Update the 3 `#[ignore]` unit tests (`lines 415, 424, 433`) to use `from_dir(&std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../fixtures"))`.
  5. In [`cs-data/src/lib.rs:27`](../../../../cs-data/src/lib.rs#L27), remove `demo_fixtures_dir` from `pub use demo_repos::{...};`.
  6. In [`scripts/check_arch.sh`](../../../../scripts/check_arch.sh) section 3, add:
     ```bash
     # TRG-09 (R4): runtime env and home-dir reads belong only in cs-app and cs-cli
     prod_code_check "no env::var or home_dir outside cs-app and cs-cli" \
       '\b(env::var(_os)?|env::vars(_os)?|home_dir)\b' '!cs-app/src' '!cs-cli/src'
     prod_code_check "no demo_fixtures_dir in cs-data" '\bdemo_fixtures_dir\b' cs-data/src
     ```
  7. Record the rule in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) under `## Enforced numbers`.
- **Green-phase check:** `cargo test -p cs-data -p cs-app -p cs-cli` and `bash scripts/check_arch.sh` pass.

### Step 3: Clean `cargo machete` findings and enforce `cargo machete` in `scripts/check.sh full` and CI (R11, `D1 = A`, `D-S03-1`, `D-S03-3`)

- **Red-phase check (before editing manifests):** Run `cargo machete` and record exact exit code `1` with both findings (`api-purity: proc-macro2` and `cs-studies: async-trait`).
- **Files:**
  - [`cs-studies/Cargo.toml`](../../../../cs-studies/Cargo.toml)
  - [`Cargo.lock`](../../../../Cargo.lock) (updated via `cargo check -p cs-studies` after removing `async-trait` from `cs-studies/Cargo.toml`)
  - [`tools/api-purity/Cargo.toml`](../../../../tools/api-purity/Cargo.toml)
  - [`scripts/check.sh`](../../../../scripts/check.sh)
  - [`.github/workflows/architecture-fitness.yml`](../../../../.github/workflows/architecture-fitness.yml)
  - [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md)
- **Changes:**
  1. Remove `async-trait = { workspace = true }` from [`cs-studies/Cargo.toml:14`](../../../../cs-studies/Cargo.toml#L14) and run `cargo check -p cs-studies` (without `--locked`) to update `Cargo.lock` cleanly.
  2. Per `D-S03-1 = A`, add `[package.metadata.cargo-machete]` to [`tools/api-purity/Cargo.toml`](../../../../tools/api-purity/Cargo.toml):
     ```toml
     [package.metadata.cargo-machete]
     # proc-macro2 is required to enable its `span-locations` feature for `Spanned::span().start().line` in src/main.rs.
     ignored = ["proc-macro2"]
     ```
  3. In [`scripts/check.sh`](../../../../scripts/check.sh), add `machete_check()` that fails closed if `cargo-machete` is missing from `PATH` and runs `cargo machete`, and call `machete_check` inside `full()` (and update the top comment of `scripts/check.sh`).
  4. In [`.github/workflows/architecture-fitness.yml`](../../../../.github/workflows/architecture-fitness.yml) (before `Run full local-equivalent gate`), install `cargo-machete` per `D-S03-3 = A`:
     ```yaml
     - uses: taiki-e/install-action@v2
       with:
         tool: cargo-machete@0.9.1
     ```
  5. Record `cargo machete` (0 unused dependencies, failing closed in `scripts/check.sh full` and CI) in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md).
- **Green-phase check:**
  - `cargo machete` exits `0`.
  - `cargo test --locked --manifest-path tools/api-purity/Cargo.toml` passes.
  - `cargo test --locked -p cs-studies` passes.
  - Negative probe: running `machete_check` with `PATH` missing `cargo-machete` (e.g. subshell with restricted `PATH`) exits non-zero with the fail-closed message.

### Step 4: Extend maths-in-entrypoint check across all of `cs-cli/src` and `cs-python/src` (R3)

- **Files:** [`scripts/check_arch.sh`](../../../../scripts/check_arch.sh), [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md)
- **Changes:**
  1. In [`scripts/check_arch.sh:308`](../../../../scripts/check_arch.sh#L308), replace:
     ```bash
     prod_code_check "no inline BPR Sharpe/std in cs-cli" '(?<!\.)\b(per_trade_sharpe|sample_std)\b' cs-cli/src/output/
     ```
     with:
     ```bash
     prod_code_check "no inline statistical/financial maths in cs-cli and cs-python" \
       '(?<!\.)\b(per_trade_sharpe|sample_std|sample_variance|annualized_sharpe|compute_win_rate|compute_sharpe|compute_avg_pnl)\s*\(|\.(sqrt|pow[if])\(\)|/\s*\(?\s*\w+\.len\(\)\s+as\s+f64' \
       cs-cli/src cs-python/src
     ```
  2. In [`scripts/check_arch.sh:255`](../../../../scripts/check_arch.sh#L255), widen `no inline Avg P&L division in cs-cli` from `cs-cli/src/output/` to `cs-cli/src cs-python/src`.
  3. Record the entrypoint maths boundary rule in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md).
- **Red-phase / negative probes:** Temporarily inject (and revert) a violation into a `cs-cli/src` file and a `cs-python/src` file (e.g., `let _ = x.sqrt();` and `let _ = n / xs.len() as f64;`) and confirm `check_arch.sh` fails on both, then passes once reverted.

### Step 5: Update Initiative Docs (Uncommitted)

- Update [`S03-machine-enforced-clean-design-checks.md`](S03-machine-enforced-clean-design-checks.md), [`STATUS.md`](../STATUS.md), [`AUDIT-hardened-gates-and-clean-design-checks.md`](../audits/AUDIT-hardened-gates-and-clean-design-checks.md), and [`REVIEW-POINTS.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/REVIEW-POINTS.md) (mark `TRG-09` as implemented/awaiting validation; keep `TRG-04` open for the owner-triggered live CI run).

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT** drive the 6 `unwrap_or(0.0)` or 72 `Result<_, String>` sites down in this session — S03 only locks the falling caps.
- **Do NOT** implement other ideas from [`clean-design-enforcement.md`](../../../review/2026-12-29/clean-design-enforcement.md) beyond the first four (e.g., file-size caps, `wildcard_enum_match_arm`, `api-purity` constructor checks, shared adapter contract suite).
- **Do NOT** touch `cs-cli/src/commands/backtest.rs` or `cs-cli/src/config/validation.rs` (they already call `cs_app::demo_fixtures_dir()`, which remains unchanged).
- **Do NOT** modify `cs-data/src/earnings_repo.rs` or `cs-data-finq/` `#[cfg(test)]` env reads.
- **Do NOT** weaken any existing constraint, warning baseline, or `check_arch.sh` guard.
- **Do NOT** run `git add` or `git commit`.

---

## Verification & Parity Checklist

1. **Red-phase & negative probes (all 4 new checks):**
   - `PROD_MAX=5` on `unwrap_or(0.0)` fails (6 hits); `PROD_MAX=71` on `Result<_, String>` fails (72 hits).
   - `env::var` / `home_dir` guard fails on `cs-data/src/demo_repos.rs:27` before Step 2 and passes after Step 2 (and fails on a temporary probe in `cs-data` or `cs-python`).
   - `cargo machete` exits `1` before Step 3 and `0` after Step 3; `machete_check` fails closed when `cargo-machete` is absent from `PATH`.
   - Maths-in-entrypoint guard fails on temporary `.sqrt()` / `/ xs.len() as f64` / `sample_std(...)` probes in `cs-cli/src` and `cs-python/src`, and passes cleanly on the repo (zero false positives on `cs-python/src/investment.rs` DTO fields).
2. **Targeted tests & examples:**
   - `cargo test --locked -p cs-data -p cs-app -p cs-studies -p cs-cli`
   - `cargo test --locked --manifest-path tools/api-purity/Cargo.toml`
   - `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`
   - `DEMO_FIXTURES_DIR=/nonexistent cargo run --locked --no-default-features -p cs-app --example run_backtest` (confirm exit `1` naming missing file, proving `DEMO_FIXTURES_DIR` still works after moving `demo_fixtures_dir()` to `cs-app`).
3. **Full gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=2735b8f878aef3a3e41e6b22ad6af3577791c11b bash scripts/check.sh full`
   - `cargo check --locked --workspace --all-features`
4. **Reference runs (`CONSTRAINTS.md`, expected movement: none — exact equality):**
   - Demo (`bash scripts/demo_command.sh`)
   - Reference config
   - Attribution, sticky strike (`jq` totals)
   - Matrix, all default vehicles
5. **Checks requiring external environment (cannot run locally):**
   - Live GitHub Actions execution of `.github/workflows/architecture-fitness.yml` (including `taiki-e/install-action@v2` for `cargo-machete@0.9.1`) — owner-triggered once pushed (already tracked in [`online-ci-run-not-yet-recorded.md`](../../../review/2026-12-30/online-ci-run-not-yet-recorded.md)).

---

## Implementation Report

**Implementer:** Claude Sonnet 5.6, 2026-12-30. `HEAD` equals the Base Commit `2735b8f`, and every change is uncommitted.

### Red phase

- The new guards, run before any Rust change:
  - `FAIL [no env::var or home_dir outside cs-app and cs-cli]` on `cs-data/src/demo_repos.rs:27`.
  - `FAIL [no demo_fixtures_dir in cs-data]` on `demo_repos.rs:26,43,202,287` and `lib.rs:27`.
- With the caps lowered by one (`PROD_MAX=5` and `71`), both fail and list 6 and 72 lines.
- `cargo machete` exited 1 with `api-purity: proc-macro2` and `cs-studies: async-trait`.

### Negative probes (planted, seen to fail, removed)

- `env::var` in `cs-data` and `home_dir` in `cs-python` fail the environment guard.
- A 7th `unwrap_or(0.0)` and a 73rd `Result<_, String>` fail their caps.
- In both `cs-cli` and `cs-python`, each of `.sqrt()`, `.powi(2)`, `/ xs.len() as f64`, `sample_std(..)` and the Avg P&L division fails.
- `machete_check` with `cargo-machete` off `PATH` exits 1 with the install message. An unused `serde` in `cs-studies` makes `cargo machete` exit 1.
- The clean tree passes, so the DTO fields named `per_trade_sharpe` are not false positives.

The `prod_code_check` probes ran the guard lines extracted from `check_arch.sh`, not the whole script.

### Files by step

1. Caps and directory exclusions: `scripts/check_arch.sh`, `CONSTRAINTS.md`.
2. Environment read: `cs-app/src/{data_source.rs,lib.rs,repository_factory.rs}`, `cs-data/src/{demo_repos.rs,lib.rs}`, `scripts/check_arch.sh`.
3. Unused dependencies: `cs-studies/Cargo.toml`, `Cargo.lock`, `tools/api-purity/Cargo.toml`, `scripts/check.sh`, `.github/workflows/architecture-fitness.yml`.
4. Entry-point maths: `scripts/check_arch.sh`, `CONSTRAINTS.md`.

### Verification

- `CARGO_LOCKED=1 CHECK_BASE=2735b8f… bash scripts/check.sh full`: exit 0. 43 suites, 912 passed, 0 failed, 14 ignored (ceiling 15), guard ok. The first run failed on formatting in `cs-data/src/lib.rs`; `cargo fmt --all` fixed it.
- `cargo check --locked --workspace --all-features`: exit 0.
- `cargo test --locked -p cs-data -p cs-app -p cs-studies -p cs-cli`, the `api-purity` tests and `demo_smoke`: exit 0.
- `DEMO_FIXTURES_DIR=/nonexistent cargo run … --example run_backtest`: exit 1, naming `/nonexistent/nvda_options.parquet`.
- Reference runs before and after (demo, reference config, attribution with its `jq` totals, matrix): identical, apart from the temporary output path in the attribution log.

### Significant results

None.

### Checks not run

- The live GitHub Actions run, including the `taiki-e/install-action@v2` step. It needs a push, and is already tracked in `work/review/2026-12-30/online-ci-run-not-yet-recorded.md`.

### Deviations / out-of-scope observations

1. **Maths pattern corrected.** The plan's `\.(sqrt|pow[if])\(\)` needs empty parentheses, so it could not match `powi(2)` or `powf(x)`, which the plan says it catches. The guard uses `\.sqrt\(\)|\.pow[if]\(`. It has no hits on the clean tree.
2. **One comment added** in `check_arch.sh`: the environment guard is a text match, and `use std::env::var; var(..)` would get past it.
3. **Already broken, not fixed:** the three `#[ignore]` tests in `cs-data/src/demo_repos.rs` fail (`--ignored`). An exported copy of `2735b8f` with `DEMO_FIXTURES_DIR` set to its fixtures fails at the same three lines. Unchanged, the base tests cannot even find the fixtures.

---

## Validation Report

- **Verdict:** `PASS` (`Validated: PASS (awaiting owner commit approval)`)
- **Validator:** Gemini Neon (Medium) — 2026-12-30
- **Git state:** `HEAD` equals Base Commit `2735b8f878aef3a3e41e6b22ad6af3577791c11b` on branch `chore/hardened-gates-and-clean-design-checks`; all changes remain uncommitted.

### Audit Checklist

| Area | Status | Evidence |
|---|---|---|
| Owner Decisions (`D1=A`, `D2=A`, `D-S03-1=A`, `D-S03-2=A`, `D-S03-3=A`) | PASS | `taiki-e/install-action@v2` (`cargo-machete@0.9.1`) in `.github/workflows/architecture-fitness.yml:53-55`; fail-closed `machete_check` in `scripts/check.sh:105-111,223`; `demo_fixtures_dir()` moved to `cs-app/src/data_source.rs:20-24`, re-exported at `cs-app/src/lib.rs:15`, passed into `from_dir(...)` at `cs-app/src/repository_factory.rs:37,83,117`; `Demo*Repository::new()` and `cs_data::demo_fixtures_dir` deleted (`cs-data/src/demo_repos.rs`, `cs-data/src/lib.rs:26`); `proc-macro2` ignored with comment in `tools/api-purity/Cargo.toml:12-14`; unused `async-trait` removed from `cs-studies/Cargo.toml` and `Cargo.lock`. |
| Spec Rules & Acceptance Invariants | PASS | All four checks from `TRG-09` active in `scripts/check_arch.sh:222,229,263,276-282,337-339`, `scripts/check.sh:105-111,223`, `.github/workflows/architecture-fitness.yml:53-55`, and recorded in `CONSTRAINTS.md:38-42`. |
| Guards & Tests | PASS | `PROD_MAX=5` (`unwrap_or(0.0)`) and `PROD_MAX=71` (`Result<_, String>`) independently verified to fail with exact counts 6 and 72; `PATH=/usr/bin:/bin machete_check` independently verified to exit `1` with install message; zero false positives on `cs-python/src` DTO fields; zero weakened assertions, suppressions, or baselines (`guard: ok`). |
| Strict Scope | PASS | Only files authorized by Steps 1–5 touched; no out-of-scope refactors or edits to `cs-cli` callers or `#[cfg(test)]` env reads. |
| Reference Runs & Parity | PASS | All four `CONSTRAINTS.md` reference runs independently re-executed (Demo matches `fixtures/demo_golden.txt` identically: `Total P&L $-99.00`, `Mean Return -6.45%`; Reference config `8/9` trades, `Total P&L $66.55`, `Mean Return -11.00%`; Attribution sticky-strike `jq` totals exact; Matrix `91/99` trades across 11 vehicles). |
| Significant Results | PASS | None (no numbers moved; no bug affecting earlier results). |
| Initiative Docs & Links | PASS | `STATUS.md`, `S03-machine-enforced-clean-design-checks.md`, `AUDIT-hardened-gates-and-clean-design-checks.md`, `REVIEW-POINTS.md`, `CONSTRAINTS.md`, and `S03-plan.md` consistent; automated link check confirmed 0 broken relative links across all 6 files (plus new loose note). |

### `clean-design` Checklist

| Rule | Answer | Evidence |
|---|---|---|
| R1 | yes | `demo_fixtures_dir()` has one owner at `cs-app/src/data_source.rs:20-24` (re-exported at `cs-app/src/lib.rs:15`). Search: `rg -n "demo_fixtures_dir\|Demo(Options\|Equity\|Earnings)Repository::new" cs-*/ tools/ scripts/` returns zero duplicates. |
| R2 | yes | Deleted `cs_data::demo_fixtures_dir`, `DemoOptionsRepository::new()`, `DemoEquityRepository::new()`, `DemoEarningsRepository::new()` (`cs-data/src/demo_repos.rs`, `cs-data/src/lib.rs:26`), and unused `async-trait` (`cs-studies/Cargo.toml`, `Cargo.lock`); migrated all 3 production callers in `cs-app/src/repository_factory.rs:37,83,117`. |
| R3 | yes | No calculation logic added to entry points; `scripts/check_arch.sh:263,337-339` enforces zero inline Avg P&L division and statistical/financial maths across all of `cs-cli/src` and `cs-python/src`. |
| R4 | yes | `std::env::var("DEMO_FIXTURES_DIR")` lives solely in composition root `cs-app/src/data_source.rs:21`; `cs-data/src/demo_repos.rs` takes explicit `&Path`; `scripts/check_arch.sh:280-282` enforces zero `env::var*`/`home_dir` outside `cs-app/src` and `cs-cli/src`. |
| R5 | n/a | No new value types or constructors with invariants added; `Demo*Repository::from_dir(&Path)` validates fixture file existence. |
| R6 | yes | `machete_check` (`scripts/check.sh:105-111`) fails closed on missing tool; `scripts/check_arch.sh:276-277` locks falling caps (`<= 6` `unwrap_or(0.0)`, `<= 72` `Result<_, String>`); `DEMO_FIXTURES_DIR=/nonexistent` surfaces exact missing file error. |
| R7 | yes | `DEMO_FIXTURES_DIR` verified to take effect (`run_backtest` example looks up `/nonexistent/nvda_options.parquet`); `machete_check` wired into `scripts/check.sh full` as documented. |
| R8 | n/a | No trait or interface methods changed. |
| R9 | yes | `scripts/check_arch.sh:222,229` generalized `!` exclusions to directory prefixes so `!cs-app/src !cs-cli/src` automatically guards any future `cs-*/src` crate. |
| R10 | yes | `cs-app/src/data_source.rs`: resolves data-source configuration and default/env directories. `cs-app/src/repository_factory.rs`: instantiates data repositories from resolved configs. `cs-data/src/demo_repos.rs`: loads demo fixture data from an explicit directory path. `scripts/check_arch.sh` & `scripts/check.sh`: enforce repository architecture and quality gates. |
| R11 | yes | Zero unused new items or deps; `Demo*Repository::new()` (0 callers) and unused `async-trait` deleted; `cs_app::demo_fixtures_dir` has production callers in `cs-app/src/repository_factory.rs:37,83,117`, `cs-cli/src/commands/backtest.rs:77`, and `cs-cli/src/config/validation.rs:311,323`; `cargo machete` passes with 1 documented `span-locations` ignore (`tools/api-purity/Cargo.toml:12-14`). |
| R12 | yes | Red-phase failures recorded and fail-closed behavior independently verified (`PROD_MAX=5`/`71`, missing `cargo-machete`, `check.sh full` with `guard: ok`). |

### Independent Verification Outputs

- `CARGO_LOCKED=1 CHECK_BASE=2735b8f878aef3a3e41e6b22ad6af3577791c11b bash scripts/check.sh full`: **exit 0** (`fmt_check` ok; `cargo machete` 0 unused deps; `test_check_dependencies.py` 17 tests OK; `api-purity` 5 tests OK; `check_arch.sh` all sections OK; workspace tests: 43 suites, 912 passed, 0 failed, 14 ignored vs ceiling 15; `experimental-cli` tests ok; `demo_smoke` ok; `library_examples` ok; `cs-domain` clippy ok; `guard` ok).
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked --workspace --all-features`: **exit 0**.
- `DEMO_FIXTURES_DIR=/nonexistent cargo run --locked --no-default-features -p cs-app --example run_backtest`: **exit 1** (`Error: Failed to create demo options repository: Data not found: Demo options file not found at "/nonexistent/nvda_options.parquet".`).
- Fail-closed probes:
  - `PATH=/usr/bin:/bin machete_check`: **exit 1** (`check.sh: cargo-machete is not installed (cargo install --locked cargo-machete@0.9.1)`).
  - `PROD_MAX=5` on `unwrap_or(0.0)`: lists exact **6** production lines; `PROD_MAX=71` on `Result<_, String>`: lists exact **72** production lines.
- Reference runs (`CONSTRAINTS.md`):
  - Demo (`bash scripts/demo_command.sh`): **exit 0**, `Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return (simple) -6.45%`, `Std Dev n/a`, `Sharpe (per trade) n/a`.
  - Reference config: **exit 0**, `Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Total P&L $66.55`, `Mean Return -11.00%`, `Std Dev 93.70%`, `Sharpe -0.12`.
  - Attribution (sticky-strike): **exit 0**, `jq` totals `{"total_gamma_pnl": -25.5, "total_gross_delta_pnl": 103.8, "total_hedge_delta_pnl": 0, "total_net_delta_pnl": 103.8, "total_theta_pnl": 2597.98, "total_unexplained": -1571.79, "total_vega_pnl": -1043.66}`.
  - Matrix (all 11 default vehicles): **exit 0**, `Opportunities: 99 | Executed: 91 | Dropped: 8`.

### Disposition of Implementer Deviations

1. **Maths regex fix (`\.sqrt\(\)|\.pow[if]\(` instead of `\.(sqrt|pow[if])\(\)`):** **Accepted.** Fixes a genuine regex bug in the draft plan so `.powi(2)` and `.powf(x)` are actually caught while preserving zero false positives.
2. **Limitation comment on `env::var` text-match guard (`scripts/check_arch.sh:279`):** **Accepted.** Accurate documentation of a regex limitation with no behavioral impact.
3. **Pre-existing failing `#[ignore]` unit tests in `cs-data/src/demo_repos.rs`:** **Accepted (out of scope).** Independently confirmed `cargo test --locked -p cs-data demo_repos -- --ignored` fails all 3 tests because they query November 2024 dates against August 2024 demo fixtures. Logged as a provisional loose note.

### Checks Still Not Run

- **Live GitHub Actions run of `.github/workflows/architecture-fitness.yml`** (including `taiki-e/install-action@v2` for `cargo-machete@0.9.1`): requires pushing the branch and the `SIBLING_REPOS_TOKEN` repository secret; already tracked in [`online-ci-run-not-yet-recorded.md`](../../../review/2026-12-30/online-ci-run-not-yet-recorded.md).

### Provisional Review Notes Logged

- [`work/review/2026-12-30/demo-repos-ignored-tests-stale-dates.md`](../../../review/2026-12-30/demo-repos-ignored-tests-stale-dates.md) — records the 3 pre-existing failing `#[ignore]` unit tests in `cs-data/src/demo_repos.rs` (`State: Open`).
