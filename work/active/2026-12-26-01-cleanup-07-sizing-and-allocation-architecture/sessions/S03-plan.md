# S03 Plan: Workspace-Wide Rename (`portfolio` / `evaluation` / `strategy` / `cs-portfolio-math`) and God-File Split

- **Session Card:** [`S03-rename-and-split-portfolio-and-evaluation.md`](S03-rename-and-split-portfolio-and-evaluation.md)
- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) (R3)
- **State:** `Committed`
- **Target Branch:** `refactor/sizing-and-allocation-architecture`
- **Base Commit:** `5e695c5966aa26532dc01b5c617cc6694a5b21e3`
- **Numbers Move:** None expected (pure structural rename and module split; zero algorithm or formula changes; default 1-contract engine, `fixtures/demo_golden.txt`, and all 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) stay bit-identical).
- **Role Tracker:**
  - **Planner:** Gemini Neon (High) — 2026-12-30
  - **Implementer:** Claude Sonnet 5.6 (Claude Code), 2026-12-30
  - **Validator:** Gemini Neon (High) — 2026-12-31

---

## Owner Decisions

### Spec-Level Decisions (Locked 2026-12-30 in [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md))

| ID | Topic | Locked Choice | Status |
|---|---|---|---|
| **D1** | Engine vs. portfolio/sizing boundary (ADR-0014) | **Path 2 (Unified Causal Engine):** One step-driven, strictly causal `Portfolio` serves both offline sweeps and chronological engine execution (S04). | Locked |
| **D2** | Naming: retire `"investment"`, `"PortfolioLedger"`, and `"sleeve"` | **Workspace-wide plain naming (`portfolio` / `evaluation` / `cs-portfolio-math` / `strategy`):** Rename `cs-investment-math` → `cs-portfolio-math`, `cs-domain::investment` → `cs-domain::portfolio`, `cs-backtest::investment` → `portfolio` + `evaluation` (`PortfolioError`, `SignalEvaluator`), and `"sleeve"` → `"strategy"` across the workspace in S03 (using lightweight subagents / codemod for mechanical renames). | Locked |
| **D3** | Ex-post vs. entry-only hygiene flags | **Confirm & separate:** `SignalEvaluator` keeps ex-post `hygiene_flags_for_snapshot`; `Portfolio` uses `entry_hygiene_flags_for_snapshot`. | Locked |
| **D4** | Cost-stress scaling in shared `pnl` helpers | **Single `scale_trade_pnl` helper:** Preserved verbatim in `cs-backtest/src/portfolio/pnl.rs`. | Locked |

### Session-Local Decisions (Locked by Owner 2026-12-30 — `"1b 2a 3a 4a"`)

| ID | Topic | Decision | Status |
|---|---|---|---|
| **D-S03-1** | Replacement name for `SleeveSpec` (collision with retired run-contract `StrategySpec` in `scripts/check_arch.sh:195-197`) | **B (`StrategySpec`):** Rename `SleeveSpec` → `StrategySpec` (`{ strategy_id, signal_name, vehicle_id }`) per `D2`, and remove `StrategySpec` from the retired run-contract regex in `scripts/check_arch.sh:195-197` (leaving the other 9 retired types banned, with a brief comment noting `cs-domain::portfolio::StrategySpec` reclaimed the name). | Locked |
| **D-S03-2** | `scripts/check.sh`'s `guard()` (`:253-286`) on renaming `"cs-investment-math"` → `"cs-portfolio-math"` in `scripts/warning_baseline.json` | **A (Workspace-synced fail-closed guard):** Upgrade `guard()` in `scripts/check.sh:253-286` to enforce: (1) `scripts/warning_baseline.json` crate keys exactly equal `cargo metadata --no-deps` workspace members (fail closed on missing or stale keys), (2) no crate present in `BASE`/`HEAD` may raise its count, and (3) any newly added/renamed crate absent from `BASE`/`HEAD` must have baseline `0` (blocking warning laundering). | Locked |
| **D-S03-3** | On-disk Stage 3 artifact schema (`_sleeves.parquet`, `sleeve_id`/`sleeve_a`/`sleeve_b`, JSON fields) & notebooks (`notebooks/signal_risk_allocation/`) | **A (Clean break across artifacts & notebooks):** Rename JSON serde fields (`strategy_ids`, `strategy`, `strategy_id`), Parquet sidecar (`_sleeves.parquet` → `_strategies.parquet`), Parquet columns (`sleeve_id` → `strategy_id`, `sleeve_a` → `strategy_a`, `sleeve_b` → `strategy_b`), CLI table header (`Sleeve` → `Strategy`), `cs-cli` test (`alloc_strategies.parquet`), and update `notebooks/signal_risk_allocation/{portfolio_lib.py,12_signal_risk_allocation_explorer.py}` (including `PORTFOLIO_RESULTS_DIR`) in lockstep so zero `"sleeve"`/`"investment"` tokens remain outside `work/` and `ADR-0014`. | Locked |
| **D-S03-4** | `cs-backtest/src/{portfolio,evaluation}/` split granularity, shared realized metrics, and exact kept vs. renamed error/pure-signal names | **A (Full split + `schedule.rs` + `*_tests.rs` + shared `metrics::compute_realized_metrics`):** In addition to the SPEC R3 split (`portfolio/{mod,error,state,batch_sizing,pnl,risk_sweep,bisection,allocator,screening,dependence,weights,metrics}.rs` + `evaluation/{mod,signal,cost_stress}.rs`): extract replay-only `SnapshotSchedule` into `portfolio/schedule.rs`; move large test suites into sibling `*_tests.rs` files (`state_tests.rs`, `risk_sweep_tests.rs`, `allocator_tests.rs`, `signal_tests.rs`); reuse `metrics::compute_realized_metrics` inside `summarize_response_point`; rename `InvestmentMathError` → `PortfolioMathError` and `PureSignalEvaluator` → `SignalEvaluator`; keep `cs-domain::portfolio::pure_signal` (`PureSignalConfig`, `PureSignalReport`, `write_pure_signal_reports`). | Locked |

---

## Finding Provenance & Phase 0 Discovery

### Provenance Table

| Item / Finding | Origin | Crate / Module | Live Status (Verified 2026-12-30 at `5e695c5`) |
|---|---|---|---|
| **`APP-18` (remainder) — God files in `cs-backtest/src/investment/`** | [`05-application-layer-usecases-and-data-adapters.md#L365`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L365) & [`AUDIT-sizing-and-allocation-architecture.md`](../audits/AUDIT-sizing-and-allocation-architecture.md) F5 | `cs-backtest/src/investment/{portfolio_allocator,risk_target,pure_signal,state}.rs` | Confirmed live after S02: `portfolio_allocator.rs` (1,817 LOC = 1,263 prod + 554 test), `pure_signal.rs` (1,527 LOC = 833 prod + 694 test), `risk_target.rs` (1,463 LOC = 562 prod + 901 test), `state.rs` (1,028 LOC = 759 prod + 269 test). |
| **Duplicate realized-metrics calculation (discovered during S03 Phase 0)** | Phase 0 audit of `risk_target.rs:410-500` vs. `portfolio_allocator.rs:1178-1262` | `cs-backtest/src/investment/{risk_target,portfolio_allocator}.rs` | Confirmed live: both compute `total_return_pct`, `ann_vol`, `cagr`, `ann_sharpe`, `sortino`, `max_drawdown_pct`, `calmar`, `worst_day_pct`, `mean_bpr_util_pct`, `peak_bpr_util_pct` with identical formulas from `(initial_equity, final_equity, equity_curve)`. Consolidating into `portfolio/metrics.rs` eliminates ~65 duplicated lines (`clean-design` R1). |
| **Owner Decision `D2` — Retire `"investment"` workspace-wide** | [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) §2 D2, §3 R3; [`ADR-0014`](../../../../docs/adr/0014-unified-engine-and-portfolio-boundary.md) | 46 files outside `work/`, `Cargo.lock`, and `target/` (manifests, scripts, 9 crates, docs, notebooks) | Confirmed live via `rg -l -i "investment"`. |
| **Owner Decision `D2` — Retire `"sleeve"` workspace-wide** | [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) §2 D2, §3 R3; [`ADR-0014`](../../../../docs/adr/0014-unified-engine-and-portfolio-boundary.md) | 16 files outside `work/`, `Cargo.lock`, and `target/` (`cs-investment-math`, `cs-domain`, `cs-backtest`, `cs-data`, `cs-cli`, `notebooks/`, `ADR-0014`) | Confirmed live via `rg -l -i "sleeve"`. |

### Exact `file:line` Inventory (Verified at `5e695c5`)

