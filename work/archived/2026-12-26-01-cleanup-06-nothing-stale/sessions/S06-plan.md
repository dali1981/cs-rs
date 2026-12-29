# S06 Plan: Sync All Documentation & Add Automated Doc-Path Checks

- **Session Card:** [`S06-docs-sync-and-path-checks.md`](S06-docs-sync-and-path-checks.md)
- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R6)
- **State:** `Committed`
- **Target Branch:** `refactor/nothing-stale`
- **Base Commit:** `643cb22`
- **Numbers Move:** None (documentation & test-only session; zero production Rust logic changes)
- **Roles:**
  - **Planner:** Gemini Neon (Medium) — 2026-12-29
  - **Implementer:** Claude Sonnet 5.6 — 2026-12-29
  - **Validator:** Gemini Neon (Medium) — 2026-12-29

---

## 1. Owner Decisions

All initiative-level decisions (`D1`–`D6`) are locked in [`../PLAN.md`](../PLAN.md). Session-local decisions for `S06`:

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| **D-S06-1** | Scope of automated doc-path existence checks (`APP-05`, `PRG-03`, `LAY-16`) | **A:** Strengthen `cs-backtest/tests/execution_paths_spec.rs` to verify every backticked repo-relative file path (with `::symbol` stripping, `{a,b}` brace expansion, and `*` directory checks) across `docs/execution_paths.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/run_contract.md`, `README.md`, and `configs/README.md` (excluding illustrative output paths like `out/...` and historical "Removals" sections).<br>**B:** Check backticked file paths in `docs/execution_paths.md` only. | **A** — ~20 extra lines in the same test file closes all three doc-drift findings (`APP-05`, `PRG-03`, `LAY-16`) with one fail-closed guard (`clean-design` R12). | **A** (Owner approved recommendations, 2026-12-29) |
| **D-S06-2** | Volatile numeric counts in `README.md` and `CONSTRAINTS.md` (`LAY-16`) | **A:** Drop volatile prose counts (`README.md` "76 inline test modules", `CONSTRAINTS.md` "92 files clean today" and legacy "652 pass, 0 fail"); update `CONSTRAINTS.md` `Source lines` to the live tracked count (`86,913`, re-measured after edits) and update the `experimental-cli` command list (`atm-iv`, `pricing-study`).<br>**B:** Keep explicit numeric counts in `README.md` (`147` inline test files) and `CONSTRAINTS.md` (`87` files in `cs-domain`). | **A** — Matches `LAY-16` recommendation ("drop volatile counts from prose") so normal development does not break prose claims. | **A** (Owner approved recommendations, 2026-12-29) |
| **D-S06-3** | ADR factual updates (`APP-05`, `LAY-16`) | **A:** Update both `docs/adr/0002-demo-is-first-class.md` (live path `cs-data/src/demo_repos.rs`, live demo dates `2024-08-14`–`2024-08-28`, `--data-source demo --no-system-config`, and note that `cs-cli/tests/demo_smoke.rs` now enforces it) and `docs/adr/0011-repository-adapters-implement-chain-methods-explicitly.md` (`cs-domain/tests/within_adapter_contract.rs` → `cs-data-finq/tests/within_adapter_contract.rs`, preserving ADR history via brief update notes).<br>**B:** Update only `docs/adr/0002-demo-is-first-class.md` and leave `0011` untouched. | **A** — `APP-05` explicitly cites ADR-0011's wrong path (`cs-domain/tests/within_adapter_contract.rs`), and the file moved to `cs-data-finq/tests/within_adapter_contract.rs`. | **A** (Owner approved recommendations, 2026-12-29) |
| **D-S06-4** | Automated CLI snippet & `configs/*.toml` validation (`PRG-03`) | **A:** Add a unit test in `cs-cli/src/config/boundary_tests.rs` that (1) loads every `configs/*.toml` via `AppConfig::from_file` (or TOML parser) and (2) extracts documented `cargo run ... -p cs-cli --bin cs -- ...` / `./target/release/cs ...` command invocations from `README.md`, `configs/README.md`, `docs/execution_paths.md`, and `docs/ARCHITECTURE_AND_RUN_SPEC.md` and parses them with `Cli::try_parse_from`.<br>**B:** Rely solely on `execution_paths_spec.rs` file-path checks and existing `reference.toml` / `demo_smoke` tests. | **A** — Directly implements `PRG-03`'s principle ("Documentation that can be executed should be tested") and `clean-design` R7 + R12. | **A** (Owner approved recommendations, 2026-12-29) |

---

## 2. Finding Provenance & Phase 0 Discovery

Every claim below was verified read-only against `refactor/nothing-stale` (`643cb22`).

### Provenance

| Finding | Source Report | Severity | Live Status at `643cb22` |
|---|---|---|---|
| `PRG-03` | [`06-program-library-examples-and-python.md`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md) | High | **Live** (`examples/configs/` was already deleted in S05; `README.md` & `configs/README.md` still stale) |
| `APP-05` | [`05-application-layer-usecases-and-data-adapters.md`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md) | Medium | **Live** (`docs/execution_paths.md`, `docs/adr/0002*`, `docs/adr/0011*`, `cs-backtest/tests/execution_paths_spec.rs`) |
| `LAY-16` | [`01-workspace-layout-and-crate-architecture.md`](../../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md) | Medium | **Live** (`README.md`, `CONSTRAINTS.md`, `configs/README.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/run_contract.md`, `docs/adr/0002*`) |

