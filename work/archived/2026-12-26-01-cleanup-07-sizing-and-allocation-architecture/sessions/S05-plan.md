# S05 Plan: App/CLI Portfolio Wiring, Architecture Guards, and Closeout

- **Session Card:** [`S05-cli-wiring-guards-and-doc-closeout.md`](S05-cli-wiring-guards-and-doc-closeout.md)
- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) (R5)
- **State:** `Committed`
- **Target Branch:** `refactor/sizing-and-allocation-architecture`
- **Base Commit:** `9aaafda6b81d4fae3a7adff840000bdc1199145f`
- **Numbers Move:** None expected (default 1-contract `cs backtest` and `cs matrix`, `fixtures/demo_golden.txt`, and all 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md) stay bit-identical; portfolio execution on `cs backtest` is opt-in via `--account-equity`).
- **Role Tracker:**
  - **Planner:** Gemini Neon (High) — 2026-12-31
  - **Implementer:** Claude Sonnet 5.6 — 2026-12-31
  - **Validator:** Gemini Neon (High) — 2026-12-31

---

## Owner Decisions

### Spec-Level Decisions (Locked 2026-12-30 in [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md))

| ID | Topic | Locked Choice | Status |
|---|---|---|---|
| **D1** | Engine vs. portfolio/sizing boundary (ADR-0014) | **Path 2 (Unified Causal Engine):** One trading engine (backtest = historical feed, live = live feed). Chronological engine execution (`BacktestUseCase::execute_portfolio`) and offline sweeps (`risk-sweep`, `allocate`) drive the single causal `Portfolio`. Default 1-contract execution stays unchanged. | Locked |
| **D2** | Naming: retire `"investment"`, `"PortfolioLedger"`, `"sleeve"` | Workspace-wide plain naming (`cs-portfolio-math`, `cs-domain::portfolio`, `cs-backtest::{portfolio,evaluation}`, `strategy` types) — completed in S03, locked by guards and docs in S05. | Locked |
| **D3** | Ex-post vs. entry-only hygiene flags | Offline `SignalEvaluator` uses ex-post `hygiene_flags_for_snapshot`; causal `Portfolio` uses strictly entry-observable `entry_hygiene_flags_for_snapshot` — documented and tested in S01. | Locked |
| **D4** | Cost-stress scaling in shared `pnl` helpers | Single `scale_trade_pnl` helper in `cs-backtest/src/portfolio/pnl.rs` propagating `CostModel` errors loudly — consolidated in S02, guarded in S05. | Locked |
| **D-S04-4** | Unresolved exits propagation | Never ignore or fabricate `$0` P&L for exit-phase failures on `q > 0` positions; surface `PortfolioBacktestResult::unresolved_exits` and `trades_unresolved_exit` on `StrategyAttribution` / `RiskResponsePoint` across all downstream `cs-app` / `cs-cli` reporting and Parquet/JSON artifacts. | Locked |

### Session-Local Decisions (Locked by Owner 2026-12-31)

Owner reply verbatim: *"approved"* (accepting all three recommended options `D-S05-1 = A`, `D-S05-2 = A`, `D-S05-3 = A`).

| ID | Topic | Locked Decision | Status |
|---|---|---|---|
| **D-S05-1** | `cs backtest` opt-in portfolio CLI flags & default policy | **Option A:** Opt in via `--account-equity <DOLLARS>` with optional `--sizing-policy <target-vol\|fixed-fractional\|bpr-capped>`, `--target-risk <VALUE>` (paired with `--sizing-policy`), `--risk-measure <bs-stress\|max-loss\|rolling-vol>`, `--daily-marks`, `--option-only`. Passing `--account-equity` alone uses `RiskTargetConfig::default()` from `cs-backtest::portfolio`; passing `--sizing-policy` + `--target-risk` without `--risk-measure` uses a new library helper `RiskTargetConfig::default_for_policy(policy)` (`BsStressLoss` for `TargetAnnualizedVol`, `MaxLossOrMargin` for `FixedFractionalRisk`/`BprCapped`, zero defaults in `cs-cli`). Passing any portfolio-only flag without `--account-equity` fails closed. | Locked |
| **D-S05-2** | Persisted `--output` format for portfolio-mode `cs backtest` | **Option A:** Support **both `.json` and `.parquet`** via a new library writer (`cs_data::artifacts::write_portfolio_backtest_result`, wrapped by `cs_app::artifacts::save_portfolio_backtest_result`). `.json` writes one atomic document (`run_config`, summary, realized metrics, `attributions`, `equity_curve`, `sized_trades`, `decisions`, `unresolved_exits`, `dropped_events`, `rebalance_history`). `.parquet` writes a tidy summary table plus sibling sidecars (`_equity_curve`, `_sized_trades`, `_decisions`, `_unresolved_exits`, `_attributions`, `_dropped_events`) matching `cs allocate` conventions. | Locked |
| **D-S05-3** | Additional regression guards in `scripts/check_arch.sh` and `execution_paths_spec.rs` | **Option A:** Add the session-card guards (`Decimal::try_from(.*)\.unwrap_or` ban + single `Decimal::try_from(` owner `error.rs` in `cs-backtest/src/{portfolio,evaluation}/`; at most 1 `fn`/`let` definition each of `can_use_marks` and `scale_trade_pnl` in `cs-backtest/src/`), **plus**: (1) add `portfolio_execution` to Section 6's `<= 600` LOC engine file guard; (2) ban reintroduction of retired `cs-backtest/src/investment`, `cs-domain/src/investment`, and `cs-investment-math`; and (3) add `docs/architecture/bounded-context-map.md` to `PATH_CHECKED_DOCS` in `cs-backtest/tests/execution_paths_spec.rs`. | Locked |
| **D-S05-4** | Inert 1-contract options in portfolio mode (`clean-design` R7, locked 2026-12-31 after Validation Pass 1) | **Option A (with precise reasons + backlog note):** When `--account-equity` is set, fail closed before running if: (1) `--return-basis` is passed on CLI or TOML sets a non-default `[metrics] return_basis` — error explains that portfolio mode measures returns on account equity, not a per-trade return basis (keep default `return_basis = "capital-required"` in TOML accepted so `configs/reference.toml` works); (2) `--attribution` / `[attribution] enabled = true` or `--track-realized-vol` / `[hedging] track_realized_vol = true` is enabled — error explains that portfolio-level Greek attribution / realized-vol reporting is not yet supported in portfolio mode. Portfolio-level attribution & realized-vol reporting is logged as an open feature note in [`portfolio-mode-greek-attribution-and-realized-vol.md`](../../../review/2026-12-31/portfolio-mode-greek-attribution-and-realized-vol.md). Also align `_attributions.parquet` count columns in `cs-data/src/artifacts/portfolio_backtest.rs` from `u32` to `u64`. | Locked |

---

## Finding Provenance & Phase 0 Discovery

### Provenance Table

| Item / Finding | Origin | Crate / Module / File | Live Status (Verified 2026-12-31 at `9aaafda`) |
|---|---|---|---|
| **App/CLI portfolio engine wiring (`SPEC` R5)** | [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) §3 R5; [`S05-cli-wiring-guards-and-doc-closeout.md`](S05-cli-wiring-guards-and-doc-closeout.md); [`S04-plan.md`](S04-plan.md) Deviation #7 & #8 | `cs-app/src/run.rs`, `cs-app/src/artifacts.rs`, `cs-data/src/artifacts/`, `cs-cli/src/{args,commands,output}/` | Confirmed live: `BacktestUseCase::execute_portfolio` and `BacktestUseCase::strategy()` + `PortfolioStrategyStream::from_composed` are wired in `cs-backtest`, but `cs-app` has no `run_portfolio_backtest` facade and `cs backtest` has no portfolio mode flags, terminal display, or artifact writer. `execute_portfolio` runs chronologically/serially (`config.parallel` does not apply; `RecordedRunConfig` should record `parallel: false` in portfolio mode). |
| **Downstream unresolved-exit surfacing (`D-S04-4`)** | [`S04-plan.md`](S04-plan.md) `D-S04-4`; [`S05-cli-wiring-guards-and-doc-closeout.md`](S05-cli-wiring-guards-and-doc-closeout.md) | `cs-data/src/artifacts/portfolio.rs`, `cs-cli/src/commands/portfolio.rs`, new `cs-cli/src/output/portfolio_backtest.rs` | Confirmed live: `RiskResponsePoint::trades_unresolved_exit` and `StrategyAttribution::trades_unresolved_exit` exist in `cs-domain` and serialize in JSON, **but**: (1) `write_risk_response_curves` (`cs-data/src/artifacts/portfolio.rs:615-713`) omits `trades_unresolved_exit` in its Parquet output; (2) `write_portfolio_allocation_result` (`:803-870`) omits `trades_unresolved_exit` in its `_strategies` Parquet sidecar; (3) `RiskSweepRow` (`cs-cli/src/commands/portfolio.rs:246-265`) and `StrategyAllocationRow` (`:349-366`) omit `trades_unresolved_exit` from terminal tables. |
| **Regression guards (`SPEC` R5)** | [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) §3 R5; [`ADR-0014`](../../../../docs/adr/0014-unified-engine-and-portfolio-boundary.md) | `scripts/check_arch.sh`, `scripts/check_dependencies.py`, `cs-backtest/tests/execution_paths_spec.rs` | Confirmed live: (1) `Decimal::try_from` appears exactly once in `cs-backtest/src/{portfolio,evaluation}/` (`cs-backtest/src/portfolio/error.rs:57`, checked, 0 `.unwrap_or`); (2) `can_use_marks` and `scale_trade_pnl` each have exactly 1 `fn`/`let` definition in `cs-backtest/src/` (`cs-backtest/src/portfolio/pnl.rs:42,102`); (3) `scripts/check_dependencies.py`, `test_check_dependencies.py`, `warning_baseline.json`, and `check.sh` have zero stale `investment` patterns; (4) `scripts/check_arch.sh` lines 89–90, 128, 131 intentionally ban both `investment` and `portfolio` leakage outside allowed crates, while Section 6 (`:467`) does not yet cover `portfolio_execution`. |
| **Repo docs sync (`SPEC` R5)** | [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) §3 R5 | `README.md`, `docs/architecture/bounded-context-map.md`, `docs/execution_paths.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/adr/0014-unified-engine-and-portfolio-boundary.md` | Confirmed live: zero stale `investment`/`sleeve`/`cs-investment-math` strings remain in `docs/` or `README.md`, **but**: (1) `docs/architecture/bounded-context-map.md` has stale entries (`cs-cli (clap, polars I/O)`, `cs-analytics` listed as depending on `cs-domain`, `cs-strategy` listing retired `MarketSnapshot` & `strategies/`, `cs-position` missing `sizing/`, `cs-backtest` missing `cs-portfolio-math` and `portfolio/`/`evaluation/`/`portfolio_execution/`, `cs-app` missing `cs-strategy`, Automated Enforcement citing obsolete "126 forbidden-edge rules"); (2) `README.md`, `docs/execution_paths.md`, and `docs/ARCHITECTURE_AND_RUN_SPEC.md` do not yet describe opt-in chronological portfolio execution (`execute_portfolio` / `cs backtest --account-equity`); (3) `docs/adr/0014-unified-engine-and-portfolio-boundary.md` still says "R2–R5 planned" and "Until S02 and S03..."; (4) `docs/adr/README.md` does not exist (verified). |
| **Review records & Initiative 07 closeout** | [`S05-cli-wiring-guards-and-doc-closeout.md`](S05-cli-wiring-guards-and-doc-closeout.md) | `work/review/2026-12-26/01-cleanup/REVIEW-POINTS.md`, `work/review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md`, `work/README.md`, `work/specs/PROGRAM-review-remediation.md`, `work/specs/SPEC-sizing-and-allocation-architecture.md`, Initiative 07 docs | Honest live check: `REVIEW-POINTS.md` rows for `pure_signal.rs` hygiene (`:17`), `APP-17` (`:116`), and `APP-18` (`:117`), plus `portfolio-allocator-f64-to-decimal-zero-fallback.md`, were already flipped to `Done` during S01–S03. What remains stale and must be synced in S05: `work/README.md:99` (still says `S01–S03 done | Sessions S04–S05`), `PROGRAM-review-remediation.md:17`, `SPEC-sizing-and-allocation-architecture.md:3,6`, Initiative 07 `README.md:31-33` (still lists `APP-17` and `f64 -> Decimal` as `Confirmed live`), `AUDIT-sizing-and-allocation-architecture.md` (F3/F4/F6 resolution annotations), and `STATUS.md` / `S05` card. |

