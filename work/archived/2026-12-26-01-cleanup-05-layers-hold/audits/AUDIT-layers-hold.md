# Audit: 05 layers hold (re-checked against current code)

- **Date:** 2026-12-28
- **Baseline:** `refactor/one-definition` (`29986c8` / `2b548da`)
- **Implements Spec:** [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../../specs/PROGRAM-review-remediation.md) — **Initiative 5 of 7**

All 21 findings assigned to Initiative 05 were re-checked against the current codebase: **16 partly resolved**, **5 still present**, **0 already resolved**.

## Summary by Layer

### 1. Domain & Adapter Ports (`LAY-12`, `DOM-07`, `DOM-11`, `APP-09`, `APP-10`)

**S01 status (2026-12-28):** done (validated and committed); details in [`S01-plan.md`](../sessions/S01-plan.md). The entries below record the state before S01.

- **`LAY-12` / `DOM-11` (Partly resolved):** `DataSourceConfig` and `EarningsSourceConfig` already moved to `cs-app`. Still open: `RepositoryError::{Io, Polars}` (`cs-domain/src/repositories.rs:14-19`), `tracing::warn!` in `EarningsTime::parse` (`cs-domain/src/value_objects.rs:184`), and unconditional `pub mod testing;` (`cs-domain/src/lib.rs:20`, `713` lines).
- **`DOM-07` / `APP-09` (Partly resolved):** `TradeFactory`, `RollableTrade`, and `TradeTiming` are deleted, and `IbOptionsRepository` returns `Unsupported` for bar queries. Still open: `OptionsDataRepository` (`cs-domain/src/repositories.rs:213-286`) mixes 7 read shapes across 14+ impls; `get_available_expirations`/`get_available_strikes` are duplicated across 3 adapters; `TradeResult` (`cs-domain/src/trade/result.rs:13,94-100`) still mixes read accessors with `&mut self apply_hedge_results` alongside `TradeResultMethods` (`cs-backtest/src/engine/backtest_use_case.rs:23-60`) despite `StructuredTradeResult` being the sole implementor; `CompositeTrade: Sized` (`cs-domain/src/trade/composite.rs:38`).
- **`APP-10` (Partly resolved):** `EarningsReaderAdapter` moved to `cs-data-earnings`. Still open: case-sensitive `filter_symbols.contains(&symbol)` (`cs-data/src/earnings_repo.rs:101-106`, `custom_file_earnings.rs:101-106,175-180`), duplicated Polars row-mapping across those two files, and `.filter_map(|e| normalize_earnings_event(e).ok())` in `cs-data-earnings/src/earnings_reader_adapter.rs:103-106`.

### 2. Artifact I/O & Investment Use Cases (`PRG-01`, `LAY-13`, `APP-19`)
- **`PRG-01` / `LAY-13` (Partly resolved):** `cs-app` extracted and diagnostic binaries deleted, and `structured_df.rs` now imports `cs_analytics::DEFAULT_RISK_FREE_RATE`. Still open: `cs-cli/src/output/structured_df.rs` (`1,603` lines) and `cs-cli/src/output/investment_io.rs` (`1,702` lines) still own matrix Parquet/JSON serialization and `read_matrix_snapshots` with no `schema_version` column and duplicated Parquet/JSON branches.
- **S02 update (2026-12-28):** `PRG-01`, `APP-19` and the `polars` part of `LAY-13` are done. The text below describes the code before S02.
- **`APP-19` (Still present):** `PureSignalEvaluator`, `RiskTargetSimulator`, and `PortfolioAllocator` (`cs-backtest/src/investment/`) all return `Result<_, String>`, and `RiskSweepCommand::execute` (`cs-cli/src/commands/investment.rs:297-306`) hard-codes `min_capital_floor: 50` and `HedgeCapitalBasis::PeakMargin`.