### Verified `file:line` Inventory

1. **`README.md` (172 lines):**
   - `:27` — `"8 spread types: calendar spreads, straddles (long/short), iron butterflies, calendar straddles, strangles, butterflies, condors, iron condors"` → `cs backtest --spread` has **7** values (`calendar`, `iron-butterfly`, `long-iron-butterfly`, `straddle`, `short-straddle`, `calendar-straddle`, `post-earnings-straddle`); `StructureKind` has **9** structures (`Straddle`, `Strangle`, `Butterfly`, `IronButterfly`, `Condor`, `IronCondor`, `Vertical`, `Calendar`, `CalendarStraddle`), exposed across `cs backtest` and multi-vehicle `cs matrix`.
   - `:28` — `"Campaign system for declarative multi-symbol trade scheduling (daily, weekly, monthly entry policies)"` → **retired** in `one-execution-path` S01 (`cs campaign` and `cs-backtest/src/campaign/` no longer exist). Replace with live multi-vehicle `cs matrix` and Stage 1–3 (`evaluate`, `risk-sweep`, `allocate`) workflows.
   - `:53-64` — `"Full Usage Example"` uses `cargo run --release -- backtest` (fails with ambiguous binary) and cites `finq-rs` instead of `finq-sdk`. Must use `cargo run --release -p cs-cli --bin cs -- backtest ...` (note: `--timing-strategy PreEarnings` is valid via `#[value(alias = "PreEarnings")]`, or use canonical `pre-earnings`).
   - `:66-76` — `"Architecture"` tree lists only 6 crates (`cs-analytics`, `cs-investment-math`, `cs-domain`, `cs-backtest`, `cs-cli`, `cs-python`). Workspace `Cargo.toml` has **15 members**:
     `cs-analytics`, `cs-investment-math`, `cs-domain`, `cs-data`, `cs-data-finq`, `cs-data-ib`, `cs-data-earnings`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-app`, `cs-cli`, `cs-python`.
   - `:164-168` — `"Test organization"`:
     - `:165` cites `"76 inline test modules"` (actual: 147 files with `#[cfg(test)]` under `cs-*/src`). Drop volatile count per `D-S06-2`.
     - `:166` lists only `cs-backtest/tests/` (actual integration test dirs: `cs-analytics/tests/`, `cs-backtest/tests/`, `cs-cli/tests/`, `cs-data-finq/tests/`, `cs-data-ib/tests/`, `cs-position/tests/`).
     - `:168` cites `cs-domain/examples/` (**does not exist**). Live library examples live in `cs-app/examples/` (`run_backtest.rs`, `run_matrix_and_evaluate.rs`) and `cs-pricing/examples/` (`price_and_greeks.rs`).

2. **`CONSTRAINTS.md` (116 lines):**
   - `:20` — `experimental-cli` description still lists `analyze`, `price`, `earnings-analysis` (deleted in S01; only `atm-iv` and `pricing-study` remain behind `experimental-cli`).
   - `:35` — `Public API purity violations in cs-domain` says `0 (92 files clean today)` (live `cs-domain/src/**/*.rs` count is `87`; drop volatile file count per `D-S06-2`).
   - `:43` — `Source lines | 61,442` (live `git ls-files '*.rs' | xargs cat | wc -l` is **86,913**; update to post-S06 tracked count and update note from `10 crates` to `15 crates`).
   - `:116` — `"Coverage can be revisited now that the test baseline is stable (652 pass, 0 fail)."` → remove stale `(652 pass, 0 fail)` parenthetical.

3. **`configs/README.md` (289 lines):**
   - Live `configs/` contains **only** `configs/demo.toml`, `configs/reference.toml`, and `configs/README.md`.
   - `:11-125` — Quick Start, Available Configs, Overriding Config Values, and Creating Custom Configs reference **7 nonexistent files**: `short_straddle_iv_filtered.toml`, `short_iron_butterfly_iv_filtered.toml`, `iron_butterfly_delta.toml`, `calendar_delta.toml`, `straddle_1m_before_15d_cap1b_hedged.toml`, `straddle_1m_before_15d_cap1b.toml`, `straddle_with_costs.toml`.
   - Rewrite Quick Start, Available Configs, Overriding, and Creating Custom Configs around the two real files (`configs/demo.toml` and `configs/reference.toml`) using `cargo run --release -p cs-cli --bin cs -- backtest ...` (and `--no-default-features` for demo). Keep the accurate `Config File Structure` and `Filters and rules` reference sections (`:150-289`, verifying every key matches live `AppConfig`).