#### 1. Workspace Manifests, Lockfile & Scripts (10 files)
- `Cargo.toml:5,30` — workspace member & dependency `"cs-investment-math"` → `"cs-portfolio-math"`.
- `Cargo.lock:1047,1167,1215` — package entry and internal dependency references (`cs-backtest`, `cs-python`) refreshed via workspace lock update and verified under `CARGO_LOCKED=1`.
- `cs-investment-math/` → `cs-portfolio-math/`:
  - `Cargo.toml:2` (`name = "cs-portfolio-math"`).
  - `src/error.rs:4` (`InvestmentMathError` → `PortfolioMathError`).
  - `src/lib.rs:1,9` (doc comment + `pub use error::PortfolioMathError;`).
  - `src/return_distribution.rs:3` + all `InvestmentMathError` sites.
  - `src/portfolio_math.rs:3` + all `InvestmentMathError` sites + 4 `"sleeve"` comments (`:369,416,984,1213`).
- `cs-backtest/Cargo.toml:10` — `cs-portfolio-math = { workspace = true }`.
- `cs-python/Cargo.toml:25` — `cs-portfolio-math = { workspace = true }`.
- `scripts/check_dependencies.py:30,43,73` — `"cs-investment-math"` → `"cs-portfolio-math"` in `ALLOWED_INTERNAL_DEPS`.
- `scripts/test_check_dependencies.py:153` — `"cs-investment-math"` → `"cs-portfolio-math"`.
- `scripts/warning_baseline.json:3` — `"cs-investment-math": 0` → `"cs-portfolio-math": 0`.
- `scripts/check.sh:12,96,253-286` — `ALL_CRATES`, `changed_crates()` regex, and `guard()` warning-baseline check per `D-S03-2`.
- `scripts/check_arch.sh:68-69,89-90,125-147,195-197,272,341,391` — update crate/module paths from `cs-investment-math` / `investment` to `cs-portfolio-math` / `portfolio` / `evaluation` (keeping `investment::` banned in `cs-strategy` and `cs-analytics` alongside `portfolio::` so neither can leak), and remove `StrategySpec` from the retired run-contract regex on lines `195-197` (per `D-S03-1 = B`, with an inline comment noting `cs-domain::portfolio::StrategySpec` reclaimed the name).

#### 2. Domain Layer (`cs-domain/src/investment/` → `cs-domain/src/portfolio/`, 6 files)
- `cs-domain/src/lib.rs:14` — `pub mod investment;` → `pub mod portfolio;` (remains namespaced, zero root `pub use portfolio::*`).
- `cs-domain/src/portfolio/mod.rs` — module doc + re-exports (`StrategyAttribution`, `StrategyScreeningConfig`, `StrategyScreeningOutcome`, `StrategySpec`, `StrategyWeight`).
- `cs-domain/src/portfolio/common.rs:1,179` — docstrings ("investment" → "portfolio").
- `cs-domain/src/portfolio/pure_signal.rs:98,140` — docstrings (`cs_investment_math` → `cs_portfolio_math`).
- `cs-domain/src/portfolio/risk_target.rs` — unchanged internal imports (`super::pure_signal::ReturnBasisKind`).
- `cs-domain/src/portfolio/allocation.rs`:
  - `SleeveSpec` → `StrategySpec`, field `sleeve_id` → `strategy_id`, error message `"strategy_id must be non-empty"`.
  - `SleeveScreeningConfig` → `StrategyScreeningConfig`.
  - `SleeveScreeningOutcome` → `StrategyScreeningOutcome`, field `sleeve` → `strategy` (no serde alias per `D-S03-3 = A`).
  - `DependenceMatrix::sleeve_ids` → `strategy_ids`.
  - `SleeveWeight` → `StrategyWeight`, field `sleeve_id` → `strategy_id`.
  - `SleeveAttribution` → `StrategyAttribution`, field `sleeve_id` → `strategy_id`.
  - Update doc comments and unit tests (`allocation_policy_and_strategy_validation`).

#### 3. Backtest Layer (`cs-backtest/src/investment/` → `portfolio/` + `evaluation/`, current 8 files → 15 prod files + 4 `*_tests.rs` files)
- `cs-backtest/src/lib.rs:6` — replace `pub mod investment;` with `pub mod evaluation;` and `pub mod portfolio;`.
- Current file sizes before split:
  - `mod.rs` (20 LOC), `error.rs` (76 LOC), `pnl.rs` (341 LOC), `batch_sizing.rs` (502 LOC), `state.rs` (1,028 LOC = 759 prod + 269 test), `risk_target.rs` (1,463 LOC = 562 prod + 901 test), `pure_signal.rs` (1,527 LOC = 833 prod + 694 test), `portfolio_allocator.rs` (1,817 LOC = 1,263 prod + 554 test).
- Key symbol renames inside `cs-backtest`:
  - `InvestmentError` → `PortfolioError` (`error.rs`); variant `DuplicateSleeveId { sleeve_id }` → `DuplicateStrategyId { strategy_id }`; `From<cs_portfolio_math::PortfolioMathError>`; error message strings `"invalid portfolio configuration"`, `"invalid portfolio input"`, `"duplicate strategy_id ..."`
  - `SleeveInput` → `StrategyInput` (`screening.rs`, re-exported from `portfolio/mod.rs` and `allocator.rs`).
  - `PortfolioAllocatorConfig::max_sleeve_weight` → `max_strategy_weight` (`allocator.rs`).
  - `PureSignalEvaluator` → `SignalEvaluator` (`evaluation/signal.rs`, re-exported from `evaluation/mod.rs`).

#### 4. Downstream Workspace Callers (12 files)
- `cs-position/src/sizing/unit_risk.rs:5` — `cs_domain::investment` → `cs_domain::portfolio`.
- `cs-position/src/sizing/position_sizer.rs:4` — `cs_domain::investment` → `cs_domain::portfolio`.
- `cs-data/src/artifacts/mod.rs:1,61,65` — `mod investment;` → `mod portfolio;`.
- `cs-data/src/artifacts/matrix.rs:11` — `cs_domain::investment::TradeUnitSnapshot` → `cs_domain::portfolio::TradeUnitSnapshot`.
- `cs-data/src/artifacts/investment.rs` → `cs-data/src/artifacts/portfolio.rs` — imports `cs_domain::portfolio::*`, `StrategyWeight`, sidecar `"strategies"`, and columns `"strategy_id"`, `"strategy_a"`, `"strategy_b"`.
- `cs-app/src/artifacts.rs:537-538,578,638` — imports `cs_backtest::evaluation::SignalEvaluator`, `cs_backtest::portfolio::{RiskTargetConfig, RiskTargetSimulator}`, `cs_domain::portfolio::PureSignalConfig`.
- `cs-app/examples/run_matrix_and_evaluate.rs:13,15,93` — `cs_backtest::evaluation::SignalEvaluator`, `cs_domain::portfolio::PureSignalConfig`.
- `cs-cli/src/lib.rs:21` — `portfolio::{AllocateCommand, EvaluateCommand, RiskSweepCommand}`.
- `cs-cli/src/cli.rs:46-47` — command help text ("strategies" instead of "sleeves").
- `cs-cli/src/args/mod.rs:15,44` + `cs-cli/src/args/investment.rs` → `cs-cli/src/args/portfolio.rs` — imports `cs_domain::portfolio::*`, doc/help strings ("strategies" instead of "sleeves").
- `cs-cli/src/commands/mod.rs:15` + `cs-cli/src/commands/investment.rs` → `cs-cli/src/commands/portfolio.rs` — imports `cs_backtest::evaluation::SignalEvaluator`, `cs_backtest::portfolio::*`, `cs_domain::portfolio::*`, `StrategyAllocationRow` (header `"Strategy"`), and test assertion `"alloc_strategies.parquet"`.
- `cs-python/src/lib.rs:10,15,42` + `cs-python/src/investment.rs` → `cs-python/src/portfolio.rs` — imports `cs_backtest::evaluation::*`, `cs_domain::portfolio::CostStressSpec`, `cs_portfolio_math::*`. Python-facing class/function names (`QuantileSummary`, `py_return_distribution`, `py_cost_stress_report`, etc.) already contain zero `"investment"` or `"sleeve"` tokens and remain unchanged.

#### 5. Notebooks & Docs (5 files)
- `notebooks/signal_risk_allocation/portfolio_lib.py` & `notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py` — updated in lockstep (`_strategies`, `strategy_id`, `strategy_a`, `strategy_b`, `format_strategy_gate_table`, `_strategy_label_series`, `PORTFOLIO_RESULTS_DIR`, comments/titles).
- `README.md:72`, `docs/architecture/bounded-context-map.md:30`, `docs/execution_paths.md:60` — update the 3 broken crate/module path lines pointing to deleted `cs-investment-math/` and `investment/` paths (full S04/S05 architecture doc sync and `REVIEW-POINTS.md` closeout remain in S05 per `PLAN.md`).
- **Already clean / no change needed:** `cs-domain/src/investment/` files are already `<= 507` LOC each; `cs-position/src/sizing/` has no `"sleeve"` references and only 2 import lines to update; `cs-python`'s exposed Python symbols already have plain names; `docs/adr/0014-unified-engine-and-portfolio-boundary.md` is a historical ADR that deliberately documents retiring `"investment"` and `"sleeve"` (keep intact).

---

## Design (`clean-design` Six-Question Check)