### 3. Reporting Maths & Research Policy (`PRG-08`, `PRG-09`, `PRC-12`)
- **S03 update (2026-12-28):** `PRG-08`, `PRG-09` and the listed `PRC-12` items are addressed; portfolio math keeps `Vec<Vec<f64>>` by decision `D-S03-3 = A`. The text below describes the code before S03.
- **`PRG-08` (Still present):** `cs-cli/src/args/investment.rs:39-42,67-71,190-220` hard-codes `RollingVol(20, 20)`, `risk_aversion: 2.0`, `alpha: 0.95`, `max_cvar: 0.05`, `assumed_pairwise_corr: 0.35`, `stress_to_sigma_divisor: 2.5`, and derived risk caps.
- **`PRG-09` (Partly resolved):** `display_capital_weighted` now delegates to `BacktestResult::accounting_statistics_for_basis`. Still open: `display_bpr_metrics` (`cs-cli/src/output/backtest.rs:416-515`) and `print_summary_table` (`cs-cli/src/commands/matrix.rs:88-169`, hard-coding `ReturnBasis::CapitalRequired` at `:116`) compute stats inline.
- **`PRC-12` (Partly resolved):** `cvar_constrained_allocation` now documents its heuristic. Still open: `cs-analytics/src/investment/` (`2,989` lines) uses `Vec<Vec<f64>>` and `Result<_, String>`, and `CONTRACT_MULTIPLIER` is defined 3 times (`cs-domain/src/lib.rs:6`, `cs-domain/src/trading_costs/models/mod.rs:30`, `cs-analytics/src/investment/unit_risk.rs:7`).

### 4. Run Facade, Config Layering & CLI (`PRG-02`, `PRG-07`, `PRG-13`, `PRG-15`, `PRG-16`, `APP-14`)
- **S04 update (2026-12-29):** `PRG-02`, `PRG-07`, `PRG-13`, `PRG-15`, `PRG-16` and `APP-14` are addressed; committed. The text below describes the code before S04.
- **`PRG-02` / `APP-14` (Partly resolved):** `cs-app` unifies `RepositoryFactory`/`UseCaseFactory` with additive features. Still open: matrix orchestration lives in `cs-cli/src/commands/matrix.rs:58-87,198-256`; `cs-python/src/backtest.rs:78-85,260-271` uses `09:35/15:55` defaults, `Calendar`+`ATM` only, and inline `HOME/trading_project/nasdaq_earnings/data`; `Demo*::default()` in `cs-data/src/demo_repos.rs:73-79,265-270,421-426` still `.expect()`; `pricing_study.rs:72` passes literal `Duration::minutes(15)`.
- **`PRG-07` (Partly resolved):** `campaign` removed. Still open: `atm_iv.rs:62-71` and `pricing_study.rs:63-67` bypass `AppConfig`; `args/matrix.rs:116-205` has no TOML section; defaults split across 3 places.
- **`PRG-13` (Still present):** `cs-cli/src/lib.rs:1-8` exports all 8 internal modules as `pub`.
- **`PRG-15` (Partly resolved):** `--data-source` (`args/{backtest,matrix}.rs`) is still `String`, and `main.rs:28-33` prints a banner to stdout on every command.
- **`PRG-16` (Still present):** `builder.rs:254-485` and `MatrixArgs::to_backtest_args` (`args/matrix.rs:248-286`) copy ~25 flags manually.

### 5. Python Surface, Domain Serde & Examples (`PRG-12`, `DOM-13`, `LAY-10`, `PRG-14`)
- **`PRG-12` (Partly resolved):** `cs-python` depends on `cs-app` with additive features. Still open: `py_*`/`Py*` names in `cs-python/src/lib.rs:35-61`, `PyBacktestResult` recomputing stats (`backtest.rs:152-193`), cost-ladder construction in `investment.rs:41-50,745-777`, no `pyproject.toml`/`.pyi`. **Done (S05):** clean Python names, stats and cost ladder from the library, runs through `cs_app::run_backtest`, `pyproject.toml` added. `.pyi` stubs not added (out of S05 scope).
- **`DOM-13` (Still present):** `StructuredTradeResult` derives direct serde with skip rules; `DeltaComputation` (`cs-domain/src/hedging/mod.rs:800-842`) carries `_marker: ()`; `HedgeStrategy` (`:379-399`) lacks `rename_all`. **Done (S05):** `_marker` removed and `HedgeStrategy` uses `snake_case`. The `StructuredTradeResult` serde split is out of S05 scope and still open.
- **`LAY-10` (Partly resolved):** `cs-domain` shrunk from ~24.8k to `19,606` lines. Still open: 17 modules and 5 glob re-exports in `cs-domain/src/lib.rs`, plus duplicate `YEAR_DAYS` (`cs-domain/src/datetime.rs:55` vs `cs-analytics/src/math_utils.rs:8`). **Done (S05):** glob re-exports replaced by explicit lists; `YEAR_DAYS` and `cs-python` guards in `check_arch.sh`. The module count is unchanged.
- **`PRG-14` (Still present):** No runnable library examples in `cs-app`, `cs-backtest`, `cs-pricing`, or `cs-domain`. **S06 (2026-12-29): done;** three examples added in `cs-pricing` and `cs-app`, run by `scripts/check.sh`.