4. **`docs/execution_paths.md` (105 lines):**
   - `:7` — `--conf configs/defaults.toml` (**does not exist**; use `configs/reference.toml`).
   - `:24` — `cs-backtest/src/backtest_use_case.rs::BacktestUseCase::execute` and `execute_with_strategy` (**stale**; live path is `cs-backtest/src/engine/backtest_use_case/mod.rs::BacktestUseCase::execute`, which calls `execute_structured_vehicles` in `cs-backtest/src/engine/matrix/mod.rs`).
   - `:25` — `cs-backtest/src/trade_strategy.rs` + `cs-backtest/src/execution/*` + `cs-backtest/src/rules/evaluator.rs` (**all three do not exist**). Live path: `cs-backtest/src/engine/matrix/{mod.rs,event_execution.rs}` + `cs-backtest/src/engine/runner/{mod.rs,entry_pricing.rs,rules.rs}` + `cs-strategy/src/rules/evaluator.rs` + `cs-pricing/src/composite_pricer.rs` + `cs-position/src/hedging/engine.rs`.
   - `:41-74` inventory table:
     - Stale/nonexistent paths: `cs-backtest/src/backtest_use_case.rs`, `cs-backtest/src/trade_strategy.rs`, `cs-backtest/src/execution/*`, `cs-backtest/src/rules/evaluator.rs`, `cs-backtest/src/trade_executor_factory.rs`, `cs-backtest/src/atm_iv_use_case.rs` (moved to `cs-studies/src/atm_iv_use_case.rs`), `cs-backtest/src/minute_aligned_iv_use_case.rs` (moved to `cs-studies/src/minute_aligned_iv_use_case.rs`), `cs-cli/src/commands/{analyze.rs,price.rs,earnings.rs}` (deleted in S01), `cs-backtest/src/lib.rs` legacy pricer files `{straddle_pricer.rs,iron_butterfly_pricer.rs,calendar_straddle_pricer.rs}` (already deleted).
     - Missing live production commands: `matrix` (`cs-cli/src/commands/matrix.rs`, `cs-app/src/run.rs::run_matrix`), `evaluate`, `risk-sweep`, `allocate` (`cs-cli/src/commands/investment.rs`, `cs-backtest/src/investment/*`), and live experimental command `pricing-study` (`cs-cli/src/commands/pricing_study.rs`, `cs-studies/src/pricing_study.rs`).
     - Update the `Dead/misleading paths` section so it accurately reflects live status (no remaining dead legacy pricer files; keep the `dead` classification and `remove`/`quarantine` legend required by `execution_paths_spec.rs`).
     - Historical `DAL-153 removals` section: keep clearly marked as historical removals (non-backticked or inside a clearly fenced/headed historical section excluded from the live-path check, or rewrite without stale backticked paths so the parser needs minimal special cases).

5. **`docs/ARCHITECTURE_AND_RUN_SPEC.md` (163 lines):**
   - `:11` — `-c configs/defaults.toml` → `--conf configs/reference.toml`.
   - `:28` & `:121` — `cs-backtest/src/engine/backtest_use_case.rs` → `cs-backtest/src/engine/backtest_use_case/mod.rs` (and `cs-backtest/src/engine/backtest_use_case/results.rs` for `BacktestResult`).
   - `:62` & `:65` — `cs-backtest/src/backtest_use_case.rs` → `cs-backtest/src/engine/backtest_use_case/mod.rs` (and `BacktestUseCase::execute` routes via `execute_structured_vehicles` in `cs-backtest/src/engine/matrix/mod.rs`, not `execute_with_strategy`).
   - `:91` — `--data-source`: add `demo` alongside `finq | ib` (`finq | ib | demo`, default `finq`).
   - Preserve all required headings (`Canonical Entrypoint`, `Run Lifecycle`, `Invariants`) and avoid all retired symbols checked by `cs-backtest/tests/run_contract_spec.rs`.

6. **`docs/run_contract.md` (59 lines):**
   - `:8` — `cs-backtest/src/engine/backtest_use_case.rs` → `cs-backtest/src/engine/backtest_use_case/results.rs` (`BacktestResult<StructuredTradeResult>`).

7. **`docs/adr/0002-demo-is-first-class.md` (84 lines):**
   - `:21` — `cs-domain/src/infrastructure/demo_repos.rs` → `cs-data/src/demo_repos.rs`.
   - `:23-28` — Update "Current state" bullets to note that `cs-cli/tests/demo_smoke.rs` now enforces the demo command and `fixtures/demo_golden.txt` pins its output.
   - `:41` — Update demo command to match `scripts/demo_command.sh`:
     `cargo run --release --no-default-features -p cs-cli --bin cs -- backtest --data-source demo --no-system-config --conf configs/demo.toml --start 2024-08-14 --end 2024-08-28`.

8. **`docs/adr/0011-repository-adapters-implement-chain-methods-explicitly.md` (32 lines) (`D-S06-3 = A`):**
   - `:27` — `cs-domain/tests/within_adapter_contract.rs` → `cs-data-finq/tests/within_adapter_contract.rs` (with brief note that it moved during `vendor-boundary`).

9. **`cs-backtest/tests/execution_paths_spec.rs` (46 lines):**
   - Currently only checks 8 substring keywords in `docs/execution_paths.md`.
   - Strengthen to parse backticked repo-relative paths (`cs-*`, `configs/`, `docs/`, `fixtures/`, `scripts/`) and assert every referenced path exists on disk (`Path::exists()`).

---

## 3. Design (`clean-design`)

1. **Modules:**
   - `cs-backtest/tests/execution_paths_spec.rs`: single job — verify that required architecture/execution-path docs exist, contain required contract sections, and reference only existing repository paths (R10).
   - `cs-cli/src/config/boundary_tests.rs` (`D-S06-4 = A`): single job — verify CLI config boundary invariants, load every `configs/*.toml`, and parse documented `cs` CLI invocations with `Cli::try_parse_from` (R10).
   - Documentation files (`README.md`, `CONSTRAINTS.md`, `configs/README.md`, `docs/execution_paths.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/run_contract.md`, `docs/adr/0002-demo-is-first-class.md`, `docs/adr/0011-repository-adapters-implement-chain-methods-explicitly.md`): truthful documentation of the live 15-crate workspace (R3, R10).
