# Session S01 Plan: CI push range, guard blind spots, demo/test isolation, and `.gitignore`

- **Session Card:** [`S01-ci-guard-demo-isolation-and-gitignore.md`](S01-ci-guard-demo-isolation-and-gitignore.md)
- **Implements Spec:** [`README.md`](../README.md) (Initiative 03: hardened gates and clean-design checks)
- **Plan:** [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-hardened-gates-and-clean-design-checks.md`](../audits/AUDIT-hardened-gates-and-clean-design-checks.md)
- **State:** `Committed`
- **Target Branch:** `chore/hardened-gates-and-clean-design-checks`
- **Base Commit:** `b8989a400861cd837b0de415a5461e3434f9b440`
- **Numbers Move:** None (no changes to pricing, selection, margin, or P&L calculations; all four `CONSTRAINTS.md` reference runs must be identical before and after).
- **Roles:**
  - **Planner:** Gemini Neon (Medium) — 2026-12-30
  - **Implementer:** Claude Sonnet 5.6 — 2026-12-30
  - **Validator:** Gemini Neon (Medium) — 2026-12-30

---

## Owner Decisions

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D-S01-1` | Distinguishing ambient `EARNINGS_DATA_DIR` from explicit `--earnings-dir` in demo mode (`TRG-06`) | **A:** Remove `env = "EARNINGS_DATA_DIR"` from `CommonRunArgs::earnings_dir` (document fallback in help text) and inject `EARNINGS_DATA_DIR` via `BacktestConfigBuilder::with_env_earnings_dir(BacktestConfigBuilder::env_earnings_dir())` from `BacktestCommand` and `MatrixCommand`, ignoring it when `--data-source demo` defaults to `EarningsSourceConfig::Demo`. Also removes spurious clap conflict when `EARNINGS_DATA_DIR` is set alongside `--earnings-file`, and keeps builder unit tests hermetic from developer shell env.<br>**B:** Keep `env = "EARNINGS_DATA_DIR"` on clap, switch `cs-cli/src/lib.rs` to `Command::get_matches()` + `ArgMatches::value_source("earnings_dir")`, and thread an `earnings_dir_from_cli: bool` flag into `BacktestConfigBuilder`. | **A** | **A** (Owner 2026-12-30: `"agreed"`) |
| `D-S01-2` | Live online CI run with `SIBLING_REPOS_TOKEN` (`TRG-04` / `LAY-05`) | **A:** Complete the `.github/workflows/architecture-fitness.yml` `CHECK_BASE` push-range fix and verify all 4 branch paths locally in `S01`; record the live online GitHub Actions run as an owner-triggered post-push external check (requiring push + repo secret `SIBLING_REPOS_TOKEN`).<br>**B:** Keep `S01` uncommitted/open until the branch is pushed and the live GitHub Actions run finishes. | **A** | **A** (Owner 2026-12-30: `"agreed"`) |

*(Initiative-level decisions `D1` and `D2` in [`PLAN.md`](../PLAN.md) belong to `S03` and are already locked.)*

---

## Finding Provenance & Phase 0 Discovery

All four findings originate from the [triage review of 2026-12-29](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md) and were re-verified read-only at `b8989a400861cd837b0de415a5461e3434f9b440`:

| Finding | Origin | Verified Live Sites | Caller / Impact Inventory |
|---|---|---|---|
| `TRG-04` | [01-findings.md](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-04-online-ci-check-lay-05-has-no-recorded-live-run-and-compares-only-head1-on-push), [believable-gates-and-read-failures-known-gaps.md](../../../review/2026-12-27/believable-gates-and-read-failures-known-gaps.md) | [`.github/workflows/architecture-fitness.yml:51-63`](../../../../.github/workflows/architecture-fitness.yml#L51-L63) | Sole workflow in `.github/workflows/`. Uses `PR_BASE_SHA` on PRs, else `HEAD~1` on push, missing earlier commits in multi-commit pushes. `fetch-depth: 0` is already set at line 18, so `github.event.before` is reachable for normal pushes. |
| `TRG-05` | [01-findings.md](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-05-scriptschecksh-guard-misses-deleted-warning-baseline-entries-and-crate-wide-allowwarnings), [believable-gates-and-read-failures-known-gaps.md](../../../review/2026-12-27/believable-gates-and-read-failures-known-gaps.md) | [`scripts/check.sh:226`](../../../../scripts/check.sh#L226), [`scripts/check.sh:271-278`](../../../../scripts/check.sh#L271-L278), [`CONSTRAINTS.md:23`](../../../../CONSTRAINTS.md#L23) | Line 226 regex `#\[ignore|#\[allow\(|todo!\(|unimplemented!\(` misses inner crate-wide `#![allow(` (verified 0 existing `#![allow(` across all `*.rs` files). Lines 271–278 iterate only over `cur_crates.items()`, ignoring keys deleted from `scripts/warning_baseline.json` relative to `$BASE` or `HEAD`. |
| `TRG-06` | [01-findings.md](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-06-demo-mode-reads-earnings_data_dir-from-env-read_failures_stay_loud-test-reads-users-systemtoml), [believable-gates-and-read-failures-known-gaps.md](../../../review/2026-12-27/believable-gates-and-read-failures-known-gaps.md), [campaign-read-failure-followups.md](../../../review/2026-12-27/campaign-read-failure-followups.md) | [`cs-cli/src/args/common_run.rs:33`](../../../../cs-cli/src/args/common_run.rs#L33), [`cs-cli/src/config/builder.rs:174-187,265-274`](../../../../cs-cli/src/config/builder.rs#L174-L187), [`cs-cli/src/commands/backtest.rs:35`](../../../../cs-cli/src/commands/backtest.rs#L35), [`cs-cli/src/commands/matrix.rs:120`](../../../../cs-cli/src/commands/matrix.rs#L120), [`cs-cli/tests/read_failures_stay_loud.rs:65-195`](../../../../cs-cli/tests/read_failures_stay_loud.rs#L65-L195) | `BacktestConfigBuilder` has exactly 2 production callers (`backtest.rs:35` and `matrix.rs:120`) and 4 test modules (`args/matrix.rs`, `config/builder/tests.rs`, `config/arg_coverage_tests.rs`, `config/boundary_tests.rs`). `cs-cli/tests/read_failures_stay_loud.rs` has 5 `Command::cargo_bin("cs")` invocations, none of which pass `--no-system-config` or isolate `HOME`/`XDG_CONFIG_HOME`/data env vars. |
| `TRG-07` | [01-findings.md](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-07-gitignore-rules-data-and-results-are-unanchored-and-match-nested-source-folders), [believable-gates-and-read-failures-known-gaps.md](../../../review/2026-12-27/believable-gates-and-read-failures-known-gaps.md) | [`.gitignore:37-38`](../../../../.gitignore#L37-L38) | Unanchored `results/` and `data/` match nested paths anywhere in the repo. Verified zero nested `data/` or `results/` directories currently exist under tracked source trees. |

---

## Design (`clean-design`)

1. **Modules (R3, R10):**
   - `.github/workflows/architecture-fitness.yml` — CI workflow: resolves `CHECK_BASE` across PR and multi-commit push ranges before running `scripts/check.sh full`.
   - `scripts/check.sh` (`guard`) — Diff floor guard: rejects newly added suppressions/stubs (including `#![allow(`) and weakened or deleted warning baseline entries.
   - `cs-cli/src/args/common_run.rs` — CLI argument schema: parses explicit `--earnings-dir` flag without conflating ambient `EARNINGS_DATA_DIR`.
   - `cs-cli/src/config/builder.rs` — CLI config builder: layers explicit `--earnings-dir` > ambient `EARNINGS_DATA_DIR` (when not demo-defaulting) > `[paths].earnings_dir`, keeping env injection explicit so unit tests stay hermetic.
   - `cs-cli/src/commands/backtest.rs` & `cs-cli/src/commands/matrix.rs` — CLI entry points: pass `BacktestConfigBuilder::env_earnings_dir()` into the builder alongside `--no-system-config`.
   - `cs-cli/tests/read_failures_stay_loud.rs` & `cs-cli/tests/demo_smoke.rs` — Hermetic CLI integration tests.
   - `.gitignore` — Repo-root ignore rules for `/results/` and `/data/`.
2. **Boundaries and dependency direction (R3, R4):**
   - Zero new crate dependencies and zero changes outside `cs-cli`, `.github/`, `scripts/`, `.gitignore`, and `CONSTRAINTS.md`.
   - `std::env::var_os("EARNINGS_DATA_DIR")` stays strictly inside `cs-cli` (an allowed composition-root/entrypoint crate under `TRG-09` `D2`).
3. **Interfaces (R5, R7, R8, R11):**
   - `BacktestConfigBuilder::env_earnings_dir() -> Option<PathBuf>` — reads non-empty `EARNINGS_DATA_DIR` from process env. Production callers: `cs-cli/src/commands/backtest.rs` and `cs-cli/src/commands/matrix.rs`.
   - `BacktestConfigBuilder::with_env_earnings_dir(self, dir: Option<PathBuf>) -> Self` — injects ambient `EARNINGS_DATA_DIR` into the builder. Production callers: `backtest.rs` and `matrix.rs`.
   - No unused options, no public library API changes.
4. **Error handling (R6):**
   - `scripts/check.sh guard` fails closed (non-zero exit + clear stderr diagnostic) on added `#![allow(`, deleted keys in `scripts/warning_baseline.json`, or non-integer/boolean values in `scripts/warning_baseline.json`.
   - `.github/workflows/architecture-fitness.yml` validates `${PUSH_BEFORE_SHA}` against `ZERO_SHA` and `git rev-parse --verify "${PUSH_BEFORE_SHA}^{commit}"` before using it, falling back safely to `HEAD~1` / `HEAD` (never passing an invalid or all-zeros SHA to `scripts/check.sh`, which would fail closed).
   - Empty `EARNINGS_DATA_DIR=""` is treated as unset (`filter(|v| !v.is_empty())`) rather than passing an empty `PathBuf` into provider validation.
5. **Reuse and removal (R1, R2, R9):**
   - Searched all `EARNINGS_DATA_DIR`, `earnings_dir`, `BacktestConfigBuilder`, and `no_system_config` usages across `cs-cli/`, `scripts/`, `configs/`, `docs/`.
   - Single owner for reading `EARNINGS_DATA_DIR`: `BacktestConfigBuilder::env_earnings_dir()`. Removes the clap `env = "EARNINGS_DATA_DIR"` attribute so there is no second path reading it.
   - Reuses the `isolated_demo_command` / `TempHome` hermetic subprocess pattern from `cs-cli/tests/demo_smoke.rs` in `cs-cli/tests/read_failures_stay_loud.rs`.
6. **Tests and checks (R12):**
   - Red-phase before green-phase for every finding:
     - `TRG-05`: scratch git repo negative probes proving `scripts/check.sh guard` currently passes on `#![allow(warnings)]` and on a deleted `scripts/warning_baseline.json` key, and fails closed after the edit.
     - `TRG-06` (demo): new `demo_smoke` test with `EARNINGS_DATA_DIR=/nonexistent/host/earnings` fails before the edit and passes after; unit tests in `cs-cli/src/config/builder/tests.rs` verify all override combinations deterministically without touching process env.
     - `TRG-06` (read_failures): hostile `system.toml` test in `read_failures_stay_loud.rs` fails before `--no-system-config` / env isolation and passes after.
     - `TRG-07`: `git check-ignore cs-domain/src/data/foo.rs cs-domain/src/results/bar.rs` matches (exit 0) before the edit and does not match (exit 1) after, while `results/foo.json` and `data/bar.parquet` remain ignored (exit 0).
     - `TRG-04`: shell test harness exercising all 4 `CHECK_BASE` branches (PR base SHA, valid push before SHA, all-zeros push before SHA, unreachable push before SHA).

---

## Implementation Plan (Logical Steps)

### Step 1 — `TRG-04`: Resolve full push range in `.github/workflows/architecture-fitness.yml`
- **File:** [`.github/workflows/architecture-fitness.yml`](../../../../.github/workflows/architecture-fitness.yml#L51-L63)
- **Change:**
  - Add `PUSH_BEFORE_SHA: ${{ github.event.before }}` to the `Run full local-equivalent gate` step `env:`.
  - Resolve `CHECK_BASE` in order:
    1. Non-empty `PR_BASE_SHA` → `CHECK_BASE="${PR_BASE_SHA}"`
    2. Non-empty `PUSH_BEFORE_SHA` != `0000000000000000000000000000000000000000` AND `git rev-parse --verify "${PUSH_BEFORE_SHA}^{commit}" >/dev/null 2>&1` → `CHECK_BASE="${PUSH_BEFORE_SHA}"`
    3. `git rev-parse --verify HEAD~1 >/dev/null 2>&1` → `CHECK_BASE="HEAD~1"`
    4. Else → `CHECK_BASE="HEAD"`
  - Echo `Resolved CHECK_BASE=${CHECK_BASE}` for CI log observability.
- **Verification:** Run a local bash check exercising all 4 branches against the current repo history and confirm the YAML parses cleanly (`python3 -c 'import yaml; ...'` or equivalent).

### Step 2 — `TRG-05`: Close `scripts/check.sh guard` blind spots & update `CONSTRAINTS.md`
- **Files:** [`scripts/check.sh`](../../../../scripts/check.sh#L225-L280), [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md#L23)
- **Red-phase probe (before edit):** In a temporary `mktemp -d` git repo containing `scripts/check.sh` and `scripts/warning_baseline.json`, confirm `bash scripts/check.sh guard` currently returns exit `0` when:
  1. a tracked `.rs` file adds `#![allow(warnings)]`,
  2. an untracked `.rs` file contains `#![allow(warnings)]`,
  3. a crate key (e.g. `cs-domain`) is deleted from `scripts/warning_baseline.json`.
- **Change:**
  - In `scripts/check.sh:226`, change `pattern` from `'#\[ignore|#\[allow\(|todo!\(|unimplemented!\('` to `'#\[ignore|#!?\[allow\(|todo!\(|unimplemented!\('`.
  - In `scripts/check.sh:271-278`, inside `for ref in (base, "HEAD"):`:
    - Reject deleted keys:
      ```python
      missing = sorted(set(old_crates) - set(cur_crates))
      if missing:
          print(
              f"guard: {rel} deleted baseline key(s) relative to {ref}: {', '.join(missing)}",
              file=sys.stderr,
          )
          raise SystemExit(1)
      ```
    - Also reject `bool` in the integer check (`if not isinstance(val, int) or isinstance(val, bool):`).
  - Update [`CONSTRAINTS.md:23`](../../../../CONSTRAINTS.md#L23) wording to reflect `#![allow(..)]` and deleted warning baseline entries.
- **Green-phase probe (after edit):** Re-run all 3 negative probes in the temporary git repo and confirm each exits non-zero with the expected diagnostic, while a clean tree exits `0`.

### Step 3 — `TRG-06` (Part A): Isolate `--data-source demo` from ambient `EARNINGS_DATA_DIR` (`D-S01-1 = A`)
- **Files:**
  - [`cs-cli/src/args/common_run.rs`](../../../../cs-cli/src/args/common_run.rs#L32-L35)
  - [`cs-cli/src/config/builder.rs`](../../../../cs-cli/src/config/builder.rs#L15-L75) & [`L174-L187`](../../../../cs-cli/src/config/builder.rs#L174-L187) & [`L262-L275`](../../../../cs-cli/src/config/builder.rs#L262-L275)
  - [`cs-cli/src/commands/backtest.rs`](../../../../cs-cli/src/commands/backtest.rs#L35-L45)
  - [`cs-cli/src/commands/matrix.rs`](../../../../cs-cli/src/commands/matrix.rs#L120-L130)
  - [`cs-cli/src/config/builder/tests.rs`](../../../../cs-cli/src/config/builder/tests.rs#L1050-L1107)
  - [`cs-cli/tests/demo_smoke.rs`](../../../../cs-cli/tests/demo_smoke.rs)
- **Red-phase test (before edit):** Add `demo_backtest_ignores_ambient_earnings_data_dir` in `cs-cli/tests/demo_smoke.rs` setting `.env("EARNINGS_DATA_DIR", "/nonexistent/host/earnings")` and running `cs backtest --data-source demo --no-system-config ...`. Run `cargo test --no-default-features -p cs-cli --test demo_smoke` and record its failure.
- **Change:**
  - Remove `env = "EARNINGS_DATA_DIR"` from `CommonRunArgs::earnings_dir`; update doc comment to note fallback to `EARNINGS_DATA_DIR` outside demo mode.
  - Add `env_earnings_dir: Option<PathBuf>` to `BacktestConfigBuilder` (default `None`), plus:
    - `pub fn env_earnings_dir() -> Option<PathBuf>` reading `std::env::var_os("EARNINGS_DATA_DIR").filter(|v| !v.is_empty()).map(PathBuf::from)`.
    - `pub fn with_env_earnings_dir(mut self, dir: Option<PathBuf>) -> Self`.
  - In `BacktestConfigBuilder::build_cli_overrides(&self)`:
    - Compute `is_demo_default_earnings`: `matches!(a.data_source, DataSourceArg::Demo) && a.earnings_file.is_none() && a.earnings_source.is_none() && a.earnings_dir.is_none()`.
    - Use `a.earnings_dir.clone().or_else(|| (!is_demo_default_earnings).then(|| self.env_earnings_dir.clone()).flatten())`.
  - Chain `.with_env_earnings_dir(BacktestConfigBuilder::env_earnings_dir())` in `BacktestCommand::build_config` and `MatrixCommand::execute`.
  - Add unit tests in `cs-cli/src/config/builder/tests.rs` verifying `with_env_earnings_dir(Some(...))` across:
    1. `--data-source demo` → `EarningsSourceConfig::Demo`
    2. `--data-source demo --earnings-dir /explicit` → provider at `/explicit`
    3. `--data-source demo --earnings-file /explicit.json` → file `/explicit.json`
    4. `--data-source demo --earnings-source yahoo` → `Yahoo` at env dir
    5. `--data-source finq` (no `--earnings-dir`) → `Nasdaq` at env dir
    6. `--data-source finq --earnings-dir /explicit` → `Nasdaq` at `/explicit`
- **Green-phase verification:** `cargo test -p cs-cli --lib` and `cargo test --no-default-features -p cs-cli --test demo_smoke` pass.

### Step 4 — `TRG-06` (Part B): Isolate `cs-cli/tests/read_failures_stay_loud.rs` from host `system.toml` and env
- **File:** [`cs-cli/tests/read_failures_stay_loud.rs`](../../../../cs-cli/tests/read_failures_stay_loud.rs)
- **Red-phase test (before edit):** Add a test (or run with a temp `XDG_CONFIG_HOME` / `HOME` containing an unparseable `cs/system.toml` such as `invalid = [` without `--no-system-config`) proving `cs backtest` fails to parse host `system.toml` unless isolated.
- **Change:**
  - Add `isolated_cs_command(home: &Path) -> Command` setting `NO_COLOR=1`, `HOME=home`, `XDG_CONFIG_HOME=home.join(".config")`, removing `FINQ_DATA_DIR`, `IB_DATA_DIR`, `EARNINGS_DATA_DIR`, and passing `--no-system-config`.
  - Route all 5 existing `Command::cargo_bin("cs")` calls through `isolated_cs_command(...)`.
  - Add `read_failures_stay_loud_ignores_hostile_system_config` writing an unparseable `system.toml` into a temp `XDG_CONFIG_HOME/cs/system.toml` (and `HOME/.config/cs/system.toml`) and verifying `isolated_cs_command` succeeds on the absent-chain case without reading it.
- **Green-phase verification:** `cargo test -p cs-cli --test read_failures_stay_loud` passes.

### Step 5 — `TRG-07`: Anchor `/results/` and `/data/` in `.gitignore`
- **File:** [`.gitignore`](../../../../.gitignore#L37-L38)
- **Red-phase check (before edit):** Run `git check-ignore -v cs-domain/src/data/foo.rs cs-domain/src/results/bar.rs` and confirm both are erroneously ignored (exit `0`).
- **Change:** Replace `results/` and `data/` with `/results/` and `/data/`.
- **Green-phase check (after edit):**
  - `git check-ignore -v results/foo.json data/bar.parquet` → exit `0` (both ignored).
  - `git check-ignore -v cs-domain/src/data/foo.rs cs-domain/src/results/bar.rs` → exit `1` (neither ignored).

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT touch** any production `.unwrap()` sites or `PROD_MAX` in `scripts/check_arch.sh` — belongs to `S02` (`TRG-08`).
- **Do NOT add** the four machine-enforced `clean-design` checks (`unwrap_or(0.0)`, `Result<_, String>`, `env::var` boundary, `cargo machete`, maths-in-entrypoint) — belongs to `S03` (`TRG-09`).
- **Do NOT modify** any pricing, selection, accounting, margin, or backtest engine code.
- **Do NOT touch** `output/` in `.gitignore` (line 35 has an intentional comment explaining `notebooks/**/output/` + `!cs-cli/src/output/`).
- **Do NOT commit or stage** any changes (`git add` / `git commit` forbidden during `implement`).

---

## Verification & Parity Checklist

1. **Targeted unit & integration tests:**
   - `cargo test -p cs-cli --lib`
   - `cargo test --no-default-features -p cs-cli --test demo_smoke`
   - `cargo test -p cs-cli --test read_failures_stay_loud`
   - `cargo test -p cs-cli --test canonical_help`
2. **Runtime checks for edited scripts & config:**
   - Scratch-repo negative probes for `scripts/check.sh guard` (`#![allow(warnings)]` tracked, `#![allow(warnings)]` untracked, deleted `scripts/warning_baseline.json` key, clean pass).
   - Local shell test of the 4 `CHECK_BASE` resolution branches from `.github/workflows/architecture-fitness.yml` + YAML parse check.
   - `git check-ignore` checks for `/results/` and `/data/` (root vs nested paths).
3. **Full repository gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=b8989a400861cd837b0de415a5461e3434f9b440 bash scripts/check.sh full`
   - `cargo check --locked --workspace --all-features`
4. **Reference runs (`CONSTRAINTS.md`) — before and after, expected movement: none (exact equality):**
   - Demo: `bash scripts/demo_command.sh` (matches `fixtures/demo_golden.txt`)
   - Reference config: `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`
   - Attribution (sticky strike): same `REF` with `--pricing-model sticky-strike --attribution --output "$OUT"` + `jq` totals
   - Matrix (all default vehicles): same `REF` with `matrix`
5. **External / owner-triggered post-push check (`D-S01-2`):**
   - Live online GitHub Actions run of `.github/workflows/architecture-fitness.yml` with `SIBLING_REPOS_TOKEN` after pushing the branch (cannot run locally without pushing).

---

## Implementation Report

- **Implementer model / session:** Claude Sonnet 5.6, 2026-12-30.
- **HEAD == Base Commit & uncommitted confirmation:** `HEAD` is `b8989a400861cd837b0de415a5461e3434f9b440`. Nothing is staged or committed.
- **Red-phase failure outputs (all taken before the matching edit):**
  - `TRG-05`: in new scratch repos, `scripts/check.sh guard` printed `guard: ok` and exited 0 for a tracked `#![allow(warnings)]`, an untracked one, a deleted `cs-domain` baseline key, and a `false` baseline value.
  - `TRG-07`: `git check-ignore -v` showed `.gitignore:38:data/` and `.gitignore:37:results/` ignoring `cs-domain/src/data/foo.rs` and `cs-domain/src/results/bar.rs`.
  - `TRG-06` demo: `demo_backtest_ignores_ambient_earnings_data_dir` failed with `Missing input data for earnings_source.provider.dir: /nonexistent/host/earnings`.
  - `TRG-06` read failures: `read_failures_stay_loud_ignores_hostile_system_config` failed with `TOML parse error at line 1, column 12` from the temporary `system.toml`.
  - `TRG-04`: the gap was read from the workflow (`HEAD~1` on every push); no failing run was made.
- **Files modified (grouped by finding):**
  - `TRG-04`: `.github/workflows/architecture-fitness.yml`.
  - `TRG-05`: `scripts/check.sh`, `CONSTRAINTS.md` (floor table wording only).
  - `TRG-06`: `cs-cli/src/args/common_run.rs`, `cs-cli/src/config/builder.rs`, `cs-cli/src/config/builder/tests.rs`, `cs-cli/src/commands/backtest.rs`, `cs-cli/src/commands/matrix.rs`, `cs-cli/tests/demo_smoke.rs`, `cs-cli/tests/read_failures_stay_loud.rs`.
  - `TRG-07`: `.gitignore`.
- **Verification & parity outputs:**
  - `cargo test -p cs-cli --lib`: 102 passed. `demo_smoke` (no default features): 4 passed. `read_failures_stay_loud`: 5 passed. `canonical_help`: 2 passed.
  - Guard probes after the edit: the clean repo exits 0; the other four cases exit 1 with their diagnostic.
  - `git check-ignore`: `results/foo.json` and `data/bar.parquet` exit 0; the two nested paths exit 1.
  - `CHECK_BASE` script extracted from the workflow and run with `bash -e`: PR gives the PR SHA; a valid push gives the before SHA; an all-zeros and an unreachable push SHA give `HEAD~1`. The fourth fallback, `HEAD` (no parent commit), was not exercised. YAML parses (Ruby).
  - `CARGO_LOCKED=1 CHECK_BASE=b8989a4... bash scripts/check.sh full`: exit 0; workspace 909 passed, 0 failed, 14 ignored (ceiling 15); architecture checks, library examples and guard pass.
  - `cargo check --locked --workspace --all-features`: exit 0 with `PYO3_PYTHON=/opt/homebrew/bin/python3.13`.
  - Reference runs, before and after: demo results, reference backtest results, matrix table and attribution totals are all identical. Attribution totals both times: gamma -25.5, gross delta 103.8, hedge delta 0, net delta 103.8, theta 2597.98, unexplained -1571.79, vega -1043.66.
- **Significant results:** none.
- **Checks not run:** the live GitHub Actions run (`D-S01-2`), which needs a push and the `SIBLING_REPOS_TOKEN` secret; it is an owner-triggered check after push.
- **Deviations / out-of-scope observations:**
  - The planned guard probe script (one scratch repo, reset with `git checkout` and `git clean`) was blocked by the permission classifier. The probes ran instead with one new scratch repo per case; the temporary folders were left in place.
  - The four unit cases for `--data-source finq` and demo are one test, `env_earnings_dir_applies_only_where_nothing_explicit_or_demo_wins`.
  - A first `--all-features` check without `PYO3_PYTHON` failed because the default `python3` on this Mac is 3.15.2 and PyO3 0.22 rejects it. This is the machine, not this change; the plan's command needs the variable.
  - `EARNINGS_DATA_DIR` set together with `--earnings-file` no longer raises a clap conflict (intended by `D-S01-1 = A`). `--help` no longer prints `[env: EARNINGS_DATA_DIR=]`; the description names the variable instead.

---

## Validation Report

- **Verdict:** **PASS** (`Validated: PASS (awaiting owner commit approval)`)
- **Validator model / session:** Gemini Neon (Medium) — 2026-12-30
- **HEAD == Base Commit & uncommitted confirmation:** Verified `HEAD` is `b8989a400861cd837b0de415a5461e3434f9b440` on `chore/hardened-gates-and-clean-design-checks`, with 14 modified tracked files + 1 untracked plan file (`S01-plan.md`), zero staged/committed changes.

### Audit Checklist

- **Owner Decisions (`D-S01-1`, `D-S01-2`):** PASS.
  - `D-S01-1 = A`: `env = "EARNINGS_DATA_DIR"` removed from [`cs-cli/src/args/common_run.rs:34`](../../../../cs-cli/src/args/common_run.rs#L34); `BacktestConfigBuilder::env_earnings_dir()` and `with_env_earnings_dir()` added in [`cs-cli/src/config/builder.rs:44-54`](../../../../cs-cli/src/config/builder.rs#L44-L54); wired from both production entry points ([`cs-cli/src/commands/backtest.rs:37`](../../../../cs-cli/src/commands/backtest.rs#L37), [`cs-cli/src/commands/matrix.rs:122`](../../../../cs-cli/src/commands/matrix.rs#L122)); ignored when `--data-source demo` uses demo earnings ([`cs-cli/src/config/builder.rs:284-291`](../../../../cs-cli/src/config/builder.rs#L284-L291)).
  - `D-S01-2 = A`: [`.github/workflows/architecture-fitness.yml:56-68`](../../../../.github/workflows/architecture-fitness.yml#L56-L68) resolves `CHECK_BASE` across PR base SHA, valid non-zero `github.event.before`, `HEAD~1`, and `HEAD`; live online GitHub Actions run recorded as owner-triggered post-push external check.
- **Spec Rules & Acceptance Invariants (`TRG-04`–`TRG-07`):** PASS. All four findings implemented faithfully with zero weakened baselines, zero new suppressions/skips/stubs, and strict scope adherence (no `S02`/`S03` or engine changes).
- **Guards & Tests:** PASS. New `#!?\[allow\(` regex and deleted/bool baseline key checks in [`scripts/check.sh:226,271-277`](../../../../scripts/check.sh#L226) fail closed on negative probes and pass on clean trees; `CONSTRAINTS.md:23` updated in lockstep. All 6 builder override cases and both hermetic integration tests (`demo_smoke`, `read_failures_stay_loud`) pass.
- **Parity & Significant Results:** PASS. All four `CONSTRAINTS.md` reference runs re-executed independently and match exact expected/before values (zero movement; no significant-result entry required).
- **Initiative Docs & Links:** PASS. `STATUS.md`, `AUDIT-hardened-gates-and-clean-design-checks.md`, `S01-ci-guard-demo-isolation-and-gitignore.md`, `README.md`, and `S01-plan.md` are consistent; automated check verified 88 relative markdown links with 0 broken.

### `clean-design` Checklist (R1–R12)

| Rule | Answer | Evidence |
|---|---|---|
| R1 | **yes** | Searched `rg -n "EARNINGS_DATA_DIR\|env_earnings_dir" .`. `BacktestConfigBuilder::env_earnings_dir()` ([`cs-cli/src/config/builder.rs:44-48`](../../../../cs-cli/src/config/builder.rs#L44-L48)) is the single CLI owner after removing clap's `env = "EARNINGS_DATA_DIR"` ([`cs-cli/src/args/common_run.rs:34`](../../../../cs-cli/src/args/common_run.rs#L34)). Pre-existing `cs-app/src/earnings_source.rs:54` is untouched serde/default fallback. |
| R2 | **yes** | Removed clap `env = "EARNINGS_DATA_DIR"` ([`cs-cli/src/args/common_run.rs:33`](../../../../cs-cli/src/args/common_run.rs#L33)) and replaced all 5 raw `Command::cargo_bin("cs")` calls in [`cs-cli/tests/read_failures_stay_loud.rs:80,112,144,164,203`](../../../../cs-cli/tests/read_failures_stay_loud.rs#L80) with `isolated_cs_command`. |
| R3 | **yes** | [`cs-cli/src/args/common_run.rs:32-35`](../../../../cs-cli/src/args/common_run.rs#L32-L35), [`cs-cli/src/commands/backtest.rs:37`](../../../../cs-cli/src/commands/backtest.rs#L37), and [`cs-cli/src/commands/matrix.rs:122`](../../../../cs-cli/src/commands/matrix.rs#L122) only parse and wire args/env; zero calculations or file formats. |
| R4 | **yes** | Zero new crate dependencies; `std::env::var_os("EARNINGS_DATA_DIR")` stays confined to `cs-cli` ([`cs-cli/src/config/builder.rs:45`](../../../../cs-cli/src/config/builder.rs#L45)). |
| R5 | **yes** | Empty `EARNINGS_DATA_DIR=""` filtered to `None` ([`cs-cli/src/config/builder.rs:46`](../../../../cs-cli/src/config/builder.rs#L46)); `scripts/check.sh:276` rejects `bool`/non-int baseline entries; [`.github/workflows/architecture-fitness.yml:60-61`](../../../../.github/workflows/architecture-fitness.yml#L60-L61) validates `PUSH_BEFORE_SHA` against zero SHA and `git rev-parse --verify`. |
| R6 | **yes** | [`scripts/check.sh:226,271-277`](../../../../scripts/check.sh#L226) fails closed (exit 1 + stderr diagnostic) on inner `#![allow(`, deleted keys, or bool/non-int values; no silent fallbacks introduced. |
| R7 | **yes** | `--earnings-dir`, `--earnings-file`, `--earnings-source`, `--data-source demo`, and `EARNINGS_DATA_DIR` all take their stated effect ([`cs-cli/src/config/builder/tests.rs:1110-1160`](../../../../cs-cli/src/config/builder/tests.rs#L1110-L1160), [`cs-cli/tests/demo_smoke.rs:240-264`](../../../../cs-cli/tests/demo_smoke.rs#L240-L264)). |
| R8 | **n/a** | No trait or multi-implementation interface added or changed. |
| R9 | **yes** | [`scripts/check.sh:271-274`](../../../../scripts/check.sh#L271-L274) diffs full key sets (`set(old_crates) - set(cur_crates)`) so deleting any crate key fails; both `BacktestConfigBuilder` production callers ([`backtest.rs:37`](../../../../cs-cli/src/commands/backtest.rs#L37), [`matrix.rs:122`](../../../../cs-cli/src/commands/matrix.rs#L122)) wire `env_earnings_dir()`. |
| R10 | **yes** | One-sentence jobs: `architecture-fitness.yml` (resolve CI diff base and run fitness gates); `scripts/check.sh` `guard` (reject diff-level quality regressions); `common_run.rs` (define shared run CLI flags); `builder.rs` (layer CLI/env/TOML into typed run configs); `backtest.rs`/`matrix.rs` (wire CLI args/env and invoke use cases); `demo_smoke.rs`/`read_failures_stay_loud.rs` (test hermetic CLI demo and read-failure contracts); `.gitignore` (ignore root outputs/data). |
| R11 | **yes** | `env_earnings_dir()` and `with_env_earnings_dir()` ([`cs-cli/src/config/builder.rs:44,51`](../../../../cs-cli/src/config/builder.rs#L44-L54)) have two production callers ([`backtest.rs:37`](../../../../cs-cli/src/commands/backtest.rs#L37), [`matrix.rs:122`](../../../../cs-cli/src/commands/matrix.rs#L122)); `isolated_cs_command` ([`read_failures_stay_loud.rs:38`](../../../../cs-cli/tests/read_failures_stay_loud.rs#L38)) is called by all 6 tests in that file. |
| R12 | **yes** | Red-phase failures recorded before edits; all 5 guard probes, all 4 `CHECK_BASE` branches (including 1-commit `HEAD` fallback), `git check-ignore`, and `scripts/check.sh full` independently verified passing and fail-closed. |

### Independent Verification Re-Run Outputs

- **Targeted tests:**
  - `cargo test -p cs-cli --lib`: **102 passed, 0 failed**
  - `cargo test --no-default-features -p cs-cli --test demo_smoke`: **4 passed, 0 failed**
  - `cargo test -p cs-cli --test read_failures_stay_loud`: **5 passed, 0 failed**
  - `cargo test -p cs-cli --test canonical_help`: **2 passed, 0 failed**
- **Runtime checks for edited scripts & config:**
  - `scripts/check.sh guard` scratch-repo probes: clean → exit `0` (`guard: ok`); tracked `#![allow(warnings)]` → exit `1`; untracked `#![allow(dead_code)]` → exit `1`; deleted `cs-domain` baseline key → exit `1` (`deleted baseline key(s) relative to HEAD: cs-domain`); boolean `False` baseline value → exit `1` (`entry 'cs-domain' is not an integer: False`). All temp repos cleaned up.
  - `.github/workflows/architecture-fitness.yml`: YAML parses cleanly (`ruby -ryaml`); extracted `CHECK_BASE` script exercised across all 4 branches (PR base SHA, valid multi-commit `PUSH_BEFORE_SHA`, all-zeros `PUSH_BEFORE_SHA` → `HEAD~1`, unreachable `PUSH_BEFORE_SHA` → `HEAD~1`, and 1-commit repo → `HEAD`) — all 5 assertions passed.
  - `.gitignore`: `git check-ignore -v results/foo.json data/bar.parquet` → exit `0` (matched lines 37–38); `cs-domain/src/data/foo.rs` and `cs-domain/src/results/bar.rs` → exit `1` (not ignored).
- **Full repository gate:**
  - `CARGO_LOCKED=1 CHECK_BASE=b8989a400861cd837b0de415a5461e3434f9b440 bash scripts/check.sh full`: **exit 0** (43 suites, 909 passed, 0 failed, 14 ignored / ceiling 15; dependency direction, public API purity, vocabulary, warning budget, library examples, and guard all pass).
  - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked --workspace --all-features`: **exit 0**.
- **Reference runs (`CONSTRAINTS.md`):**
  - Demo (`bash scripts/demo_command.sh`): `Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return (simple) -6.45%` — exact match to `fixtures/demo_golden.txt`.
  - Reference config: `Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Total P&L (with hedge) $66.55`, `Mean Return (simple) -11.00%`, `Sharpe (per trade) -0.12` — unchanged.
  - Attribution (sticky strike): `Total P&L (with hedge) $60.82`; `jq` totals exact match (`total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`).
  - Matrix (all default vehicles): `Opportunities: 99 | Executed: 91 | Dropped: 8`, all 11 vehicle rows unchanged.

### Checks Still Not Run

- **Live online GitHub Actions run of `.github/workflows/architecture-fitness.yml` with `SIBLING_REPOS_TOKEN`** (`D-S01-2 = A`): requires pushing the branch to GitHub and access to the repository secret `SIBLING_REPOS_TOKEN`; owner-triggered post-push check. (Note: the 4th `CHECK_BASE` branch `HEAD` that the Implementer did not exercise was independently verified by the Validator above.)

### Rulings on Deviations / Provisional Notes Logged

- **Guard probe scratch repos left in `/tmp` by Implementer:** non-blocking (permission classifier blocked `git checkout`/`git clean`); Validator probes cleaned up their own temp dirs.
- **Consolidated unit test (`env_earnings_dir_applies_only_where_nothing_explicit_or_demo_wins`):** covers all 6 planned override combinations; acceptable.
- **`PYO3_PYTHON=/opt/homebrew/bin/python3.13` required for standalone `--all-features` check:** expected host-Python detail already documented in [`CONSTRAINTS.md:18`](../../../../CONSTRAINTS.md#L18); `scripts/check.sh` sets it automatically.
- **Clap `--help` & `--earnings-file` conflict removal:** intended consequence of `D-S01-1 = A`.
- **Provisional review notes logged:** none.
