# Execution Plan: S05 — Python binding alignment and domain serde hygiene

- **Session Card:** [`S05-python-alignment-and-domain-serde.md`](S05-python-alignment-and-domain-serde.md)
- **Implements Spec:** [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md) (`R5`, `R7`; `D2 = A`, `D3 = B` approved 2026-12-28)
- **State:** `Committed`
- **Target Branch:** `refactor/layers-hold`
- **Base Commit:** `95813fafe74fc480fa7349355ae9a01eb8705a97` (`95813fa`; initiative branch cut from `0c283bd`)
- **Numbers Move:** Only Python backtest defaults (`D2 = A`: `entry 09:35 / exit 15:55` → `entry 10:00 / exit 15:45`, strictly as overridable defaults, and `BacktestResult::win_rate()` now uses hedge-included P&L via `cs_backtest::BacktestResult` instead of option-leg-only `r.is_winner()`). All four CLI reference runs (`CONSTRAINTS.md`) and `fixtures/demo_golden.txt` must remain bit-for-bit identical.
- **Roles:**
  - **Planner:** Gemini Neon (2026-12-29)
  - **Implementer:** Claude Sonnet 5.6 (2026-12-29)
  - **Validator:** Gemini Neon (2026-12-29)

---

## Owner Decisions

Initiative-level decisions **`D2 = A`** and **`D3 = B`** were approved on 2026-12-28 (see [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md)):
- **`D2 = A`:** Align `cs-python` default entry/exit times (`09:35/15:55` → `10:00/15:45`, strictly as overridable defaults matching `TimingConfig::default()` / `MarketTime::DEFAULT_ENTRY` & `DEFAULT_HEDGE_CHECK`), export clean unprefixed Python names via `#[pyo3(name = ...)]`, and add `cs-python/pyproject.toml`.
- **`D3 = B`:** Clean break on `DeltaComputation` (drop `_marker: ()` placeholders → unit variants) and `HedgeStrategy` (add `#[serde(rename_all = "snake_case")]`); no legacy serde aliases.

Two session-local design choices were approved by the owner on 2026-12-29 ("Go with option A for each recommended, and this validates it."):

| ID | Question | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D-S05-1` | When renaming `cs-python` exports via `#[pyo3(name = ...)]` (`py_bs_price` → `bs_price`, `PyBacktestConfig` → `BacktestConfig`, `py_return_distribution` → `return_distribution`, etc., per `D2 = A`), how should existing in-repo callers in `notebooks/hypothesis_mechanism/` be handled? | **A:** Clean break (meets `clean-design` R2: replacing means removing) — export **only** the clean unprefixed names in `cs-python/src/lib.rs`, remove all `py_`/`Py*` names from the Python module, and update the two in-repo Python callers (`notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py`, `notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py`), comment references in `01..06_*.py`, and `cs-python/README.md` in S05.<br>**B:** Export clean names **and** keep temporary `py_`/`Py*` aliases on the module until Initiative 06 (`nothing-stale`), leaving notebooks untouched in S05 (requires an explicit R2 owner exception naming Initiative 06 as the removal session). | **A** (only 2 Python files call `cs_rust.py_*`; updating them in the same change keeps R2 clean with zero dual-export debt) | `A` (approved 2026-12-29) |
| `D-S05-2` | How should `cs-python`'s `BacktestConfig` expose data-source selection when routing through `cs_app::run_backtest`? | **A:** Add `data_source: String = "finq"` (resolved via `DataSourceConfig::resolve` for `"finq"`, `"ib"`, `"demo"`) and make `data_dir: Option<String> = None` (defaulting to `cs_app::default_data_dir_path()` when `None` for `"finq"`, and using `EarningsSourceConfig::Demo` when `data_source == "demo"` and `earnings_dir` is `None`). This enables running `cs-python` against demo fixtures without real market data.<br>**B:** Keep `data_dir: String` required and Finq-only (`DataSourceConfig::for_data_dir`), only routing execution through `cs_app::run_backtest` and `EarningsSourceConfig::provider_default_dir`. | **A** (matches `cs-app` / `cs-cli`, lets Python users run demo backtests out of the box, and preserves positional `BacktestConfig("/path/to/data")` compatibility because `data_dir` stays the first argument with `Option<String>`) | `A` (approved 2026-12-29) |

---

## Finding Provenance & Phase 0 Discovery

### Finding Provenance