2. **Boundaries and dependency direction:**
   - Zero changes to `Cargo.toml` dependencies or production crate boundaries (R4).
   - `execution_paths_spec.rs` is a dev-only integration test in `cs-backtest` reading repo files via `CARGO_MANIFEST_DIR`.
   - `boundary_tests.rs` is an existing `#[cfg(test)]` module inside `cs-cli` with direct access to `crate::cli::Cli` and `crate::config::AppConfig` (R4).
3. **Interfaces:**
   - Zero new or changed production public interfaces (R5, R7, R8, R11).
   - Test helpers in `execution_paths_spec.rs` (`extract_repo_paths`, `expand_braces`, `assert_repo_paths_exist`) stay private to that test binary (R11).
4. **Error handling:**
   - Both test guards fail closed with an explicit list of every missing path, unparseable TOML file, or invalid CLI command (including source doc filename and line number) — no silent skips (R6, R12).
   - Every doc path check asserts at least one path was extracted per audited file so a broken parser cannot vacuously pass (R12).
5. **Reuse and removal:**
   - Searched `cs-backtest/tests/` (`execution_paths_spec.rs`, `run_contract_spec.rs`) and `cs-cli/tests/` (`canonical_help.rs`, `demo_smoke.rs`, `config_layering.rs`).
   - Reuse existing `cs-backtest/tests/execution_paths_spec.rs` and `cs-cli/src/config/boundary_tests.rs` instead of creating parallel doc-guard test crates (R1, R2).
   - Remove all references to deleted files, retired commands (`campaign`, `price`, `analyze`, `earnings-analysis`), and nonexistent configs from the synced docs (R2).
6. **Tests and checks:**
   - **Red phase:** Strengthen `cs-backtest/tests/execution_paths_spec.rs` and `cs-cli/src/config/boundary_tests.rs` **before** editing any markdown files; run both tests and record exact failures on the live stale paths (`configs/defaults.toml`, `cs-backtest/src/trade_strategy.rs`, `cs-domain/examples/`, `configs/short_straddle_iv_filtered.toml`, `cargo run --release -- backtest`, etc.).
   - **Green phase:** Sync docs, re-run targeted tests, verify zero broken relative markdown links, and run `CARGO_LOCKED=1 CHECK_BASE=643cb22 bash scripts/check.sh full` plus all 4 reference runs (R12).

---

## 4. Implementation Plan (Logical Steps)

### Step 1 — Red Phase: Strengthen Automated Doc-Path & CLI-Doc Guards

1. **`cs-backtest/tests/execution_paths_spec.rs`:**
   - Keep `execution_paths_doc_exists_and_has_required_sections` intact.
   - Add `documented_repo_paths_exist_on_disk` test:
     - Scans `docs/execution_paths.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/run_contract.md`, `README.md`, and `configs/README.md` (`D-S06-1 = A`).
     - Stops scanning a file at any `## Historical` / `## DAL-153 removals` heading (so historical removal logs do not false-positive) and skips fenced code blocks except when extracting `--conf <path>` flags if desired (backticked inline code spans `` `...` `` outside fenced blocks are the primary target).
     - Extracts tokens starting with a known repo root prefix (`cs-`, `configs/`, `docs/`, `fixtures/`, `scripts/`) containing `/` and not containing spaces or URL schemes.
     - Strips `::...` Rust symbol suffixes, expands single-level `{a,b,c}` brace groups, strips trailing `/*` (checking that the parent directory exists and is a directory), and asserts `repo_root.join(path).exists()`.
     - Asserts `checked_count > 0` per file (fail-closed against broken parsing).
   - Run `cargo test -p cs-backtest --test execution_paths_spec` and record the exact failing paths.
