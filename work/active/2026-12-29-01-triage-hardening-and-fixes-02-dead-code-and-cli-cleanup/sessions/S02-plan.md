# Session S02 Plan: remove discarded `compute_atm_ivs` call and update `cs --help`

- **Session Card:** [`S02-remove-discarded-atm-iv-call-and-update-cli-help.md`](S02-remove-discarded-atm-iv-call-and-update-cli-help.md)
- **Implements Spec:** [`README.md`](../README.md) (Initiative 02: dead code and CLI cleanup; [`PLAN.md`](../PLAN.md))
- **Audit:** [`AUDIT-dead-code-and-cli-cleanup.md`](../audits/AUDIT-dead-code-and-cli-cleanup.md)
- **State:** Committed
- **Target Branch:** `refactor/dead-code-and-cli-cleanup`
- **Base Commit:** `7c896867d18d7f0c4acd79721d02ea7e2bbc5ed4`
- **Numbers Move:** None — removes a discarded pure computation (`AtmIvComputer::compute_atm_ivs(&self, ...)`) and updates CLI `--help` copy; all four reference runs in `CONSTRAINTS.md` must remain byte-for-byte identical.
- **Roles:**
  - **Planner:** Gemini Neon (2026-12-30)
  - **Implementer:** Claude Sonnet 5.6 (2026-12-30)
  - **Validator:** Gemini Neon (2026-12-30)

---

## Owner Decisions

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D-S02-1` | Exact `cs --help` `about` wording (`TRG-13`) | **A:** `"Options volatility strategy backtest and research CLI"` (aligns with `README.md` and covers `backtest`, `matrix`, `evaluate`, `risk-sweep`, `allocate`, and experimental studies; also update doc comment at `cs-cli/src/cli.rs:11` and header comment at `cs-cli/src/main.rs:1`).<br>**B:** `"Multi-strategy options backtest CLI"`. | **A** | **A (Approved by owner: "Approved.")** |
| `D-S02-2` | Placement of the `cs --help` regression test (`TRG-13`) | **A:** Add an unconditional `#[test] fn help_describes_multi_strategy_cli()` in `cs-cli/tests/canonical_help.rs` (which already owns `cs --help` integration tests and runs under both default and `--features experimental-cli`), asserting `!stdout.contains("Calendar Spread Backtest")` and checking the updated `about` text.<br>**B:** Add the test to `cs-cli/tests/demo_smoke.rs`. | **A** (keeps all `--help` assertions in one cohesive test file per R10) | **A (Approved by owner: "Approved.")** |
| `D-S02-3` | Architecture guard for `TRG-12` (`compute_atm_ivs` call count) | **A:** Add `PROD_MAX=2 prod_code_check "no duplicate compute_atm_ivs call in GenerateIvTimeSeriesUseCase" 'compute_atm_ivs\(' cs-studies/src/atm_iv_use_case.rs` in `scripts/check_arch.sh` (fails with 3 hits before the fix, passes with 2 hits after), alongside broadening line 277 to `'Calendar Spread Backtest'`.<br>**B:** Broaden only line 277 (`'Calendar Spread Backtest'` in `cs-cli/src`) and omit a `PROD_MAX` guard for `TRG-12`. | **A** (gives both `TRG-12` and `TRG-13` failing-first machine guards per R12) | **A (Approved by owner: "Approved.")** |

---

## Finding Provenance & Phase 0 Discovery

All sites were verified read-only against `7c896867d18d7f0c4acd79721d02ea7e2bbc5ed4` across the full workspace (`rg -n` excluding `work/` and `target/`).

### 1. `TRG-12` — Duplicate discarded `compute_atm_ivs` call in `GenerateIvTimeSeriesUseCase`