| Finding | Source Report | Layer / Crate | Live Status (Verified 2026-12-29) |
|---|---|---|---|
| `PRG-12` | [`06-program-library-examples-and-python.md`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L229) | `cs-python`, `cs-backtest`, `cs-domain` | Still present: (1) `cs-python/src/lib.rs:35-62` exports `py_*`/`Py*` prefixed names; (2) `cs-python/src/backtest.rs:78-85` hard-codes `09:35/15:55` defaults, `:260-271` hard-codes inline `HOME/trading_project/nasdaq_earnings/data`, `:307` calls `UseCaseFactory::create_backtest` directly instead of `cs_app::run_backtest`, and `:163-185` recomputes `win_rate()` (using option-only `r.is_winner()`, diverging from `BacktestResult::win_rate()`!), `total_pnl()`, and `avg_pnl()` in `PyBacktestResult`; (3) `cs-python/src/investment.rs:41-50,757-775` constructs cost-stress ladder labels and `Vec<CostStressSpec>` inline instead of calling a shared library builder; (4) `cs-python/pyproject.toml` is missing (despite `cs-python/README.md` documenting `maturin develop --release`). |
| `DOM-13` | [`02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md#L624) | `cs-domain` + callers | Still present: `DeltaComputation` (`cs-domain/src/hedging/mod.rs:789-842`) carries `#[serde(skip)] _marker: ()` on `EntryIV`, `CurrentMarketIV`, and `HistoricalAverageIV`; `HedgeStrategy` (`cs-domain/src/hedging/mod.rs:380-399`) has no `#[serde(rename_all = "snake_case")]` (unlike neighbouring `HedgeCapitalBasis` and `DeltaComputation`) and lacks `PartialEq`. |
| `LAY-10` | [`01-workspace-layout-and-crate-architecture.md`](../../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md#L316) | `cs-domain`, `cs-analytics`, `scripts/` | Partly resolved: `cs-domain/src/lib.rs:31,36,44,53,58` still has 5 glob re-exports (`entities::*`, `value_objects::*`, `hedging::*`, `repositories::*`, `timing::*`). `CONTRACT_MULTIPLIER` already has one canonical definition (`cs-domain/src/lib.rs:6`) and a `check_arch.sh:315` guard. `YEAR_DAYS` has two definitions in independent leaf crates (`cs-domain/src/datetime.rs:55` and `cs-analytics/src/math_utils.rs:8`, neither depends on the other per `ALLOWED_INTERNAL_DEPS`), already asserted equal in `cs-pricing/src/lib.rs:31`, but lacks a `check_arch.sh` guard banning a third definition and carries stale doc comments saying "pinned in cs-backtest". |

### Verified `file:line` Inventory

#### 1. `cs-python` Alignment & Packaging (`PRG-12`, `D2 = A`)
- **`cs-python/src/lib.rs:17-64`:**
  - Module docstring (`:17-31`) references old `"Calendar Spread Backtest - Rust Edition"` title and `PyBacktestConfig`/`PyBacktestUseCase`.
  - Exports 9 functions (`py_bs_price`, `py_bs_implied_volatility`, `py_bs_greeks`, `py_return_distribution`, `py_mechanism_distribution`, `py_date_clustered_inference`, `py_evaluate_hypothesis`, `py_cost_stress_report`, `py_cross_trial_sr_variance`) and 13 classes (`PyGreeks`, `PyLegResult`, `PyTradeResult`, `PyQuantileSummary`, `PyReturnDistribution`, `PyMechanismDistribution`, `PyInferenceSummary`, `PyHypothesisEvaluation`, `PyCostStressRung`, `PyCostStressReport`, `PyBacktestConfig`, `PyBacktestResult`, `PyBacktestUseCase`).
- **`cs-python/src/analytics.rs:18,54,85,112`:** `py_bs_price`, `py_bs_implied_volatility`, `py_bs_greeks`, `PyGreeks`.
- **`cs-python/src/domain.rs:9,77`:** `PyLegResult`, `PyTradeResult`.
- **`cs-python/src/backtest.rs:14-336`:**
  - `PyBacktestConfig` (`:78-85`): defaults `entry_hour=9, entry_minute=35, exit_hour=15, exit_minute=55` instead of `10:00` / `15:45` (`TimingConfig::default()`).
  - `PyBacktestResult` (`:153-193`): recomputes `win_rate()` (`r.is_winner()` — option-only!), `total_pnl()`, `avg_pnl()`.
  - `PyBacktestUseCase::execute` (`:250-330`): inline `HOME/trading_project/nasdaq_earnings/data` (`:261-271`), calls `UseCaseFactory::create_backtest` directly (`:307`) instead of `cs_app::run_backtest`.
- **`cs-python/src/investment.rs:41-50,69-650,745-824`:**
  - `format_half_spread_pct_label` (`:41-50`) and inline cost-ladder construction (`:757-775`) duplicate `CostStressSpec::default_ladder()` conventions.
  - 7 pyclasses (`PyQuantileSummary`, `PyReturnDistribution`, `PyMechanismDistribution`, `PyInferenceSummary`, `PyHypothesisEvaluation`, `PyCostStressRung`, `PyCostStressReport`) and 6 pyfunctions (`py_return_distribution`, `py_mechanism_distribution`, `py_date_clustered_inference`, `py_evaluate_hypothesis`, `py_cost_stress_report`, `py_cross_trial_sr_variance`).
- **`cs-backtest/src/engine/backtest_use_case.rs:101-135`:** `BacktestResult<R>` has `win_rate()`, `total_pnl()`, `total_pnl_with_hedge()`, `successful_trades()`, `avg_winner()`, `avg_loser()`, but no `avg_pnl()` method yet.
- **`cs-domain/src/investment/common.rs:76-140`:** `CostStressSpec` has `new(...)` and `default_ladder()`, ready for a general `CostStressSpec::ladder(commission_per_leg_side, half_spread_pcts)` constructor.
- **`cs-python/pyproject.toml`:** missing (to be created for `maturin`).
- **In-repo Python callers (for `D-S05-1`):**
  - `notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py:656,660,684,685,713,882,885,944` (8 calls)
  - `notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py:94,99,132,133,191,192,268,393,394,404,418,420` (12 calls)
  - Comments in `notebooks/hypothesis_mechanism/01..06_*.py` and examples in `cs-python/README.md`.

#### 2. Domain Serde Hygiene (`DOM-13`, `D3 = B`)
- **`cs-domain/src/hedging/mod.rs:380-399`:** `HedgeStrategy` — add `PartialEq` and `#[serde(rename_all = "snake_case")]`.
- **`cs-domain/src/hedging/mod.rs:789-842`:** `DeltaComputation` — turn `EntryIV { #[serde(skip)] _marker: () }` → `EntryIV`, `CurrentMarketIV { #[serde(skip)] _marker: () }` → `CurrentMarketIV`, and `HistoricalAverageIV { lookback_days: u32, #[serde(skip)] _marker: () }` → `HistoricalAverageIV { lookback_days: u32 }`.
- **Verified workspace callers of `_marker` / affected `DeltaComputation` patterns (6 files, 16 sites total):**
  1. `cs-domain/src/hedging/policy.rs:117,120,121,143,146,147-150`
  2. `cs-position/src/hedging/engine.rs:117,172,182,985`
  3. `cs-backtest/src/config/mod.rs:1179,1180-1183,1340,1343,1344-1347`
  4. `cs-backtest/src/engine/runner.rs:1027`
  5. `cs-backtest/tests/read_failures_stay_loud.rs:580,597-600`
  6. `cs-cli/src/config/app.rs:832,836,837-840`
- **Honest note on `DOM-13`:** `02-domain-model.md` also mentions direct serde derives on `StructuredTradeResult`. Per `SPEC-layers-hold.md` R5 and `S05` session card scope, S05's `DOM-13` work is strictly `DeltaComputation` (`_marker: ()` → unit variants) and `HedgeStrategy` (`rename_all = "snake_case"`, clean break `D3 = B`). Separating JSON/DTO output serialization from `StructuredTradeResult` is out of scope for S05.

#### 3. `cs-domain` Glob Re-Exports & Constant Invariants (`LAY-10`)
- **`cs-domain/src/lib.rs:31,36,44,53,58`:** five glob re-exports:
  - `pub use entities::*;`
  - `pub use value_objects::*;`
  - `pub use hedging::*;`
  - `pub use repositories::*;`
  - `pub use timing::*;`
- **`cs-domain/src/datetime.rs:54-55` & `cs-analytics/src/math_utils.rs:7-8`:** `pub const YEAR_DAYS: f64 = 365.0;` (independent leaf crates; equality already pinned in `cs-pricing/src/lib.rs:31`; doc comments say "pinned in cs-backtest" instead of "pinned in cs-pricing").
- **`cs-domain/src/lib.rs:6` & `scripts/check_arch.sh:315`:** `CONTRACT_MULTIPLIER` already has one definition and an active `check_arch.sh` guard.

---

## Design (`clean-design` 6-Point Check)

1. **Modules (R3, R10):**
   - `cs-domain/src/investment/common.rs`: owns `CostStressSpec` validation and parametric ladder construction (`CostStressSpec::ladder` + `default_ladder`).
   - `cs-domain/src/hedging/mod.rs`: owns hedging domain enums (`HedgeStrategy`, `DeltaComputation`) and their canonical `snake_case` serde representation.
   - `cs-domain/src/lib.rs`: explicit crate-root re-export facade (zero glob re-exports).
   - `cs-backtest/src/engine/backtest_use_case.rs`: owns `BacktestResult<R>` summary statistics (`win_rate`, `total_pnl`, `avg_pnl`).
   - `cs-python/src/{lib,analytics,domain,backtest,investment}.rs`: thin PyO3 FFI adapter that only parses Python arguments, calls `cs-app` / `cs-backtest` / `cs-analytics` / `cs-investment-math`, and wraps results with clean `#[pyo3(name = ...)]` exports.
   - `cs-python/pyproject.toml`: Maturin build metadata for installing `cs_rust`.
2. **Boundaries and dependency direction (R3, R4):**
   - Zero changes to `ALLOWED_INTERNAL_DEPS` in `scripts/check_dependencies.py`.
   - `cs-python` remains an outer entry point that delegates all run assembly and default path resolution to `cs-app` (`run_backtest`, `DataSourceConfig`, `EarningsSourceConfig`, `default_data_dir_path`), all backtest summary math to `cs-backtest`, and all cost-ladder construction to `cs-domain`.
   - `cs-domain` and `cs-analytics` remain independent leaf crates; their shared `YEAR_DAYS` constant is pinned by both a compile/test equality check in `cs-pricing` and a `check_arch.sh` guard forbidding any third definition.
3. **Interfaces (R5, R7, R8, R11):**
   - `CostStressSpec::ladder(commission_per_leg_side: Decimal, half_spread_pcts: &[f64]) -> Result<Vec<Self>, String>` in `cs-domain/src/investment/common.rs`: validates non-empty `half_spread_pcts`, non-negative commission, finite half-spreads in `[0, 1)`; called by both `CostStressSpec::default_ladder()` and `cs-python::investment::cost_stress_report`.
   - `BacktestResult<R>::avg_pnl(&self) -> Decimal` in `cs-backtest/src/engine/backtest_use_case.rs`: returns `Decimal::ZERO` when empty, else `total_pnl() / Decimal::from(self.results.len())`; called by `cs-python::backtest::PyBacktestResult::from_backtest_result`.
   - `PyBacktestResult` stores precomputed `win_rate: f64`, `total_pnl: f64`, `avg_pnl: f64` computed from `cs_backtest::BacktestResult` (unit: ratio in `[0, 1]` for `win_rate`, USD for `total_pnl`/`avg_pnl`); Python methods `win_rate()`, `total_pnl()`, `avg_pnl()` return those stored values with zero recomputation.
   - `PyBacktestConfig` (exported as `BacktestConfig`): defaults `entry_hour=10, entry_minute=0, exit_hour=15, exit_minute=45` (from `MarketTime::DEFAULT_ENTRY` / `MarketTime::DEFAULT_HEDGE_CHECK`), strictly overridable by callers; validates `TimingConfig::validate()` before running (R5).
   - Clean `#[pyo3(name = "...")]` exports on all 9 functions and 13 classes in `cs-python`.
   - `DeltaComputation` unit variants `EntryIV`, `CurrentMarketIV`, and struct variant `HistoricalAverageIV { lookback_days: u32 }` (no `_marker: ()`); `HedgeStrategy` derives `PartialEq` + `#[serde(rename_all = "snake_case")]`.
4. **Error handling (R6):**
   - `CostStressSpec::ladder` rejects empty `half_spread_pcts`, negative commission, and non-finite/out-of-range half-spreads with descriptive `Err(String)` mapped to `PyValueError` in `cs-python`.
   - `BacktestUseCase::execute` validates `TimingConfig` (`validate()` → `PyValueError`), parses `DataSourceConfig` and `EarningsProvider` via `cs-app` (`PyValueError`), converts `Decimal` totals via `ToPrimitive::to_f64()` returning `PyRuntimeError` on non-representable values instead of `.unwrap_or(0.0)`, and maps `cs_app::run_backtest` errors to `PyRuntimeError`.
   - `HedgeStrategy` / `DeltaComputation` deserialization fails loudly on unknown/legacy PascalCase tags (`D3 = B`, no silent fallback or aliases).
5. **Reuse and removal (R1, R2, R9):**
   - **Reuse:** `cs_app::run_backtest`, `cs_app::DataSourceConfig`, `cs_app::EarningsSourceConfig::provider_default_dir`, `cs_app::default_data_dir_path`, `cs_domain::MarketTime::DEFAULT_ENTRY` / `DEFAULT_HEDGE_CHECK`, `cs_backtest::BacktestResult::{win_rate, total_pnl, avg_pnl}`, `cs_domain::investment::CostStressSpec::ladder`.
   - **Remove:** inline `HOME/trading_project/nasdaq_earnings/data` path construction in `cs-python/src/backtest.rs`; inline `win_rate`/`total_pnl`/`avg_pnl` formulas in `PyBacktestResult`; `format_half_spread_pct_label` and inline ladder construction in `cs-python/src/investment.rs`; `_marker: ()` fields on `DeltaComputation`; all 5 glob `pub use ...::*` re-exports in `cs-domain/src/lib.rs`; all old `py_`/`Py*` Python export names (`D-S05-1 = A`).
6. **Tests and checks (R12):**
   - Red-phase tests in `cs-domain` (`DeltaComputation` unit-variant JSON round-trip & `HedgeStrategy` `snake_case` JSON round-trip + rejection of legacy PascalCase; `CostStressSpec::ladder` parity with `default_ladder()` and error cases).
   - Red-phase test in `cs-backtest` (`BacktestResult::avg_pnl` empty and multi-trade cases).
   - Red-phase guards in `scripts/check_arch.sh` (fail before implementation, pass after):
     - no `_marker` in `cs-domain/src/hedging/`
     - no glob re-exports (`pub use .*::\*`) in `cs-domain/src/lib.rs`
     - pinned `YEAR_DAYS` definitions (only `cs-domain/src/datetime.rs` and `cs-analytics/src/math_utils.rs`)
     - no inline `trading_project/nasdaq_earnings` path in `cs-python/src/`
     - no `UseCaseFactory::create_backtest` in `cs-python/src/` (must route through `cs_app::run_backtest`)
     - no `CostStressSpec::new` in `cs-python/src/` (must route through `CostStressSpec::ladder`)
   - Compile & Python verification: `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked -p cs-python` (and full `scripts/check.sh full`).

---

## Implementation Plan (Logical Steps)

### Step 1 — Domain Serde Hygiene (`DOM-13`, `D3 = B`)

1. **Red-phase tests (`cs-domain/src/hedging/mod.rs`):**
   - Add unit tests in `cs-domain/src/hedging/mod.rs` asserting:
     - `HedgeStrategy` serializes and round-trips every variant in `snake_case`: `None` → `"none"`, `TimeBased { interval }` → `{"time_based":...}`, `DeltaThreshold { threshold: 0.10 }` → `{"delta_threshold":{"threshold":0.1}}`, `GammaDrift { threshold: 0.10 }` → `{"gamma_drift":{"threshold":0.1}}`, `GammaDollar { threshold: 10.0 }` → `{"gamma_dollar":{"threshold":10.0}}`, and rejects legacy PascalCase `"None"` / `{"DeltaThreshold":{"threshold":0.1}}` (`D3 = B`).
     - `DeltaComputation` serializes and round-trips every variant cleanly (`GammaApproximation`, `EntryIV`, `CurrentMarketIV`, `EntryHV { window: 20 }`, `CurrentHV { window: 20 }`, `HistoricalAverageIV { lookback_days: 30 }`) with `"mode"` in `snake_case`.
   - Run `cargo test --locked -p cs-domain hedging` — confirm failure before the fix (PascalCase output on `HedgeStrategy`; `_marker` compilation failure on unit `EntryIV`/`CurrentMarketIV`).
2. **Implementation:**
   - In `cs-domain/src/hedging/mod.rs`:
     - Add `PartialEq` and `#[serde(rename_all = "snake_case")]` to `HedgeStrategy`.
     - Remove `#[serde(skip)] _marker: ()` from `DeltaComputation::{EntryIV, CurrentMarketIV, HistoricalAverageIV}`, turning `EntryIV` and `CurrentMarketIV` into unit variants and `HistoricalAverageIV` into `HistoricalAverageIV { lookback_days: u32 }`.
   - Update all 6 caller files (verified in Phase 0):
     - `cs-domain/src/hedging/policy.rs`
     - `cs-position/src/hedging/engine.rs`
     - `cs-backtest/src/config/mod.rs`
     - `cs-backtest/src/engine/runner.rs`
     - `cs-backtest/tests/read_failures_stay_loud.rs`
     - `cs-cli/src/config/app.rs`
   - Run `cargo test --locked -p cs-domain -p cs-position -p cs-backtest -p cs-cli` — confirm green.

### Step 2 — Library Helpers for `cs-python` (`CostStressSpec::ladder` & `BacktestResult::avg_pnl`)

1. **Red-phase tests:**
   - In `cs-domain/src/investment/common.rs`: add tests asserting `CostStressSpec::ladder(dec!(0.65), &[0.0, 0.01, 0.02, 0.05]) == Ok(CostStressSpec::default_ladder())`, zero-commission omits the `"gross"` rung, formatting of fractional half-spreads (`0.005` → `"comm_0.65_hs_0.5pct"`), and error cases (empty `half_spread_pcts`, negative commission, non-finite/out-of-range half-spread).
   - In `cs-backtest/src/engine/backtest_use_case.rs`: add unit tests for `BacktestResult::avg_pnl()` (empty returns `Decimal::ZERO`; multi-trade returns `total_pnl() / Decimal::from(len)`).
   - Run `cargo test --locked -p cs-domain -p cs-backtest` — confirm failure before adding the methods.
2. **Implementation:**
   - Add `CostStressSpec::ladder(commission_per_leg_side: Decimal, half_spread_pcts: &[f64]) -> Result<Vec<Self>, String>` in `cs-domain/src/investment/common.rs` (moving `format_half_spread_pct_label` here as a private helper, and having `default_ladder()` delegate to `Self::ladder` or stay verified identical by test).
   - Add `pub fn avg_pnl(&self) -> rust_decimal::Decimal` on `impl<R: TradeResultMethods> BacktestResult<R>` in `cs-backtest/src/engine/backtest_use_case.rs`.
   - Confirm targeted tests pass.

### Step 3 — Align `cs-python` with `cs-app` Facade, Clean Exports & Packaging (`PRG-12`, `D2 = A`)

1. **Route `cs-python/src/backtest.rs` through `cs-app` & `cs-backtest`:**
   - Align `PyBacktestConfig` default times to `entry_hour = MarketTime::DEFAULT_ENTRY.hour` (`10`), `entry_minute = MarketTime::DEFAULT_ENTRY.minute` (`0`), `exit_hour = MarketTime::DEFAULT_HEDGE_CHECK.hour` (`15`), `exit_minute = MarketTime::DEFAULT_HEDGE_CHECK.minute` (`45`) — strictly as overridable defaults (`D2 = A`). Validate `TimingConfig::validate()` before constructing `BacktestConfig`.
   - Per **`D-S05-2 = A`**:
     - Make `PyBacktestConfig::data_dir: Option<String>` (default `None`, kept as first positional/keyword arg) and add `data_source: String` (default `"finq"`).
     - Resolve `DataSourceConfig` via `cs_app::DataSourceConfig::resolve(&self.config.data_source, data_dir_path, ib_data_dir)` where `data_dir_path = self.config.data_dir.as_deref().map(PathBuf::from).unwrap_or_else(cs_app::default_data_dir_path)` and for `"ib"` pass `self.config.data_dir.as_deref().map(PathBuf::from)` as `ib_data_dir` so `IB_DATA_DIR` still works when `data_dir` is `None`.
     - Resolve `EarningsSourceConfig`: when `matches!(data_source, DataSourceConfig::Demo)` and `self.config.earnings_dir.is_none()`, use `EarningsSourceConfig::Demo`; otherwise parse `earnings_provider: EarningsProvider` and use `EarningsSourceConfig::provider(earnings_provider, PathBuf::from(dir))` if `earnings_dir` is `Some(dir)` or `EarningsSourceConfig::provider_default_dir(earnings_provider)` if `None` (deleting the inline `HOME/trading_project/nasdaq_earnings/data` construction completely).
   - Call `cs_app::run_backtest(rust_config, &data_source, &earnings_source)` inside `py.allow_threads(|| runtime.block_on(...))` instead of `UseCaseFactory::create_backtest(...).execute()`.
   - Replace `PyBacktestResult`'s inline `win_rate()`, `total_pnl()`, `avg_pnl()` formulas with precomputed fields populated directly from `result.win_rate()`, `result.total_pnl()`, and `result.avg_pnl()` (converting `Decimal` to `f64` via `ToPrimitive::to_f64()` with `PyRuntimeError` on failure).
2. **Route `cs-python/src/investment.rs` through `CostStressSpec::ladder`:**
   - Delete `format_half_spread_pct_label` and the inline ladder loop (`cs-python/src/investment.rs:41-50,757-775`).
   - Call `CostStressSpec::ladder(comm_dec, &half_spread_pcts).map_err(PyValueError::new_err)?`.
3. **Clean `#[pyo3(name = ...)]` exports across `cs-python/src/*.rs` (`D2 = A`, `D-S05-1`):**
   - Functions:
     - `py_bs_price` → `#[pyo3(name = "bs_price")]`
     - `py_bs_implied_volatility` → `#[pyo3(name = "bs_implied_volatility")]`
     - `py_bs_greeks` → `#[pyo3(name = "bs_greeks")]`
     - `py_return_distribution` → `#[pyo3(name = "return_distribution")]`
     - `py_mechanism_distribution` → `#[pyo3(name = "mechanism_distribution")]`
     - `py_date_clustered_inference` → `#[pyo3(name = "date_clustered_inference")]`
     - `py_evaluate_hypothesis` → `#[pyo3(name = "evaluate_hypothesis")]`
     - `py_cost_stress_report` → `#[pyo3(name = "cost_stress_report")]`
     - `py_cross_trial_sr_variance` → `#[pyo3(name = "cross_trial_sr_variance")]`
   - Classes:
     - `PyGreeks` → `#[pyclass(name = "Greeks")]`
     - `PyLegResult` → `#[pyclass(name = "LegResult")]`
     - `PyTradeResult` → `#[pyclass(name = "TradeResult")]`
     - `PyQuantileSummary` → `#[pyclass(name = "QuantileSummary")]`
     - `PyReturnDistribution` → `#[pyclass(name = "ReturnDistribution")]`
     - `PyMechanismDistribution` → `#[pyclass(name = "MechanismDistribution")]`
     - `PyInferenceSummary` → `#[pyclass(name = "InferenceSummary")]`
     - `PyHypothesisEvaluation` → `#[pyclass(name = "HypothesisEvaluation")]`
     - `PyCostStressRung` → `#[pyclass(name = "CostStressRung")]`
     - `PyCostStressReport` → `#[pyclass(name = "CostStressReport")]`
     - `PyBacktestConfig` → `#[pyclass(name = "BacktestConfig")]`
     - `PyBacktestResult` → `#[pyclass(name = "BacktestResult")]`
     - `PyBacktestUseCase` → `#[pyclass(name = "BacktestUseCase")]`
   - Update `__repr__` strings and module/README docstrings to match the clean names.
   - Per **`D-S05-1 = A`**: export **only** the clean unprefixed names (no `py_`/`Py*` aliases), update `notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py`, `notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py`, comment references in `notebooks/hypothesis_mechanism/01..06_*.py`, and `cs-python/README.md` to use the clean unprefixed names.
4. **Add `cs-python/pyproject.toml`:**
   - Standard `[build-system]` (`requires = ["maturin>=1.0,<2.0"]`, `build-backend = "maturin"`), `[project]` (`name = "cs-rust"`, `requires-python = ">=3.9,<3.14"`, version matching workspace), and `[tool.maturin]` (`module-name = "cs_rust"`, `manifest-path = "Cargo.toml"`).
   - Verify `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked -p cs-python` exits `0`.

### Step 4 — Explicit `cs-domain/src/lib.rs` Re-Exports & Constant Guards (`LAY-10`)

1. **Replace all 5 glob re-exports in `cs-domain/src/lib.rs`:**
   - Replace `pub use entities::*;`, `pub use value_objects::*;`, `pub use hedging::*;`, `pub use repositories::*;`, and `pub use timing::*;` with explicit `pub use <mod>::{...};` lists covering every public symbol currently exported at crate root.
   - Verify `cargo check --locked --workspace --all-targets` and `cargo test --locked -p cs-cli --features experimental-cli --no-run` compile with zero breakage and zero warnings.
2. **Fix stale `YEAR_DAYS` doc comments:**
   - Update `cs-domain/src/datetime.rs:54` and `cs-analytics/src/math_utils.rs:7` from `"pinned in cs-backtest"` / `"pinned by a test in cs-backtest"` to `"pinned in cs-pricing"` (matching `cs-pricing/src/lib.rs:31`).
3. **Add `scripts/check_arch.sh` guards (red-phase verified against pre-fix code or mutated target, then green):**
   - `no _marker placeholder in cs-domain hedging`: `prod_code_check` for `\b_marker\b` in `cs-domain/src/hedging`
   - `no glob re-exports in cs-domain lib.rs`: `strip_comments_check` for `pub\s+use\s+.*::\*` in `cs-domain/src/lib.rs`
   - `pinned YEAR_DAYS definitions`: `prod_code_check` for `const\s+YEAR_DAYS\b` excluding `!cs-domain/src/datetime.rs` and `!cs-analytics/src/math_utils.rs`
   - `no inline earnings path in cs-python`: `prod_code_check` for `trading_project/nasdaq_earnings` in `cs-python/src`
   - `no direct UseCaseFactory in cs-python`: `prod_code_check` for `UseCaseFactory::create_backtest` in `cs-python/src`
   - `no inline CostStressSpec::new in cs-python`: `prod_code_check` for `CostStressSpec::new` in `cs-python/src`

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT** add new Python entry points (`run_matrix`, `evaluate`, `risk-sweep`, `allocate`) or `.pyi` type stubs in S05 (keep S05 focused on aligning existing `cs-python` bindings, removing duplicated logic/paths, clean names, and `pyproject.toml`).
- **Do NOT** split `StructuredTradeResult` into separate domain vs. CLI output DTOs (not in `SPEC-layers-hold.md` R5 / S05 scope).
- **Do NOT** split large files in `cs-domain` (`value_objects.rs`, `hedging/mod.rs`) or extract a `cs-portfolio` crate (deferred to Initiative 07 `sizing-and-allocation-architecture` / future work).
- **Do NOT** add library examples (that is **S06**).
- **Do NOT** touch `scripts/warning_baseline.json`, `Cargo.lock` (unless needed — no new crate dependencies are added in S05), or `CONSTRAINTS.md`.
- **Do NOT** edit `notebooks/` files outside updating the `cs_rust.py_*` call sites and comments required by `D-S05-1 = A`.

---

## Verification & Parity Checklist

### Targeted Tests & Checks
- `cargo test --locked -p cs-domain -- hedging` (new `DeltaComputation` & `HedgeStrategy` serde round-trip + PascalCase rejection tests)
- `cargo test --locked -p cs-domain -- investment::common` (new `CostStressSpec::ladder` tests)
- `cargo test --locked -p cs-backtest -- avg_pnl` (new `BacktestResult::avg_pnl` tests)
- `cargo test --locked -p cs-pricing -- year_days` (existing `YEAR_DAYS` equality test)
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked -p cs-python`
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked --no-default-features -p cs-python`

### Full Repo Gate
- `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full` (must exit `0` with zero new warnings, zero new `#[allow]`/`#[ignore]`, and all new `scripts/check_arch.sh` guards passing).

### Reference Runs (`CONSTRAINTS.md`)
Run all four before the first edit ("before") and again after all edits ("after"). **Expected moves: none** (every counted value must be identical; no rounding allowed):

1. **Demo:** `bash scripts/demo_command.sh` — `Results:` section equals `fixtures/demo_golden.txt` (SHA-256 `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`).
2. **Reference config:** `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel` — `Results:` through `Sample Trades` identical (`9/8/1`, `$66.55`, mean return `-11.00%`, Sharpe `-0.12`, basis `$1969.85`).
3. **Attribution, sticky strike:** `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest ... --pricing-model sticky-strike --attribution --output "$OUT"` + `jq` totals — identical.
4. **Matrix, all default vehicles:** `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- matrix ...` — `Matrix Results:` to end identical.

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6, 2026-12-29.
- **HEAD / Base Commit Confirmation:** `HEAD` is `95813fa`, equal to `Base Commit`. Nothing is staged or committed.

### Reference Runs (Before)

All four ran before the first edit (script kept in `/tmp/s05-refs/run.sh`, outputs in `/tmp/s05-refs/before/`). Demo: `1` opportunity, `1` trade, `$-99.00`, `-6.45%`. Reference config: `9/8/1`, `$66.55`, mean return `-11.00%`, Sharpe `-0.12`, basis `$1969.85`. Attribution totals: gamma `-25.5`, gross delta `103.8`, hedge delta `0`, net delta `103.8`, theta `2597.98`, unexplained `-1571.79`, vega `-1043.66`. Matrix: `99` opportunities, `91` executed, `8` dropped.

### Red-Phase Failure Outputs

- `HedgeStrategy` / `DeltaComputation` tests: `error[E0369]: binary operation '==' cannot be applied to type 'hedging::HedgeStrategy'` and `error[E0533]: expected value, found struct variant 'DeltaComputation::EntryIV'` (same for `CurrentMarketIV`).
- `CostStressSpec::ladder` tests: `error[E0599]: no associated function or constant named 'ladder' found` (5 errors).
- `BacktestResult::avg_pnl` test (shown by renaming the method for one run, because the `cs-domain` failure hid it): `error[E0599]: no method named 'avg_pnl' found` (2 errors).
- New guards run against a copy of `HEAD`: `no _marker placeholder` failed at `hedging/mod.rs:805,814,840`; `no glob re-exports` at `lib.rs:31,36,45,54,58`; `no inline earnings path` at `backtest.rs:266`; `no direct UseCaseFactory` at `backtest.rs:304`; `no inline CostStressSpec::new` at `investment.rs:762,773`. `pinned YEAR_DAYS definitions` passed on `HEAD` and failed on a planted third definition (`cs-x/src/lib.rs`).

### Files Modified (Grouped by Step)

1. **Serde (`DOM-13`):** `cs-domain/src/hedging/{mod,policy}.rs`, `cs-position/src/hedging/engine.rs`, `cs-backtest/src/{config/mod.rs,engine/runner.rs}`, `cs-backtest/tests/read_failures_stay_loud.rs`, `cs-cli/src/config/app.rs`.
2. **Library helpers:** `cs-domain/src/investment/common.rs`, `cs-backtest/src/engine/backtest_use_case.rs`.
3. **Python (`PRG-12`):** `cs-python/src/{lib,analytics,domain,backtest,investment}.rs`, `cs-python/README.md`, `cs-python/pyproject.toml` (new), `notebooks/hypothesis_mechanism/*` (names only), `docs/run_contract.md`.
4. **Re-exports and guards (`LAY-10`):** `cs-domain/src/{lib,datetime}.rs`, `cs-analytics/src/math_utils.rs`, `scripts/check_arch.sh`.

No test assertion was removed or weakened; test call sites only lost the `_marker: ()` argument.

### Verification & Reference Runs (After)

- `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full` (with `PYO3_PYTHON` 3.13) exited `0`: `1018` passed, `0` failed, `14` ignored (baseline 15), `0` warnings in every crate.
- `cargo check --locked` passed for `cs-python` with default and with no default features, for `--workspace --all-targets`, and `cargo test -p cs-cli --features experimental-cli --no-run` compiled.
- `maturin build` in a temporary virtual environment produced `cs_rust-0.1.0-cp313-...whl`. A smoke script against it confirmed: 22 public names with no `py_`/`Py` prefix; defaults `10:00`/`15:45`; positional `BacktestConfig("/dir", 9, 35, 15, 55)` still works; unknown data source, `entry_hour=25` and unknown earnings source raise `ValueError`; ladder labels `gross`, `comm_0.65`, `comm_0.65_hs_0.5pct`.
- Demo backtest through Python (`2024-08-14..28`): `1` opportunity, `0` trades. The CLI calendar on the same demo data also gives `1` opportunity and `1` dropped.
- Reference runs: **no counted value moved.** Demo equals `fixtures/demo_golden.txt` (SHA-256 unchanged). Reference config and attribution tables are identical; attribution totals are identical; matrix is identical; the saved attribution trades are identical once sorted. Only the order of `Sample Trades` differs, which `CONSTRAINTS.md` says does not count.

### Significant Results Written

None. No reference run moved and no bug that makes earlier results unreliable was found.

### Deviations / Out-of-Scope Observations

Deviations:
- `pyproject.toml` uses `dynamic = ["version"]`, so maturin reads the workspace version instead of a second copy.
- `notebooks/hypothesis_mechanism/Pre-Earnings IV Ramp Strategy.md` also showed the old call names, so they were renamed there too (the plan listed only the `.py` files and the README).
- One stale sentence in `docs/run_contract.md` about how `cs-python` starts a run was corrected.
- `default_ladder()` and `ladder()` share a private `rungs` builder, so the labels have one owner.
- **Plan correction:** the plan says Python's `win_rate()` moves to hedge-included P&L. The code path changed, but the value cannot differ today, because `cs-python` never turns hedging on.

Observations (not fixed):
- With `data_dir=None`, `cs-python` uses `~/polygon/data` as `D-S05-2` specifies, and so ignores `FINQ_DATA_DIR`. Before S05 `data_dir` was required, so no existing script changes behaviour.
- `BacktestResult::total_pnl` (and so `avg_pnl`) is option-leg only, while `win_rate` includes the hedge.
- `DeltaComputation` mode tags read `entry_i_v`, `current_h_v` and so on. S05 did not change them; the new test pins them as they are.

---

## Validation Report

- **Validator:** Gemini Neon (2026-12-29)
- **Verdict:** `PASS` (committed)

### Audit Checklist

- **HEAD / Base Commit:** Confirmed `HEAD` is `95813fafe74fc480fa7349355ae9a01eb8705a97` (`Base Commit`), branch `refactor/layers-hold`, all S05 changes uncommitted. (Note: untracked `.agents/skills/diagnose-slow-app/` is unrelated to S05 and must not be staged at commit time.)
- **Owner Decisions:**
  - `D2 = A`: Verified `cs-python/src/backtest.rs:85-88` aligns defaults to `10:00`/`15:45` via `MarketTime::DEFAULT_ENTRY`/`DEFAULT_HEDGE_CHECK` as overridable defaults; all 9 functions and 13 classes export clean unprefixed names via `#[pyo3(name = ...)]` / `#[pyclass(name = ...)]`; `cs-python/pyproject.toml` added with `dynamic = ["version"]`.
  - `D3 = B`: Verified `DeltaComputation` (`cs-domain/src/hedging/mod.rs:799-833`) drops all `_marker: ()` fields into unit/clean struct variants, and `HedgeStrategy` (`:379-381`) derives `PartialEq` + `#[serde(rename_all = "snake_case")]` with no legacy aliases (verified by PascalCase rejection test `:1138-1140`). All 6 caller files updated cleanly.
  - `D-S05-1 = A`: Verified clean break with zero remaining `cs_rust.py_*` / `cs_rust.Py*` references across `notebooks/`, `cs-python/`, `docs/`, and `scripts/` (`rg 'cs_rust\.(py_|Py)'` returned 0 matches).
  - `D-S05-2 = A`: Verified `BacktestConfig` keeps `data_dir: Option<String> = None` as first arg and adds `data_source: String = "finq"`, delegating to `cs_app::DataSourceConfig::resolve`, `cs_app::default_data_dir_path`, `EarningsSourceConfig::{Demo, provider, provider_default_dir}`, and `cs_app::run_backtest`.
- **Spec Rules (`SPEC-layers-hold.md` R5, R7) & Session Acceptance:** All satisfied.
- **Guards & Tests:** All 6 new `scripts/check_arch.sh:321-327` guards run and pass without false positives; zero new `#[allow]`, `#[ignore]`, `todo!()`, `unimplemented!()`, or weakened assertions.
- **Scope:** Held cleanly. Minor justified documentation syncs (`docs/run_contract.md:25`, `notebooks/hypothesis_mechanism/Pre-Earnings IV Ramp Strategy.md`) keep docs accurate with zero scope creep.
- **Parity & Significant Results:** All four `CONSTRAINTS.md` reference runs and `fixtures/demo_golden.txt` SHA-256 are bit-for-bit identical. Confirmed zero significant results required.
- **Docs & Links:** `STATUS.md`, `README.md`, `audits/AUDIT-layers-hold.md`, and `sessions/S05-python-alignment-and-domain-serde.md` are consistent with `Implemented (uncommitted, awaiting validation)`; verified zero broken relative links across `work/active/2026-12-26-01-cleanup-05-layers-hold/`.

### Clean-Design Checklist (`file:line` Evidence)

| Rule | Answer | Evidence |
|---|---|---|
| R1 | **yes** | `CostStressSpec::ladder` / `default_ladder` share private `rungs` (`cs-domain/src/investment/common.rs:114-157`; `rg 'CostStressSpec::(new\|ladder\|default_ladder)'` confirms `cs-python` delegates to `ladder`). `BacktestResult::avg_pnl` lives once (`cs-backtest/src/engine/backtest_use_case.rs:120-126`; `rg 'fn avg_pnl'`). Python defaults read `MarketTime::DEFAULT_ENTRY` / `DEFAULT_HEDGE_CHECK` (`cs-python/src/backtest.rs:85-88`). `YEAR_DAYS` is pinned to the 2 independent leaf crates (`rg 'const YEAR_DAYS'`, `scripts/check_arch.sh:324`). |
| R2 | **yes** | Old `py_`/`Py*` exports removed (`cs-python/src/{analytics,domain,backtest,investment}.rs`, `rg 'cs_rust\.(py_\|Py)'` = 0); inline earnings path, direct `UseCaseFactory::create_backtest`, and recomputed `PyBacktestResult` stats removed (`cs-python/src/backtest.rs:171-334`); inline cost ladder removed (`cs-python/src/investment.rs:749-751`); `_marker: ()` removed (`cs-domain/src/hedging/mod.rs:802-832`, `rg '\b_marker\b'` = 0); all 5 glob re-exports removed (`cs-domain/src/lib.rs:31-80`). |
| R3 | **yes** | `cs-python/src/backtest.rs:251-334` only parses Python args, calls `cs_app::run_backtest`, and wraps precomputed `BacktestResult` stats; `cs-python/src/investment.rs:749-751` calls `CostStressSpec::ladder`. |
| R4 | **yes** | Zero new crate deps; `scripts/check_dependencies.py` reports 4/4 passed across all 15 crates; `scripts/check_public_api.sh` reports 73 `cs-domain` files clean. |
| R5 | **yes** | `CostStressSpec::ladder` validates non-empty `half_spread_pcts` and routes every rung through `CostStressSpec::new` (`cs-domain/src/investment/common.rs:114-125`); `PyBacktestUseCase::execute` validates `TimingConfig::validate()` (`cs-python/src/backtest.rs:277`); units are explicit in names/docstrings. |
| R6 | **yes** | `CostStressSpec::ladder` returns `Err(String)` → `PyValueError` (`cs-python/src/investment.rs:751`); `DataSourceConfig::resolve`, `EarningsProvider::from_str`, `TimingConfig::validate` → `PyValueError`; `cs_app::run_backtest` and `Decimal::to_f64()` → `PyRuntimeError` (`cs-python/src/backtest.rs:253-320`); legacy PascalCase `HedgeStrategy` rejected (`cs-domain/src/hedging/mod.rs:1138-1140`). |
| R7 | **yes** | `data_source` (`finq`/`ib`/`demo`) and `data_dir: Option<String>` take effect via `DataSourceConfig::resolve` or raise `PyValueError`; `cs-python/README.md` examples and `cs-python/pyproject.toml` match exported names and defaults. |
| R8 | **n/a** | No trait interface changed in S05. |
| R9 | **yes** | `DeltaComputation` matches in `cs-domain/src/hedging/policy.rs:115-122` and `cs-position/src/hedging/engine.rs:117,172` remain exhaustive; serde tests cover every `HedgeStrategy` and `DeltaComputation` variant (`cs-domain/src/hedging/mod.rs:1105-1175`). |
| R10 | **yes** | Each edited module has a one-sentence job: `hedging/mod.rs` (hedging domain types & serde), `investment/common.rs` (cost-stress & unit primitives), `cs-domain/src/lib.rs` (explicit domain root facade), `backtest_use_case.rs` (backtest orchestration & result summaries), `cs-python/src/*.rs` (thin PyO3 FFI adapters). |
| R11 | **yes** | `CostStressSpec::ladder` called by `cs-python/src/investment.rs:751`; `BacktestResult::avg_pnl` called by `cs-python/src/backtest.rs:333`; zero unused public items or dependencies added. |
| R12 | **yes** | Red-phase failures verified for new tests and all 6 new `scripts/check_arch.sh:321-327` guards; full gate fails closed and passes. |

### Independent Verification & Reference Run Outputs

- `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full`: exited `0` (`43` workspace suites: `902` passed, `0` failed, `14` ignored <= ceiling `15`; `111` `experimental-cli` tests passed; `5` `api_purity` tests passed; `0` compiler warnings in all 15 crates; `guard: ok`; all 6 new `check_arch.sh` guards passed).
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked -p cs-python` and `--no-default-features -p cs-python`: both exited `0`.
- `shasum -a 256 fixtures/demo_golden.txt`: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (exact match).
- **Reference Runs (all 4 independently re-run, zero counted values moved):**
  1. **Demo (`scripts/demo_command.sh`):** `1` opportunity, `1` trade, `$-99.00`, `-6.45%`, `premium`/`capital-required`/`max-loss` `$1536.00` (exact match).
  2. **Reference config:** `9/8/1`, Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, basis `$1969.85` (`8/8`) (exact match).
  3. **Attribution, sticky strike:** `9/8/1`, Option/Total P&L `$60.82`, Mean Return `-11.27%`, Sharpe `-0.12`, basis `$1974.70`; `jq` totals: `total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66` (exact match).
  4. **Matrix, all default vehicles:** `99` opportunities, `91` executed, `8` dropped, all 11 vehicle rows identical.

### Blocking Issues

None.

### Provisional Review Notes Logged

- [`work/review/2026-12-29/s05-python-and-serde-observations.md`](../../../review/2026-12-29/s05-python-and-serde-observations.md) (out-of-scope observations on `FINQ_DATA_DIR`, `BacktestResult` hedge P&L semantics, and `DeltaComputation` acronym serde tags).