2. **`cs-cli/src/config/boundary_tests.rs` (`D-S06-4 = A`):**
   - Add `all_committed_configs_load_cleanly`: enumerates `configs/*.toml` (asserting non-empty) and loads each through `AppConfig::from_file`.
   - Add `documented_cli_commands_parse_cleanly`: extracts `bash` fenced command invocations containing `-p cs-cli --bin cs --` or `./target/release/cs ` (or `cargo run --release -- backtest` to catch the broken `PRG-03` README form!) from `README.md`, `configs/README.md`, `docs/execution_paths.md`, and `docs/ARCHITECTURE_AND_RUN_SPEC.md`, joins `\`-continued lines, verifies no `cargo run ... -- backtest` omits `-p cs-cli`, and parses the `cs` argv slice with `Cli::try_parse_from` (asserting at least 4 commands parsed).
   - Run `cargo test -p cs-cli boundary_tests` and record exact red-phase failures.

### Step 2 — Sync `README.md` & `configs/README.md` (`PRG-03`, `LAY-16`)

1. **`README.md`:**
   - Update `Strategies` bullet to reflect the live 7 canonical `cs backtest --spread` types and 9 `StructureKind` payoff structures across `cs backtest` and multi-vehicle `cs matrix`, plus Stage 1–3 (`evaluate`, `risk-sweep`, `allocate`) workflows (removing retired campaign system).
   - Fix `Full Usage Example` to use `cargo run --release -p cs-cli --bin cs -- backtest ...` (and reference `finq-sdk` / `earnings-rs`).
   - Update `Architecture` tree to list all **15 workspace crates** grouped clearly (analytics/math, domain, data & vendor adapters, pricing/strategy/position/studies, backtest, app composition root, CLI & Python).
   - Update `Testing` section: remove volatile `"76 inline test modules"` count (per `D-S06-2`), list actual integration test directories, and replace `cs-domain/examples/` with `cs-app/examples/` and `cs-pricing/examples/`.
2. **`configs/README.md`:**
   - Remove all references to the 7 nonexistent `.toml` files (`short_straddle_iv_filtered.toml`, `short_iron_butterfly_iv_filtered.toml`, `iron_butterfly_delta.toml`, `calendar_delta.toml`, `straddle_1m_before_15d_cap1b*.toml`, `straddle_with_costs.toml`).
   - Document the two real committed configs: `configs/demo.toml` (hermetic NVDA demo matching `scripts/demo_command.sh`) and `configs/reference.toml` (ADR-backed reference config), with valid `cargo run --release -p cs-cli --bin cs -- backtest ...` override and custom-config examples.
   - Keep and verify the `Config File Structure` and `Filters and rules` sections against live `AppConfig`.

### Step 3 — Sync `docs/execution_paths.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/run_contract.md`, and ADRs (`APP-05`, `LAY-16`)

1. **`docs/execution_paths.md`:**
   - Fix canonical command `--conf configs/reference.toml` (replacing nonexistent `configs/defaults.toml`).
   - Rewrite `What runs for canonical cs backtest` to match the live call chain (`cs-cli/src/main.rs`, `cs-cli/src/commands/backtest.rs`, `cs-cli/src/config/builder.rs`, `cs-app/src/use_case_factory.rs`, `cs-backtest/src/engine/backtest_use_case/mod.rs`, `cs-backtest/src/engine/matrix/{mod.rs,event_execution.rs}`, `cs-backtest/src/engine/runner/{mod.rs,entry_pricing.rs,rules.rs}`, `cs-strategy/src/rules/evaluator.rs`, `cs-cli/src/output/backtest.rs`).
   - Rewrite the `Module/function classification inventory` table so every path exists on disk:
     - Include all live canonical commands (`backtest`, `matrix`, `evaluate`, `risk-sweep`, `allocate`) and their `cs-cli` / `cs-app` / `cs-backtest` owners.
     - Update `experimental` entries to `cs-cli/src/commands/{atm_iv.rs,pricing_study.rs}` and `cs-studies/src/{atm_iv_use_case.rs,minute_aligned_iv_use_case.rs,pricing_study.rs}`.
     - Remove nonexistent `trade_strategy.rs`, `execution/*`, `rules/evaluator.rs`, `trade_executor_factory.rs`, deleted CLI stubs `{analyze.rs,price.rs,earnings.rs}`, and deleted legacy pricer files.
     - Preserve the classification legend (`production`, `test-support`, `benchmark`, `experimental`, `dead`) and `remove`/`quarantine` status section so `execution_paths_doc_exists_and_has_required_sections` remains truthful and green.
2. **`docs/ARCHITECTURE_AND_RUN_SPEC.md`:**
   - Replace `-c configs/defaults.toml` with `--conf configs/reference.toml`.
   - Replace `cs-backtest/src/backtest_use_case.rs` and `cs-backtest/src/engine/backtest_use_case.rs` with `cs-backtest/src/engine/backtest_use_case/mod.rs` (and `results.rs` for `BacktestResult`), and update `execute_with_strategy` → `execute_structured_vehicles` (`cs-backtest/src/engine/matrix/mod.rs`).
   - Update `--data-source` list to `finq | ib | demo`.
   - Verify `cs-backtest/tests/run_contract_spec.rs` passes without modifying its retired-symbol assertions.
3. **`docs/run_contract.md`:**
   - Update `cs-backtest/src/engine/backtest_use_case.rs` → `cs-backtest/src/engine/backtest_use_case/results.rs`.
4. **`docs/adr/0002-demo-is-first-class.md` and `docs/adr/0011-repository-adapters-implement-chain-methods-explicitly.md` (`D-S06-3 = A`):**
   - Update `cs-domain/src/infrastructure/demo_repos.rs` → `cs-data/src/demo_repos.rs`, update demo dates/command to match `scripts/demo_command.sh` (`2024-08-14`–`2024-08-28`, `--data-source demo --no-system-config`), and note `cs-cli/tests/demo_smoke.rs` + `fixtures/demo_golden.txt`.
   - In ADR-0011, update `cs-domain/tests/within_adapter_contract.rs` → `cs-data-finq/tests/within_adapter_contract.rs` with a brief move note.

### Step 4 — Sync `CONSTRAINTS.md` (`LAY-16`) & Update Initiative Tracking Docs

1. **`CONSTRAINTS.md`:**
   - Update `experimental-cli` command list on line 20 (`atm-iv`, `pricing-study`).
   - Drop volatile `cs-domain` file count (`92 files clean today` → `0`) per `D-S06-2`.
   - Measure `git ls-files '*.rs' | xargs cat | wc -l` after Step 1 test additions and update `Source lines` and its note (`15 crates`).
   - Remove stale `(652 pass, 0 fail)` parenthetical on line 116.
2. **Update initiative docs (uncommitted, keeping folder in `work/active/` until `commit`):**
   - Update `S06-docs-sync-and-path-checks.md`, `STATUS.md`, `README.md`, and `audits/AUDIT-nothing-stale.md` (`PRG-03`, `APP-05`, `LAY-16`, plus note `s01` and `s06` obs. 3 already done in S04) to `Implemented (uncommitted, awaiting validation)`.
   - **Note for `commit` (not `implement`):** After `validate` passes and the owner approves `commit`, the Committer archives `work/active/2026-12-26-01-cleanup-06-nothing-stale/` → `work/archived/2026-12-26-01-cleanup-06-nothing-stale/`, updates `work/README.md`, `work/specs/SPEC-nothing-stale.md`, `work/specs/PROGRAM-review-remediation.md`, `work/review/2026-12-26/01-cleanup/REVIEW-POINTS.md` (`PRG-03`, `APP-05`, `LAY-16` → `Done`), and repairs all relative links pointing to `active/2026-12-26-01-cleanup-06-nothing-stale/`.

---

## 5. Strict Scope Boundaries & Non-Goals

- **No Rust production code changes** in any crate (`src/` outside `#[cfg(test)]`).
- **No weakening** of `CONSTRAINTS.md` limits, `scripts/check.sh`, `cs-backtest/tests/run_contract_spec.rs`, or `scripts/warning_baseline.json`.
- **No touching** `cs-backtest/src/investment/` or Initiative 07 (`07-sizing-and-allocation-architecture`) design work.
- **No archiving** `work/active/2026-12-26-01-cleanup-06-nothing-stale/` during `implement` — archiving happens in the final `commit` step after `validate` passes and the owner approves commit.
- **Do not rewrite** historical `Context` sections of unrelated ADRs (`0001`, `0005`, `0007`) or `docs/architecture/domain-migration-checklist.md`.

---

## 6. Verification & Parity Checklist

1. **Red-phase checks (before doc edits):**
   - `cargo test -p cs-backtest --test execution_paths_spec` — must fail listing the stale paths in `docs/execution_paths.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/run_contract.md`, `README.md`, and `configs/README.md`.
   - `cargo test -p cs-cli boundary_tests` — must fail on `README.md`'s `cargo run --release -- backtest` and/or `configs/README.md`'s nonexistent configs.
2. **Targeted green-phase tests:**
   - `cargo test -p cs-backtest --test execution_paths_spec --test run_contract_spec`
   - `cargo test -p cs-cli --test canonical_help --test demo_smoke`
   - `cargo test -p cs-cli --features experimental-cli --test canonical_help --test config_layering`
   - `cargo test -p cs-cli boundary_tests`
3. **Markdown relative-link check:**
   - Automated check verifying zero broken relative links across `README.md`, `CONSTRAINTS.md`, `configs/README.md`, `docs/**/*.md`, and `work/active/2026-12-26-01-cleanup-06-nothing-stale/**/*.md`.
4. **Full quality gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=643cb22 bash scripts/check.sh full`
5. **Reference runs (`CONSTRAINTS.md`):**
   - Expected numbers to move: **None** (exact equality on all 4 reference runs: Demo, Reference config, Attribution sticky-strike, Matrix all default vehicles).

