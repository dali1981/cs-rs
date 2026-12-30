# S05 Plan: Notebooks Cleanup (Owner Granularity Gate) & Root Clutter Consolidation

- **Session Card:** [`S05-notebooks-and-root-clutter.md`](S05-notebooks-and-root-clutter.md)
- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R5)
- **State:** `Committed`
- **Target Branch:** `refactor/nothing-stale`
- **Base Commit:** `60b9a7dd201a175d2b8b9367ec3808fc3da2ae0e`
- **Numbers Move:** None (S05 touches Python notebooks, notebook docs, root layout, and `scripts/check_arch.sh` notebook checks; Rust crates are untouched).
- **Pre-existing Planner Doc Edits (Step 1.2, committed with S05):**
  - [`work/review/2026-12-29/python-research-backtest-api.md`](../../../review/2026-12-29/python-research-backtest-api.md) (calendar/sequence roadmap note for Initiative 8: Granular Python Research & Backtest API, scheduled immediately after Initiative 7)
  - [`work/specs/PROGRAM-review-remediation.md`](../../../specs/PROGRAM-review-remediation.md) (added `Queued After Initiative #7` roadmap anchor linking to that note)
- **Roles:**
  - **Planner:** Gemini Neon (Medium) — 2026-12-29
  - **Implementer:** Claude Sonnet 5.6 (Claude Code), 2026-12-29
  - **Validator:** Gemini Neon (Medium) — 2026-12-29

---

## 1. Owner Decisions (Locked 2026-12-29)

Locked initiative-level decision governing S05:
- **`D5` (Locked, Owner 2026-12-29):** Monitor abstraction granularity closely — do **not** turn notebooks into black-box `.plot()` wrappers around pre-baked Rust analytics objects where a reader cannot tell what happened without reading Rust. Keep the Rust-to-Python API granular (reusable building blocks and intermediate tables) so researchers can inspect, slice, and experiment freely in Python.

### Locked Session Decisions (`D-S05-1` – `D-S05-5`)

| ID | Topic | Options | Decision |
|---|---|---|---|
| **D-S05-1** | **Group A: Legacy Q3 2025 JSON audit & stock-pattern notebooks** (`01`–`10`, `audit_lib.py`, `strategy_pattern_lib.py`) | **A:** Delete superseded v1 pilot `01_pre_earnings_calendar_audit.py` (847L); move `01_v2`–`10`, `audit_lib.py`, `strategy_pattern_lib.py` to `notebooks/legacy/`; remove import-time `_load_env_file()` side effect from `strategy_pattern_lib.py:31-52`; update `.env.example:1`. | **A (Approved, 2026-12-29)** |
| **D-S05-2** | **Group C: `notebooks/hypothesis_mechanism/` & D5 Granularity Gate** | **B:** Keep `01_h1_pre_earnings_iv_ramp_v2.py` as the canonical granular template; delete superseded `01_h1_pre_earnings_iv_ramp.py` (v1) and raw chat transcript `Pre-Earnings IV Ramp Strategy.md`; **rewrite `02_h2`–`06_h6` in the `v2` granular style** (plain `pandas`/`matplotlib` + direct `cs_rust` primitives); **delete `hypothesis_mechanism_lib.py` (2,475L) completely**. | **B (Approved, 2026-12-29)** |
| **D-S05-3** | **Stage-1 clean-mask & `unit_ret` duplication** | **A:** No Rust/Parquet schema change in S05. With `hypothesis_mechanism_lib.py` deleted (`D-S05-2 = B`), the duplicate Python mask is gone. Keep `portfolio_lib.load_matrix_for_plots` solely for notebook `12`'s distribution plot, and keep explicit cell-1 pandas filters (`MIN_CAPITAL`, `DROP_STATIC_ARB`, `REAL_PRINTS_ONLY`) in `01_h1`–`06_h6`. Anchor the granular Python strategy/backtest API as Initiative 8 after Initiative 7. | **A (Approved, 2026-12-29)** |
| **D-S05-4** | **Group D: QuantConnect studies (`13_*`, `14_*`) & root `plans/`** | **A:** Move `notebooks/13_small_account_1k_pre_earnings_study.py` and `notebooks/14_butterfly_1k_pre_earnings_study.py` → `research/quantconnect/notebooks/`, and move `plans/01..05*.md` → `research/quantconnect/docs/` (deleting empty `plans/`), updating all relative links. | **A (Approved, 2026-12-29)** |
| **D-S05-5** | **Remaining root clutter (`tasks/baseline.md`, `examples/configs/README.md`, `skills/`) & syntax guard** | **A:** Move `tasks/baseline.md` → `docs/baseline.md` (update `CONSTRAINTS.md:19`, delete empty `tasks/`); delete `examples/configs/README.md` (delete empty `examples/`); leave `skills/` untouched (already gitignored at `.gitignore:23`, zero tracked files); add `python3 -m py_compile` + no-import-time-`_load_env_file` guards to `scripts/check_arch.sh` section 5. | **A (Approved, 2026-12-29)** |

---

### Approved Per-Notebook Rust-vs-Python Granularity Table (Owner Gate `D5`)