1. **Modules (R3, R10):**
   - **`cs-portfolio-math/`** *(renamed from `cs-investment-math/`)*: Pure leaf crate for return-distribution statistics, hypothesis inference, Ledoit-Wolf shrinkage covariance, and portfolio weight optimizers (`PortfolioMathError`).
   - **`cs-domain/src/portfolio/`** *(renamed from `cs-domain/src/investment/`)*: Layered domain contracts (`common` → `pure_signal` → `risk_target` → `allocation`) using plain `"strategy"` terminology (`StrategySpec`, `StrategyScreeningConfig`, `StrategyScreeningOutcome`, `StrategyWeight`, `StrategyAttribution`).
   - **`cs-backtest/src/portfolio/`** *(replaces `cs-backtest/src/investment/`)*:
     - `mod.rs`: Public facade re-exporting portfolio/sweep/allocator API and error type.
     - `error.rs`: `PortfolioError` + checked numeric helpers (`money_f64`, `decimal_from_f64`).
     - `pnl.rs`: Single owner of mark eligibility (`can_use_marks`), `classify_series_mode`, unit net/gross/MTM P&L, and `scale_trade_pnl`.
     - `batch_sizing.rs`: Single owner of entry-observable candidate preparation, `EntryOrdering` simultaneous-entry batch sizing, and `policy_limits`.
     - `schedule.rs`: Chronological replay `SnapshotSchedule` for cached `TradeUnitSnapshot` streams.
     - `state.rs` (+ `state_tests.rs`): Step-driven, strictly causal `Portfolio` state machine (`settle_exits`, `size_entries`, `open_or_settle_position`, `book_daily_marks`, `record_eod`, `step_day`, `into_output`).
     - `metrics.rs`: Single owner of daily equity-curve realized metrics (`compute_realized_metrics`) and risk-sweep point summarization (`summarize_response_point`).
     - `bisection.rs`: Minimum viable equity bisection (`find_min_viable_equity`, `probe_upward`) parameterized over a pass predicate closure.
     - `risk_sweep.rs` (+ `risk_sweep_tests.rs`): `RiskTargetConfig`, `RiskSimulationOutput`, and `RiskTargetSimulator` (`simulate`, `simulate_curve`).
     - `screening.rs`: `StrategyInput`, snapshot cost-stress pre-application (`apply_cost_stress_to_snapshot`), Stage-1 evaluation + DSR cross-trial screening (`evaluate_and_screen_strategies`, `screen_from_report`), and `active_date_bounds`.
     - `dependence.rs`: Calendar-series alignment (`AlignedSeries`, `align_calendar_series`), zero-variance filtering (`filter_nonzero_variance_series`), and shrinkage dependence matrix assembly (`compute_dependence_matrix`).
     - `weights.rs`: Rebalance boundary schedule (`rebalance_boundaries`), weight optimization (`optimize_weights`), ex-ante portfolio vol / diversification ratio (`portfolio_vol_and_dr`), window weight estimation (`estimate_window_weights`), `zero_strategy_weights`, and `active_rebalance_index`.
     - `allocator.rs` (+ `allocator_tests.rs`): `PortfolioAllocatorConfig`, `PortfolioAllocator::allocate` orchestrator, and `run_portfolio_ledger`.
   - **`cs-backtest/src/evaluation/`** *(new sibling module separated from live-capable `portfolio/`)*:
     - `mod.rs`: Public facade exporting `SignalEvaluator`, `cross_trial_sr_variance`, `UnitCostInput`, `CostStressRungSummary`, `CostStressReport`, `compute_cost_stress_report`.
     - `cost_stress.rs`: Parametric cost-stress ladder and exact breakeven commission / half-spread solvers.
     - `signal.rs` (+ `signal_tests.rs`): Allocation-free Stage-1 `SignalEvaluator` (ex-post hygiene audit, unit returns, clustered inference, calendar book) and `cross_trial_sr_variance`.
   - **Renamed thin adapter/entry-point files (path/import renames only, zero added logic):** `cs-data/src/artifacts/portfolio.rs`, `cs-cli/src/args/portfolio.rs`, `cs-cli/src/commands/portfolio.rs`, `cs-python/src/portfolio.rs`.

2. **Boundaries and dependency direction (R3, R4):**
   - Crate DAG unchanged structurally; `cs-portfolio-math` remains a leaf crate (zero workspace deps; used only by `cs-backtest` and `cs-python`, enforced by `scripts/check_dependencies.py`).
   - `cs-domain::portfolio` remains namespaced (zero root `pub use portfolio::*`, zero imports from sibling domain modules, acyclic `common` → `pure_signal` → `risk_target` → `allocation`, enforced by `scripts/check_arch.sh`).
   - Internal `cs-backtest` submodule DAG is **strictly acyclic**:
     ```text
     portfolio::{error, pnl}
       ├── evaluation::cost_stress ──► evaluation::signal ──► portfolio::screening ──┐
       ├── portfolio::batch_sizing ──┬──► portfolio::state ──► portfolio::risk_sweep ◄─┤
       │                             └──► portfolio::metrics ──┘                       │
       ├── portfolio::schedule ─────────► portfolio::{risk_sweep, allocator}           │
       ├── portfolio::bisection ────────► portfolio::risk_sweep                        │
       └── portfolio::dependence ───────► portfolio::weights ──► portfolio::allocator ◄┘
     ```
   - `bisection.rs` accepts a predicate closure `impl Fn(Decimal) -> Result<bool, PortfolioError>` instead of `&RiskTargetSimulator`, eliminating any cycle between `bisection.rs` and `risk_sweep.rs`.
   - `screening.rs` accepts `&StrategyScreeningConfig` and `&PureSignalConfig` instead of `&PortfolioAllocatorConfig`, eliminating any cycle between `screening.rs` and `allocator.rs`.
   - `weights.rs` accepts explicit optimization/cadence parameters (`&AllocationPolicy`, `Option<f64>`) in `WindowWeightContext` instead of `&PortfolioAllocatorConfig`, eliminating any cycle between `weights.rs` and `allocator.rs`.
   - Entry points (`cs-cli`, `cs-python`, `notebooks/`) contain zero added calculation, policy default, or format logic.

3. **Interfaces (R5, R7, R8, R11):**
   - Every renamed public symbol has an existing production caller; zero new unused public items or compatibility aliases (`R2`, `R11`):
     - `cs_portfolio_math::PortfolioMathError` — callers: `cs-backtest::portfolio::error`, `cs-python::portfolio`.
     - `cs_domain::portfolio::{StrategySpec, StrategyScreeningConfig, StrategyScreeningOutcome, StrategyWeight, StrategyAttribution}` — callers: `cs-backtest::portfolio`, `cs-data::artifacts::portfolio`, `cs-cli::commands::portfolio`.
     - `cs_backtest::portfolio::{PortfolioError, PortfolioAllocator, PortfolioAllocatorConfig, StrategyInput, RiskTargetConfig, RiskTargetSimulator, RiskSimulationOutput, PortfolioAllocationResult, PortfolioRealizedMetrics, RebalanceWeightRecord}` — callers: `cs-cli::commands::portfolio`, `cs-app::artifacts` tests.
     - `cs_backtest::evaluation::{SignalEvaluator, cross_trial_sr_variance, UnitCostInput, CostStressRungSummary, CostStressReport, compute_cost_stress_report}` — callers: `cs-backtest::portfolio::screening`, `cs-cli::commands::portfolio`, `cs-python::portfolio`, `cs-app::artifacts` tests, `cs-app/examples/run_matrix_and_evaluate.rs`.
   - All newly split internal submodules (`schedule`, `metrics`, `bisection`, `screening`, `dependence`, `weights`) are `pub(crate)` or module-private `mod` inside `portfolio/`, matching `clean-design` R11.
   - All unit-bearing types and validation constructors (`StrategySpec::new`, `StrategyScreeningConfig::validate`, `PortfolioAllocatorConfig::validate`, `RiskTargetConfig::validate`, `PortfolioConfig::validate`) remain intact and enforced (`R5`).

4. **Error handling (R6):**
   - `PortfolioMathError` (formerly `InvestmentMathError`) and `PortfolioError` (formerly `InvestmentError`, with `DuplicateStrategyId { strategy_id }`) preserve all typed error variants, checked `decimal_from_f64` / `money_f64` conversions, and `NumericOverflow` / `CostModel` propagation with zero silent fallbacks.
   - All `Result<_, String>` guards in `scripts/check_arch.sh` continue covering `cs-portfolio-math/src`, `cs-backtest/src/portfolio`, and `cs-backtest/src/evaluation`.

5. **Reuse and removal (R1, R2, R9):**
   - Searched the entire repo (`rg -l -i "investment"`, `rg -l -i "sleeve"`, `rg -n "StrategySpec|StrategyDescriptor"`).
   - **Reused:** `metrics::compute_realized_metrics(initial_equity, final_equity, equity_curve)` is shared by both `allocator.rs` and `metrics::summarize_response_point` (called by `risk_sweep.rs`), deleting ~65 lines of duplicated metric formulas (`R1`).
   - **Deleted (no shims or re-export aliases left behind per `R2`):**
     - `cs-investment-math/` directory (replaced by `cs-portfolio-math/`).
     - `cs-domain/src/investment/` directory (replaced by `cs-domain/src/portfolio/`).
     - `cs-backtest/src/investment/` directory (replaced by `cs-backtest/src/portfolio/` + `cs-backtest/src/evaluation/`).
     - `cs-data/src/artifacts/investment.rs` (replaced by `portfolio.rs`).
     - `cs-cli/src/args/investment.rs` and `cs-cli/src/commands/investment.rs` (replaced by `portfolio.rs`).
     - `cs-python/src/investment.rs` (replaced by `portfolio.rs`).