---

## 7. Implementation Report

**Implementer:** Claude Sonnet 5.6, 2026-12-29. `HEAD` is `643cb22`, the base commit. All changes are uncommitted; nothing was staged.

### Red phase (guards added, no document edited yet)

`cargo test -p cs-backtest --test execution_paths_spec`: `documented_repo_paths_exist_on_disk` FAILED with `missing paths:`

- `docs/execution_paths.md`: `configs/defaults.toml`, `cs-backtest/src/{backtest_use_case.rs,trade_strategy.rs,execution/*,rules/evaluator.rs,trade_executor_factory.rs,atm_iv_use_case.rs,minute_aligned_iv_use_case.rs}`, `cs-cli/src/commands/{analyze.rs,price.rs,earnings.rs}`
- `docs/ARCHITECTURE_AND_RUN_SPEC.md`: `configs/defaults.toml`, `cs-backtest/src/engine/backtest_use_case.rs`, `cs-backtest/src/backtest_use_case.rs`
- `docs/run_contract.md`: `cs-backtest/src/engine/backtest_use_case.rs`
- `README.md`: `cs-domain/examples/`
- `configs/README.md`: `configs/{short_straddle_iv_filtered,short_iron_butterfly_iv_filtered,iron_butterfly_delta,calendar_delta}.toml`

`cargo test -p cs-cli boundary_tests`: `documented_cli_commands_parse_cleanly` FAILED with `README.md: ambiguous binary: cargo run --release -- backtest --start 2025-01-01 ...`. `all_committed_configs_load_cleanly` passed from the start (both committed configs were already valid); it is a guard, not a fix.

### Files modified by step

1. Guards: `cs-backtest/tests/execution_paths_spec.rs`, `cs-cli/src/config/boundary_tests.rs`.
2. `README.md`, `configs/README.md`.
3. `docs/execution_paths.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/run_contract.md`, ADR `0002`, ADR `0011`.
4. `CONSTRAINTS.md` (source lines now 87,055), and the initiative `README.md`, `STATUS.md`, audit, S06 card and this plan.

### Verification