### Exact `file:line` Inventory & Guard Baselines (at `9aaafda`)

1. **`cs-backtest/src/portfolio/risk_sweep.rs` (`:40-90`):**
   - Add `pub fn default_for_policy(policy: RiskTargetPolicy) -> Self` on `RiskTargetConfig` (`D-S05-1`): returns `RiskTargetConfig` with `policy` and its compatible default `unit_risk_measure` (`UnitRiskMeasure::BsStressLoss` for `TargetAnnualizedVol`, `UnitRiskMeasure::MaxLossOrMargin` for `FixedFractionalRisk` and `BprCapped`), keeping every policy default in the library (`R3`).
2. **`cs-data/src/artifacts/`:**
   - `portfolio.rs` (982 LOC):
     - Add `trades_unresolved_exit` (`u64`) column to `write_risk_response_curves` Parquet output (`:615-713`).
     - Add `trades_unresolved_exit` (`u64`) column to `write_portfolio_allocation_result` `_strategies` Parquet sidecar (`:803-870`).
     - Promote `dec_to_f64`, `derived_sibling_path`, `RebalanceWeightJsonRow`, `RealizedMetricsJson`, and extract `pub(super) fn write_equity_curve_parquet(equity_curve: &[EquityCurvePoint], output_path: &Path) -> Result<()>` so `portfolio_backtest.rs` reuses them with zero duplication (`R1`).
   - `portfolio_backtest.rs` *(new, ~240–320 LOC)*:
     - Define `pub struct PortfolioBacktestArtifact<'a>` borrowing `run_config: &'a serde_json::Value`, `initial_equity`, `final_equity`, `series_mode`, `total_opportunities`, `realized_metrics`, `summary`, `attributions`, `equity_curve`, `sized_trades`, `decisions`, `unresolved_exits`, `rebalance_history`, `dropped_events: &'a [MatrixDropRow]`.
     - Implement `pub fn write_portfolio_backtest_result(artifact: &PortfolioBacktestArtifact<'_>, output_path: &Path) -> Result<()>` (supporting `.json` and `.parquet` + sibling sidecars per `D-S05-2`, always emitting `unresolved_exits` / `trades_unresolved_exit`).
   - `mod.rs`: declare `mod portfolio_backtest;` and re-export `PortfolioBacktestArtifact`, `write_portfolio_backtest_result`.
3. **`cs-app/src/`:**
   - `run.rs` (203 LOC): add `pub async fn run_portfolio_backtest(config: BacktestConfig, portfolio_config: &PortfolioExecutionConfig, data_source: &DataSourceConfig, earnings_source: &EarningsSourceConfig) -> Result<PortfolioBacktestResult>` constructing `UseCaseFactory::create_backtest(config, data_source, earnings_source)?`, building `PortfolioStrategyStream::from_composed(use_case.strategy().vehicle().id(), use_case.strategy())`, and executing `use_case.execute_portfolio(&[stream], portfolio_config).await`. Add hermetic demo-fixture test in `run.rs` `#[cfg(test)]`.
   - `artifacts.rs` (679 LOC): add `pub fn save_portfolio_backtest_result(result: &PortfolioBacktestResult, run_config: &serde_json::Value, output_path: &Path) -> Result<()>` delegating `result.dropped_events` through `matrix_drops_to_rows` and calling `cs_data::artifacts::write_portfolio_backtest_result`. Extend unit tests in `artifacts.rs` to assert `trades_unresolved_exit` on `sweep.parquet`, `alloc_strategies.parquet`, and `save_portfolio_backtest_result` (both `.json` and `.parquet`, including non-empty `unresolved_exits`).
   - `lib.rs` (22 LOC): re-export `run_portfolio_backtest`.
4. **`cs-cli/src/`:**
   - `args/backtest.rs` (19 LOC): add flattened `PortfolioBacktestArgs` (`account_equity`, `sizing_policy`, `target_risk`, `risk_measure`, `daily_marks`, `option_only`, reusing `RiskSweepPolicyArg` and `RiskMeasureArg` from `args/portfolio.rs`) with a clean validation/conversion method `to_execution_config(&self, config: &BacktestConfig) -> Result<Option<PortfolioExecutionConfig>>` (zero policy defaults in `cs-cli`, failing closed on any flag without `--account-equity` or unpaired `--sizing-policy` / `--target-risk` or non-positive/non-finite inputs).
   - `commands/backtest.rs` (107 LOC): validate output path upfront (`.json` for 1-contract mode; `.json`/`.parquet` via `cs_app::artifacts::validate_output_extension` + `output::check_parent_dir` in portfolio mode per `D-S05-2`); when `portfolio_config` is `Some(p_cfg)`: set `config.capture_daily_marks |= self.args.portfolio.daily_marks`, set `config.parallel = false` before serializing `RecordedRunConfig`, print chronological portfolio header, call `cs_app::run_portfolio_backtest(...)`, display via `PortfolioBacktestOutputHandler::display(&result)`, and save via `cs_app::artifacts::save_portfolio_backtest_result(...)`. When `None`: keep existing 1-contract path 100% untouched.
   - `commands/portfolio.rs`:
     - Add `Unres` column (`trades_unresolved_exit`) to `RiskSweepRow` (`:246-265`) and `StrategyAllocationRow` (`:349-366`), plus a yellow warning line whenever any point/strategy reports `trades_unresolved_exit > 0`.
   - `output/portfolio_backtest.rs` *(new, ~160–200 LOC)* & `output/mod.rs`:
     - Implement `PortfolioBacktestOutputHandler::display(&PortfolioBacktestResult)` formatting pre-computed metrics (summary table, opportunity/execution/skip/unresolved-exit accounting table, prominent warning + details when `result.has_unresolved_exits()`, sample sized trades, dropped-events summary). Zero inline calculations (`clean-design` R3 & `check_arch.sh` math guard).
   - `config/arg_coverage_tests.rs` (`:11-24`): register the new command-consumed portfolio flags in `NOT_CONFIG` and add explicit unit tests proving every flag parses, alters the built `PortfolioExecutionConfig`, or fails closed.
   - `cs-cli/tests/portfolio_backtest_smoke.rs` *(new)*: hermetic `--data-source demo --no-system-config` CLI integration tests covering:
     1. Portfolio mode with `--account-equity 100000` (verifies sized trade execution, equity curve output, zero unresolved exits, and `--output` `.json` + `.parquet` round-trip).
     2. Portfolio mode with small equity (`--account-equity 100`) verifying `SkipReason::MinLotExceedsRiskBudget` / skip count reporting with 0 trades executed.
     3. Portfolio mode with explicit `--sizing-policy target-vol --target-risk 0.15 --risk-measure bs-stress --daily-marks`.
     4. Fail-closed CLI rejections (portfolio flag without `--account-equity`, `--account-equity 0`, `--sizing-policy target-vol --target-risk 0.15 --risk-measure max-loss`, `--sizing-policy` without `--target-risk`).
5. **Guards & Docs:**
   - `scripts/check_arch.sh`: add the S05 guards (and verify zero stale `investment` patterns).
   - `cs-backtest/tests/execution_paths_spec.rs`: add `docs/architecture/bounded-context-map.md` to `PATH_CHECKED_DOCS` (`D-S05-3`) and verify `execute_portfolio` doc coverage.
   - `README.md`, `docs/architecture/bounded-context-map.md`, `docs/execution_paths.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/adr/0014-unified-engine-and-portfolio-boundary.md`.
   - `work/review/2026-12-26/01-cleanup/REVIEW-POINTS.md`, `work/review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md`, `work/README.md`, `work/specs/PROGRAM-review-remediation.md`, `work/specs/SPEC-sizing-and-allocation-architecture.md`, and Initiative 07 docs (`README.md`, `STATUS.md`, `audits/AUDIT-sizing-and-allocation-architecture.md`, `sessions/S05-cli-wiring-guards-and-doc-closeout.md`).
6. **Constraint ceilings verified live (must not regress):**
   - Production `.unwrap()`: `0` (must remain `0`).
   - Production `Result<_, String>`: `72 / 72` cap (add **zero** new `Result<_, String>` anywhere — use `anyhow::Result`, `ArtifactError`, or `PortfolioError`).
   - Production `unwrap_or(0.0)`: `<= 6`.
   - Compiler warnings: `0` across all 15 crates.
   - Ignored tests: `14 / 15` ceiling (add **zero** `#[ignore]`).
   - Unused deps (`cargo machete`): `0`.
   - Engine module files (`backtest_use_case`, `runner`, `matrix`, `portfolio_execution`): `<= 600` LOC each.

---

## Design (`clean-design` Six-Question Check)

1. **Modules (R3, R10):**
   - `cs-backtest/src/portfolio/risk_sweep.rs`: Adds `RiskTargetConfig::default_for_policy` so policy-to-default-risk-measure mapping lives in the library rather than `cs-cli`.
   - `cs-data/src/artifacts/portfolio.rs`: Adds `trades_unresolved_exit` column to Stage 2 (`write_risk_response_curves`) and Stage 3 (`write_portfolio_allocation_result`) Parquet writers, and shares `write_equity_curve_parquet` and JSON DTO helpers within `cs-data::artifacts`.
   - `cs-data/src/artifacts/portfolio_backtest.rs` *(new)*: Single responsibility — persist `PortfolioBacktestArtifact` atomically to JSON or Parquet + sibling sidecars (including `_unresolved_exits`).
   - `cs-app/src/run.rs` & `cs-app/src/artifacts.rs`: Wires `run_portfolio_backtest` (calling `BacktestUseCase::execute_portfolio` via `PortfolioStrategyStream::from_composed(use_case.strategy()...)`) and `save_portfolio_backtest_result` at the shared composition root.
   - `cs-cli/src/args/backtest.rs`: Thin `clap` DTO (`PortfolioBacktestArgs`) reusing `RiskSweepPolicyArg` / `RiskMeasureArg` and converting/validating into `Option<PortfolioExecutionConfig>` with zero policy defaults or calculations.
   - `cs-cli/src/commands/backtest.rs`: Routes `--account-equity` runs to `cs_app::run_portfolio_backtest` and keeps default 1-contract runs untouched.
   - `cs-cli/src/commands/portfolio.rs`: Surfaces `trades_unresolved_exit` (`Unres` column + warning banner) in `cs risk-sweep` and `cs allocate` output.
   - `cs-cli/src/output/portfolio_backtest.rs` *(new)*: Single responsibility — terminal formatting of `PortfolioBacktestResult` (including explicit unresolved-exit reporting) with zero financial/statistical calculations.