6. **Tests and checks (R12):**
   - **Red-phase checks (must fail before edits, pass after):**
     1. Repo-wide stale-term check (`rg -i "cs[-_]investment[-_]math|cs_domain::investment|cs_backtest::investment|\bsleeve"` outside `work/`, `Cargo.lock`, `target/`, `docs/adr/0014-*.md`) — currently returns 46+ files (red) and must return 0 hits (green) after S03.
     2. Updated `scripts/check_dependencies.py` + `scripts/test_check_dependencies.py` + `scripts/check_arch.sh` targeting `cs-portfolio-math`, `cs-domain/src/portfolio/`, and `cs-backtest/src/{portfolio,evaluation}/` — fail before the crate/module moves and pass after.
     3. New focused unit tests for `portfolio/metrics.rs` (verifying `compute_realized_metrics` and `summarize_response_point` agree on every shared metric) and `portfolio/bisection.rs` (testing closure-driven bracketing/probing directly).
     4. New unit test(s) for `scripts/check.sh` warning-baseline guard logic (if extracted/tested) or direct negative probe verifying deleting an existing crate key or adding a non-zero baseline for a renamed crate fails closed.
   - **Runtime executable checks:** `library_examples` (`price_and_greeks`, `run_backtest`, `run_matrix_and_evaluate`), `cs-cli` integration & unit tests (`evaluate`/`risk-sweep`/`allocate` Parquet+JSON round-trip), and Python `py_compile` + `portfolio_lib.py` smoke import/helper check.

---

## Implementation Plan (Logical Steps)

> **Execution guidance (per Owner D2 preference & workflow rules):** Use a scripted codemod for uniform import/identifier renames touching `>= 5` files (`cs_domain::investment` → `cs_domain::portfolio`, `cs_investment_math` → `cs_portfolio_math`, `InvestmentMathError` → `PortfolioMathError`), and dispatch lightweight write subagents (`Model: "flash"`, write tools only) for mechanical caller renames across `cs-data`, `cs-app`, `cs-cli`, `cs-python`, and `notebooks/`, verifying with one combined check pass at the end.

### Step 1 — Baseline Reference Runs & Red-Phase Verification
1. Capture the 4 `CONSTRAINTS.md` reference runs (`Demo`, `Reference config`, `Attribution, sticky strike`, `Matrix, all default vehicles`) before any edit and keep outputs as the "before" baseline.
2. Run and record the pre-flight red-phase `rg` counts for `cs-investment-math` / `cs_investment_math`, `cs_domain::investment`, `cs_backtest::investment`, and `sleeve` outside `work/`, `Cargo.lock`, `target/`, and `docs/adr/0014-unified-engine-and-portfolio-boundary.md`.

### Step 2 — Rename Crate `cs-investment-math` → `cs-portfolio-math`
1. Move `cs-investment-math/` → `cs-portfolio-math/` (`git mv` is NOT needed; normal move/rename leaving changes uncommitted; never run `git add`/`git commit`).
2. Update `cs-portfolio-math/Cargo.toml` (`name = "cs-portfolio-math"`), `Cargo.toml` (workspace members & `[workspace.dependencies]`), `cs-backtest/Cargo.toml`, and `cs-python/Cargo.toml`.
3. Inside `cs-portfolio-math/src/`:
   - Rename `InvestmentMathError` → `PortfolioMathError` across `error.rs`, `lib.rs`, `portfolio_math.rs`, and `return_distribution.rs`.
   - Replace `"investment-process"` docstrings and the 4 `"sleeve"` comments in `portfolio_math.rs:369,416,984,1213` with `"portfolio"` / `"strategy"`.

### Step 3 — Rename Domain Module `cs-domain/src/investment/` → `cs-domain/src/portfolio/` & Retire `"sleeve"`
1. Move `cs-domain/src/investment/` → `cs-domain/src/portfolio/` and update `cs-domain/src/lib.rs` (`pub mod portfolio;`, keeping zero root `pub use portfolio::*`).
2. In `cs-domain/src/portfolio/allocation.rs` and `mod.rs`:
   - Rename `SleeveSpec` → `StrategySpec`, `SleeveScreeningConfig` → `StrategyScreeningConfig`, `SleeveScreeningOutcome` → `StrategyScreeningOutcome`, `SleeveWeight` → `StrategyWeight`, `SleeveAttribution` → `StrategyAttribution`.
   - Rename fields `sleeve_id` → `strategy_id`, `sleeve_ids` → `strategy_ids`, `sleeve` → `strategy` (no serde alias).
   - Update validation error messages, docstrings, and unit tests.
3. Update docstrings in `cs-domain/src/portfolio/{common,pure_signal}.rs` (`investment` → `portfolio`, `cs_investment_math` → `cs_portfolio_math`).
4. Update `cs-position/src/sizing/{unit_risk,position_sizer}.rs` imports from `cs_domain::investment` to `cs_domain::portfolio`.

### Step 4 — Split `cs-backtest/src/investment/` into `portfolio/` + `evaluation/` (`APP-18`)
1. Replace `pub mod investment;` in `cs-backtest/src/lib.rs` with `pub mod evaluation;` and `pub mod portfolio;`.
2. Create `cs-backtest/src/portfolio/`:
   - `error.rs`: `PortfolioError` (renamed from `InvestmentError`), variant `DuplicateStrategyId { strategy_id: String }`, `From<cs_portfolio_math::PortfolioMathError>`, `money_f64`, `decimal_from_f64`.
   - `pnl.rs`: moved verbatim from `investment/pnl.rs` with `PortfolioError` and `cs_domain::portfolio` imports.
   - `batch_sizing.rs`: moved verbatim from `investment/batch_sizing.rs` with `cs_domain::portfolio` imports.
   - `schedule.rs`: `SnapshotSchedule` extracted cleanly from `state.rs`.
   - `state.rs` + `state_tests.rs`: `Portfolio`, `PortfolioConfig`, `EntryBudgetPolicy`, `PlannedStrategyEntry`, `StrategyLedgerStats`, `PortfolioRunOutput`; uses `StrategyWeight` / `strategy_id` and `PortfolioError`.
   - `metrics.rs`: `compute_realized_metrics(initial_equity, final_equity, equity_curve)` (single owner) + `summarize_response_point` (delegating shared metrics to `compute_realized_metrics`) + `target_risk_scalar` + dedicated unit tests.
   - `bisection.rs`: `find_min_viable_equity` (parameterized by `passes_at: impl Fn(Decimal) -> Result<bool, PortfolioError>` to stay acyclic) + `probe_upward` + `MAX_BISECTION_EQUITY` + `MIN_VIABLE_SKIP_LIMIT_PCT` + dedicated unit tests.
   - `risk_sweep.rs` + `risk_sweep_tests.rs`: `RiskTargetConfig`, `RiskSimulationOutput`, `RiskTargetSimulator` calling `state::Portfolio`, `schedule::SnapshotSchedule`, `bisection::find_min_viable_equity`, `metrics::summarize_response_point`.
   - `screening.rs`: `StrategyInput`, `apply_cost_stress_to_snapshot`, `evaluate_and_screen_strategies`, `screen_from_report`, `active_date_bounds` calling `crate::evaluation::{SignalEvaluator, cross_trial_sr_variance}`.
   - `dependence.rs`: `AlignedSeries`, `align_calendar_series`, `filter_nonzero_variance_series`, `compute_dependence_matrix`.
   - `weights.rs`: `rebalance_boundaries`, `portfolio_vol_and_dr`, `optimize_weights`, `zero_strategy_weights`, `WindowWeightContext`, `estimate_window_weights`, `active_rebalance_index`.
   - `allocator.rs` + `allocator_tests.rs`: `PortfolioAllocatorConfig` (`max_strategy_weight`), `PortfolioAllocator::allocate`, `run_portfolio_ledger`.
   - `mod.rs`: re-exports `PortfolioError`, `PortfolioAllocator`, `PortfolioAllocatorConfig`, `StrategyInput`, `RiskSimulationOutput`, `RiskTargetConfig`, `RiskTargetSimulator`, and `cs_domain::portfolio::{PortfolioAllocationResult, PortfolioRealizedMetrics, RebalanceWeightRecord}`.