- `execution_paths_spec` 2 passed; `run_contract_spec` 4 passed; `boundary_tests` 6 passed.
- `canonical_help` + `demo_smoke`: passed. `canonical_help` + `config_layering` with `experimental-cli`: passed.
- `CARGO_LOCKED=1 CHECK_BASE=643cb22 bash scripts/check.sh full`: exit 0 (`library_examples: ok`, `guard: ok`).
- Relative links: 145 checked in 42 files. One "broken" hit is the literal placeholder `(...)` in `S05-plan.md`, which this session did not write.
- Documented commands run end to end, all exit 0: the three `configs/README.md` `reference.toml` commands (2 trades each), the copied custom config, and the README full usage example (789 trades, after the fix below). The demo command ran as reference run "Demo".
- Reference runs, before and after: Demo (`Total P&L $-99.00`), Reference config, Attribution sticky-strike (tables and `jq` totals) and Matrix are all exactly equal.

### Significant-result entries

None.

### Checks not run

None.

### Deviations / out-of-scope observations

- The plan names `AppConfig::from_file`, which does not exist. The config test uses the real loader, `load_config_with_system(None, ..)` followed by `to_backtest_config()`.
- The README full usage example parsed but failed when run (`--target-delta has no effect with ATM selection`). Added `--selection delta`. The parse guard cannot catch this kind of error.
- `docs/execution_paths.md`: the historical section is now headed `## Historical: DAL-153 removals`, so the path check needs only one stop rule.
- The path check does not read ADRs (not in `D-S06-1`), and checks fenced blocks only for words starting with `configs/`.
- `configs/demo.toml` has a usage comment without `--bin cs`; not changed.

---

## 8. Validation Report

- **Validator:** Gemini Neon (Medium) — 2026-12-29
- **Verdict:** **PASS** (awaiting owner commit approval)
- **Git state verified:** Branch `refactor/nothing-stale`, `HEAD` = `643cb22fcf72a90f48f7ad57af01a3936d3c1a4f` (matches `Base Commit`), 14 modified files + 1 untracked (`S06-plan.md`), zero staged or committed changes.

### Audit Checklist

| Area | Result | Evidence |
|---|---|---|
| **Owner Decisions (`D-S06-1`–`D-S06-4`)** | Pass | `D-S06-1 = A` (`execution_paths_spec.rs:48-125` checks all 5 docs with `::` stripping, `{a,b}` expansion, `/*` dir checks, and `configs/` in fenced blocks); `D-S06-2 = A` (volatile counts dropped from `README.md` & `CONSTRAINTS.md`, `Source lines` updated to `87,055`, `experimental-cli` list updated to `atm-iv`, `pricing-study`); `D-S06-3 = A` (ADRs `0002` and `0011` updated with live paths, dates, and move/status notes); `D-S06-4 = A` (`boundary_tests.rs:272-327` loads all `configs/*.toml` and parses documented CLI commands). |
| **Spec Rules (`SPEC-nothing-stale.md` R6)** | Pass | All 6 named docs + `docs/run_contract.md` + ADR `0011` match the live 15-crate workspace, CLI surface, and on-disk paths; `execution_paths_spec.rs` fails closed on path drift. |
| **Guards & Tests** | Pass | Zero new `#[ignore]`, `#[allow(..)]`, stubs, or weakened assertions; `scripts/check.sh guard` = `ok`; both new guards assert non-empty extraction (`!paths.is_empty()`, `parsed >= 4`). |
| **Scope** | Pass | Zero production Rust code changes; only test files (`execution_paths_spec.rs`, `boundary_tests.rs`) and docs touched; initiative remains in `work/active/` pending `commit`. |
| **Parity & Reference Runs** | Pass | Zero production logic changed; all 4 reference runs match baseline identically. |
| **Significant Results** | Pass | None (no numbers moved, no pre-existing result-invalidating bug discovered). |
| **Initiative Docs & Relative Links** | Pass | `README.md`, `STATUS.md`, `AUDIT-nothing-stale.md`, `S06-docs-sync-and-path-checks.md`, and `S06-plan.md` are consistent; independent link checker verified 145 relative links across 42 files with 0 broken links in S06 scope (only pre-existing literal `(...)` in `S05-plan.md:302`). |

### `clean-design` Checklist

| Rule | Answer | Evidence |
|---|---|---|
| R1 | **yes** | `rg -n "referenced_paths\|expand_braces\|PATH_CHECKED_DOCS\|all_committed_configs_load_cleanly\|documented_cli_commands_parse_cleanly" cs-*` returns only `cs-backtest/tests/execution_paths_spec.rs:48-112` and `cs-cli/src/config/boundary_tests.rs:273-327`; `all_committed_configs_load_cleanly` reuses `load_config_with_system` and `to_backtest_config`. |
| R2 | **yes** | Stale paths, retired commands (`campaign`, `analyze`, `price`, `earnings-analysis`), and 7 nonexistent configs removed from `README.md:27-76,176-179`, `configs/README.md:3-62`, `docs/execution_paths.md:7-94`, `docs/ARCHITECTURE_AND_RUN_SPEC.md:11-121`, `docs/run_contract.md:8`, `CONSTRAINTS.md:20-116`, and ADRs `0002`/`0011`. |
| R3 | **n/a** | No CLI/binding/script/notebook entry points modified (test and doc edits only). |
| R4 | **yes** | Zero `Cargo.toml` changes; `cs-backtest/tests/execution_paths_spec.rs:1` uses only `std::path::Path`; `cs-cli/src/config/boundary_tests.rs:19-20` imports internal `crate::cli_args::CliOverrides` and `crate::config::app::load_config_with_system`. |
| R5 | **n/a** | No new or changed domain/production types. |
| R6 | **yes** | Both guards collect every failure with source doc and path/command context (`execution_paths_spec.rs:108-124`, `boundary_tests.rs:279-283,309-326`) and fail loudly with no silent skips. |
| R7 | **yes** | Every documented CLI example in `README.md:56-65` and `configs/README.md:17-62` parses via `Cli::try_parse_from` and runs end-to-end with exit 0. |
| R8 | **n/a** | No trait or interface modified. |
| R9 | **yes** | `all_committed_configs_load_cleanly` (`boundary_tests.rs:274-284`) enumerates `configs/*.toml` dynamically; `documented_repo_paths_exist_on_disk` (`execution_paths_spec.rs:106-125`) checks every extracted path in all 5 audited docs. |
| R10 | **yes** | `cs-backtest/tests/execution_paths_spec.rs` verifies execution-path/architecture doc sections and on-disk path existence; `cs-cli/src/config/boundary_tests.rs` verifies CLI config boundaries, committed configs, and documented CLI invocations. |
| R11 | **yes** | Zero new public items or dependencies; `PATH_CHECKED_DOCS`, `referenced_paths`, `expand_braces` (`execution_paths_spec.rs:48-103`), and `repo_root` (`boundary_tests.rs:268-270`) are private helpers called directly by the new tests. |
| R12 | **yes** | Both guards failed in red phase before doc updates (recorded in §7), and both fail closed on empty extraction (`execution_paths_spec.rs:113`, `boundary_tests.rs:279,325`). |