2. **Boundaries and Dependency Direction (R3, R4):**
   - Zero changes to any `Cargo.toml` dependency graph (`scripts/check_dependencies.py` allow-list stays untouched).
   - `cs-data` continues to depend only on `cs-domain` (never `cs-backtest`): `PortfolioBacktestArtifact` borrows `cs-domain::portfolio` / `cs-domain::artifacts` types only.
   - `cs-cli` continues to depend on `cs-app` (never `cs-data*` or `polars`): all Parquet/JSON file writing routes through `cs_app::artifacts`.
   - No `env::var`, `home_dir`, or vendor adapters added outside `cs-app` / `cs-cli`.

3. **Interfaces (R5, R7, R8, R11):**
   - `RiskTargetConfig::default_for_policy(policy: RiskTargetPolicy) -> Self` (`cs-backtest::portfolio`) — production caller: `cs-cli/src/args/backtest.rs`.
   - `PortfolioBacktestArtifact<'a>` & `write_portfolio_backtest_result(&PortfolioBacktestArtifact<'_>, &Path) -> Result<(), ArtifactError>` (`cs-data::artifacts`) — production caller: `cs-app/src/artifacts.rs`.
   - `cs_app::run_portfolio_backtest(BacktestConfig, &PortfolioExecutionConfig, &DataSourceConfig, &EarningsSourceConfig) -> Result<PortfolioBacktestResult>` — production caller: `cs-cli/src/commands/backtest.rs` (also connects `BacktestUseCase::strategy()`, `PortfolioStrategyStream::from_composed`, and `BacktestUseCase::execute_portfolio` to production callers, closing S04's R11 phasing!).
   - `cs_app::artifacts::save_portfolio_backtest_result(&PortfolioBacktestResult, &serde_json::Value, &Path) -> Result<()>` — production caller: `cs-cli/src/commands/backtest.rs`.
   - `PortfolioBacktestArgs` (flattened on `BacktestArgs`) — every flag (`--account-equity`, `--sizing-policy`, `--target-risk`, `--risk-measure`, `--daily-marks`, `--option-only`) takes effect or fails closed (`R7`), with units (`DOLLARS`) explicit in clap help and `Decimal` type (`R5`).
   - `PortfolioBacktestOutputHandler::display(&PortfolioBacktestResult)` (`cs-cli::output`) — production caller: `cs-cli/src/commands/backtest.rs`.

4. **Error Handling (R6):**
   - All validation happens before repository wiring or data reads: invalid `--output` extension / missing parent dir, portfolio flags without `--account-equity`, unpaired `--sizing-policy` / `--target-risk`, non-positive `--account-equity`, non-finite / out-of-range `--target-risk`, and incompatible `(policy, risk_measure)` fail closed immediately with descriptive `anyhow::Error` / `PortfolioError::InvalidConfig`.
   - `write_portfolio_backtest_result` uses atomic temp-file writes (`write_atomic` / `write_parquet_atomic`) and checked `dec_to_f64` returning `ArtifactError` (zero `.unwrap()`, zero silent zero substitution).
   - `unresolved_exits` and `trades_unresolved_exit` are explicitly printed (with warning banner + per-trade details) and persisted in every JSON and Parquet output (never silently dropped).

5. **Reuse and Removal (R1, R2, R9):**
   - Searched workspace via `rg` for `RiskSweepPolicyArg`, `RiskMeasureArg`, `matrix_drops_to_rows`, `write_portfolio_allocation_result`, `write_risk_response_curves`, `can_use_marks`, `scale_trade_pnl`, `Decimal::try_from`.
   - **Reused (one owner per concept):**
     - `RiskSweepPolicyArg`, `RiskMeasureArg`, and `RiskTargetPolicy::preset_*` reused by `PortfolioBacktestArgs` (no duplicate CLI enums or policy constructors).
     - `cs_backtest::artifacts::matrix_drops_to_rows` reused by `save_portfolio_backtest_result`.
     - `write_equity_curve_parquet`, `dec_to_f64`, `derived_sibling_path`, `RebalanceWeightJsonRow`, `RealizedMetricsJson` shared inside `cs-data/src/artifacts/`.
     - `BacktestUseCase::execute_portfolio` + `PortfolioStrategyStream::from_composed` + `BacktestUseCase::strategy()` reused directly in `cs_app::run_portfolio_backtest`.
   - **No parallel code paths:** 1-contract `cs backtest` (`--account-equity` omitted) and chronological portfolio `cs backtest` (`--account-equity` provided) are distinct execution modes sharing one config builder (`BacktestConfigBuilder`) and one use-case factory (`UseCaseFactory::create_backtest`).
   - Exhaustive `match` on `RiskSweepPolicyArg` and `SkipReason` (no catch-all hiding new cases — `R9`).

6. **Tests and Checks (R12):**
   - Red-phase guard checks: temporarily inject (then revert) (a) `Decimal::try_from(1.0).unwrap_or(Decimal::ZERO)` in `cs-backtest/src/portfolio/`, (b) a second `fn can_use_marks` (or `let can_use_marks =`) and a second `fn scale_trade_pnl` in `cs-backtest/src/`, confirming `bash scripts/check_arch.sh` fails on each and passes cleanly after revert.
   - Red-phase unit & integration tests written before implementation:
     1. `cs-app/src/artifacts.rs`: tests asserting `trades_unresolved_exit` column in `write_risk_response_curves` Parquet, `_strategies.parquet` of `write_portfolio_allocation_result`, and full `.json`/`.parquet` round-trip of `save_portfolio_backtest_result` (including non-empty `unresolved_exits` and `_unresolved_exits.parquet`).
     2. `cs-app/src/run.rs`: hermetic demo-fixture test calling `run_portfolio_backtest`.
     3. `cs-cli/src/args/backtest.rs` & `cs-cli/src/output/portfolio_backtest.rs`: unit tests for all flag parsing/validation failure modes and terminal display of unresolved exits.
     4. `cs-cli/tests/portfolio_backtest_smoke.rs`: end-to-end hermetic binary invocations of `cs backtest --account-equity ...` (normal sizing + min-lot skip + explicit policy/daily-marks + JSON/Parquet outputs + fail-closed invalid flags).
     5. `cs-backtest/tests/execution_paths_spec.rs`: verifies `docs/architecture/bounded-context-map.md` (`D-S05-3`) and all repo paths in docs exist on disk.

---

## Implementation Plan (Logical Steps)

### Step 1 — Library Policy Default Helper & Artifact Unresolved-Exit Surfacing (`cs-backtest`, `cs-data`, `cs-app`)
- **Files:**
  - `cs-backtest/src/portfolio/risk_sweep.rs`
  - `cs-data/src/artifacts/portfolio.rs`
  - `cs-data/src/artifacts/portfolio_backtest.rs` *(new)*
  - `cs-data/src/artifacts/mod.rs`
  - `cs-app/src/artifacts.rs`
  - `cs-app/src/run.rs`
  - `cs-app/src/lib.rs`
- **Changes:**
  - In `cs-backtest/src/portfolio/risk_sweep.rs`: add `RiskTargetConfig::default_for_policy(policy: RiskTargetPolicy) -> Self` (selecting `UnitRiskMeasure::BsStressLoss` for `TargetAnnualizedVol` and `UnitRiskMeasure::MaxLossOrMargin` for `FixedFractionalRisk` / `BprCapped`, keeping all policy defaults in the library).
  - In `cs-data/src/artifacts/portfolio.rs`:
    - Add `trades_unresolved_exit` (`u64`) column to `write_risk_response_curves` Parquet DataFrame.
    - Add `trades_unresolved_exit` (`u64`) column to `write_portfolio_allocation_result` `_strategies.parquet` DataFrame.
    - Make `dec_to_f64`, `derived_sibling_path`, `RebalanceWeightJsonRow`, `RealizedMetricsJson` `pub(super)`, and extract `pub(super) fn write_equity_curve_parquet(equity_curve: &[EquityCurvePoint], output_path: &Path) -> Result<()>` called by both `write_portfolio_allocation_result` and `write_portfolio_backtest_result`.
  - In `cs-data/src/artifacts/portfolio_backtest.rs` *(new)* and `mod.rs`:
    - Implement `PortfolioBacktestArtifact<'a>` and `write_portfolio_backtest_result`:
      - `.json`: atomic pretty JSON with `run_config`, `initial_equity`, `final_equity`, `series_mode`, `total_opportunities`, `realized_metrics`, `summary`, `attributions`, `equity_curve`, `sized_trades`, `decisions`, `unresolved_exits`, `rebalance_history`, `dropped_events`.
      - `.parquet` (`D-S05-2`): atomic summary `.parquet` (`initial_equity`, `final_equity`, `series_mode`, `total_opportunities`, `dropped_events_count`, `trades_evaluated`, `trades_executed`, `trades_unresolved_exit`, realized metrics) + sibling sidecars `_equity_curve.parquet` (via shared `write_equity_curve_parquet`), `_sized_trades.parquet`, `_decisions.parquet`, `_unresolved_exits.parquet` (always written with full schema even when empty), `_attributions.parquet` (including `trades_unresolved_exit`), and `_dropped_events.parquet`.
  - In `cs-app/src/run.rs` and `lib.rs`:
    - Implement and export `pub async fn run_portfolio_backtest(config: BacktestConfig, portfolio_config: &PortfolioExecutionConfig, data_source: &DataSourceConfig, earnings_source: &EarningsSourceConfig) -> Result<PortfolioBacktestResult>`, wiring `UseCaseFactory::create_backtest`, `PortfolioStrategyStream::from_composed(use_case.strategy().vehicle().id(), use_case.strategy())`, and `use_case.execute_portfolio(&[stream], portfolio_config).await`.
  - In `cs-app/src/artifacts.rs`:
    - Implement `pub fn save_portfolio_backtest_result(result: &PortfolioBacktestResult, run_config: &serde_json::Value, output_path: &Path) -> Result<()>` using `cs_backtest::artifacts::matrix_drops_to_rows` and `cs_data::artifacts::write_portfolio_backtest_result`.
- **Red-phase tests (written & run before implementation):**
  - In `cs-app/src/artifacts.rs`: assert `sweep.parquet` has `trades_unresolved_exit` column (failing before the column is added), assert `alloc_strategies.parquet` has `trades_unresolved_exit` column, and assert `save_portfolio_backtest_result` round-trips a result with 1 `UnresolvedExitRecord` to both `.json` and `.parquet` + sidecars with exact column values.
  - In `cs-app/src/run.rs`: hermetic demo-fixture test invoking `run_portfolio_backtest` on NVDA (`configs/demo.toml` params, `$100,000` equity) and asserting `sized_trades.len() == 1`, `final_equity != initial_equity`, `unresolved_exits.is_empty()`, and `!equity_curve.is_empty()`.

### Step 2 — Thin CLI Wiring & Reporting (`cs-cli`)
- **Files:**
  - `cs-cli/src/args/backtest.rs`
  - `cs-cli/src/args/mod.rs`
  - `cs-cli/src/commands/backtest.rs`
  - `cs-cli/src/commands/portfolio.rs`
  - `cs-cli/src/output/portfolio_backtest.rs` *(new)*
  - `cs-cli/src/output/mod.rs`
  - `cs-cli/src/config/arg_coverage_tests.rs`
  - `cs-cli/tests/portfolio_backtest_smoke.rs` *(new)*
- **Changes:**
  - In `cs-cli/src/args/backtest.rs`:
    - Add `PortfolioBacktestArgs` (flattened onto `BacktestArgs`):
      - `--account-equity <DOLLARS>` (`Option<Decimal>`)
      - `--sizing-policy <target-vol|fixed-fractional|bpr-capped>` (`Option<RiskSweepPolicyArg>`)
      - `--target-risk <VALUE>` (`Option<f64>`)
      - `--risk-measure <bs-stress|max-loss|rolling-vol>` (`Option<RiskMeasureArg>`)
      - `--daily-marks` (`bool`)
      - `--option-only` (`bool`)
    - Implement `PortfolioBacktestArgs::is_portfolio_mode(&self) -> bool` and `PortfolioBacktestArgs::to_execution_config(&self, config: &BacktestConfig) -> Result<Option<PortfolioExecutionConfig>>` (reusing `RiskTargetPolicy::preset_*`, `RiskTargetConfig::default()` / `default_for_policy`, validating `equity > 0`, paired `--sizing-policy`/`--target-risk`, rejecting portfolio flags without `--account-equity`, and propagating `hedge_capital_basis`, `hedge_margin_rate`, `include_hedge_pnl = !option_only`).
  - In `cs-cli/src/commands/backtest.rs`:
    - Before running, branch cleanly on `self.args.portfolio.is_portfolio_mode()`:
      - **Default 1-contract mode (`false`):** unchanged (`BacktestOutputHandler::check_output_path`, `cs_app::run_backtest`, `BacktestOutputHandler::display_with_accounting`, `BacktestOutputHandler::save`).
      - **Portfolio mode (`true`):** check output parent dir & extension upfront (`output::check_parent_dir` + `cs_app::artifacts::validate_output_extension` for `D-S05-2 = A`), build `(mut config, data_source, earnings_source)`, build `portfolio_config = self.args.portfolio.to_execution_config(&config)?`, set `config.capture_daily_marks |= self.args.portfolio.daily_marks`, set `config.parallel = false` before constructing `RecordedRunConfig`, print run header including `Execution: chronological portfolio (serial)` and initial equity/policy, call `cs_app::run_portfolio_backtest(...)`, display with `PortfolioBacktestOutputHandler::display(&result)`, and save with `cs_app::artifacts::save_portfolio_backtest_result(&result, &run_config, output)` if `--output` is set.
  - In `cs-cli/src/output/portfolio_backtest.rs` *(new)* and `output/mod.rs`:
    - Implement `PortfolioBacktestOutputHandler::display(result: &PortfolioBacktestResult)` (plus `format_report(result: &PortfolioBacktestResult) -> String` for deterministic unit testing!):
      - `Portfolio Results:` summary table (Initial Equity, Final Equity, Total Return %, CAGR, Ann Vol, Ann Sharpe, Sortino, Calmar, Max Drawdown %, Worst Day %, Mean/Peak BPR Util %, Series Mode, Binding Regime if `summary.is_some()`).
      - `Execution Accounting:` table (Total Opportunities, Entry Drops, Sizing Decisions, Trades Executed, Skipped Min-Lot, Skipped BPR, Skipped Hygiene, Skipped Other, **Unresolved Exits**).
      - When `result.has_unresolved_exits()`: print explicit warning banner and list every `UnresolvedExitRecord` (`symbol`, `vehicle_id`, `entry_time`, `scheduled_exit_time`, `q`, `capital_committed`, `phase`, `reason`, `details`).
      - Sample Sized Trades (up to 5) and Dropped Events summary (grouped by reason).
      - Strictly zero inline math (uses only precomputed fields on `PortfolioBacktestResult`, passing `check_arch.sh`'s `cs-cli` math guard).
  - In `cs-cli/src/commands/portfolio.rs`:
    - Add `#[tabled(rename = "Unres")] unresolved_exits: usize` to `RiskSweepRow` and `StrategyAllocationRow`, and print an explicit yellow warning if any row has `trades_unresolved_exit > 0`.
  - In `cs-cli/src/config/arg_coverage_tests.rs`:
    - Add `"account_equity"`, `"sizing_policy"`, `"target_risk"`, `"risk_measure"`, `"daily_marks"`, `"option_only"` to `NOT_CONFIG`.
- **Red-phase tests:**
  - `cs-cli/tests/portfolio_backtest_smoke.rs` *(new)*: hermetic demo CLI invocations testing normal portfolio sizing (`--account-equity 100000` with JSON & Parquet outputs), min-lot skip (`--account-equity 100`), explicit policy + daily marks (`--sizing-policy target-vol --target-risk 0.15 --risk-measure bs-stress --daily-marks`), and all fail-closed flag rejection cases.
  - Unit tests in `cs-cli/src/output/portfolio_backtest.rs` asserting non-empty `unresolved_exits` renders the warning and per-trade record details, and in `cs-cli/src/commands/portfolio.rs` asserting `trades_unresolved_exit` appears in `RiskSweepRow` / `StrategyAllocationRow`.

### Step 3 — Architecture Regression Guards (`scripts/check_arch.sh` & `execution_paths_spec.rs`)
- **Files:**
  - `scripts/check_arch.sh`
  - `cs-backtest/tests/execution_paths_spec.rs`
- **Changes:**
  - In `scripts/check_arch.sh` (Section 3, production-code guards):
    - `prod_code_check "no Decimal::try_from unwrap_or in cs-backtest portfolio and evaluation" 'Decimal::try_from\(.*\)\.unwrap_or' cs-backtest/src/portfolio cs-backtest/src/evaluation`
    - `prod_code_check "one decimal_from_f64 conversion owner in cs-backtest portfolio and evaluation" 'Decimal::try_from\(' '!cs-backtest/src/portfolio/error.rs' cs-backtest/src/portfolio cs-backtest/src/evaluation` (`D-S05-3`, catches multi-line fallbacks too)
    - `PROD_MAX=1 prod_code_check "one can_use_marks definition in cs-backtest" '\b(fn|let)\s+can_use_marks\b' cs-backtest/src`
    - `PROD_MAX=1 prod_code_check "one scale_trade_pnl definition in cs-backtest" '\b(fn|let)\s+scale_trade_pnl\b' cs-backtest/src`
    - Check retired `"investment"` directories/crates have not returned (`! -e cs-backtest/src/investment && ! -e cs-domain/src/investment && ! -e cs-investment-math`) (`D-S05-3`).
  - In `scripts/check_arch.sh` (Section 6, engine god-file guard):
    - Extend `for module in backtest_use_case runner matrix portfolio_execution; do` (`D-S05-3`).
  - Verify `scripts/check_dependencies.py` and `scripts/test_check_dependencies.py` have zero stale `investment` patterns.
  - In `cs-backtest/tests/execution_paths_spec.rs`:
    - Add `"docs/architecture/bounded-context-map.md"` to `PATH_CHECKED_DOCS` (`D-S05-3`).
- **Red-phase guard proof (must fail before cleanup, pass after):**
  - Temporarily inject (and immediately revert after recording failure output):
    1. `let _ = Decimal::try_from(1.0).unwrap_or(Decimal::ZERO);` in a production function under `cs-backtest/src/portfolio/` → `bash scripts/check_arch.sh` exits non-zero naming the new guard.
    2. A duplicate `fn can_use_marks` (and/or `let can_use_marks =`) and a duplicate `fn scale_trade_pnl` in production code under `cs-backtest/src/` → `bash scripts/check_arch.sh` exits non-zero naming both single-definition guards.
    3. Verify test literals inside `#[cfg(test)]` / `*_tests.rs` do NOT trigger false positives.

### Step 4 — Repository Documentation Sync & Initiative 07 Closeout
- **Files:**
  - `README.md`
  - `docs/architecture/bounded-context-map.md`
  - `docs/execution_paths.md`
  - `docs/ARCHITECTURE_AND_RUN_SPEC.md`
  - `docs/adr/0014-unified-engine-and-portfolio-boundary.md`
  - `work/review/2026-12-26/01-cleanup/REVIEW-POINTS.md`
  - `work/review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md`
  - `work/README.md`
  - `work/specs/PROGRAM-review-remediation.md`
  - `work/specs/SPEC-sizing-and-allocation-architecture.md`
  - `work/archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/{README.md,STATUS.md,audits/AUDIT-sizing-and-allocation-architecture.md,sessions/S05-cli-wiring-guards-and-doc-closeout.md}`
- **Changes:**
  - `README.md`: document opt-in chronological portfolio sizing on `cs backtest --account-equity ...`, update `cs-backtest` description (`engine`, `portfolio`, `evaluation`).
  - `docs/architecture/bounded-context-map.md`: fix stale crate descriptions & dependency rows (`cs-cli` delegates Parquet/JSON I/O via `cs-app`, `cs-analytics` is a leaf crate, `cs-strategy` lists `SignalSpec` / `VehicleSpec` / `ComposedStrategy` / `rules/` / `selection/`, `cs-position` includes `sizing/`, `cs-backtest` includes `cs-portfolio-math` and `engine/portfolio_execution/`, `portfolio/`, `evaluation/`, `cs-app` includes `cs-strategy`, `cs-domain` notes `portfolio/`, Automated Enforcement matches the 15-crate allow-list in `scripts/check_dependencies.py`, reference ADR-0014).
  - `docs/execution_paths.md` & `docs/ARCHITECTURE_AND_RUN_SPEC.md`: add chronological portfolio mode (`cs backtest --account-equity ...` → `cs-app/src/run.rs::run_portfolio_backtest` → `cs-backtest/src/engine/portfolio_execution/{mod.rs,config.rs,clock.rs}` → `cs-backtest/src/portfolio/state.rs::Portfolio` → `cs-cli/src/output/portfolio_backtest.rs` & `cs-app/src/artifacts.rs::save_portfolio_backtest_result`), noting that chronological portfolio mode runs serially across timestamps.
  - `docs/adr/0014-unified-engine-and-portfolio-boundary.md`: update `Status:` to `Accepted; R1–R5 implemented (S01–S05)` and update `Consequences` from future tense ("S04 adds...", "S05 adds...", "Until S02 and S03...") to implemented state.
  - Closeout records:
    - Confirm `APP-17`, `APP-18`, and the `pure_signal.rs` hygiene row in `REVIEW-POINTS.md` and `portfolio-allocator-f64-to-decimal-zero-fallback.md` are `Done` (noting S05 regression guards where helpful, preserving valid relative links).
    - Update `work/README.md`, `PROGRAM-review-remediation.md`, `SPEC-sizing-and-allocation-architecture.md`, and Initiative 07 `README.md`, `STATUS.md`, `AUDIT-sizing-and-allocation-architecture.md`, and `S05-cli-wiring-guards-and-doc-closeout.md` to reflect S05 `Implemented (uncommitted, awaiting validation)` (and zero broken relative links).

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT** add live feed adapters, broker routing, `cs paper`, or `cs replay` commands (`SPEC-live-paper-trading-and-historical-replay.md`).
- **Do NOT** modify `cs-python` bindings or add `.pyi` stubs (queued in Initiative 8: [`python-research-backtest-api.md`](../../../review/2026-12-29/python-research-backtest-api.md)).
- **Do NOT** refactor `cs-cli/src/commands/portfolio.rs` (`EvaluateCommand` / `RiskSweepCommand` / `AllocateCommand`) to move their existing simulator orchestration into `cs-app` — only add the `Unres` column / warning banner for `trades_unresolved_exit` (`D-S04-4`).
- **Do NOT** refactor `cs-backtest/src/portfolio/state.rs` (857 LOC) or `risk_sweep_tests.rs` (899 LOC) for line-count caps.
- **Do NOT** alter default 1-contract `cs backtest` stdout/JSON output, `fixtures/demo_golden.txt`, or any of the 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md).
- **Do NOT** archive/move `work/archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/` into `work/archived/` (archiving happens only after S05 is committed and merged).
- **Do NOT** weaken `CONSTRAINTS.md`, `scripts/check.sh`, `scripts/warning_baseline.json`, or add any `#[ignore]`, `#[allow(..)]`, `.unwrap()`, `Result<_, String>`, `todo!()`, or `unimplemented!()` in production code.

---

## Verification & Parity Checklist

1. **Red-phase guard verification:**
   - Confirm new `scripts/check_arch.sh` guards fail on injected `Decimal::try_from(...).unwrap_or(...)`, duplicate `fn`/`let can_use_marks`, and duplicate `fn`/`let scale_trade_pnl`, and pass cleanly on the live tree without false-positiving on test code.
2. **Targeted unit & integration suites:**
   - `cargo test --locked -p cs-data --lib artifacts`
   - `cargo test --locked -p cs-app`
   - `cargo test --locked -p cs-backtest --test execution_paths_spec --test run_contract_spec`
   - `cargo test --locked -p cs-cli --test portfolio_backtest_smoke --test demo_smoke --test canonical_help`
   - `cargo test --locked -p cs-cli --lib`
3. **End-to-end runtime CLI execution (real binaries, not compile-only):**
   - **Hermetic demo portfolio backtest:**
     `NO_COLOR=1 cargo run --locked --no-default-features -p cs-cli --bin cs -- backtest --data-source demo --no-system-config --conf configs/demo.toml --start 2024-08-14 --end 2024-08-28 --account-equity 100000 --output <tmp>/demo_pf.parquet` (and `.json`), verifying non-zero sized trade, equity curve, and artifact files exist and parse cleanly.
   - **Real market data portfolio backtest** *(closes S04's deferred real-data check)*:
     `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --account-equity 100000 --sizing-policy target-vol --target-risk 0.15 --risk-measure bs-stress --output <tmp>/ref_pf.json` — verify exit `0`, sized trades, equity curve, and zero panics/silent drops.
   - **Staged CLI smoke (`cs matrix` → `cs evaluate` → `cs risk-sweep` → `cs allocate`)** on a temp matrix artifact (verifying `Unres` columns and `trades_unresolved_exit` Parquet schema).
4. **Full repository gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=9aaafda6b81d4fae3a7adff840000bdc1199145f bash scripts/check.sh full`
   - Must exit `0`: `cargo fmt --all -- --check`, `cargo machete`, `test_check_dependencies.py`, `tools/api-purity`, `check_arch.sh` (0 warnings across 15 crates, 0 `.unwrap()`, `<= 72` `Result<_, String>`, `<= 6` `unwrap_or(0.0)`, `<= 600` LOC engine files), full `cargo test --workspace` (`<= 15` ignored), `cs-cli --features experimental-cli`, `demo_smoke` (`fixtures/demo_golden.txt` byte-identical), `library_examples`, `cargo clippy -p cs-domain -- -D warnings`, and `guard`.
5. **Markdown relative-link verification:**
   - Verify zero broken relative links across all edited `docs/` and `work/` markdown files.
6. **Reference runs (`CONSTRAINTS.md`) — before & after (zero number movement expected):**
   - **Demo:** `bash scripts/demo_command.sh` — `Results:` bit-identical to `fixtures/demo_golden.txt`.
   - **Reference config:** `cs backtest $REF` — tables from `Results:` down to `Sample Trades` bit-identical.
   - **Attribution, sticky strike:** `cs backtest $REF --pricing-model sticky-strike --attribution --output $OUT` + `jq` totals — bit-identical.
   - **Matrix, all default vehicles:** `cs matrix $REF` — `Matrix Results:` to end bit-identical.
   - **Expected number movement:** None.

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Claude Code), 2026-12-31.
- **HEAD / Working Tree Check:** `HEAD` is `9aaafda6b81d4fae3a7adff840000bdc1199145f`, equal to the Base Commit. Everything is uncommitted and nothing is staged.

### Open issue for the owner (not in the plan, not fixed)

In portfolio mode (`cs backtest --account-equity`), two existing options are accepted and have no effect: `--return-basis` and `--attribution`. The chronological engine does not read the return basis, and the portfolio report and artifacts carry no position attribution. This breaks `clean-design` rule R7 (every option takes effect or is rejected). Choosing between rejecting them and reporting them is a design decision outside the approved scope.

- **Option A (recommended):** reject both with an error when `--account-equity` is given. It is a few lines in `PortfolioBacktestArgs` or the command, plus one test. TOML settings for the same fields need the same decision.
- **Option B:** leave them ignored and record the exception here with the session that will fix it.

### Red-Phase Failure Outputs

- `scripts/check_arch.sh` with an injected `Decimal::try_from(1.0).unwrap_or(..)`, a second `fn can_use_marks`, a `let scale_trade_pnl` and a second `fn scale_trade_pnl` in `cs-backtest/src/portfolio/pnl.rs`: all four new guards printed `FAIL` naming the injected lines. An empty `cs-investment-math` directory printed `FAIL retired path cs-investment-math has returned`. All passed on the clean tree. Injections were reverted.
- `execution_paths_spec` after adding the context map: `no repo path found in docs/architecture/bounded-context-map.md`.
- `cargo test -p cs-app`: did not compile (`cannot find function save_portfolio_backtest_result`, `run_portfolio_backtest`, `PortfolioExecutionConfig`). The new column assertions were therefore not observed failing on their own.
- `portfolio_backtest_smoke`: 4 of 4 failed with `unexpected argument '--account-equity'`.

### Files Modified (Grouped by Step)

1. Library: `cs-backtest/src/portfolio/risk_sweep.rs`, `cs-data/src/artifacts/{mod.rs,portfolio.rs,portfolio_backtest.rs}`, `cs-app/src/{artifacts.rs,run.rs,lib.rs}`, `cs-app/Cargo.toml`.
2. CLI: `cs-cli/src/args/{backtest.rs,portfolio.rs}`, `commands/{backtest.rs,portfolio.rs}`, `output/{mod.rs,portfolio_backtest.rs}`, `config/{arg_coverage_tests.rs,builder/tests.rs}`, `tests/portfolio_backtest_smoke.rs`.
3. Guards: `scripts/check_arch.sh`, `cs-backtest/tests/execution_paths_spec.rs`.
4. Docs: `README.md`, `docs/{ARCHITECTURE_AND_RUN_SPEC.md,execution_paths.md}`, `docs/architecture/bounded-context-map.md`, ADR-0014, and the closeout records under `work/`. `REVIEW-POINTS.md` and the `f64 -> Decimal` note already said Done and were not edited.

### Verification & Parity Command Outputs

- `CARGO_LOCKED=1 CHECK_BASE=9aaafda… bash scripts/check.sh full`: exit 0; 45 suites, 963 passed, 0 failed, 14 ignored (ceiling 15); all architecture checks passed.
- Demo portfolio run (`configs/demo.toml`, `$100,000`): 1 trade, q=1, net P&L `$-99.00`; `.json` written, and `.parquet` with its 6 sidecars.
- Real-data portfolio run (reference symbols and week, target-vol 0.15, bs-stress): exit 0; 9 opportunities, 1 entry drop, 8 decisions, 5 trades, 3 hygiene skips, 0 unresolved, final equity `$96,982.14`.
- Real-data runs with default sizing: final equity `$97,642.99` both without and with `--hedge`; `--hedge --daily-marks` reports `daily_mtm`.
- Staged run `cs matrix` → `evaluate` → `risk-sweep` → `allocate`: all exit 0, `Unres` column shows 0, both Parquet outputs contain `trades_unresolved_exit`.
- Markdown relative links in the edited files: 13 files, 0 broken.

### Reference Runs (Before vs. After)

Demo, reference config, sticky-strike attribution (tables and `jq` totals) and matrix are identical before and after (compared with trade order and log timestamps ignored).

- **Significant Result Entries Written:** none.
- **Checks Not Run:** a portfolio run with a hedge that visibly trades. `--hedge` alone did not change the result on the reference week, so hedged portfolio P&L is not verified end to end. A run with real unresolved exits does not occur in these data; the warning is covered by a unit test only.

### Deviations / Out-of-Scope Observations

- `cs-app/Cargo.toml`: `serde_json` moved from dev-dependency to dependency, needed by `save_portfolio_backtest_result`. No internal edge and no `Cargo.lock` change. The plan said no manifest graph changes.
- `RiskSweepPolicyArg::preset` was extracted from `parse_target_grid` so both commands share one policy constructor (not in the plan).
- No `is_portfolio_mode` method; the command reads `account_equity` and `to_execution_config` returns `None`.
- The terminal report counts skip reasons from `decisions` (exhaustive `match`); the plan said precomputed fields only. No financial maths.
- The `_dropped_events` sidecar reuses `write_matrix_drop_rows`. `rebalance_history` is written to JSON only; it is always empty for single-strategy runs.
- The `Unres` warning is unit-tested through its helper `unresolved_warning`, not through the two table row structs.

### Fix Pass 1 (`D-S05-4`)

- **Implementer:** Claude Sonnet 5.6 (Claude Code), 2026-12-31. `HEAD` is still `9aaafda`; everything is uncommitted and nothing is staged. This closes the *Open issue for the owner* above.
- **Red phase:** `options_the_portfolio_cannot_report_are_rejected` failed because the first case (`--return-basis`) ran to completion. The new `u64` assertion on `_attributions.parquet` was written before the change but was not run on its own.
- **Changes:** `cs-cli/src/args/backtest.rs` (`to_execution_config` rejects the three options; it now also takes whether `--return-basis` was typed), `commands/backtest.rs`, `tests/portfolio_backtest_smoke.rs` (6 rejected cases and the accepted default TOML basis), `cs-data/src/artifacts/portfolio_backtest.rs` (`u64` counts), `cs-app/src/artifacts.rs` (assertion), `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/execution_paths.md`.
- **Covered by smoke tests only:** the plan asked for unit and CLI tests; each case is tested once, through the CLI.
- **Verification:** `check.sh full` with `CHECK_BASE=9aaafda…` exit 0; 56 suites, 1098 passed, 0 failed, 14 ignored (this count includes the `experimental-cli` run). `configs/reference.toml` portfolio run: final equity `$96,982.14`, 5 trades, 0 unresolved, as before.
- **Reference runs:** demo identical to the golden file; reference config, sticky-strike attribution totals and matrix show the values recorded in Validation Pass 1. No significant result.
- **Checks not run:** none beyond the unresolved-exit real-data case already listed.
- **Observation:** `[hedging] track_realized_vol = true` with hedging off is still accepted and does nothing, in both modes. The config builder drops it before this check, which is older behaviour.

---

## Validation Report

### Pass 1 (2026-12-31)

- **Validator:** Gemini Neon (High) — 2026-12-31
- **Verdict:** `NEEDS FIXES`
- **HEAD / Working Tree Check:** Confirmed `HEAD == 9aaafda6b81d4fae3a7adff840000bdc1199145f` (Base Commit) on branch `refactor/sizing-and-allocation-architecture`; all changes are uncommitted (`28` modified files + `4` untracked files).

#### Audit Checklist

| Area | Status | Evidence |
|---|---|---|
| **Owner Decisions (`D1`–`D4`, `D-S04-4`, `D-S05-1`–`D-S05-3`)** | **Pass** | `D-S05-1`: `--account-equity` opt-in with `--sizing-policy`, `--target-risk`, `--risk-measure`, `--daily-marks`, `--option-only` in `cs-cli/src/args/backtest.rs:31-98` and library `RiskTargetConfig::default_for_policy` in `cs-backtest/src/portfolio/risk_sweep.rs:63-75`. `D-S05-2`: `.json` and `.parquet` + 6 sidecars in `cs-data/src/artifacts/portfolio_backtest.rs:64-272` wrapped by `cs-app/src/artifacts.rs:21-44`. `D-S04-4`: `trades_unresolved_exit` added to `sweep.parquet` (`cs-data/src/artifacts/portfolio.rs:609,645,675`), `alloc_strategies.parquet` (`:833,864,882`), `portfolio_backtest` JSON/Parquet (`portfolio_backtest.rs:179,233-250,264`), `RiskSweepRow`/`StrategyAllocationRow` `Unres` column + warning (`cs-cli/src/commands/portfolio.rs:231-235,270,380`), and `PortfolioBacktestOutputHandler` (`cs-cli/src/output/portfolio_backtest.rs:34-55`). `D-S05-3`: all 5 guards + `portfolio_execution` god-file cap added to `scripts/check_arch.sh:400-409,478`, and `docs/architecture/bounded-context-map.md` added to `PATH_CHECKED_DOCS` (`cs-backtest/tests/execution_paths_spec.rs:48-55`). |
| **Spec Rules (`SPEC` R5) & Session Card** | **Pass** | App/CLI wiring, unresolved-exit surfacing, architecture guards, doc sync, and closeout records all match `SPEC` R5 and `S05` session card. |
| **Guards, Tests & Caps** | **Pass** | `scripts/check.sh full` exits `0`: `0` warnings across all 15 crates, `0` `.unwrap()`, `<= 72` `Result<_, String>`, `<= 6` `unwrap_or(0.0)`, `0` unused deps (`cargo machete`), `0` new suppressions/stubs (`guard: ok`), `45` suites / `963` passed / `0` failed / `14` ignored (`<= 15`). `prod_code_check` guards skip `#[cfg(test)]` and `*_tests.rs` (zero false positives) and catch production regressions. |
| **`clean-design` Rules (R1–R12)** | **Fail (Blocking Issue 1)** | **R7 breach (no recorded owner exception):** in portfolio mode (`cs backtest --account-equity`), `--return-basis` (and non-default `[metrics] return_basis`), `--attribution` / `[attribution] enabled = true`, and `--track-realized-vol` / `[hedging] track_realized_vol = true` are silently accepted and have zero observable effect on the portfolio report or saved artifacts (surfaced honestly by the Implementer under *Open issue for the owner*). |
| **Scope Boundaries** | **Pass** | Zero live-feed/broker additions, zero `cs-python` changes, zero refactoring of `cs evaluate`/`cs risk-sweep`/`cs allocate` orchestration, zero changes to 1-contract execution path or `fixtures/demo_golden.txt`, initiative folder not archived. |
| **Parity & Reference Runs** | **Pass** | All 4 reference runs in `CONSTRAINTS.md` independently re-run and verified bit-identical to S04 baseline and `fixtures/demo_golden.txt`. |
| **Significant Results** | **Pass** | Zero numbers moved; no entry required. |
| **Docs & Relative Links** | **Pass** | `README.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/adr/0014-unified-engine-and-portfolio-boundary.md`, `docs/architecture/bounded-context-map.md`, `docs/execution_paths.md`, `work/README.md`, `work/specs/{PROGRAM,SPEC}*`, and Initiative 07 docs are consistent; `314` relative links across `15` markdown files verified with `0` broken. |

#### `clean-design` Checklist (R1–R12)

| Rule | Verdict | Evidence (`file:line`) |
|---|---|---|
| **R1** | **yes** | `rg` across `cs-*/src/` confirmed single definitions for `RiskTargetConfig::default_for_policy` (`cs-backtest/src/portfolio/risk_sweep.rs:63`), `write_portfolio_backtest_result` (`cs-data/src/artifacts/portfolio_backtest.rs:64`), `write_equity_curve_parquet` (`cs-data/src/artifacts/portfolio.rs:976`), `save_portfolio_backtest_result` (`cs-app/src/artifacts.rs:21`), `run_portfolio_backtest` (`cs-app/src/run.rs:81`), `PortfolioBacktestOutputHandler` (`cs-cli/src/output/portfolio_backtest.rs:15`), `RiskSweepPolicyArg::preset` (`cs-cli/src/args/portfolio.rs:47`), `can_use_marks`/`scale_trade_pnl` (`cs-backtest/src/portfolio/pnl.rs:42,102`), and `decimal_from_f64` (`cs-backtest/src/portfolio/error.rs:57`). |
| **R2** | **yes** | Inline policy matching in `RiskSweepArgs::parse_target_grid` (`cs-cli/src/args/portfolio.rs:209`), inline equity-curve Parquet writing (`cs-data/src/artifacts/portfolio.rs:968`), and inline JSON DTO conversions (`:764-765`) were removed and unified onto the shared helpers. |
| **R3** | **yes** | `cs-cli/src/args/backtest.rs:80-87` delegates all policy defaults to `RiskTargetConfig::default()` / `default_for_policy`; `cs-cli/src/commands/backtest.rs:112-122` only parses, calls `cs_app::{run_portfolio_backtest, artifacts::save_portfolio_backtest_result}`, and prints via `PortfolioBacktestOutputHandler`; `cs-cli/src/output/portfolio_backtest.rs` holds zero financial/statistical maths (`check_arch.sh` passes). |
| **R4** | **yes** | Zero internal dependency edges added (`check_dependencies.py`: 4/4 passed); `cs-cli` has zero `polars` or `cs-data*` imports; `cs-data` imports only `cs-domain`; `cs-app/Cargo.toml:28` promoted `serde_json` from dev-dep to dep (no `Cargo.lock` change, `cargo machete` clean). |
| **R5** | **yes** | `PortfolioBacktestArgs::to_execution_config` (`cs-cli/src/args/backtest.rs:59-98`) validates `equity > 0`, paired `--sizing-policy`/`--target-risk`, finite/in-range targets (`args/portfolio.rs:47-70`), and `risk.validate()?` before any IO; units (`DOLLARS`) are stated in `value_name` and `Decimal` field docs (`args/backtest.rs:33`, `portfolio_backtest.rs:26-29`). |
| **R6** | **yes** | Invalid flags/extensions/parent dirs fail closed before work starts (`commands/backtest.rs:56-68`, `args/backtest.rs:63-95`); `dec_to_f64` propagates `ArtifactError` (`portfolio_backtest.rs:106-112`); `unresolved_exits` and `trades_unresolved_exit` are surfaced explicitly in terminal output and JSON/Parquet artifacts with zero silent `$0` substitution. |
| **R7** | **no** | **Blocking Issue 1:** Every new `--account-equity` / `--sizing-policy` / `--target-risk` / `--risk-measure` / `--daily-marks` / `--option-only` flag takes effect or fails closed, **but** in portfolio mode `cs-cli/src/commands/backtest.rs:64-70` silently accepts `--return-basis` (and non-default `[metrics] return_basis`), `--attribution` / `[attribution] enabled = true`, and `--track-realized-vol` / `[hedging] track_realized_vol = true`, none of which has any effect on portfolio execution output or persisted artifacts (`PortfolioBacktestOutputHandler` and `save_portfolio_backtest_result` never read `config.return_basis` or `PortfolioBacktestResult::executed_results`). No owner exception is recorded in this plan. |
| **R8** | **yes** | Both default 1-contract and portfolio `cs backtest` share `BacktestConfigBuilder` and `UseCaseFactory::create_backtest`; `run_portfolio_backtest` drives the single `BacktestUseCase::execute_portfolio` / `Portfolio` engine tested by S04's parity suite and S05's demo/real-data runs. |
| **R9** | **yes** | Exhaustive matches on `RiskTargetPolicy` (`cs-backtest/src/portfolio/risk_sweep.rs:64-69`), `RiskSweepPolicyArg` (`cs-cli/src/args/portfolio.rs:52-68`), and `SkipReason` (`cs-cli/src/output/portfolio_backtest.rs:80-89`) with zero catch-all branches. |
| **R10** | **yes** | One-sentence job per new/changed module: `cs-data/src/artifacts/portfolio_backtest.rs` (272 LOC: atomic JSON/Parquet serialization of one chronological portfolio backtest), `cs-cli/src/output/portfolio_backtest.rs` (217 LOC: terminal formatting of `PortfolioBacktestResult` and unresolved-exit warnings), `cs-cli/src/args/backtest.rs` (149 LOC: CLI DTO and upfront validation for `cs backtest`), `cs-cli/src/commands/backtest.rs` (139 LOC: dispatch `cs backtest` to 1-contract or chronological portfolio facade), `cs-app/src/run.rs` (+19 prod LOC: shared composition-root run facades), `cs-app/src/artifacts.rs` (+30 prod LOC: shared artifact-save facades). |
| **R11** | **yes** | Every new public symbol (`default_for_policy`, `PortfolioBacktestArtifact`, `write_portfolio_backtest_result`, `run_portfolio_backtest`, `save_portfolio_backtest_result`, `PortfolioBacktestOutputHandler`, `RiskSweepPolicyArg::preset`) has a production caller; S04's `BacktestUseCase::strategy()`, `PortfolioStrategyStream::from_composed`, and `BacktestUseCase::execute_portfolio` now have their production caller in `cs-app/src/run.rs:88-93`; `cargo machete` reports 0 unused dependencies. |
| **R12** | **yes** | Red-phase failures recorded for the `scripts/check_arch.sh` guards, `execution_paths_spec`, and `portfolio_backtest_smoke` (`cs-app` tests failed to compile prior to new functions); all guards fail closed on missing paths or regressions; `portfolio_backtest_smoke` is hermetic (temp `HOME`, demo fixtures, no system config or clock dependence). |

#### Independent Verification Outputs

- **`CARGO_LOCKED=1 CHECK_BASE=9aaafda6b81d4fae3a7adff840000bdc1199145f bash scripts/check.sh full`:** exit `0` (41 s) — `cargo fmt --all -- --check`, `cargo machete` (0 unused), `test_check_dependencies.py` (17/17), `tools/api-purity` (5/5), `check_dependencies.py` (4/4), `check_public_api.sh` (89 files clean), `check_arch.sh` (all new S05 guards OK; 0 warnings across all 15 crates; 0 `.unwrap()`; caps respected; `portfolio_execution` <= 600 LOC), workspace tests (**45 suites, 963 passed, 0 failed, 14 ignored**, ceiling 15), `cs-cli --features experimental-cli` (128 passed, 0 failed), `demo_smoke` (pass), `library_examples: ok`, `cargo clippy -p cs-domain -- -D warnings` (0 warnings), `guard: ok`.
- **Hermetic demo portfolio backtest (`--account-equity 100000`, `.parquet` + `.json`):** exit `0`; `Initial Equity $100000.00`, `Final Equity $99901.00`, `Trades Executed 1` (`NVDA straddle-long q=1 | net P&L: $-99.00 | capital: $1536.00`), `Unresolved Exits 0`, `equity_curve_len 5`, `parallel: false`; `.json`, `.parquet`, and all 6 sidecar `.parquet` files written and parsed cleanly.
- **Real-data portfolio backtest (`configs/reference.toml`, 2025-07-21..2025-07-25, `--account-equity 100000 --sizing-policy target-vol --target-risk 0.15 --risk-measure bs-stress`):** exit `0`; `Total Opportunities 9`, `Entry Drops 1`, `Sizing Decisions 8`, `Trades Executed 5`, `Skipped Hygiene 3`, `Unresolved Exits 0`, `Final Equity $96982.14`, `Series Mode cohort_realized`.
- **Real-data hedged portfolio backtest *(independently closes Implementer's "Checks Not Run" hedge gap)*:**
  - Default unhedged (`--account-equity 100000`): `Final Equity $97642.99`, `Series Mode cohort_realized`, `Trades Executed 5`.
  - Hedged (`--account-equity 100000 --hedge --hedge-strategy time --hedge-interval-hours 1 --daily-marks`): `Final Equity $99173.39`, `Series Mode daily_mtm`, `Trades Executed 5` — confirms hedging visibly trades and flows into portfolio equity and daily MTM marks.
  - Hedged with `--option-only`: `Final Equity $97642.99`, `Series Mode cohort_realized`, `Trades Executed 5` — confirms `--option-only` cleanly excludes stock-hedge P&L.
- **Staged CLI smoke (`cs matrix` → `cs evaluate` → `cs risk-sweep` → `cs allocate`):** all exit `0`; both `Stage 2 Risk-Response Sweep` and `Stage 3 Portfolio Allocation Report` print the `Unres` column (`0`), and both `sweep.parquet` and `alloc_strategies.parquet` contain `trades_unresolved_exit`.
- **Markdown relative links:** `314` relative links across `15` modified/referenced files checked, `0` broken.

#### Reference Runs Comparison (Independent Re-Run vs. S04 Baseline)

- **Demo (`bash scripts/demo_command.sh`):** exit `0`, `diff -u fixtures/demo_golden.txt -` empty (`DEMO_GOLDEN_IDENTICAL`).
- **Reference config (`cs backtest $REF`):** exit `0`, bit-identical (`Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Total P&L (with hedge) $66.55`, `Mean Return -11.00%`, `Std Dev 93.70%`, `Sharpe -0.12`, `Profit Factor 1.11`, `total_basis $1969.85 (8/8)`, `Daily-Normalized Sharpe -1.37`, `Mean Daily Return -4.1027%`).
- **Attribution, sticky strike (`cs backtest $REF --pricing-model sticky-strike --attribution` + `jq`):** exit `0`, bit-identical (`total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`).
- **Matrix, all default vehicles (`cs matrix $REF`):** exit `0`, bit-identical (`Opportunities: 99 | Executed: 91 | Dropped: 8`; all 11 vehicle rows identical).

#### Disposition of Implementer Deviations

1. `cs-app/Cargo.toml` (`serde_json` dev-dep → dep): **Accepted** — required by `save_portfolio_backtest_result`, zero new internal edges, `Cargo.lock` unchanged, `check_dependencies.py` & `cargo machete` pass.
2. `RiskSweepPolicyArg::preset` extraction (`cs-cli/src/args/portfolio.rs:47`): **Accepted** — improves R1 reuse across `cs risk-sweep` and `cs backtest`.
3. Omitting `is_portfolio_mode` helper in favor of `account_equity.is_some()` / `to_execution_config`: **Accepted**.
4. Exhaustive `SkipReason` tally in `cs-cli/src/output/portfolio_backtest.rs:78-90`: **Accepted** — zero financial maths, enforces R9 exhaustiveness.
5. `_dropped_events` reusing `write_matrix_drop_rows`; `rebalance_history` JSON-only: **Accepted**.
6. `unresolved_warning` unit-tested directly (`cs-cli/src/commands/portfolio.rs:1158-1164`): **Accepted**.
7. *(Non-blocking consistency note for fix pass)*: `cs-data/src/artifacts/portfolio_backtest.rs:257-266` writes `_attributions.parquet` count columns (`trades_executed`, `trades_skipped_min_lot`, `trades_skipped_bpr`, `trades_unresolved_exit`) as `u32`, whereas the summary table (`:175-180`), `sweep.parquet` (`portfolio.rs:643-645`), and `alloc_strategies.parquet` (`:861-864`) write them as `u64`. Aligning `_attributions.parquet` to `u64` during the fix pass is recommended for uniform Parquet schemas.

#### Blocking Issues (`NEEDS FIXES`)

1. **`clean-design` R7 breach — silent no-op options in portfolio mode (`cs-cli/src/commands/backtest.rs:64-70`, `cs-cli/src/args/backtest.rs:59-98`):**
   - When `--account-equity` is supplied, `cs backtest` silently accepts options that have no observable effect on portfolio output or artifacts:
     - `--return-basis` (and non-default TOML `[metrics] return_basis`; note `configs/reference.toml` sets the default `return_basis = "capital-required"`, which must remain accepted so `--conf configs/reference.toml --account-equity ...` keeps working),
     - `--attribution` (and `--attribution-vol-source` / `--attribution-snapshots` / TOML `[attribution] enabled = true`; attribution is computed onto `executed_results` but never displayed or saved by `PortfolioBacktestOutputHandler` or `save_portfolio_backtest_result`),
     - `--track-realized-vol` (and TOML `[hedging] track_realized_vol = true`; same — only stored on `executed_results`, never displayed or saved in portfolio mode).
   - **Locked fix (`D-S05-4` — Owner confirmed Option A with precise reasons + backlog note):**
     - Reject explicit CLI `--return-basis` or non-default `config.return_basis` (`!= ReturnBasis::default()`) with a precise message stating that portfolio mode measures returns on account equity rather than a per-trade return basis (keeping default TOML `return_basis = "capital-required"` accepted so `configs/reference.toml` works).
     - Reject enabled `config.attribution_config` (`--attribution` / `[attribution] enabled = true`) and `config.hedge_config.track_realized_vol` (`--track-realized-vol` / `[hedging] track_realized_vol = true`) with a precise message stating that portfolio-level Greek attribution / realized-vol reporting is not yet supported in portfolio mode.
     - Add red-phase → green-phase unit and CLI smoke tests covering each rejected flag/config case (and confirming `--conf configs/reference.toml --account-equity ...` still succeeds).
     - Align `_attributions.parquet` count columns in `cs-data/src/artifacts/portfolio_backtest.rs:257-266` from `u32` to `u64` to match `summary`, `sweep.parquet`, and `alloc_strategies.parquet`.

#### Checks Still Not Run

- **Real-data run with a live unresolved exit:** none of the demo or reference-week symbols produce an exit-phase drop after a sized entry (`Unres = 0` on live data). Covered deterministically by unit tests (`cs-app/src/artifacts.rs::portfolio_result_round_trips_unresolved_exits_to_json_and_parquet`, `cs-cli/src/output/portfolio_backtest.rs::an_unresolved_exit_is_named_with_its_size_and_reason`, `cs-cli/src/commands/portfolio.rs::unresolved_exits_raise_a_warning_only_when_present`) and S04's engine semantics test (`cs-backtest/src/engine/portfolio_execution/tests/semantics.rs`). *(Note: the Implementer's hedged-run gap was independently executed and verified above.)*

#### Provisional Notes Logged

- [`work/review/2026-12-31/portfolio-mode-greek-attribution-and-realized-vol.md`](../../../review/2026-12-31/portfolio-mode-greek-attribution-and-realized-vol.md) (`**State:** Open`) — backlog feature note for sized portfolio-level Greek P&L attribution and realized-vol reporting.

#### Next Step

- Run `/session-execution implement S05` for the targeted Fix Pass 1 implementing `D-S05-4`, then re-run `/session-execution validate S05`.

---

### Pass 2 (2026-12-31)

- **Validator:** Gemini Neon (High) — 2026-12-31
- **Verdict:** `PASS`
- **HEAD / Working Tree Check:** Confirmed `HEAD == 9aaafda6b81d4fae3a7adff840000bdc1199145f` (Base Commit) on branch `refactor/sizing-and-allocation-architecture`; all changes remain uncommitted (`28` modified files + `6` untracked files including `S05-plan.md` and two loose review notes under `work/review/2026-12-31/`).

#### Audit Checklist

| Area | Status | Evidence |
|---|---|---|
| **Owner Decisions (`D1`–`D4`, `D-S04-4`, `D-S05-1`–`D-S05-4`)** | **Pass** | All Pass 1 decisions remain intact, plus `D-S05-4` is implemented faithfully: `cs-cli/src/args/backtest.rs:80-95` rejects explicit CLI `--return-basis` (`return_basis_given`) or non-default `config.return_basis` with an account-equity explanation while keeping default TOML `[metrics] return_basis = "capital-required"` accepted; rejects `config.attribution_config.is_some()` and `config.hedge_config.track_realized_vol` with precise "not yet supported" errors (`attribution` checked first since it also turns `track_realized_vol` on); `cs-cli/src/commands/backtest.rs:64-67` passes `self.args.common.metrics.return_basis.is_some()`; `cs-data/src/artifacts/portfolio_backtest.rs:106-111,264-267` aligns all four `_attributions.parquet` count columns (`trades_executed`, `trades_skipped_min_lot`, `trades_skipped_bpr`, `trades_unresolved_exit`) to `u64` via `tallies`, verified in `cs-app/src/artifacts.rs:841-852`. |
| **Spec Rules (`SPEC` R5) & Session Card** | **Pass** | App/CLI wiring, unresolved-exit surfacing, regression guards, doc sync (`docs/ARCHITECTURE_AND_RUN_SPEC.md:83`, `docs/execution_paths.md:34` updated for `D-S05-4`), and Initiative 07 closeout records all match `SPEC` R5 and `S05` session card. |
| **Guards, Tests & Caps** | **Pass** | `scripts/check.sh full` exits `0`: `0` warnings across all 15 crates, `0` `.unwrap()`, `<= 72` `Result<_, String>`, `<= 6` `unwrap_or(0.0)`, `0` unused deps (`cargo machete`), `0` new suppressions/stubs (`guard: ok`), `45` workspace suites / `964` passed / `0` failed / `14` ignored (`<= 15`), plus `experimental-cli` (`129` passed, `0` failed). |
| **`clean-design` Rules (R1–R12)** | **Pass** | All 12 rules pass (R7 breach from Pass 1 resolved under `D-S05-4`). |
| **Scope Boundaries** | **Pass** | Zero live-feed/broker additions, zero `cs-python` changes, zero refactoring of `cs evaluate`/`cs risk-sweep`/`cs allocate` orchestration, zero changes to 1-contract execution path or `fixtures/demo_golden.txt`, initiative folder not archived. |
| **Parity & Reference Runs** | **Pass** | All 4 reference runs in `CONSTRAINTS.md` independently re-run after Fix Pass 1 and verified bit-identical to `fixtures/demo_golden.txt` and S04/Pass 1 baselines. |
| **Significant Results** | **Pass** | Zero numbers moved; no entry required. |
| **Docs & Relative Links** | **Pass** | `317` relative links across `16` modified/referenced markdown files checked (plus new loose review note); `0` broken. |

#### `clean-design` Checklist (R1–R12)

| Rule | Verdict | Evidence (`file:line`) |
|---|---|---|
| **R1** | **yes** | Single definitions across `cs-*/src/` for `RiskTargetConfig::default_for_policy` (`cs-backtest/src/portfolio/risk_sweep.rs:63`), `write_portfolio_backtest_result` (`cs-data/src/artifacts/portfolio_backtest.rs:64`), `write_equity_curve_parquet` (`cs-data/src/artifacts/portfolio.rs:976`), `save_portfolio_backtest_result` (`cs-app/src/artifacts.rs:21`), `run_portfolio_backtest` (`cs-app/src/run.rs:81`), `PortfolioBacktestOutputHandler` (`cs-cli/src/output/portfolio_backtest.rs:15`), `RiskSweepPolicyArg::preset` (`cs-cli/src/args/portfolio.rs:47`), `can_use_marks`/`scale_trade_pnl` (`cs-backtest/src/portfolio/pnl.rs:42,102`), and `decimal_from_f64` (`cs-backtest/src/portfolio/error.rs:57`). |
| **R2** | **yes** | Inline policy matching (`cs-cli/src/args/portfolio.rs:209`), inline equity-curve Parquet writing (`cs-data/src/artifacts/portfolio.rs:968`), and inline JSON DTO conversions (`:764-765`) were removed and unified onto shared helpers. |
| **R3** | **yes** | `cs-cli/src/args/backtest.rs:96-103` delegates all policy defaults to `RiskTargetConfig::default()` / `default_for_policy`; `cs-cli/src/commands/backtest.rs:115-126` only parses, calls `cs_app::{run_portfolio_backtest, artifacts::save_portfolio_backtest_result}`, and prints via `PortfolioBacktestOutputHandler`; `cs-cli/src/output/portfolio_backtest.rs` holds zero financial/statistical maths (`check_arch.sh` passes). |
| **R4** | **yes** | Zero internal dependency edges added (`check_dependencies.py`: 4/4 passed); `cs-cli` has zero `polars` or `cs-data*` imports; `cs-data` imports only `cs-domain`; `cs-app/Cargo.toml:28` promoted `serde_json` from dev-dep to dep (no `Cargo.lock` change, `cargo machete` clean). |
| **R5** | **yes** | `PortfolioBacktestArgs::to_execution_config` (`cs-cli/src/args/backtest.rs:59-115`) validates `equity > 0`, paired `--sizing-policy`/`--target-risk`, finite/in-range targets (`args/portfolio.rs:47-70`), unsupported 1-contract reporting options (`:80-95`), and `risk.validate()?` before any IO; units (`DOLLARS`) are stated in `value_name` and `Decimal` field docs (`args/backtest.rs:33`, `portfolio_backtest.rs:26-29`). |
| **R6** | **yes** | Invalid flags/extensions/parent dirs and unsupported portfolio options fail closed before work starts (`commands/backtest.rs:55-67`, `args/backtest.rs:63-111`); `dec_to_f64` propagates `ArtifactError` (`portfolio_backtest.rs:113-119`); `unresolved_exits` and `trades_unresolved_exit` are surfaced explicitly in terminal output and JSON/Parquet artifacts (uniform `u64` counts across `summary`, `_attributions`, `sweep`, and `alloc_strategies`) with zero silent `$0` substitution. |
| **R7** | **yes** | Every portfolio flag (`--account-equity`, `--sizing-policy`, `--target-risk`, `--risk-measure`, `--daily-marks`, `--option-only`) takes effect or fails closed (`cs-cli/src/args/backtest.rs:59-115`, `cs-cli/tests/portfolio_backtest_smoke.rs:64-174`); every inert 1-contract reporting option in portfolio mode (`--return-basis`, non-default `[metrics] return_basis`, `--attribution` / `[attribution] enabled = true`, `--track-realized-vol` / `[hedging] track_realized_vol = true`) is rejected before execution (`cs-cli/src/args/backtest.rs:80-95`, `cs-cli/tests/portfolio_backtest_smoke.rs:176-222`), while default `[metrics] return_basis = "capital-required"` in TOML (`configs/reference.toml`) stays accepted (`:214-221`). |
| **R8** | **yes** | Default 1-contract and portfolio `cs backtest` share `BacktestConfigBuilder` and `UseCaseFactory::create_backtest`; `run_portfolio_backtest` drives the single `BacktestUseCase::execute_portfolio` / `Portfolio` engine tested by S04's parity suite and S05's demo/real-data runs. |
| **R9** | **yes** | Exhaustive matches on `RiskTargetPolicy` (`cs-backtest/src/portfolio/risk_sweep.rs:64-69`), `RiskSweepPolicyArg` (`cs-cli/src/args/portfolio.rs:52-68`), and `SkipReason` (`cs-cli/src/output/portfolio_backtest.rs:80-89`) with zero catch-all branches. |
| **R10** | **yes** | One-sentence job per new/changed module: `cs-data/src/artifacts/portfolio_backtest.rs` (275 LOC: atomic JSON/Parquet serialization of one chronological portfolio backtest), `cs-cli/src/output/portfolio_backtest.rs` (217 LOC: terminal formatting of `PortfolioBacktestResult` and unresolved-exit warnings), `cs-cli/src/args/backtest.rs` (166 LOC: CLI DTO and upfront validation for `cs backtest`), `cs-cli/src/commands/backtest.rs` (142 LOC: dispatch `cs backtest` to 1-contract or chronological portfolio facade), `cs-app/src/run.rs` (+19 prod LOC: shared composition-root run facades), `cs-app/src/artifacts.rs` (+30 prod LOC: shared artifact-save facades). |
| **R11** | **yes** | Every new public symbol (`default_for_policy`, `PortfolioBacktestArtifact`, `write_portfolio_backtest_result`, `run_portfolio_backtest`, `save_portfolio_backtest_result`, `PortfolioBacktestOutputHandler`, `RiskSweepPolicyArg::preset`) has a production caller; S04's `BacktestUseCase::strategy()`, `PortfolioStrategyStream::from_composed`, and `BacktestUseCase::execute_portfolio` now have their production caller in `cs-app/src/run.rs:88-93`; `cargo machete` reports 0 unused dependencies. |
| **R12** | **yes** | Red-phase failures recorded for the `scripts/check_arch.sh` guards, `execution_paths_spec`, `portfolio_backtest_smoke`, and Fix Pass 1's `options_the_portfolio_cannot_report_are_rejected`; all guards fail closed on missing paths or regressions; `portfolio_backtest_smoke` is hermetic (temp `HOME`, demo fixtures, no system config or clock dependence). |

#### Independent Verification Outputs (Pass 2)

- **`CARGO_LOCKED=1 CHECK_BASE=9aaafda6b81d4fae3a7adff840000bdc1199145f bash scripts/check.sh full`:** exit `0` (44 s) — `cargo fmt --all -- --check`, `cargo machete` (0 unused), `test_check_dependencies.py` (17/17), `tools/api-purity` (5/5), `check_dependencies.py` (4/4), `check_public_api.sh` (89 files clean), `check_arch.sh` (all 5 S05 guards + `portfolio_execution` <= 600 LOC OK; 0 warnings across all 15 crates; 0 `.unwrap()`; caps respected), workspace tests (**45 suites, 964 passed, 0 failed, 14 ignored**, ceiling 15), `cs-cli --features experimental-cli` (129 passed, 0 failed), `demo_smoke` (pass), `library_examples: ok`, `cargo clippy -p cs-domain -- -D warnings` (0 warnings), `guard: ok`.
- **Hermetic demo portfolio backtest (`--account-equity 100000`, `.parquet` + `.json`):** exit `0`; `Initial Equity $100000.00`, `Final Equity $99901.00`, `Trades Executed 1` (`NVDA straddle-long q=1 | net P&L: $-99.00 | capital: $1536.00`), `Unresolved Exits 0`; `.json`, `.parquet`, and all 6 sidecars written cleanly.
- **Real-data portfolio backtest (`configs/reference.toml`, 2025-07-21..2025-07-25, `--account-equity 100000 --sizing-policy target-vol --target-risk 0.15 --risk-measure bs-stress`):** exit `0`; `Total Opportunities 9`, `Entry Drops 1`, `Sizing Decisions 8`, `Trades Executed 5`, `Skipped Hygiene 3`, `Unresolved Exits 0`, `Final Equity $96982.14`, `Series Mode cohort_realized` (confirms `configs/reference.toml` default `return_basis = "capital-required"` remains accepted).
- **Real-data `D-S05-4` rejection checks (`configs/reference.toml` + `--account-equity 100000`):**
  - `--return-basis capital-required` → exit non-zero: `Error: --return-basis / [metrics] return_basis does not apply with --account-equity: portfolio mode measures returns on account equity`
  - `--hedge --attribution` → exit non-zero: `Error: portfolio-level Greek attribution is not yet supported with --account-equity`
  - `--hedge --track-realized-vol` → exit non-zero: `Error: portfolio-level realized-vol reporting is not yet supported with --account-equity`
- **Staged CLI smoke (`cs matrix` → `cs evaluate` → `cs risk-sweep` → `cs allocate`):** all exit `0`; both `Stage 2 Risk-Response Sweep` (`calendar-call`, `straddle-short`) and `Stage 3 Portfolio Allocation Report` print the `Unres` column (`0`) and write `.parquet` outputs.
- **Reference runs (`CONSTRAINTS.md`) — independently re-run after Fix Pass 1:**
  - **Demo (`bash scripts/demo_command.sh`):** exit `0`, `diff -u fixtures/demo_golden.txt -` empty (`DEMO_GOLDEN_IDENTICAL`).
  - **Reference config (`cs backtest $REF`):** exit `0`, bit-identical (`Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Total P&L (with hedge) $66.55`, `Mean Return -11.00%`, `Std Dev 93.70%`, `Sharpe -0.12`, `Profit Factor 1.11`, `total_basis $1969.85 (8/8)`, `Daily-Normalized Sharpe -1.37`, `Mean Daily Return -4.1027%`).
  - **Attribution, sticky strike (`cs backtest $REF --pricing-model sticky-strike --attribution` + `jq`):** exit `0`, bit-identical (`total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`).
  - **Matrix, all default vehicles (`cs matrix $REF`):** exit `0`, bit-identical (`Opportunities: 99 | Executed: 91 | Dropped: 8`; all 11 vehicle rows identical).
- **Markdown relative links:** `317` relative links across `16` edited/referenced files verified, `0` broken.

#### Disposition of Fix Pass 1 Deviations & Observations

1. **Smoke-test-only coverage of `D-S05-4` rejection cases (`cs-cli/tests/portfolio_backtest_smoke.rs:176-222`):** **Accepted** — all 6 rejection cases (CLI + TOML) and default TOML acceptance are tested end-to-end through the real `cs` binary, exercising both `BacktestConfigBuilder` and `PortfolioBacktestArgs::to_execution_config`, while `args/backtest.rs` unit tests already cover `to_execution_config` flag mapping and target validation.
2. **Pre-existing TOML `[hedging] track_realized_vol = true` with `[hedging] enabled = false`:** **Verified & logged out-of-scope** — confirmed in `cs-cli/src/config/app.rs:738-747` that `AppConfig::hedging_to_domain_config` drops `track_realized_vol` when hedging is off before `BacktestConfig` is built (in both 1-contract and portfolio modes). Recorded as a standalone open note under `work/review/2026-12-31/toml-track-realized-vol-ignored-when-hedging-disabled.md`.

#### Checks Still Not Run

- **Real-data run with a live unresolved exit:** none of the demo or reference-week symbols produce an exit-phase drop after a sized entry (`Unres = 0` on live data). Covered deterministically by unit tests (`cs-app/src/artifacts.rs::portfolio_result_round_trips_unresolved_exits_to_json_and_parquet`, `cs-cli/src/output/portfolio_backtest.rs::an_unresolved_exit_is_named_with_its_size_and_reason`, `cs-cli/src/commands/portfolio.rs::unresolved_exits_raise_a_warning_only_when_present`) and S04's engine semantics test (`cs-backtest/src/engine/portfolio_execution/tests/semantics.rs`).

#### Provisional Notes Logged

- [`work/review/2026-12-31/portfolio-mode-greek-attribution-and-realized-vol.md`](../../../review/2026-12-31/portfolio-mode-greek-attribution-and-realized-vol.md) (`**State:** Open`) — backlog feature note for sized portfolio-level Greek P&L attribution and realized-vol reporting.
- [`work/review/2026-12-31/toml-track-realized-vol-ignored-when-hedging-disabled.md`](../../../review/2026-12-31/toml-track-realized-vol-ignored-when-hedging-disabled.md) (`**State:** Open`) — pre-existing config-builder note for `[hedging] track_realized_vol = true` when hedging is disabled.

#### Next Step

- Awaiting explicit owner approval to run `/session-execution commit S05` (one single commit covering all session code, tests, guards, plan, initiative docs, and loose review notes).