3. Create `cs-backtest/src/evaluation/`:
   - `cost_stress.rs`: `UnitCostInput`, `CostStressRungSummary`, `CostStressReport`, `compute_cost_stress_report`, `compute_breakeven_commission`, `compute_breakeven_half_spread` + cost-stress unit tests moved from `pure_signal.rs`.
   - `signal.rs` + `signal_tests.rs`: `SignalEvaluator` (renamed from `PureSignalEvaluator`), `cross_trial_sr_variance`, calendar book & clustered inference helpers + signal/hygiene tests moved from `pure_signal.rs`.
   - `mod.rs`: re-exports `SignalEvaluator`, `cross_trial_sr_variance`, `UnitCostInput`, `CostStressRungSummary`, `CostStressReport`, `compute_cost_stress_report`.
4. Delete `cs-backtest/src/investment/` completely.

### Step 5 — Update Downstream Callers (`cs-data`, `cs-app`, `cs-cli`, `cs-python`, `notebooks/`, Docs)
1. **`cs-data`:** Rename `cs-data/src/artifacts/investment.rs` → `portfolio.rs`; update `artifacts/mod.rs` and `artifacts/matrix.rs`; update imports/types (`StrategyWeight`, `strategy_id`), sidecar `"strategies"`, and columns `"strategy_id"`, `"strategy_a"`, `"strategy_b"`.
2. **`cs-app`:** Update `cs-app/src/artifacts.rs` tests and `cs-app/examples/run_matrix_and_evaluate.rs` to use `cs_backtest::evaluation::SignalEvaluator`, `cs_backtest::portfolio::*`, and `cs_domain::portfolio::PureSignalConfig`.
3. **`cs-cli`:**
   - Rename `cs-cli/src/args/investment.rs` → `portfolio.rs` and `cs-cli/src/commands/investment.rs` → `portfolio.rs`; update `args/mod.rs`, `commands/mod.rs`, `lib.rs`, `cli.rs`.
   - Update imports, types (`StrategyInput`, `StrategySpec`, `StrategyScreeningConfig`, `SignalEvaluator`, `StrategyAllocationRow`), help text ("strategies"), table column (`"Strategy"`), and test fixture assertion (`"alloc_strategies.parquet"`).
4. **`cs-python`:** Rename `cs-python/src/investment.rs` → `portfolio.rs`; update `cs-python/src/lib.rs` and imports (`cs_backtest::evaluation`, `cs_domain::portfolio`, `cs_portfolio_math`); keep Python-facing symbol names unchanged.
5. **Notebooks:** Update `notebooks/signal_risk_allocation/portfolio_lib.py` and `12_signal_risk_allocation_explorer.py` to match `_strategies.parquet`, `strategy_id`, `strategy_a`, `strategy_b`, `format_strategy_gate_table`, `_strategy_label_series`, and `PORTFOLIO_RESULTS_DIR`.
6. **Docs (3 path lines only):** Update `README.md:72`, `docs/architecture/bounded-context-map.md:30`, and `docs/execution_paths.md:60` so no doc references deleted `cs-investment-math/` or `investment/` directories.

### Step 6 — Update Build/Arch Scripts, Warning Baseline & `Cargo.lock`
1. Update `scripts/check_dependencies.py` and `scripts/test_check_dependencies.py` (`"cs-investment-math"` → `"cs-portfolio-math"`).
2. Update `scripts/warning_baseline.json` (`"cs-investment-math": 0` → `"cs-portfolio-math": 0`).
3. Update `scripts/check.sh`:
   - `ALL_CRATES` and `changed_crates()` regex (`cs-portfolio-math`).
   - `guard()` (`:253-286`) warning-baseline check: load current workspace crate names via `cargo metadata --no-deps --format-version=1`; assert `set(cur_crates) == workspace_crates` (fail closed on missing or stale entries); assert for every `k in cur_crates` that `cur_crates[k] <= old_crates.get(k, 0)` across both `BASE` and `HEAD` (so existing crates cannot raise baselines, and any newly added/renamed crate absent from `BASE`/`HEAD` must have baseline `0`).
4. Update `scripts/check_arch.sh`:
   - Lines `68-69`, `89-90`, `125-147`, `272`, `341`, `391` to target `cs-portfolio-math`, `cs-domain/src/portfolio/`, `cs-backtest/src/portfolio`, and `cs-backtest/src/evaluation` (keeping `investment::` banned in `cs-strategy` and `cs-analytics` too).
   - Lines `195-197`: remove `StrategySpec` from the retired run-contract regex across `cs-backtest/src/`, `cs-app/src/`, and `cs-cli/src/` (keeping the other 9 retired types banned, with a comment noting `cs-domain::portfolio::StrategySpec` reclaimed the name per `D-S03-1`).
5. Refresh `Cargo.lock` for the renamed workspace package (`cargo metadata --format-version=1 >/dev/null` or `cargo check --workspace` without `--locked`, inspecting `git diff Cargo.lock` to verify ONLY the `cs-investment-math` → `cs-portfolio-math` entries changed, zero external dependency bumps!).

### Step 7 — Full Verification, Post-Flight `rg` Audit & Reference Runs
Run all checks in `## Verification & Parity Checklist` below, verify zero stale references and zero reference-run movement, update initiative docs (`STATUS.md`, `README.md`, `sessions/S03-*.md`, `audits/AUDIT-*.md`), and fill `## Implementation Report` (leaving all changes uncommitted).

---

## Strict Scope Boundaries & Non-Goals

- **No algorithmic or behavioral changes:** Every ledger, sizing, screening, covariance, optimizer, bisection, cost-stress, and signal-evaluation computation must stay bit-identical to S02.
- **No engine wiring:** Do not wire `Portfolio` into `cs-backtest/src/engine/` (that is S04).
- **No new CLI portfolio-backtest flags or new S05 `check_arch.sh` rules:** Only update existing `check_arch.sh`, `check_dependencies.py`, and `check.sh` checks so they enforce the same (or stricter, per `D-S03-2`) invariants on the renamed paths. Adding new `Decimal::try_from(...).unwrap_or` and single-definition `can_use_marks`/`scale_trade_pnl` guards stays in S05 per `PLAN.md` / SPEC R5.
- **No splitting `cs-cli/src/commands/portfolio.rs` or `cs-data/src/artifacts/portfolio.rs`:** `APP-18` targets the `cs-backtest` god files; keep CLI and artifact modules as clean renames only.
- **No touching `cs-position/src/sizing/position_sizer.rs:190-198`:** The `BprCapped` skip-reason mislabeling is tracked separately in [`work/review/2026-12-30/bpr-capped-skip-reason-mislabeled-as-risk-budget.md`](../../../review/2026-12-30/bpr-capped-skip-reason-mislabeled-as-risk-budget.md).
- **No Python API surface redesign:** Do not rename Python-facing classes/functions in `cs-python/src/portfolio.rs` (`py_return_distribution`, `py_cost_stress_report`, etc.); Python research API work is queued in Initiative 8.
- **No `Cargo.lock` external dependency upgrades:** `git diff Cargo.lock` must show only the internal workspace package rename `cs-investment-math` → `cs-portfolio-math`.
- **No `git add` or `git commit`.**

---

## Verification & Parity Checklist

1. **Post-flight zero-stale-reference `rg` checks:**
   - `rg -n "cs-investment-math|cs_investment_math|cs_domain::investment|cs_backtest::investment" --glob '!work/**' --glob '!target/**' --glob '!docs/adr/0014-unified-engine-and-portfolio-boundary.md'` → **0 hits** (including `Cargo.lock`!).
   - `rg -n -i "\bsleeve" --glob '!work/**' --glob '!target/**' --glob '!docs/adr/0014-unified-engine-and-portfolio-boundary.md'` → **0 hits**.
   - `rg -n -i "\binvestment\b" --glob '!work/**' --glob '!target/**' --glob '!docs/adr/0014-unified-engine-and-portfolio-boundary.md' --glob '!scripts/check_arch.sh'` → **0 hits** (where `scripts/check_arch.sh` may only contain negative guards banning `investment::` reintroduction).
   - Verify `git diff Cargo.lock` changes only `cs-investment-math` → `cs-portfolio-math` (zero external package version/rev changes).