### Independent Verification Re-Run

1. **Targeted tests:**
   - `cargo test --locked -p cs-backtest --test execution_paths_spec --test run_contract_spec`: `2 passed` + `4 passed`, 0 failed.
   - `cargo test --locked -p cs-cli --test canonical_help --test demo_smoke`: `1 passed` + `3 passed`, 0 failed.
   - `cargo test --locked -p cs-cli --features experimental-cli --test canonical_help --test config_layering`: `3 passed` + `1 passed`, 0 failed.
   - `cargo test --locked -p cs-cli boundary_tests`: `6 passed`, 0 failed.
2. **Full quality gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=643cb22 bash scripts/check.sh full`: exit 0 (`workspace test totals: 43 suites, 890 passed, 0 failed, 14 ignored (ceiling 15)`, `87 files outside infrastructure/ checked: clean`, `library_examples: ok`, `guard: ok`).
3. **Source line count & relative links:**
   - `git ls-files '*.rs' | xargs cat | wc -l`: `87055` (matches `CONSTRAINTS.md:43` exactly).
   - Relative links across `README.md`, `CONSTRAINTS.md`, `configs/README.md`, `docs/**/*.md`, and `work/active/2026-12-26-01-cleanup-06-nothing-stale/**/*.md`: 145 checked across 42 files, 0 broken in S06 scope.
4. **Documented CLI examples end-to-end:**
   - `configs/README.md` #1 (`reference.toml`, GOOGL,TSLA): exit 0, 2 trades, Total P&L `$-24.00`.
   - `configs/README.md` #2 (`--spread iron-butterfly --wing-width 15`): exit 0, 2 trades, Total P&L `$432.00`.
   - `configs/README.md` #3 (`--spread calendar --option-type put --min-short-dte 7 --max-short-dte 21`): exit 0, 2 trades, Total P&L `$31.00`.
   - `README.md` Full Usage Example (`--selection delta --target-delta 0.50`): exit 0, 789 trades, Total P&L `$2538.77`.
5. **Reference runs (`CONSTRAINTS.md`):**
   - **Demo (`bash scripts/demo_command.sh`):** exit 0; `Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return (simple) -6.45%`. Exact match.
   - **Reference config:** exit 0; `Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Total P&L (with hedge) $66.55`, `Mean Return (simple) -11.00%`. Exact match.
   - **Attribution, sticky strike:** exit 0; `Total P&L (with hedge) $60.82`; `jq` totals `{"total_gamma_pnl": -25.5, "total_gross_delta_pnl": 103.8, "total_hedge_delta_pnl": 0, "total_net_delta_pnl": 103.8, "total_theta_pnl": 2597.98, "total_unexplained": -1571.79, "total_vega_pnl": -1043.66}`. Exact match.
   - **Matrix, all default vehicles:** exit 0; `Opportunities: 99 | Executed: 91 | Dropped: 8` across all 11 default vehicles (`straddle-long $-3034.08`, `calendar-call $66.55`, `calendar-straddle $1036.34`, etc.). Exact match.

### Disposition of Implementer Deviations

1. **`load_config_with_system` + `to_backtest_config` instead of nonexistent `AppConfig::from_file`:** Accepted — exercises the real CLI config loader and validation path.
2. **Added `--selection delta` to `README.md` Full Usage Example:** Accepted — required for the example to actually run (`--target-delta` is rejected under default ATM selection); verified end-to-end (789 trades, exit 0) per `clean-design` R7.
3. **Renamed historical heading in `docs/execution_paths.md` to `## Historical: DAL-153 removals`:** Accepted — gives `referenced_paths` a single clean stop rule.
4. **Path check scope (skips ADRs, checks fenced blocks for `configs/`):** Accepted — matches `D-S06-1 = A`.
5. **`configs/demo.toml` usage comment omits `--bin cs`:** Accepted — `cs-cli` has only one binary (`cs`) since `PRG-06`, so the comment command is valid as written; no provisional note needed.

### Checks Still Not Run

None.

### Provisional Review Notes Logged

None.