| File (Lines) | Group | Rust / Artifact Boundary | Python Boundary | Locked S05 Action |
|---|---|---|---|---|
| `notebooks/01_pre_earnings_calendar_audit.py` (847L) | A (Legacy) | Pre-unification JSON | Superseded v1 pilot | **Delete** (`D-S05-1 = A`) |
| `notebooks/01_pre_earnings_calendar_audit_v2.py` (137L) | A (Legacy) | Pre-unification JSON | Calls `audit_lib` | **Move → `notebooks/legacy/`** (`D-S05-1 = A`) |
| `notebooks/02`–`04_*_audit.py` (103–109L each) | A (Legacy) | Pre-unification JSON | Calls `audit_lib` | **Move → `notebooks/legacy/`** (`D-S05-1 = A`) |
| `notebooks/05_iron_butterfly_max_loss_study.py` (273L) | A (Legacy) | Pre-unification JSON + Polygon flatfiles | Explicit pandas + matplotlib study | **Move → `notebooks/legacy/`** (`D-S05-1 = A`) |
| `notebooks/06`–`09_stock_pattern_*.py` (127–132L each) | A (Legacy) | Pre-unification JSON | Calls `strategy_pattern_lib` | **Move → `notebooks/legacy/`** (`D-S05-1 = A`) |
| `notebooks/10_strategy_performance_recap.py` (514L) | A (Legacy) | Pre-unification JSON | Combines `al` + `spl` | **Move → `notebooks/legacy/`** (`D-S05-1 = A`) |
| `notebooks/audit_lib.py` (1,236L) | A (Legacy lib) | Pre-unification JSON + Polygon flatfiles | 5 reliability gates + plots | **Move → `notebooks/legacy/`** (`D-S05-1 = A`) |
| `notebooks/strategy_pattern_lib.py` (874L) | A (Legacy lib) | Pre-unification JSON; had import-time `.env` | Persistence, OLS, KMeans, permutation tests | **Move → `notebooks/legacy/`** + **remove `_load_env_file()`** (`D-S05-1 = A`) |
| `notebooks/11_organic_hypothesis_explorer.py` (278L) | B (Active) | `cs matrix` Parquet (`HYPOTHESIS_DIR`) | Exploratory ML/clustering via `hypothesis_lib` | **Keep**; replace hardcoded `~/cs-rs-defects/...` default path |
| `notebooks/hypothesis_lib.py` (1,034L) | B (Active lib) | `cs matrix` Parquet | Exploratory sklearn/diagnostics | **Keep** |
| `notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py` (381L) | B (Active) | Stage 1–3 Rust CLI Parquet | Explicit plots via `portfolio_lib` | **Keep** |
| `notebooks/signal_risk_allocation/portfolio_lib.py` (1,234L) | B (Active lib) | Stage 1–3 Parquet + `cs matrix` Parquet (plot-only) | Stage 1–3 loaders/tables/plots | **Keep** (`D-S05-3 = A`; sole remaining Python Stage-1 plot loader) |
| `notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py` (510L) | C (Active — **D5 Template**) | Direct granular `cs_rust` primitives on `cs matrix` Parquet | **100% explicit in Python:** pandas loading, transparent filters, `σ√T`, matplotlib | **Keep as canonical granular template** (`D-S05-2 = B`) |
| `notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp.py` (101L) | C (Superseded) | Wrapped `cs_rust` via `hlib` | Opaque `.plot_*_chart(bundle)` wrapper | **Delete** (`D-S05-2 = B`) |
| `notebooks/hypothesis_mechanism/02_h2_pre_earnings_calm_drift.py` (102L) | C (Active) | Direct granular `cs_rust` primitives on `pre_earnings_matrix.parquet` | **Rewrite to `v2` granular style** (plain pandas + matplotlib + direct `cs_rust`) | **Rewrite in `v2` style** (`D-S05-2 = B`) |
| `notebooks/hypothesis_mechanism/03_h3_cross_earnings_iv_crush.py` (103L) | C (Active) | Direct granular `cs_rust` primitives on `cross_earnings_matrix.parquet` | **Rewrite to `v2` granular style** (plain pandas + matplotlib + direct `cs_rust`) | **Rewrite in `v2` style** (`D-S05-2 = B`) |
| `notebooks/hypothesis_mechanism/04_h4_cross_earnings_big_jumps.py` (102L) | C (Active) | Direct granular `cs_rust` primitives on `cross_earnings_matrix.parquet` | **Rewrite to `v2` granular style** (plain pandas + matplotlib + direct `cs_rust`) | **Rewrite in `v2` style** (`D-S05-2 = B`) |
| `notebooks/hypothesis_mechanism/05_h5_cross_earnings_calendar_crush.py` (102L) | C (Active) | Direct granular `cs_rust` primitives on `cross_earnings_matrix.parquet` | **Rewrite to `v2` granular style** (plain pandas + matplotlib + direct `cs_rust`) | **Rewrite in `v2` style** (`D-S05-2 = B`) |
| `notebooks/hypothesis_mechanism/06_h6_earnings_directional_drift.py` (101L) | C (Active) | Direct granular `cs_rust` primitives on `pre_` & `cross_earnings_matrix.parquet` | **Rewrite to `v2` granular style** (plain pandas + matplotlib + direct `cs_rust`) | **Rewrite in `v2` style** (`D-S05-2 = B`) |
| `notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py` (2,475L) | C (Wrapper lib) | Wrapped `cs_rust` + duplicated Stage-1 mask | Monolithic opaque wrapper | **Delete completely** (`D-S05-2 = B`) |
| `notebooks/hypothesis_mechanism/Pre-Earnings IV Ramp Strategy.md` (1,701L) | C (Artifact) | None (raw AI chat transcript) | None | **Delete** (`D-S05-2 = B`) |
| `notebooks/13_small_account_1k_pre_earnings_study.py` (570L) | D (QuantConnect) | QuantConnect Cloud OPRA JSON / `QuantBook` | Standalone matplotlib study | **Move → `research/quantconnect/notebooks/`** (`D-S05-4 = A`) |
| `notebooks/14_butterfly_1k_pre_earnings_study.py` (480L) | D (QuantConnect) | QuantConnect Cloud OPRA JSON / `QuantBook` | Standalone matplotlib study | **Move → `research/quantconnect/notebooks/`** (`D-S05-4 = A`) |
| `notebooks/interactive_iv_viewer.py` (461L) | E (Utility) | Invokes `./target/release/cs atm-iv` | Interactive Plotly IV viewer | **Keep**; document `--features experimental-cli` in README |
| `notebooks/README.md` (97L) | E (Doc) | Corrupted doubled words, duplicated blocks, dead `run.sh` | Outdated | **Rewrite cleanly** |

---

## 2. Finding Provenance & Phase 0 Discovery