2. **Targeted unit & guard checks:**
   - `python3 scripts/test_check_dependencies.py && python3 scripts/check_dependencies.py`
   - `bash scripts/check_public_api.sh`
   - `bash scripts/check_arch.sh`
   - `cargo test --locked -p cs-portfolio-math -p cs-domain -p cs-position -p cs-backtest -p cs-data -p cs-app -p cs-cli --no-fail-fast`
   - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked -p cs-python` (or `scripts/check.sh`'s auto-detected `< 3.14` Python)
3. **Runtime execution checks for executable artifacts touched:**
   - Library examples (executed, not merely compiled):
     - `cargo run --locked -q -p cs-pricing --example price_and_greeks`
     - `cargo run --locked -q --no-default-features -p cs-app --example run_backtest`
     - `cargo run --locked -q --no-default-features -p cs-app --example run_matrix_and_evaluate`
   - CLI end-to-end Stage 1–3 round-trip test (`cs evaluate` / `cs risk-sweep` / `cs allocate` Parquet + JSON output in `cs-cli` tests).
   - Notebook scripts:
     - `python3 -m py_compile notebooks/signal_risk_allocation/portfolio_lib.py notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py`
     - Runtime Python smoke check importing `portfolio_lib` and running `load_allocate_bundle` + `format_strategy_gate_table` against a synthetic `cs allocate` Parquet output (verifying `REQUIRED_STRATEGIES_COLS`, `REQUIRED_CORRELATIONS_COLS`, `REQUIRED_WEIGHTS_COLS`).
4. **Full repository gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=5e695c5966aa26532dc01b5c617cc6694a5b21e3 bash scripts/check.sh full`
5. **Reference runs (`CONSTRAINTS.md`) — Expected number movement: NONE:**
   - `Demo`: `bash scripts/demo_command.sh` — `Results:` identical to `fixtures/demo_golden.txt` and before-run.
   - `Reference config`: `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel` — identical from `Results:` down to `Sample Trades`.
   - `Attribution, sticky strike`: same command with `--pricing-model sticky-strike --attribution --output $OUT` + `jq` totals — identical tables and attribution totals.
   - `Matrix, all default vehicles`: same `REF` with `matrix` — identical from `Matrix Results:` to end.

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Claude Code), 2026-12-30.
- **HEAD / Uncommitted Status:** `HEAD` is still `5e695c5966aa26532dc01b5c617cc6694a5b21e3`. Nothing was staged or committed.
- **Red-Phase Outputs:**
  - `python3 scripts/check_dependencies.py`, with the allow-list renamed before the crate moved: `FAIL [internal allow-list]: cs-backtest has disallowed transitive internal dep cs-investment-math` (also `cs-cli`, `cs-python`); `3 passed, 8 failed`, exit 1.
  - Stale terms before the edits (files / lines): `cs-investment-math` 18 / 28, `cs_domain::investment` 16 / 23, `cs_backtest::investment` 4 / 4, `sleeve` 15 / 265.
  - The new `metrics` and `bisection` tests had no red run: the modules they test did not exist.
  - Warning-baseline guard probes (each restored afterwards): a deleted key and a stale `cs-investment-math` key fail with "keys differ from the workspace members"; a non-zero `cs-portfolio-math` and a raised `cs-domain` fail with "raised"; the unchanged file passes.
- **Files Modified (by Step):**
  - Step 2: `cs-investment-math/` moved to `cs-portfolio-math/`; `Cargo.toml`, `cs-backtest/Cargo.toml`, `cs-python/Cargo.toml`.
  - Step 3: `cs-domain/src/portfolio/`, `cs-domain/src/lib.rs`, `cs-position/src/sizing/{unit_risk,position_sizer}.rs`.
  - Step 4: `cs-backtest/src/{portfolio,evaluation}/` replace `cs-backtest/src/investment/`; `cs-backtest/src/lib.rs`.
  - Step 5: `cs-data` artifacts, `cs-app` artifacts test and example, `cs-cli` args, commands, `lib.rs`, `cli.rs`, `cs-python`, the two notebooks, `README.md`, `bounded-context-map.md`, `execution_paths.md`.
  - Step 6: `scripts/{check.sh,check_arch.sh,check_dependencies.py,test_check_dependencies.py,warning_baseline.json}`, `Cargo.lock` (three lines, all the crate rename).
- **Verification & Parity Outputs (including Reference Runs Before vs. After):**
  - `CARGO_LOCKED=1 CHECK_BASE=5e695c5… bash scripts/check.sh full`: exit 0; 43 suites, 938 passed, 0 failed, 14 ignored (ceiling 15); library examples ok; guard ok. It includes `check_arch.sh`, the dependency tests, the experimental CLI tests and the demo golden test.
  - `scripts/check_dependencies.py` and `check_public_api.sh` passed within `check_arch.sh` or the full gate.
  - `cargo check --workspace --all-targets`: no warnings.
  - `cs-backtest` tests: all 47 earlier test names are still present, plus 4 new ones.
  - Reference runs before and after: Demo, Reference config, Attribution (sticky strike) and Matrix are identical in their counted sections (compared with lines sorted, because trade order varies between runs). The only difference is the printed output path of the attribution run. Attribution totals are identical (gamma -25.5, gross delta 103.8, hedge delta 0, net delta 103.8, theta 2597.98, unexplained -1571.79, vega -1043.66).
  - Stale terms after: zero for the crate and module paths and `sleeve`. The word `investment` appears only in the three `check_arch.sh` guards that ban its return.
  - Notebooks: `py_compile` passed; `load_allocate_bundle` and `format_strategy_gate_table` ran on real `cs allocate` output with no missing required column; the explorer script ran to exit 0 on real Stage 1-3 outputs (pre-earnings only), with pandas in a temporary virtual environment.
- **Significant Results Written:** none.
- **Checks Not Run:**
  - The explorer's cross-earnings and multi-quarter sections: no such outputs were generated, so it printed `[SKIP]` for them.
  - Visual inspection of the explorer's figures.
- **Deviations / Out-of-Scope Observations:**
  - The renames were done with scripts, not subagents.
  - `TRADING_DAYS_PER_YEAR` now has one definition, in `portfolio/pnl.rs` (it had three). `finite_ratio` moved to `evaluation/cost_stress.rs`, so that `signal.rs` imports from it and not the reverse.
  - `passes_min_lot` in `risk_sweep.rs` holds the viability rule that was written twice.
  - One existing risk-sweep test now calls `find_min_viable_equity` with its new closure signature; its assertion is unchanged. `make_snap` became visible to the cost-stress test.
  - New split files have new module doc lines; item doc comments moved with their items.
  - `check_arch.sh` bans both `investment` and `portfolio` imports where it banned `investment`.
  - The default `python3` here is 3.15, so `check_arch.sh` run on its own needs `PYO3_PYTHON` set to 3.13 (this was so before S03).
  - No installed Python has pandas, so the notebooks cannot run in the configured environment.

---

### Pass 2 — Fixes for Validation Pass 1 (Claude Sonnet 5.6, 2026-12-31)

- **Blocking 1:** `scripts/check_arch.sh:89` now bans `investment::\|portfolio::`. Probe: a temporary `cs-strategy/src/zz_probe.rs` holding `use cs_domain::investment::Foo;` made the guard report `FAIL [no portfolio:: in cs-strategy]`; the probe file was removed.
- **Blocking 2:** the end of Step 7, `## Strict Scope Boundaries & Non-Goals` and `## Verification & Parity Checklist` are restored verbatim from the Implementer session transcript of 2026-12-30, which read lines 219-336 of the approved plan before it was overwritten.
- **Cleanups:** doubled word in `cs-domain/src/portfolio/allocation.rs:11`; `pub use` is now `use` in `cs-backtest/src/portfolio/allocator.rs:11`.
- **Verification:** `HEAD` is still `5e695c5`, nothing staged or committed. `CARGO_LOCKED=1 CHECK_BASE=5e695c5… bash scripts/check.sh full` exit 0 (43 suites, 938 passed, 0 failed, 14 ignored; `guard: ok`; `library_examples: ok`). The stale-term searches give 0 hits.
- **Reference runs:** Demo equals `fixtures/demo_golden.txt`; Reference config, Attribution (totals included) and all 11 Matrix vehicles equal the Pass 1 values. Significant results: none.
- **Correction to Pass 1 report:** the notebooks do run in `~/.local/share/venvs/cs-rs/bin/python`, as the Validator found.
- **Checks not run:** the notebook runs were not repeated (no notebook or artifact code changed); the Validator's two open items stand (cross-earnings and multi-quarter explorer sections, visual figure check).

---

## Validation Report

- **Validator:** Gemini Neon (High) — 2026-12-31 (Pass 2 re-validation after fix pass)
- **Verdict:** `PASS`
- **Git / Uncommitted Status:** Confirmed `HEAD` equals `Base Commit` (`5e695c5966aa26532dc01b5c617cc6694a5b21e3`) on branch `refactor/sizing-and-allocation-architecture`, and all changes remain uncommitted (nothing staged; zero leftover probe files).

### Resolution of Pass 1 Blocking Issues & Cleanups

