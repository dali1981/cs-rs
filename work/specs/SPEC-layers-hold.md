# SPEC: layers hold (programs only parse and print)

- **Status:** Proposed (awaiting owner validation of D1–D5)
- **Initiative:** [`work/input/05-layers-hold/`](../input/05-layers-hold/README.md)
- **Program:** [`PROGRAM-review-remediation.md`](PROGRAM-review-remediation.md) — **Initiative 5 of 7**
- **Sources:** reports [`01`](../review/2026-12-26/01-workspace-layout-and-crate-architecture.md), [`02`](../review/2026-12-26/02-domain-model.md), [`03`](../review/2026-12-26/03-analytics-and-pricing.md), [`05`](../review/2026-12-26/05-application-layer-usecases-and-data-adapters.md), [`06`](../review/2026-12-26/06-program-library-examples-and-python.md); [`s05-deferred-dom07-interface-hygiene.md`](../review/2026-12-28/s05-deferred-dom07-interface-hygiene.md)
- **Findings:** `LAY-10, 12, 13` · `DOM-07, 11, 13` · `PRG-01, 02, 07–09, 12–16` · `APP-09, 10, 14, 19` · `PRC-12`

Entry points (`cs-cli`, `cs-python`) only parse inputs, call the library facade, and render outputs. Domain ports stay clean and narrow; artifact contracts, reporting maths, and research policy live in the library.

## Rules

- **R1. Domain stays free of infrastructure and wide ports (`LAY-12`, `DOM-11`, `DOM-07`, `APP-09`, `APP-10`).**
  `RepositoryError` carries no `Polars` or `std::io::Error` variants (storage errors use `Storage(String)`). `cs-domain` has no `tracing` calls in value-object parsing, and `cs-domain::testing` is gated behind a `test-support` feature. `OptionsDataRepository` is split into cohesive snapshot-chain vs. day/minute-bar ports with pure chain-discovery helpers, and `TradeResult` / `TradeResultMethods` are simplified around `StructuredTradeResult`. Earnings adapters share one Polars row-mapper, match symbols case-insensitively, and fail loud on malformed rows.
- **R2. Artifact contracts and typed investment use cases live in the library (`PRG-01`, `LAY-13`, `APP-19`).**
  Matrix Parquet/JSON writers and `read_matrix_snapshots` move out of `cs-cli/src/output/` into the shared library layer (D1) with an explicit `schema_version` column. `PureSignalEvaluator`, `RiskTargetSimulator`, and `PortfolioAllocator` return typed `InvestmentError` instead of `Result<_, String>`, and config defaults live on their config types.
- **R3. Reporting maths and research policy live in the library (`PRG-08`, `PRG-09`, `PRC-12`).**
  `cs-cli` output handlers render precomputed summary structs (`BprSummary`, `MatrixSummary`) from `cs-backtest` instead of computing Sharpe, RoC, or averages inline. Hard-coded risk-sweep and allocation constants move out of `cs-cli/src/{args,commands}/investment.rs` into `cs-domain::investment` defaults/presets. `CONTRACT_MULTIPLIER` has one canonical definition.
- **R4. One run facade, one config layering, and a thin CLI (`PRG-02`, `PRG-07`, `PRG-13`, `PRG-15`, `PRG-16`, `APP-14`).**
  `cs-app` exposes a high-level run facade (`run_backtest`, `run_matrix`, `run_pricing_study`, default path resolution) used by both `cs-cli` and `cs-python`; `Demo*::default()` panics are removed. `atm-iv` and `pricing-study` use `AppConfig` layering, `CommonRunArgs` removes manual field copying in `MatrixArgs::to_backtest_args`, `--data-source` is a `ValueEnum`, and `cs-cli/src/lib.rs` stops exposing all 8 internal modules publicly.
- **R5. Aligned Python bindings and clean domain serde (`PRG-12`, `DOM-13`, `LAY-10`).**
  `cs-python` delegates summary stats and cost-ladder construction to the library, aligns defaults/names with the CLI (D2), and adds `pyproject.toml`. `DeltaComputation` drops `_marker: ()` placeholders and `HedgeStrategy` uses consistent `rename_all` (D3).
- **R6. Runnable library examples (`PRG-14`).**
  Three runnable examples (price a structure, run a demo backtest, run matrix → evaluate) live in the library and are compile-checked in `scripts/check.sh`.
- **R7. Parity and clean gates.**
  `fixtures/demo_golden.txt` and the post-`one-definition` `configs/reference.toml` baseline (`9/8/1`, `$66.55`, mean return `-11.00%`, Sharpe `-0.12`, basis `$1969.85`) remain unchanged unless an approved decision moves them. `scripts/check.sh full` passes with zero new warnings, `#[allow]`, or `#[ignore]`.

## Decisions for the owner

| ID | Question | Recommendation |
|---|---|---|
| D1 | Where should shared matrix/investment Parquet & JSON artifact I/O live (`PRG-01`, `LAY-13`)? | **A (Recommended):** `cs-app::artifacts` (already the shared composition root for `cs-cli` and `cs-python`; keeps `cs-backtest` Polars-free).<br>**B:** New `cs-io` crate. |
| D2 | Align `cs-python` default times (`09:35/15:55` → `10:00/15:45`) and rename `py_*`/`Py*` exports with `#[pyo3(name = ...)]` (`PRG-02`, `PRG-12`)? | **A (Recommended):** Align defaults with CLI/domain, add clean Python names + `pyproject.toml`.<br>**B:** Keep legacy `09:35/15:55` defaults in `cs-python`. |
| D3 | Backward compatibility when cleaning `DeltaComputation` (`_marker: ()`) and `HedgeStrategy` (`rename_all`) (`DOM-13`)? | **A (Recommended):** Add serde aliases so existing saved `run_config` JSONs still load.<br>**B:** Clean break. |
| D4 | Split `cs-analytics/src/investment/` into a new `cs-investment-math` crate now (`PRC-12`, `LAY-10`)? | **A (Recommended):** Keep in `cs-analytics` for now (fix typed errors and `CONTRACT_MULTIPLIER` here; avoid adding a 15th crate before Initiative 07).<br>**B:** Extract `cs-investment-math` now. |
| D5 | Remove or move the `"Calendar Spread Backtest - Rust Edition"` stdout banner in `cs-cli/src/main.rs` (`PRG-15`)? | **A (Recommended):** Move to `stderr` or remove (verify `demo_golden.txt` in S04).<br>**B:** Keep on `stdout`. |