- **Origin:** [triage report](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-12-duplicate-discarded-compute_atm_ivs-call-in-generateivtimeseriesusecase) (originally item #2 in [data-adapter-and-study-followups.md](../../../review/2026-12-27/data-adapter-and-study-followups.md)).
- **Verified inventory (`cs-studies/src/atm_iv_use_case.rs`):**
  - Lines `187-192`: maps `config.atm_strike_method` to `cs_analytics::AtmMethod` (`atm_method` is still required by `compute_rolling_ivs`, `compute_constant_maturity_ivs`, and `compute_nearest_iv` at lines 215, 226, 236, 248).
  - Lines `194-201`: `let _results = self.atm_computer.compute_atm_ivs(&options, spot_f64, pricing_time, &config.maturity_targets, config.maturity_tolerance, atm_method);` — return value is bound to `_results` and immediately dropped.
  - Purity verification: `AtmIvComputer::compute_atm_ivs` (`cs-analytics/src/atm_iv_computer.rs:202-235`) takes `&self`, performs pure in-memory grouping and BS IV computation, has no side effects, no mutation, and no I/O.
  - Live callers in `cs-studies/src/atm_iv_use_case.rs` (2 legitimate calls that remain):
    - Line `268` in `compute_rolling_ivs`: computes rolling ATM IVs for `&config.maturity_targets`.
    - Line `354` in `compute_nearest_iv`: computes nearest-expiry ATM IVs for `&[4, 7, 14, 21]`.
  - Existing test gap noted honestly: none of the 3 existing tests in `cs-studies/src/atm_iv_use_case.rs:403-474` (`test_use_case_creation`, `app11_atm_iv_fails_loudly_on_non_not_found_repo_errors`, `app11_atm_iv_counts_skips_by_reason_and_skips_weekends`) reach line 194 with valid option bars. Adding a synthetic unit test covering both `IvInterpolationMethod::Rolling` and `IvInterpolationMethod::ConstantMaturity` verifies both paths compute valid `AtmIvObservation`s after removing the dead call.

### 2. `TRG-13` — `cs --help` still describes the CLI as `"Calendar Spread Backtest CLI"`

- **Origin:** [triage report](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-13-cs---help-still-describes-the-cli-as-calendar-spread-backtest-cli) (originally [cli-help-still-says-calendar-spread.md](../../../review/2026-12-29/cli-help-still-says-calendar-spread.md)).
- **Verified inventory:**
  - `cs-cli/src/cli.rs:11`: `/// Calendar Spread Backtest CLI`
  - `cs-cli/src/cli.rs:14`: `#[command(about = "Calendar Spread Backtest CLI")]`
  - `cs-cli/src/main.rs:1`: `// cs-cli: Command-line interface for calendar spread backtesting` (stale top-of-file comment; align with `cli.rs` per `D-S02-1=A`).
  - `scripts/check_arch.sh:277`: `prod_code_check "no Calendar Spread Backtest banner in cs-cli" 'Calendar Spread Backtest - Rust Edition' cs-cli/src` — only banned the old stdout banner, allowing `"Calendar Spread Backtest CLI"` in `cli.rs:14`. Broadening the pattern to `'Calendar Spread Backtest'` catches both the old banner and any `"Calendar Spread Backtest ..."` string in `cs-cli/src` while skipping `tests/` and `#[cfg(test)]` blocks (so test literals in `demo_smoke.rs:156` and `canonical_help.rs` do not false-positive).
  - Out-of-scope occurrence verified and intentionally untouched: `cs-python/README.md:1` (`# cs-python: Python Bindings for Calendar Spread Backtest`). Legitimate structure-specific docs in `cs-cli/src/args/` (`pricing_model.rs:110`, `spread_type.rs:10`, `strategy.rs:19`) and `cs-cli/src/config/app.rs:189` describe the calendar spread structure itself and stay unchanged.

---

## Design (`clean-design` Six Answers)

1. **Modules (R3, R10):**
   - `cs-studies/src/atm_iv_use_case.rs`: owns daily EOD ATM IV time-series generation (`GenerateIvTimeSeriesUseCase`); removes the wasted pre-branch `compute_atm_ivs` call.
   - `cs-cli/src/cli.rs` (and `cs-cli/src/main.rs:1` header comment): owns top-level CLI command definition and `--help` metadata; updated to describe the multi-strategy CLI accurately.
   - `cs-cli/tests/canonical_help.rs`: owns integration tests for `cs --help` output (both default and `--features experimental-cli`).
   - `scripts/check_arch.sh`: owns machine-enforced production-code regression guards.
2. **Boundaries and dependency direction (R3, R4):**
   - Zero new dependencies or cross-crate edges. No calculations or defaults enter `cs-cli`.
3. **Interfaces (R5, R7, R8, R11):**
   - No Rust API signatures, CLI flags, or subcommands change. `cs --help` `about` line accurately reflects the CLI's multi-strategy surface.
4. **Error handling (R6):**
   - Unchanged; `GenerateIvTimeSeriesUseCase` continues to propagate non-`NotFound` repository errors loudly and count missing-data skips by reason.
5. **Reuse and removal (R1, R2, R9):**
   - Searched workspace with `rg -n "Calendar Spread Backtest|compute_atm_ivs|GenerateIvTimeSeriesUseCase"` and `rg -in "calendar spread" cs-cli/ scripts/check_arch.sh`.
   - Removes the redundant `compute_atm_ivs` call in `GenerateIvTimeSeriesUseCase::compute_observation`; reuses `compute_rolling_ivs` and `compute_nearest_iv` as the sole callers of `compute_atm_ivs`.
   - Reuses the existing `scripts/check_arch.sh:277` guard slot (broadened) and `cs-cli/tests/canonical_help.rs` test suite rather than inventing parallel files.
6. **Tests and checks (R12):**
   - Red-phase before green-phase:
     1. Broadened `scripts/check_arch.sh:277` guard (`'Calendar Spread Backtest'`) fails on `cs-cli/src/cli.rs:14` before the edit and passes after.
     2. New `cs --help` test in `cs-cli/tests/canonical_help.rs` fails before updating `cli.rs:14` and passes after.
     3. `PROD_MAX=2` guard on `compute_atm_ivs\(` in `cs-studies/src/atm_iv_use_case.rs` (`D-S02-3=A`) fails with 3 hits before removing lines 194-201 and passes with 2 hits after.
   - New unit test in `cs-studies/src/atm_iv_use_case.rs` exercises both `IvInterpolationMethod::Rolling` and `IvInterpolationMethod::ConstantMaturity` with synthetic `OptionBar` data (no clock/machine/filesystem dependence).

---

## Implementation Plan (Logical Steps)

### Step 1 — Remove discarded `compute_atm_ivs` call (`TRG-12`)

1. **Red phase (`D-S02-3=A`):**
   - Add to `scripts/check_arch.sh` (next to the `S01` guards):
     ```bash
     PROD_MAX=2 prod_code_check "no duplicate compute_atm_ivs call in GenerateIvTimeSeriesUseCase" 'compute_atm_ivs\(' cs-studies/src/atm_iv_use_case.rs
     ```
   - Run `bash scripts/check_arch.sh` and record the failure showing 3 hits (`lines 194, 268, 354` > `PROD_MAX=2`).
2. **Edit `cs-studies/src/atm_iv_use_case.rs`:**
   - Remove lines `194-201` (`let _results = self.atm_computer.compute_atm_ivs(...);`).
   - Update the comment at line 187 from `// Compute ATM IVs for all maturity targets` to `// Map domain ATM strike selection method`.
   - Add a unit test in `mod tests` (e.g., `compute_observation_populates_rolling_and_constant_maturity_ivs`) using `StubEquityRepo::constant_spot` and `StubOptionsRepo` with synthetic valid `OptionBar`s at 30d and 60d expirations around spot, asserting that `execute(...)` produces `successful_days == 1` and populated `atm_iv_30d` / `atm_iv_60d` (for `Rolling`) and `cm_iv_30d` / `cm_iv_60d` + `atm_iv_30d` (for `ConstantMaturity`).
3. **Green phase:**
   - Run `cargo test --locked -p cs-studies` and verify all tests pass.
   - Run `bash scripts/check_arch.sh` and verify the `TRG-12` guard passes (2 hits <= `PROD_MAX=2`).

### Step 2 — Update `cs --help` copy, test, and guard (`TRG-13`)

1. **Red phase:**
   - Broaden `scripts/check_arch.sh:277` from:
     ```bash
     prod_code_check "no Calendar Spread Backtest banner in cs-cli" 'Calendar Spread Backtest - Rust Edition' cs-cli/src
     ```
     to:
     ```bash
     prod_code_check "no Calendar Spread Backtest branding in cs-cli" 'Calendar Spread Backtest' cs-cli/src
     ```
   - Add unconditional `#[test] fn help_describes_multi_strategy_cli()` in `cs-cli/tests/canonical_help.rs` (`D-S02-2=A`) invoking `cs --help` and asserting:
     - `stdout` does **not** contain `"Calendar Spread Backtest"`, and
     - `stdout` contains `"Options volatility strategy backtest and research CLI"` (`D-S02-1=A`).
   - Run `cargo test --locked -p cs-cli --test canonical_help` and `bash scripts/check_arch.sh`; record both exact red-phase failures (`cs-cli/src/cli.rs:14`).
2. **Edit `cs-cli/src/cli.rs` and `cs-cli/src/main.rs:1` (`D-S02-1=A`):**
   - Replace `/// Calendar Spread Backtest CLI` (line 11) with `/// Options volatility strategy backtest and research CLI` and `#[command(about = "Calendar Spread Backtest CLI")]` (line 14) with `#[command(about = "Options volatility strategy backtest and research CLI")]`.
   - Update `cs-cli/src/main.rs:1` to `// cs-cli: Command-line interface for options volatility strategy backtesting and research`.
3. **Green phase:**
   - Run `cargo test --locked -p cs-cli --test canonical_help`, `cargo test --locked -p cs-cli --features experimental-cli --test canonical_help`, `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`, and `bash scripts/check_arch.sh`.
   - Run runtime CLI help checks:
     - `cargo run --locked -q -p cs-cli --bin cs -- --help`
     - `cargo run --locked -q -p cs-cli --features experimental-cli --bin cs -- --help`

### Step 3 — Full Verification, Reference Runs & Initiative Docs

1. Re-run all 4 reference runs from `CONSTRAINTS.md` and compare against the pre-edit baseline (must be byte-for-byte identical).
2. Run the full repository gate: `CARGO_LOCKED=1 CHECK_BASE=7c896867d18d7f0c4acd79721d02ea7e2bbc5ed4 bash scripts/check.sh full`.
3. Update initiative docs (uncommitted) to `Implemented (uncommitted, awaiting validation)`:
   - `sessions/S02-remove-discarded-atm-iv-call-and-update-cli-help.md`
   - `STATUS.md`
   - `audits/AUDIT-dead-code-and-cli-cleanup.md`
   - `README.md`
   - Fill `## Implementation Report` in `sessions/S02-plan.md` and flip `- **State:**` to `Implemented (uncommitted, awaiting validation)`.

---

## Strict Scope Boundaries & Non-Goals

- Do **not** edit `cs-python/README.md` or docs outside `cs-cli`.
- Do **not** refactor `GenerateIvTimeSeriesUseCase` beyond removing lines 194-201, clarifying line 187's comment, and adding the synthetic unit test.
- Do **not** touch `TRG-04`–`TRG-09` (deferred to Initiative 03: `hardened-gates-and-clean-design-checks`).
- Do **not** modify `CONSTRAINTS.md`, `fixtures/demo_golden.txt`, or `scripts/warning_baseline.json`.
- Do **not** run `git add` or `git commit`.

---

## Verification & Parity Checklist

- [ ] **Targeted unit & integration tests:**
  - `cargo test --locked -p cs-studies`
  - `cargo test --locked -p cs-cli --test canonical_help`
  - `cargo test --locked -p cs-cli --features experimental-cli --test canonical_help`
  - `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`
- [ ] **Runtime execution checks (executable artifacts):**
  - `cargo run --locked -q -p cs-cli --bin cs -- --help` (verify updated `about` line and zero `"Calendar Spread Backtest"`)
  - `cargo run --locked -q -p cs-cli --features experimental-cli --bin cs -- --help` (verify updated `about` line + experimental subcommands)
- [ ] **Architecture guards:**
  - `bash scripts/check_arch.sh`
- [ ] **Full repository gate:**
  - `CARGO_LOCKED=1 CHECK_BASE=7c896867d18d7f0c4acd79721d02ea7e2bbc5ed4 bash scripts/check.sh full`
- [ ] **Reference runs (`CONSTRAINTS.md` — expected movement: NONE, byte-for-byte identical before and after):**
  1. Demo (`bash scripts/demo_command.sh`) — `Results:` matches `fixtures/demo_golden.txt` byte-for-byte.
  2. Reference config (`cs backtest --conf configs/reference.toml ...`) — `Results:` through `Sample Trades` identical.
  3. Attribution, sticky strike (`cs backtest ... --pricing-model sticky-strike --attribution --output ...` + `jq`) — tables and `jq` totals identical.
  4. Matrix, all default vehicles (`cs matrix --conf configs/reference.toml ...`) — `Matrix Results:` to end identical.

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6, 2026-12-30.
- **HEAD / Base Commit Check:** `HEAD` is `7c896867d18d7f0c4acd79721d02ea7e2bbc5ed4`, equal to the Base Commit. Nothing is staged or committed.
- **Red-Phase Failures:** with the guards and tests added and no production edit:

```text
  FAIL [no duplicate compute_atm_ivs call in GenerateIvTimeSeriesUseCase]: pattern 'compute_atm_ivs\('
    cs-studies/src/atm_iv_use_case.rs:194: let _results = self.atm_computer.compute_atm_ivs(
    cs-studies/src/atm_iv_use_case.rs:268: let results = self.atm_computer.compute_atm_ivs(
    cs-studies/src/atm_iv_use_case.rs:354: let nearest_results = self.atm_computer.compute_atm_ivs(
  FAIL [no Calendar Spread Backtest branding in cs-cli]: pattern 'Calendar Spread Backtest'
    cs-cli/src/cli.rs:14: #[command(about = "Calendar Spread Backtest CLI")]
test help_describes_multi_strategy_cli ... FAILED
```

  The new study test passed on the old code (`cs-studies`: 17 passed). It records current behaviour, because removing a discarded call changes none.
- **Files Modified:**
  - `TRG-12`: `cs-studies/src/atm_iv_use_case.rs`, `scripts/check_arch.sh`.
  - `TRG-13`: `cs-cli/src/cli.rs`, `cs-cli/src/main.rs`, `cs-cli/tests/canonical_help.rs`, `scripts/check_arch.sh`.
- **Verification & Parity Outputs (including Reference Runs Before vs. After):**
  - `cargo test --locked -p cs-studies`: 17 passed. `canonical_help`: 2 passed by default, 4 with `experimental-cli`. `demo_smoke` without default features: 3 passed.
  - `cs --help`, both builds: shows `Options volatility strategy backtest and research CLI`; the experimental build also lists `pricing-study` and `atm-iv`.
  - `CARGO_LOCKED=1 CHECK_BASE=7c896867… bash scripts/check.sh full`: exit 0; 43 suites, 906 passed, 0 failed, 14 ignored (ceiling 15). `bash scripts/check_arch.sh`: all checks passed.
  - Reference runs: demo, reference config and matrix are identical before and after. Attribution and its `jq` totals are identical; the only differing line is the path of the saved JSON file. Trade order in `Sample Trades` was sorted before comparing.
- **Significant-Result Entries:** none.
- **Checks Not Run:** none.
- **Deviations / Out-of-Scope Observations:**
  - `cargo` prints a linker warning (`__eh_frame section too large`) when it builds the `cs` binary in debug. It is a `linker_messages` warning, the gate and warning budget pass with it, and it also appeared in the S01 gate run.

---

## Validation Report

- **Validator:** Gemini Neon (2026-12-30)
- **Verdict:** **PASS** (awaiting owner commit approval)

### Audit Checklist

| Area | Result | Evidence |
|---|---|---|
| HEAD / Base Commit & Working Tree | **PASS** | `HEAD` is `7c896867d18d7f0c4acd79721d02ea7e2bbc5ed4` (matches `Base Commit`); 9 modified files + untracked `S02-plan.md`, all uncommitted. |
| Owner Decisions (`D-S02-1..3`) | **PASS** | `D-S02-1=A`: `cs-cli/src/cli.rs:11,14` and `cs-cli/src/main.rs:1` match approved wording verbatim. `D-S02-2=A`: unconditional `help_describes_multi_strategy_cli` in `cs-cli/tests/canonical_help.rs:4-15`. `D-S02-3=A`: `PROD_MAX=2` guard at `scripts/check_arch.sh:261` and broadened branding guard at `scripts/check_arch.sh:278`. |
| Spec Rules & Acceptance Invariants | **PASS** | Discarded `let _results = self.atm_computer.compute_atm_ivs(...)` removed from `cs-studies/src/atm_iv_use_case.rs`; only the 2 live calls remain (`:259`, `:345`). Synthetic unit test (`:466-508`) covers both `Rolling` and `ConstantMaturity`. `cs --help` accurately describes the multi-strategy CLI. |
| Guards & Tests | **PASS** | Both `scripts/check_arch.sh:261,278` use `prod_code_check` (skipping `tests/` and `#[cfg(test)]`), so test literals in `canonical_help.rs:14` and `demo_smoke.rs:156` do not false-positive while production regressions fail closed. |
| Scope & Quality Bar | **PASS** | Zero suppressions, skips, stubs, new production `.unwrap()`, or weakened assertions/baselines. `cs-python/README.md`, `CONSTRAINTS.md`, `fixtures/demo_golden.txt`, and `scripts/warning_baseline.json` untouched. |
| Parity & Significant Results | **PASS** | Zero backtest/matrix code touched; all 4 `CONSTRAINTS.md` reference runs pass independently with unchanged results (`demo_smoke` enforces byte-for-byte `fixtures/demo_golden.txt` parity). Significant-result entries: none required. |
| Initiative Docs & Links | **PASS** | `README.md`, `STATUS.md`, `audits/AUDIT-dead-code-and-cli-cleanup.md`, `sessions/S02-remove-discarded-atm-iv-call-and-update-cli-help.md`, and `sessions/S02-plan.md` are consistent; automated link check verified 80 relative links with 0 broken. |

### `clean-design` Checklist

| Rule | Answer | Evidence |
|---|---|---|
| R1 | **yes** | `rg -n "Calendar Spread Backtest\|compute_atm_ivs" --glob '!work/**' --glob '!target/**'` confirms `compute_atm_ivs` is defined once (`cs-analytics/src/atm_iv_computer.rs:202`) with only the 2 live calls (`cs-studies/src/atm_iv_use_case.rs:259,345`), and zero `"Calendar Spread Backtest"` strings remain in `cs-cli/src`. |
| R2 | **yes** | Redundant `compute_atm_ivs` call removed (`cs-studies/src/atm_iv_use_case.rs:184-200`) and stale CLI text replaced in place (`cs-cli/src/cli.rs:11,14`, `cs-cli/src/main.rs:1`); no parallel path left behind. |
| R3 | **yes** | `cs-cli/src/cli.rs:11-15` and `cs-cli/src/main.rs:1` contain only CLI metadata/comments; no calculation, policy default, or file format in entry points. |
| R4 | **yes** | Zero new imports or crate dependencies introduced across all modified files. |
| R5 | **n/a** | No new or changed types/constructors. |
| R6 | **yes** | Error handling in `GenerateIvTimeSeriesUseCase::compute_observation` (`cs-studies/src/atm_iv_use_case.rs:184-200`) is unchanged; no substituted values introduced. |
| R7 | **yes** | `cs --help` (`cs-cli/src/cli.rs:14`) accurately reflects all active canonical and `[experimental]` subcommands. |
| R8 | **n/a** | No interface/trait changed. |
| R9 | **n/a** | No closed-set enum or dispatch added/changed; both `IvInterpolationMethod` variants are exercised in `cs-studies/src/atm_iv_use_case.rs:482-506`. |
| R10 | **yes** | Single job per changed module: `cs-studies/src/atm_iv_use_case.rs` (daily EOD ATM IV time-series generation), `cs-cli/src/cli.rs` (top-level CLI surface), `cs-cli/src/main.rs` (CLI entrypoint), `cs-cli/tests/canonical_help.rs` (`cs --help` integration tests), `scripts/check_arch.sh` (production architecture guards). |
| R11 | **yes** | No new public items, abstractions, options, or dependencies introduced. |
| R12 | **yes** | Both guards (`scripts/check_arch.sh:261,278`) and `cs-cli/tests/canonical_help.rs:4-15` failed before the production edits and pass after; `compute_observation_populates_rolling_and_constant_maturity_ivs` (`cs-studies/src/atm_iv_use_case.rs:466-508`) is hermetic (fixed date `2025-02-25`, in-memory stubs). |

### Independent Verification Outputs

- **Targeted tests:**
  - `cargo test --locked -p cs-studies`: 17 passed, 0 failed, 0 ignored.
  - `cargo test --locked -p cs-cli --test canonical_help`: 2 passed, 0 failed.
  - `cargo test --locked -p cs-cli --features experimental-cli --test canonical_help`: 4 passed, 0 failed.
  - `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`: 3 passed, 0 failed.
- **Runtime executable checks:**
  - `cargo run --locked -q -p cs-cli --bin cs -- --help`: prints `Options volatility strategy backtest and research CLI` and only canonical subcommands (`backtest`, `matrix`, `evaluate`, `risk-sweep`, `allocate`, `help`); zero `"Calendar Spread Backtest"`.
  - `cargo run --locked -q -p cs-cli --features experimental-cli --bin cs -- --help`: prints `Options volatility strategy backtest and research CLI` plus `[experimental]` subcommands (`pricing-study`, `atm-iv`).
- **Full repository gate:**
  - `CARGO_LOCKED=1 CHECK_BASE=7c896867d18d7f0c4acd79721d02ea7e2bbc5ed4 bash scripts/check.sh full`: exit 0 (`17` dependency tests OK, `5` api-purity tests OK, `check_arch.sh` all sections passed including `cs-python` 0/0 warnings, workspace tests `43 suites, 906 passed, 0 failed, 14 ignored (ceiling 15)`, `cs-cli --features experimental-cli` all passed, `library_examples: ok`, `guard: ok`).
- **Reference runs (`CONSTRAINTS.md`):**
  1. **Demo (`bash scripts/demo_command.sh`):** exit 0; `Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return (simple) -6.45%`, `Std Dev n/a`, `Sharpe (per trade) n/a` (matches `fixtures/demo_golden.txt`).
  2. **Reference config (`cs backtest --conf configs/reference.toml ...`):** exit 0; `Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Total P&L (with hedge) $66.55`, `Mean Return (simple) -11.00%`.
  3. **Attribution, sticky strike (`cs backtest ... --pricing-model sticky-strike --attribution` + `jq`):** exit 0; `jq` totals: `total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`.
  4. **Matrix, all default vehicles (`cs matrix --conf configs/reference.toml ...`):** exit 0; `Signal: cross-earnings-1-1`, `Opportunities: 99 | Executed: 91 | Dropped: 8` across all 11 vehicles.

### Disposition of Implementer Deviations

- **Debug linker warning (`ld: __eh_frame section too large`):** Independently observed when linking `cs` in debug mode. Pre-existing macOS linker warning (also present in `S01`), not introduced by `S02`, and `check_warning_budget.py` passes with 0 warnings across all 15 crates. **Disposition: Acknowledged, non-blocking, out of scope.**

### Checks Still Not Run

- None.

### Provisional Notes Logged

- None (`cs-python/README.md:1` was already identified and explicitly marked out of scope in the approved plan).