1. **Blocking 1 ([`scripts/check_arch.sh:89`](../../../../scripts/check_arch.sh#L89), `clean-design` R12) — Resolved:** Updated pattern from `"portfolio::\|portfolio::"` to `"investment::\|portfolio::"`, matching lines 90, 128, and 131. Independently verified the regex matches both `use cs_domain::investment::Foo;` and `use cs_domain::portfolio::Bar;` while ignoring unrelated paths, and confirmed no probe file remains in `cs-strategy/src/`.
2. **Blocking 2 ([`S03-plan.md`](S03-plan.md)) — Resolved:** Restored the closing sentence of Step 7, `## Strict Scope Boundaries & Non-Goals`, and `## Verification & Parity Checklist` verbatim above `## Implementation Report`, with all relative links verified (`BROKEN: []`).
3. **Non-Blocking Cleanups — Resolved:**
   - [`cs-domain/src/portfolio/allocation.rs:11`](../../../../cs-domain/src/portfolio/allocation.rs#L11): `"across qualified strategy strategies."` → `"across qualified strategies."`.
   - [`cs-backtest/src/portfolio/allocator.rs:11`](../../../../cs-backtest/src/portfolio/allocator.rs#L11): `pub use super::screening::StrategyInput;` → `use super::screening::StrategyInput;`.

### Audit Checklist

- **Owner Decisions (`D1`–`D4`, `D-S03-1`–`D-S03-4`):** All locked decisions implemented faithfully (`cs-portfolio-math`, `cs-domain::portfolio`, `cs-backtest::{portfolio,evaluation}`, `StrategySpec` reclaiming the name with `scripts/check_arch.sh:195-198` updated, workspace-synced fail-closed warning-baseline guard in `scripts/check.sh:279-307`, clean-break `_strategies.parquet` / `strategy_id` / `strategy_a` / `strategy_b` / `PORTFOLIO_RESULTS_DIR` across `cs-data`, `cs-cli`, and `notebooks/`, `schedule.rs` + `*_tests.rs` + shared `metrics::compute_realized_metrics`).
- **Spec Rules (`SPEC-sizing-and-allocation-architecture.md` R3):** Module layout, crate rename, domain layering, and `"sleeve"` → `"strategy"` retirement match R3.
- **Guards / Existing Tests / Scope:** All guards fail closed and pass (including [`scripts/check_arch.sh:89`](../../../../scripts/check_arch.sh#L89)). Zero new `#[ignore]`, `#[allow(..)]`, `#![allow(..)]`, `todo!()`, `unimplemented!()`, or weakened assertions. Verified exact assertion-count parity across all 4 split test suites (`risk_target` 56→56, `portfolio_allocator` 32→32, `pure_signal` 54→54, `state` 29→29) and test count increase (`cs-backtest` portfolio+evaluation: 47→51, with 3 renamed `sleeve`→`strategy` tests and 4 new tests in `metrics_tests.rs` and `bisection_tests.rs`). `Cargo.lock` diff contains strictly the 3 renamed lines for `cs-portfolio-math`.
- **Parity & Significant Results:** All 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) independently re-run in Pass 1 and confirmed bit-identical to S02's baseline (Pass 2 touched zero runtime logic; `demo_smoke` re-verified in Pass 2's full gate). Significant results: none.
- **Docs & Links:** `README.md`, `docs/architecture/bounded-context-map.md`, `docs/execution_paths.md`, initiative `README.md`, `STATUS.md`, `PLAN.md`, `AUDIT-*.md`, `S03-*.md`, `S03-plan.md`, and provisional note are consistent with `BROKEN: []` across all relative markdown links.

### `clean-design` Checklist

| Rule | Answer | Evidence (`file:line`) |
|---|---|---|
| R1 | **yes** | Single owner per defined/consolidated concept (verified via `rg` across workspace): `compute_realized_metrics` ([`metrics.rs:16`](../../../../cs-backtest/src/portfolio/metrics.rs#L16), shared by [`metrics.rs:122`](../../../../cs-backtest/src/portfolio/metrics.rs#L122) and [`allocator.rs:472`](../../../../cs-backtest/src/portfolio/allocator.rs#L472)), `TRADING_DAYS_PER_YEAR` inside `cs-backtest` ([`pnl.rs:15`](../../../../cs-backtest/src/portfolio/pnl.rs#L15), imported by `metrics.rs:6`, `weights.rs:6`, `signal.rs:5`), `passes_min_lot` ([`risk_sweep.rs:293`](../../../../cs-backtest/src/portfolio/risk_sweep.rs#L293)), `can_use_marks` ([`pnl.rs:42`](../../../../cs-backtest/src/portfolio/pnl.rs#L42)), `scale_trade_pnl` ([`pnl.rs:102`](../../../../cs-backtest/src/portfolio/pnl.rs#L102)), `StrategySpec` ([`allocation.rs:76`](../../../../cs-domain/src/portfolio/allocation.rs#L76)), `PortfolioMathError` ([`cs-portfolio-math/src/error.rs:4`](../../../../cs-portfolio-math/src/error.rs#L4)), `PortfolioError` ([`error.rs:7`](../../../../cs-backtest/src/portfolio/error.rs#L7)), `SignalEvaluator` ([`signal.rs:30`](../../../../cs-backtest/src/evaluation/signal.rs#L30)). Pre-existing cross-crate `TRADING_DAYS_PER_YEAR` copies logged as provisional note. |
| R2 | **yes** | All replaced paths deleted with zero shims or serde aliases: `cs-investment-math/`, `cs-domain/src/investment/`, `cs-backtest/src/investment/`, `cs-data/src/artifacts/investment.rs`, `cs-cli/src/{args,commands}/investment.rs`, `cs-python/src/investment.rs`. Post-edit `rg` shows 0 stale `sleeve` hits and 0 stale `investment` hits outside `work/`, `Cargo.lock`, `target/`, `docs/adr/0014-*.md`, and the 4 `check_arch.sh` ban rules. |
| R3 | **yes** | Changed entry points ([`cs-cli/src/args/portfolio.rs`](../../../../cs-cli/src/args/portfolio.rs), [`cs-cli/src/commands/portfolio.rs`](../../../../cs-cli/src/commands/portfolio.rs), [`cs-python/src/portfolio.rs`](../../../../cs-python/src/portfolio.rs), [`cs-app/examples/run_matrix_and_evaluate.rs`](../../../../cs-app/examples/run_matrix_and_evaluate.rs), [`notebooks/signal_risk_allocation/portfolio_lib.py`](../../../../notebooks/signal_risk_allocation/portfolio_lib.py), [`12_signal_risk_allocation_explorer.py`](../../../../notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py)) only parse, call, format, and plot; zero added calculations, defaults, or formats (`check_arch.sh` inline-math check passes). |
| R4 | **yes** | `cs-portfolio-math` remains a leaf crate ([`cs-portfolio-math/Cargo.toml:1-14`](../../../../cs-portfolio-math/Cargo.toml#L1-L14)); `scripts/check_dependencies.py` passes `4/4` (15 crates); `cs-domain/src/portfolio/` remains isolated and acyclic (`check_arch.sh:123-147`); `cs-backtest/src/{portfolio,evaluation}/` internal import graph is strictly acyclic (`rg` across all `use super::`/`use crate::`: `bisection.rs` takes a closure, `screening.rs` takes `&StrategyScreeningConfig`/`&PureSignalConfig`, `weights.rs` takes `WindowWeightContext`). |
| R5 | **yes** | Constructors/validators preserved on all renamed types: `StrategySpec::new` ([`allocation.rs:84-108`](../../../../cs-domain/src/portfolio/allocation.rs#L84-L108)), `StrategyScreeningConfig::validate` ([`allocation.rs:134-154`](../../../../cs-domain/src/portfolio/allocation.rs#L134-L154)), `RiskTargetConfig::validate` ([`risk_sweep.rs:61-94`](../../../../cs-backtest/src/portfolio/risk_sweep.rs#L61-L94)), `PortfolioAllocatorConfig::validate` ([`allocator.rs:87-187`](../../../../cs-backtest/src/portfolio/allocator.rs#L87-L187)), `PortfolioConfig::validate` ([`state.rs:32-49`](../../../../cs-backtest/src/portfolio/state.rs#L32-L49)); units stay in types/names (`Decimal`, `_pct`, `_ann_vol`, `_per_leg_side`). |
| R6 | **yes** | Typed errors preserved across `PortfolioMathError` ([`cs-portfolio-math/src/error.rs:4`](../../../../cs-portfolio-math/src/error.rs#L4)) and `PortfolioError` ([`error.rs:7-36`](../../../../cs-backtest/src/portfolio/error.rs#L7-L36)) including `DuplicateStrategyId`, `NumericOverflow`, `CostModel`; `check_arch.sh` confirms `0` production `.unwrap()`, `0` `Result<_, String>` in `cs-portfolio-math` / `portfolio` / `evaluation`, and `unwrap_or(0.0)` unchanged at `2` (both pre-existing). |
| R7 | **yes** | Every renamed CLI command (`evaluate`, `risk-sweep`, `allocate`), sidecar (`_strategies.parquet`), column (`strategy_id`, `strategy_a`, `strategy_b`), and notebook env var (`PORTFOLIO_RESULTS_DIR`) takes effect end-to-end (independently executed and verified). |
| R8 | **yes** | Single `Portfolio` serves both `RiskTargetSimulator` ([`risk_sweep.rs:160-190`](../../../../cs-backtest/src/portfolio/risk_sweep.rs#L160-L190)) and `PortfolioAllocator` ([`allocator.rs:519-578`](../../../../cs-backtest/src/portfolio/allocator.rs#L519-L578)); single `compute_realized_metrics` serves both `summarize_response_point` ([`metrics.rs:122`](../../../../cs-backtest/src/portfolio/metrics.rs#L122)) and `PortfolioAllocator::allocate` ([`allocator.rs:472`](../../../../cs-backtest/src/portfolio/allocator.rs#L472)), pinned by [`metrics_tests.rs:16-54`](../../../../cs-backtest/src/portfolio/metrics_tests.rs#L16-L54). |
| R9 | **yes** | Exhaustive matches with no catch-all arms on `AllocationPolicy` ([`weights.rs:84-101`](../../../../cs-backtest/src/portfolio/weights.rs#L84-L101)), `RebalanceCadence` ([`weights.rs:25-48`](../../../../cs-backtest/src/portfolio/weights.rs#L25-L48), [`allocator.rs:335-338`](../../../../cs-backtest/src/portfolio/allocator.rs#L335-L338)), and `RiskTargetPolicy` ([`metrics.rs:101-111`](../../../../cs-backtest/src/portfolio/metrics.rs#L101-L111)). |
| R10 | **yes** | Every new/split module has one clear job (all prod files `<= 671` LOC): `error.rs` (typed errors & checked conversions), `pnl.rs` (unit/scaled P&L & mark eligibility), `batch_sizing.rs` (simultaneous-entry batch sizing), `schedule.rs` (chronological snapshot replay schedule), `state.rs` (step-driven causal `Portfolio` ledger), `metrics.rs` (equity-curve realized metrics & sweep point summary), `bisection.rs` (closure-driven minimum viable equity search), `risk_sweep.rs` (single-strategy target-risk sweep), `screening.rs` (Stage-1 evaluation, cost stress & DSR screening), `dependence.rs` (calendar alignment & shrinkage dependence matrix), `weights.rs` (rebalance schedule & per-window weight optimization), `allocator.rs` (walk-forward multi-strategy allocation orchestration), `evaluation/cost_stress.rs` (parametric cost-stress ladder & breakevens), `evaluation/signal.rs` (allocation-free Stage-1 `SignalEvaluator`). |
| R11 | **yes** | Every renamed public symbol has a production caller (`cs-cli`, `cs-python`, `cs-data`, `cs-app`, `cs-position`, or `cs-backtest`); split internal modules are private `mod` (only `error` and `pnl` are `pub(crate)` for `evaluation/`); redundant `pub use` in [`allocator.rs:11`](../../../../cs-backtest/src/portfolio/allocator.rs#L11) removed. `cargo machete`: 0 unused dependencies. |
| R12 | **yes** | All guards fail closed and pass: [`scripts/check_arch.sh:89`](../../../../scripts/check_arch.sh#L89) now bans `"investment::\|portfolio::"` (verified on both patterns), `scripts/check_dependencies.py` (4/4) & `test_check_dependencies.py` (17/17), `scripts/check.sh` warning-baseline guard (independently probed on 6 cases), `check_public_api.sh` (89 files), and all 51 `cs-backtest` portfolio/evaluation tests. |

### Independent Verification Outputs (Pass 2)

- **Full Gate (`CARGO_LOCKED=1 CHECK_BASE=5e695c5966aa26532dc01b5c617cc6694a5b21e3 bash scripts/check.sh full`):** exit `0` (37 s) — `cargo fmt --check`, `cargo machete` (0 unused), `test_check_dependencies.py` (17/17), `tools/api-purity` (5/5), `check_dependencies.py` (4/4 across 15 crates), `check_public_api.sh` (89 files clean), `check_arch.sh` (0 warnings across all 15 crates, 0 `.unwrap()`, `notebooks/` 32 files compiled), workspace tests (**43 suites, 938 passed, 0 failed, 14 ignored**, ceiling 15), `cs-cli --features experimental-cli` (120 passed, 0 failed), `library_examples: ok`, `cs-domain` clippy `-D warnings`, `guard: ok`.
- **Stale-Term `rg` Audit (Pass 2, outside `work/`, `Cargo.lock`, `target/`, `docs/adr/0014-*.md`):**
  - `rg -n -i "sleeve"`: **0 hits**.
  - `rg -n -i "cs[-_]investment[-_]math|cs_domain::investment|cs_backtest::investment|\binvestment\b"`: **4 hits**, strictly the intentional ban rules in `scripts/check_arch.sh:89,90,128,131`.
- **Warning-Baseline Guard Negative Probes (Pass 1, script unchanged in Pass 2):** all 6 cases verified (current passes; deleted key, stale key, non-zero new key, raised existing key, and boolean value all fail closed).
- **Reference Runs (Pass 1, zero runtime code changed in Pass 2; `demo_smoke` re-verified in Pass 2):**
  - **Demo (`bash scripts/demo_command.sh`):** exact match to `fixtures/demo_golden.txt` (`Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return -6.45%`, `total_basis $1536.00 (1/1)`, `Mean Daily Return -1.1043%`).
  - **Reference config (`backtest $REF`):** `Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Total P&L (with hedge) $66.55`, `Mean Return -11.00%`, `Std Dev 93.70%`, `Sharpe -0.12`, `Profit Factor 1.11`, `total_basis $1969.85 (8/8)`, `Daily-Normalized Sharpe -1.37`, `Mean Daily Return -4.1027%`.
  - **Attribution, sticky strike (`backtest $REF --pricing-model sticky-strike --attribution` + `jq`):** `Total P&L (with hedge) $60.82`, `Mean Return -11.27%`, `Std Dev 93.49%`, `Sharpe -0.12`, `Profit Factor 1.10`, `total_basis $1974.70 (8/8)`, `Daily-Normalized Sharpe -1.43`, `Mean Daily Return -4.2822%`; `jq` totals identical (`total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`).
  - **Matrix, all default vehicles (`matrix $REF`):** `Opportunities: 99 | Executed: 91 | Dropped: 8`; all 11 vehicle totals identical (`straddle-long $-3034.08`, `straddle-short $3016.00`, `strangle-long $-1268.29`, `strangle-short $1268.29`, `butterfly-call-long $897.90`, `iron-butterfly-short $824.38`, `vertical-call-long $-1301.84`, `vertical-put-long $453.22`, `calendar-call $66.55`, `calendar-put $-23.91`, `calendar-straddle $1036.34`).
- **End-to-End CLI + Notebook Execution (Pass 1, zero notebook/artifact code changed in Pass 2):**
  - `python3 -m py_compile notebooks/signal_risk_allocation/{portfolio_lib.py,12_signal_risk_allocation_explorer.py}`: `py_compile: ok`.
  - Ran `target/debug/cs matrix` → `cs evaluate` → `cs risk-sweep` → `cs allocate` (`q3_alloc_erc_strategies.parquet` + sidecars) → `MPLBACKEND=Agg PORTFOLIO_RESULTS_DIR=<tmp> SAVE_FIGURES=0 ~/.local/share/venvs/cs-rs/bin/python notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py`: exit `0`, printed Stage 1–3 tables including `Strategy Qualification Gate & Attribution (ERC)` with `strategy_id`, ended with `Explorer complete.`.
- **Relative Markdown Link Check (Pass 2):** `BROKEN: []` across all 10 checked docs (`README.md`, `docs/`, initiative docs, `S03-plan.md`, and provisional note).

### Disposition of Implementer Deviations & Out-of-Scope Observations

1. **Renames done with scripts instead of subagents:** **Accepted** — full diff audited line-by-line; the one script typo (`scripts/check_arch.sh:89`) is fixed in Pass 2.
2. **`TRADING_DAYS_PER_YEAR` consolidated into `portfolio/pnl.rs` and `finite_ratio` moved to `evaluation/cost_stress.rs`:** **Approved** — improves `clean-design` R1 and keeps `evaluation::cost_stress` → `evaluation::signal` acyclic.
3. **`passes_min_lot` extracted in `risk_sweep.rs`:** **Approved** — removes inline duplication.
4. **Risk-sweep test adapted to `find_min_viable_equity` closure signature + `make_snap` visibility:** **Approved** — assertion preserved verbatim (`56/56` assertions intact).
5. **`check_arch.sh` banning both `investment` and `portfolio`:** **Approved (fixed in Pass 2)** — lines 89, 90, 128, and 131 all consistently ban both.
6. **`check_arch.sh` standalone needing `PYO3_PYTHON=python3.13`:** **Accepted** — pre-existing host Python 3.15 behavior documented in `CONSTRAINTS.md`; `scripts/check.sh` sets `PYO3_PYTHON` automatically.
7. **Configured notebook venv (`~/.local/share/venvs/cs-rs/bin/python`):** **Resolved** — confirmed healthy in Pass 1 and acknowledged in Pass 2 Implementation Report.

### Checks Still Not Run

- **Cross-earnings and multi-quarter sections of `12_signal_risk_allocation_explorer.py`** (printed `[SKIP]` in the temp smoke run because only single-week pre-earnings matrix outputs were generated; the same `inspect_stage1`/`inspect_stage2`/`inspect_stage3` functions and `_strategies.parquet` schema loaders executed cleanly on real pre-earnings Stage 1–3 outputs).
- **Human visual inspection of rendered figures** from `12_signal_risk_allocation_explorer.py` (`SAVE_FIGURES=0` headless `Agg` backend used).

### Provisional Notes Logged

- [`work/review/2026-12-31/trading-days-per-year-duplicated-across-crates.md`](../../../review/2026-12-31/trading-days-per-year-duplicated-across-crates.md) (`**State:** Open`) — tracks the 4 remaining cross-crate copies of `TRADING_DAYS_PER_YEAR: f64 = 252.0` (`cs-analytics`, `cs-position`, `cs-backtest`).