### Provenance
- **`PRG-11`** — [`work/review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md:217-227`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L217-L227) (`Medium`, `REVIEW-POINTS.md:138`).
- **`LAY-15`** — [`work/review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md:387-399`](../../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md#L387-L399) (`Low`, `REVIEW-POINTS.md:38`).

### Verified `file:line` Inventory
1. **`.env` import side effect (`PRG-11`):** `notebooks/strategy_pattern_lib.py:31-52` runs `_load_env_file()` at import time; `.env.example:1` references it. No other notebook library mutates `os.environ` at import.
2. **Duplicate Stage-1 hygiene mask (`PRG-11`):** `notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py:362-440` (`load_raw_matrix`) duplicated `notebooks/signal_risk_allocation/portfolio_lib.py:305-365` (`load_matrix_for_plots`). Deleting `hypothesis_mechanism_lib.py` (`D-S05-2 = B`) eliminates the duplicate completely.
3. **Opaque wrappers vs. D5 granular template:** `01_h1_pre_earnings_iv_ramp_v2.py` (510L) already implements the D5 granular pattern (plain `pandas` + `matplotlib` + direct `cs_rust` primitives). `01`–`06` v1 (101–103L each) and `hypothesis_mechanism_lib.py` (2,475L) are opaque wrappers; `Pre-Earnings IV Ramp Strategy.md` (1,701L) is a raw AI chat log.
4. **Corrupted `notebooks/README.md`:** Doubled words at lines 34 & 41, duplicated paragraphs at lines 57–74, dead `bash results/post-refactor-baseline-2026-11-28/run.sh` at line 92.
5. **QuantConnect scripts & `plans/`:** `notebooks/13_*` (570L) and `notebooks/14_*` (480L) analyze QuantConnect OPRA outputs, not `cs-rs`; `plans/01..05*.md` all belong to that QuantConnect research thread and link to `../research/quantconnect/` and `../notebooks/13_*`, `../notebooks/14_*`.
6. **Root clutter (`LAY-15`):** `tasks/baseline.md` (25L, cited by `CONSTRAINTS.md:19`); `examples/configs/README.md` (91L, zero `.toml` files, zero external callers); `skills/` is already untracked & gitignored (`.gitignore:23`).
7. **Compile baseline:** `python3 -m py_compile notebooks/*.py notebooks/*/*.py` currently exits `0`.

---

## 3. Design (`clean-design` R1–R12)

1. **Modules (R3, R10):**
   - `notebooks/hypothesis_mechanism/{01_h1_pre_earnings_iv_ramp_v2,02_h2_pre_earnings_calm_drift,03_h3_cross_earnings_iv_crush,04_h4_cross_earnings_big_jumps,05_h5_cross_earnings_calendar_crush,06_h6_earnings_directional_drift}.py`: 6 self-contained, transparent `# %%` research notebooks (one hypothesis per file) using plain `pandas` + `matplotlib` for data/filtering/plotting and direct `cs_rust` calls for exact stats/inference/cost-stress.
   - `notebooks/legacy/`: isolated home for pre-unification Q3 2025 JSON audit/pattern scripts (`01_v2`–`10`, `audit_lib.py`, `strategy_pattern_lib.py` without import-time `.env` mutation).
   - `research/quantconnect/{docs,notebooks}/`: single consolidated home for QuantConnect plans, results, runners, and dual-mode `QuantBook` studies (`13_*`, `14_*`).
   - `docs/baseline.md`: historical T0.1 baseline record moved from stray `tasks/baseline.md`.
   - `scripts/check_arch.sh` (section 5): automated `python3 -m py_compile` + no-import-time-`_load_env_file` guards over tracked Python files.
2. **Boundaries and dependency direction (R3, R4):**
   - Rust crates (`cs-*`) stay completely untouched and know nothing about `notebooks/` or `research/`.
   - Active `notebooks/` call `cs_rust` granular primitives directly and read CLI Parquet outputs via explicit paths or env vars — zero import-time `os.environ` mutation, zero 2,475-line wrapper library.
   - `research/quantconnect/` is self-contained with zero dependency on `cs-rs` or `notebooks/`.
3. **Interfaces (R5, R7, R8, R11):**
   - No Rust public APIs changed.
   - `02_h2`–`06_h6` call the exact existing `cs_rust` primitives directly (`return_distribution`, `cross_trial_sr_variance`, `date_clustered_inference`, `evaluate_hypothesis`, `cost_stress_report`), matching `01_h1_pre_earnings_iv_ramp_v2.py`.
   - `strategy_pattern_lib.py` drops `_load_env_file()`; `find_run_dir()` reads `CS_RUN_DIR` from process env directly.
4. **Error handling (R6):**
   - Every rewritten `02_h2`–`06_h6` notebook preserves `NaN` (zero silent fallback filling), prints a transparent `filter_summary` table before filtering, and fails loudly if the Parquet path is missing.
   - `scripts/check_arch.sh` section 5 fails closed if `python3` is missing, any tracked `.py` file under `notebooks/` or `research/` fails `py_compile`, or any import-time `_load_env_file()` call appears in `notebooks/`.
5. **Reuse and removal (R1, R2, R9):**
   - **Removed:** `notebooks/01_pre_earnings_calendar_audit.py` (847L), `notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp.py` (101L), `notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py` (2,475L), `notebooks/hypothesis_mechanism/Pre-Earnings IV Ramp Strategy.md` (1,701L), `examples/configs/README.md` (91L), stray root `tasks/`, `plans/`, `examples/` directories, and `_load_env_file()` import-time side effect.
   - **Reused:** `cs_rust` primitives directly in `01_h1`–`06_h6`; `portfolio_lib.load_matrix_for_plots` solely in notebook `12`.
6. **Tests and checks (R12):**
   - Red-phase guards in `scripts/check_arch.sh` section 5 (no `_load_env_file()` in `notebooks/`, `python3 -m py_compile` over tracked `notebooks/**/*.py` and `research/**/*.py`).
   - Relative markdown link existence check across all modified/moved docs.
   - Full `scripts/check.sh full` gate + all 4 reference runs (`CONSTRAINTS.md`) with zero movement.

---

## 4. Implementation Plan (Logical Steps)

### Step 1 — Red-Phase Guard & Reference Run "Before" Baseline
- Run all 4 reference runs from `CONSTRAINTS.md` and record their outputs as the "before" baseline.
- Add two checks to `scripts/check_arch.sh` section 5 ("Notebook hygiene"):
  1. `python3 -m py_compile` across all tracked `*.py` files under `notebooks/` and `research/`.
  2. Guard forbidding `_load_env_file()` in `notebooks/` (using `absent` or `grep` — fails red on `notebooks/strategy_pattern_lib.py:52` before Step 2).
- Run `bash scripts/check_arch.sh` and record the exact red-phase failure output.

### Step 2 — Group A: Isolate Legacy Q3 2025 JSON Notebooks (`PRG-11`, `D-S05-1 = A`)
- Delete superseded v1 pilot `notebooks/01_pre_earnings_calendar_audit.py`.
- Move `01_pre_earnings_calendar_audit_v2.py`, `02`–`10_*.py`, `audit_lib.py`, and `strategy_pattern_lib.py` into `notebooks/legacy/`.
- Update `sys.path` / `RUN_DIR` resolution in moved `notebooks/legacy/01_v2`–`10` scripts so they import `audit_lib` / `strategy_pattern_lib` from `notebooks/legacy/` cleanly.
- Remove `_load_env_file()` and its import-time call from `notebooks/legacy/strategy_pattern_lib.py:31-52`, and update `.env.example:1` comment (`# Repo-local environment variables for optional local notebook paths / QuantConnect.`).
- Update `work/specs/SPEC-backtest-pricing-selection-and-attribution.md:6` (`../../notebooks/01_pre_earnings_calendar_audit_v2.py` → `../../notebooks/legacy/01_pre_earnings_calendar_audit_v2.py`).

### Step 3 — Group C: Rewrite `02_h2`–`06_h6` in `v2` Granular Style & Delete `hypothesis_mechanism_lib.py` (`PRG-11`, `D5`, `D-S05-2 = B`, `D-S05-3 = A`)
- Delete:
  - `notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp.py` (superseded by `01_h1_pre_earnings_iv_ramp_v2.py`)
  - `notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py` (2,475L monolithic wrapper)
  - `notebooks/hypothesis_mechanism/Pre-Earnings IV Ramp Strategy.md` (1,701L raw AI chat log)
- Keep `notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py` unchanged as the canonical granular template.
- Rewrite `02_h2` through `06_h6` in `notebooks/hypothesis_mechanism/` following the exact transparent `# %%` structure of `01_h1_pre_earnings_iv_ramp_v2.py` (plain `pandas` + `matplotlib` + direct `cs_rust` calls: `return_distribution`, `cross_trial_sr_variance`, `date_clustered_inference`, `cost_stress_report`; explicit cell-1 `MIN_CAPITAL = 50.0`, `DROP_STATIC_ARB = True`, `REAL_PRINTS_ONLY = False` + `filter_summary`; zero dependency on `hypothesis_mechanism_lib`):
  1. **`02_h2_pre_earnings_calm_drift.py`** (`pre_earnings_matrix.parquet`, `7 → 2d`):
     - Vehicles: `strangle-short` (default), `straddle-short`, `iron-butterfly-short`, `butterfly-call-long`.
     - Mechanism: `realized_to_implied_move = |spot_exit - spot_entry| / (expected_move_100x / 100)` (`< 1.0` fired; tail ratios `> 1.5`, `> 2.0`), secondary `iv_change` (`ΔIV`).
     - Question: Do stocks stay calmer than implied before earnings, and how often do tail moves wipe out small short-vol wins?
  2. **`03_h3_cross_earnings_iv_crush.py`** (`cross_earnings_matrix.parquet`, `-1 → +1d`):
     - Vehicles: `straddle-short` (default), `strangle-short`, `iron-butterfly-short`, `butterfly-call-long`.
     - Mechanism: both `realized_to_implied_move` (diffusive `expected_move_100x / 100`) AND `realized_to_straddle_implied` (`|spot_exit - spot_entry| / (|entry_net_cost| / 100)` from ATM straddle per `(symbol, earnings_date)`), plus `iv_change` (`ΔIV` crush, `< 0`).
     - Question: Across earnings, do options overprice the jump so IV crush beats realized move?
  3. **`04_h4_cross_earnings_big_jumps.py`** (`cross_earnings_matrix.parquet`, `-1 → +1d`):
     - Vehicles: `straddle-long` (default), `strangle-long`.
     - Mechanism: right-tail jumps — `realized_to_implied_move` and `realized_to_straddle_implied` (`> 1.0×`, `> 1.5×`, `> 2.0×`) and `abs_spot_ret_pct` (`> 5%`).
     - Question: Do surprise earnings jumps exceed implied move often enough to pay for long-vol convexity?
  4. **`05_h5_cross_earnings_calendar_crush.py`** (`cross_earnings_matrix.parquet`, `-1 → +1d`):
     - Vehicles: `calendar-call` (default), `calendar-put`, `calendar-straddle`.
     - Mechanism: `iv_change` (`ΔIV < 0`, front-IV collapse) and `realized_to_straddle_implied` (`< 1.0`, calm jump so short jump gamma doesn't wipe out front-IV collapse).
     - Question: Does front-IV collapse beat jump gamma and back-IV crush on cross-earnings calendars?
  5. **`06_h6_earnings_directional_drift.py`** (`WINDOW = "cross"` or `"pre"`, loading `cross_earnings_matrix.parquet` or `pre_earnings_matrix.parquet`):
     - Vehicles: `vertical-call-long` (default, bullish drift `spot_ret_pct > 0`) and `vertical-put-long` (bearish drift `spot_ret_pct < 0`).
     - Mechanism: signed `spot_ret_pct` (`> 0` vs `<= 0`).
     - Question: Is there systematic directional drift before/across earnings, or is P&L noise / surface-mark artifact?
- Verify zero remaining references to `hypothesis_mechanism_lib` across `notebooks/`.
- In `notebooks/11_organic_hypothesis_explorer.py:30`, replace the developer-specific `Path.home() / "cs-rs-defects" / ...` default with `NOTEBOOKS_DIR / "output" / "hypothesis-matrix-q3-2025"` (still overridable via `HYPOTHESIS_DIR`).

### Step 4 — Group D & `LAY-15`: Consolidate QuantConnect & Stray Root Folders (`PRG-11`, `LAY-15`, `D-S05-4 = A`, `D-S05-5 = A`)
- Move `notebooks/13_small_account_1k_pre_earnings_study.py` and `notebooks/14_butterfly_1k_pre_earnings_study.py` → `research/quantconnect/notebooks/` (ensure local `OUT_DIR` resolution checks `QC_OUT_DIR` env var or `Path(__file__).resolve().parent / "output" / ...` cleanly).
- Move `plans/01_quantconnect-pre-earnings-research-and-backtest-plan.md` .. `plans/05_quantconnect-butterfly-1k-viability-results.md` → `research/quantconnect/docs/` and remove empty `plans/`.
- Update all relative links inside `research/quantconnect/docs/01..05*.md` (`../research/quantconnect/<file>` → `../<file>`, `../notebooks/13_*` → `../notebooks/13_*`, `../notebooks/14_*` → `../notebooks/14_*`) so every link resolves cleanly on disk.
- Move `tasks/baseline.md` → `docs/baseline.md`, update `CONSTRAINTS.md:19` (`tasks/baseline.md` → `docs/baseline.md`), and remove empty `tasks/`.
- Delete `examples/configs/README.md` and remove empty `examples/`.

### Step 5 — Rewrite `notebooks/README.md` & Full Verification
- Rewrite `notebooks/README.md` cleanly: fix doubled words and duplicated sections, document active notebooks (`01_h1`–`06_h6`, `11`, `12`, `interactive_iv_viewer.py` noting `--features experimental-cli`), state the **D5 granularity convention** (plain `pandas`/`matplotlib` + direct `cs_rust` primitives; zero opaque `.plot()` wrappers), point to `notebooks/legacy/` and `research/quantconnect/`, and remove the dead `results/post-refactor-baseline-2026-11-28/run.sh` reference.
- Run targeted checks (`py_compile`, link verifier, `scripts/check_arch.sh`), full gate (`CARGO_LOCKED=1 CHECK_BASE=60b9a7dd201a175d2b8b9367ec3808fc3da2ae0e bash scripts/check.sh full`), and final pass of all 4 reference runs.

---

## 5. Strict Scope Boundaries & Non-Goals

- **Do NOT touch any Rust crates (`cs-*`)** — S05 is strictly Python notebooks, notebook docs, root layout, and `scripts/check_arch.sh` section 5.
- **Do NOT redesign `cs-python`** (`PRG-12` remainder / Granular Python Research & Backtest API is scheduled as Initiative 8 after Initiative 7; see [`work/review/2026-12-29/python-research-backtest-api.md`](../../../review/2026-12-29/python-research-backtest-api.md)).
- **Do NOT rewrite `README.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/execution_paths.md`, `docs/adr/0002*`, or `configs/README.md`** — full docs sync is **S06** (only `CONSTRAINTS.md:19` gets the 1-line `tasks/baseline.md` → `docs/baseline.md` link repair).
- **Do NOT touch `skills/`** — already gitignored and untracked.
- **Do NOT touch `cs-backtest/src/investment/`** — deferred to Initiative 7 (`D2 = A`).

---

## 6. Verification & Parity Checklist

1. **Targeted Python & Link Checks:**
   - `bash scripts/check_arch.sh` passes (including new section 5 checks: zero `.ipynb`, zero `_load_env_file` in `notebooks/`, `python3 -m py_compile` on every tracked `.py` under `notebooks/` and `research/`).
   - Zero references to `hypothesis_mechanism_lib` across `notebooks/`.
   - Relative markdown link existence check across `notebooks/README.md`, `research/quantconnect/docs/*.md`, `CONSTRAINTS.md`, and `work/active/2026-12-26-01-cleanup-06-nothing-stale/`.
   - `git ls-files tasks plans examples` prints nothing.
2. **Full Repository Gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=60b9a7dd201a175d2b8b9367ec3808fc3da2ae0e bash scripts/check.sh full`
3. **Reference Runs (`CONSTRAINTS.md`) — Expected Movement: NONE**
   - Demo (`bash scripts/demo_command.sh`) — exact match to `fixtures/demo_golden.txt`
   - Reference config (`cs backtest $REF`) — exact match before vs. after
   - Attribution, sticky strike (`cs backtest $REF --pricing-model sticky-strike --attribution --output ...` + `jq` totals) — exact match before vs. after
   - Matrix, all default vehicles (`cs matrix $REF`) — exact match before vs. after

---

## 7. Implementation Report

**Implementer:** Claude Sonnet 5.6 (Claude Code), 2026-12-29. `HEAD` equals Base Commit `60b9a7dd201a175d2b8b9367ec3808fc3da2ae0e`; nothing is committed. Some deletions and moves are already in the index because `git rm` and `git mv` were used; the other edits are unstaged.

### Red phase

`bash scripts/check_arch.sh`, section 5, after adding the two guards and before any other change:

```text
  OK   no .ipynb files in repository
  OK   notebooks/ and research/ Python compiles (35 files)
    notebooks/strategy_pattern_lib.py:31:def _load_env_file() -> None:
    notebooks/strategy_pattern_lib.py:49:_load_env_file()
  FAIL no import-time .env loader in notebooks/
```

The compile guard passed on the old tree (the plan records a clean baseline), so it was not red.

### Files by step

1. **Guards:** `scripts/check_arch.sh` section 5 (compile every tracked or new `.py` under `notebooks/` and `research/`, failing on an empty list; no `_load_env_file` in `notebooks/`).
2. **Legacy (`PRG-11`):** deleted the v1 pilot; moved 12 files to `notebooks/legacy/` and repointed their `results/` and `sys.path` lookups; removed `_load_env_file()`; `.env.example`; one spec link.
3. **Hypothesis notebooks:** rewrote `02_h2`–`06_h6`; deleted the `01_h1` v1, `hypothesis_mechanism_lib.py` and the chat transcript; new default path in notebook `11`.
4. **Root clutter (`LAY-15`):** `13_*`, `14_*` → `research/quantconnect/notebooks/`; `plans/` → `research/quantconnect/docs/`; `tasks/baseline.md` → `docs/baseline.md` (`CONSTRAINTS.md:19`); deleted `examples/configs/README.md`; the two QuantConnect runners now write to the new output folder.
5. **README:** `notebooks/README.md` rewritten.

### Verification

- `CARGO_LOCKED=1 CHECK_BASE=60b9a7d… bash scripts/check.sh full`: exit 0; 1005 tests passed, 0 failed, 14 ignored.
- `bash scripts/check_arch.sh` run directly in this shell fails only its `cs-python` check, because `python3` here is 3.15 and PyO3 supports up to 3.13. `check.sh` sets `PYO3_PYTHON`, and passes.
- `01_h1`–`06_h6` run headlessly on both universes (12 runs, exit 0), and every other vehicle and `06_h6` window option runs. Both implied-move ratios equal the deleted library's values on every event (pre 2,689, cross 3,370; 0 differ).
- `13_*` and `14_*` run from their new location into a temporary `QC_OUT_DIR` (5 PNGs each).
- `audit_lib` and `strategy_pattern_lib` import from `notebooks/legacy/`.
- Relative markdown links over all tracked `*.md`: the same 3 broken links before and after (pre-existing, links to Rust files that S04 and earlier moved).
- `git ls-files tasks plans examples` and `git grep hypothesis_mechanism_lib -- notebooks research` print nothing.
- Reference runs, before the first edit and after the last: Demo, Reference config and Matrix have identical `Results:` output; Attribution differs only in the printed output path, and its `jq` totals are identical.

**Significant results:** none.

**Checks not run:**
- The notebooks under `notebooks/legacy/` were not executed: their run artifacts (`results/post-refactor-baseline-2026-11-28/`) are not in this worktree. Imports and compilation were checked.
- Notebooks `11`, `12` and `interactive_iv_viewer.py` were not executed (only a path default changed in `11`).
- The QuantConnect runners were not run (they need QuantConnect Cloud); only their output path changed.
- Charts were rendered with a non-interactive backend and not looked at.

### Deviations and out-of-scope observations

- **New notebooks differ from the old ones in two ways.** They apply the `v2` filters (no 0-DTE filter; it drops 0 rows on this data) and take event metrics from the ATM straddle row, so vehicle trades with no clean straddle row are left out of the conditional split (the count is printed).
- **Extra link repairs:** the moves broke links in four older `work/` documents (two audits, one spec, one README); repointed to `notebooks/legacy/`, and the link to the deleted library became plain text.
- **Ignored local data moved:** `notebooks/output/{small_account_1k,butterfly_1k}` → `research/quantconnect/notebooks/output/`. This applies to this worktree only; the main checkout keeps its old folders.
- **Stale installed extension:** the `cs_rust` in `~/.local/share/venvs/cs-rs` predates the current function names, so `01_h1` cannot run on it. Verification used a temporary venv. Rebuild with `bash scripts/install_cs_rust.sh`.

### Fix pass after validation (2026-12-29)

- **Implementer:** Claude Sonnet 5.6 (Claude Code). `HEAD` still equals Base Commit `60b9a7dd201a175d2b8b9367ec3808fc3da2ae0e`; nothing is committed.
- **Blocking issue 1 fixed:** `notebooks/README.md:48` now reads `Expiration Risk`. A scan of that file for other doubled words found none.
- **Red phase:** none. This is a one-line documentation typo with no guard behind it.
- **Verification:** `CARGO_LOCKED=1 CHECK_BASE=60b9a7dd… bash scripts/check.sh full` exit 0; 52 suites, 1005 passed, 0 failed, 14 ignored; section 5 guards pass; `guard: ok`.
- **Checks not run in this pass:** the 4 reference runs and the notebook runs were not repeated, because only one Markdown line changed. The earlier results above and in the Validation Report stand, as do the earlier *Checks not run*.
- **Significant results:** none.

---

## 8. Validation Report

- **Validator:** Gemini Neon (Medium), 2026-12-29 (initial validation + re-validation after fix pass)
- **Verdict:** **`PASS`** (blocking issue 1 in `notebooks/README.md:48` fixed and verified; all code, guards, link checks, full gate, and reference runs pass)

### Audit Checklist

| Area | Status | Evidence |
|---|---|---|
| **HEAD & Uncommitted State** | PASS | `HEAD` = `60b9a7dd201a175d2b8b9367ec3808fc3da2ae0e` (matches `Base Commit`); all changes uncommitted (`git status --short`: 46 tracked changes + 2 untracked files). |
| **Owner Decisions (`D5`, `D-S05-1`–`D-S05-5`)** | PASS | `D5` & `D-S05-2 = B` honored (`01_h1` v1, `hypothesis_mechanism_lib.py`, and chat transcript deleted; `02_h2`–`06_h6` rewritten in `v2` granular pandas/matplotlib + direct `cs_rust` style). `D-S05-1 = A` honored (v1 pilot deleted, 12 legacy files in `notebooks/legacy/`, `_load_env_file()` removed, `.env.example` updated). `D-S05-3 = A` honored (no Rust/Parquet schema change; `portfolio_lib` kept for `12`). `D-S05-4 = A` honored (`13_*`, `14_*` → `research/quantconnect/notebooks/`; `plans/` → `research/quantconnect/docs/`; `run_qc_*.py` output dirs updated). `D-S05-5 = A` honored (`tasks/baseline.md` → `docs/baseline.md`, `CONSTRAINTS.md:19` updated, `examples/configs/README.md` deleted, `skills/` untouched, `scripts/check_arch.sh` section 5 guards added). |
| **Spec Rule R5 (`SPEC-nothing-stale.md`)** | PASS | Granular Python/Rust boundary preserved; unversioned legacy scripts isolated/removed; stray root `tasks/`, `plans/`, `examples/` removed (`git ls-files tasks plans examples` empty; directories gone). |
| **Guards & Tests** | PASS | `scripts/check_arch.sh` section 5 checks `.ipynb` absence, `py_compile` across all 32 tracked/new `.py` files under `notebooks/` and `research/` (verified `git_py=32 == fs_py=32`), and fails closed on `_load_env_file` in `notebooks/` (`env_rc -eq 1`). |
| **Scope & Quality Bar** | PASS | Zero Rust crate edits (`cs-*` untouched); zero new suppressions, skips, or stubs; `guard: ok`. |
| **Reference Runs & Significant Results** | PASS | All 4 reference runs (`CONSTRAINTS.md`) re-run independently: Demo matches `fixtures/demo_golden.txt` (`Total P&L $-99.00`, `Mean Return -6.45%`); Reference config, Attribution (`jq` totals: `gamma -25.5`, `gross/net delta 103.8`, `theta 2597.98`, `vega -1043.66`, `unexplained -1571.79`), and Matrix (`99` opp / `91` exec / `8` drop) all exit 0 with zero movement. Significant results: none. |
| **Docs & Relative Links** | PASS | Initiative docs (`README.md`, `STATUS.md`, `AUDIT-nothing-stale.md`, `S05-notebooks-and-root-clutter.md`) consistent; `notebooks/README.md:48` fixed (`Expiration Risk`, zero remaining doubled spaced or glued words); zero new broken relative markdown links across all modified/tracked docs (only the 3 pre-existing S04 Rust-move links). |

### `clean-design` Checklist

| Rule | Answer | Evidence |
|---|---|---|
| **R1** | yes | Deleted duplicate Stage-1 hygiene mask in `hypothesis_mechanism_lib.py` (`git grep hypothesis_mechanism_lib -- notebooks research` empty). `portfolio_lib.load_matrix_for_plots` remains sole Python plot loader (`D-S05-3 = A`). Cell-1 pandas filters in `02_h2`–`06_h6` are intentionally explicit per Owner Gate `D5`. |
| **R2** | yes | Replaced/superseded paths deleted: `notebooks/01_pre_earnings_calendar_audit.py`, `notebooks/hypothesis_mechanism/{01_h1_pre_earnings_iv_ramp.py,hypothesis_mechanism_lib.py,Pre-Earnings IV Ramp Strategy.md}`, `examples/configs/README.md`, `_load_env_file()` in `notebooks/legacy/strategy_pattern_lib.py`, and stray `tasks/`, `plans/`, `examples/`. |
| **R3** | yes | `02_h2`–`06_h6` delegate exact stats/inference/cost-stress to `cs_rust` primitives (`return_distribution`, `cross_trial_sr_variance`, `mechanism_distribution`, `date_clustered_inference`, `evaluate_hypothesis`, `cost_stress_report`); only transparent pandas/matplotlib exploration stays in Python (`D5`). |
| **R4** | yes | Zero Rust crate imports changed; `notebooks/legacy/strategy_pattern_lib.py` drops import-time `.env` mutation; `research/quantconnect/` has zero dependency on `cs-rs` or `notebooks/`. |
| **R5** | yes | No Rust types changed. `02_h2`–`06_h6` raise `ValueError` on empty vehicle slice and `KeyError` on unknown `VEHICLE` in `06_h6:49`; units are explicit in names/conversions (`expected_move_100x / 100.0`, `entry_net_cost.abs() / 100.0`, `unit_ret_%`, `iv_change_vp`, `mean_$`). |
| **R6** | yes | `02_h2`–`06_h6` preserve `NaN` (`em.where(em > 0)`, `straddle_px.where(straddle_px > 0)`), print `filter_summary`, `missing` counts, and unmatched event row counts, and fail loudly on missing Parquet. `scripts/check_arch.sh:424-439` fails closed on empty file list, compile failure, or `grep` exit 0/2. |
| **R7** | yes | Documented options (`UNIVERSE`, `VEHICLE`, `WINDOW`, `QC_OUT_DIR`, `HYPOTHESIS_DIR`, `--features experimental-cli` in `notebooks/README.md:27`) all take effect or fail loudly; dead `run.sh` reference removed. |
| **R8** | n/a | No trait or shared interface modified. |
| **R9** | n/a | No closed enum or dispatch table modified (`06_h6:49` `DIRECTION` dict fails loudly on unknown `VEHICLE`). |
| **R10** | yes | Each rewritten notebook (`02_h2`–`06_h6`) evaluates one earnings mechanism hypothesis; `notebooks/legacy/` isolates pre-unification Q3 2025 JSON scripts; `research/quantconnect/{docs,notebooks}/` consolidates QuantConnect artifacts; `docs/baseline.md` records the T0.1 test baseline; `scripts/check_arch.sh` §5 enforces notebook hygiene. |
| **R11** | yes | All new guards in `scripts/check_arch.sh` run in `scripts/check.sh full`; no unused abstractions or dependencies added. |
| **R12** | yes | Red-phase failure recorded for `_load_env_file` guard (`notebooks/strategy_pattern_lib.py:31,49`); `py_compile` baseline was already green (honestly noted); both section-5 guards fail closed. |

### Independent Verification Outputs

- **Re-validation pass (after `notebooks/README.md:48` fix):**
  - `CARGO_LOCKED=1 CHECK_BASE=60b9a7dd201a175d2b8b9367ec3808fc3da2ae0e bash scripts/check.sh full`: **exit 0** (37s) — dependency check 4/4 passed, public API purity 87 files clean, section 5 notebook hygiene clean, workspace tests `43 suites, 887 passed, 0 failed, 14 ignored (ceiling 15)`, `experimental-cli` tests pass, `library_examples: ok`, `guard: ok`.
  - `notebooks/README.md:48` verified (`2. **Fill Provenance, No-Arbitrage & Expiration Risk**`); regex scan across `notebooks/README.md` reports zero doubled spaced or glued words (`[]`).
  - Relative markdown link check across 23 key/modified docs (`notebooks/README.md`, `CONSTRAINTS.md`, `research/quantconnect/docs/*.md`, `work/active/2026-12-26-01-cleanup-06-nothing-stale/**/*.md`, `work/review/2026-12-29/python-research-backtest-api.md`): **0 broken links** (excluding literal `[...](...)` placeholder text).
  - `git ls-files tasks plans examples` = `""`, `git grep hypothesis_mechanism_lib -- notebooks research` = `""`.
- **Initial validation pass (unchanged code/notebooks/reference runs stand since only `notebooks/README.md:48` was edited in the fix pass):**
- **Hypothesis notebooks (`01_h1`–`06_h6`, 15 headless runs against freshly built `cs_rust.so`):** **all 15 passed (exit 0)**:
  - `01_h1_pre_earnings_iv_ramp_v2.py`: `unfiltered` (`n=2596`), `largecap-10b` (`n=1553`)
  - `02_h2_pre_earnings_calm_drift.py`: `unfiltered` (`n=660`), `largecap-10b` (`n=528`)
  - `03_h3_cross_earnings_iv_crush.py`: `unfiltered` (`n=3370`), `largecap-10b` (`n=1847`)
  - `04_h4_cross_earnings_big_jumps.py`: `unfiltered` (`n=3262`), `largecap-10b` (`n=1833`)
  - `05_h5_cross_earnings_calendar_crush.py`: `unfiltered` (`n=1384`), `largecap-10b` (`n=1011`)
  - `06_h6_earnings_directional_drift.py`: `unfiltered` (`n=1118`), `largecap-10b` (`n=952`), `[pre, vertical-call-long]` (`n=759`), `[cross, vertical-put-long]` (`n=1050`), `[pre, vertical-put-long]` (`n=700`)
- **Active & QuantConnect notebooks (independent headless runs):**
  - `notebooks/11_organic_hypothesis_explorer.py` (with `HYPOTHESIS_DIR=~/cs-rs-defects/results/hypothesis-matrix-q3-2025`): **exit 0**.
  - `notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py`: **exit 0**.
  - `research/quantconnect/notebooks/13_small_account_1k_pre_earnings_study.py` & `14_butterfly_1k_pre_earnings_study.py` (with temporary `QC_OUT_DIR`): **exit 0**, 5 PNGs each.
- **Legacy library import check** (`~/.local/share/venvs/cs-rs/bin/python` importing `audit_lib` and `strategy_pattern_lib` from `notebooks/legacy/`): **exit 0**, `hasattr(strategy_pattern_lib, "_load_env_file") == False`. Smoke-running `notebooks/legacy/06_stock_pattern_pre_calendar.py` with `CS_RUN_DIR=~/cs-rs-defects/results/post-refactor-baseline-2026-11-28/runs` resolved `strategy_pattern_lib` and loaded the run artifacts cleanly (only stopping at Jupyter's `display()` builtin at line 94).
- Stray root folders & grep checks: `git ls-files tasks plans examples` = `""` (directories absent), `git grep hypothesis_mechanism_lib -- notebooks research` = `""`.
- Relative markdown links across all tracked `*.md` + `S05-plan.md` + `python-research-backtest-api.md`: **0 new broken links** (only the 3 pre-existing S04 Rust-move links).
- All 4 reference runs (`CONSTRAINTS.md`): **exit 0**, zero movement.

### Disposition of Implementer Deviations & Dev-Environment Workarounds

1. **`v2` filter & ATM-straddle join differences in `02_h2`–`06_h6`:** **Accepted.** Follows the approved `01_h1_pre_earnings_iv_ramp_v2.py` template (`D-S05-2 = B`), drops 0 rows on the 0-DTE difference, preserves `NaN`, and prints unmatched event row counts transparently (`clean-design` R6).
2. **Extra link repairs in 4 older `work/` docs:** **Accepted.** Necessary to uphold S05's "zero broken relative links across `work/` and `notebooks/`" acceptance criterion after moving `notebooks/` → `notebooks/legacy/` and deleting `hypothesis_mechanism_lib.py`.
3. **Ignored local data moved (`notebooks/output/{small_account_1k,butterfly_1k}` → `research/quantconnect/notebooks/output/`):** **Accepted.** Untracked/gitignored worktree-local outputs only; does not affect git history or other worktrees.
4. **Stale local venv extension (`~/.local/share/venvs/cs-rs`):** **Accepted (non-blocking, surfaced for owner).** Pre-existing local dev-environment drift predating S05 (S05 touched zero Rust crates). Both Implementer and Validator ran `01_h1`–`06_h6` end-to-end against a freshly built `cs_rust.so` in a temporary venv; the shared local venv can be refreshed anytime via `bash scripts/install_cs_rust.sh`.

### Blocking Issues

None (blocking issue 1 in `notebooks/README.md:48` fixed and verified).

### Checks Still Not Run

- `notebooks/legacy/01_v2`–`05` and `07`–`10` were not executed end-to-end in a Jupyter kernel (`display()` builtin + `results/post-refactor-baseline-2026-11-28/` is outside this worktree; compilation, library imports, and `06`'s `CS_RUN_DIR` loading were verified).
- `notebooks/interactive_iv_viewer.py` was not executed (requires `./target/release/cs atm-iv` built with `--features experimental-cli` + interactive browser).
- `research/quantconnect/run_qc_{butterfly,small_account}_1k.py` were not executed (require QuantConnect Cloud credentials/API).
- Charts in `01_h1`–`06_h6` and `13_*`/`14_*` were rendered with `MPLBACKEND=Agg` and not visually inspected.

### Provisional Review Notes Logged

None (no new out-of-scope codebase defects found; the stale local `~/.local/share/venvs/cs-rs` wheel is local environment state rebuildable via `bash scripts/install_cs_rust.sh`).
