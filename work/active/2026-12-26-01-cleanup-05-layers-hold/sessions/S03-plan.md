# Execution Plan: S03 — Reporting maths, research-stage policy, and `cs-investment-math`

- **Session Card:** [`S03-reporting-maths-and-research-policy.md`](S03-reporting-maths-and-research-policy.md)
- **Implements Spec:** [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md) (`R3`, `R7`; `D4 = B` approved 2026-12-28)
- **State:** `Committed`
- **Target Branch:** `refactor/layers-hold`
- **Base Commit:** `19793f2` (branch cut from `0c283bd`)
- **Numbers Move:** No (`fixtures/demo_golden.txt` SHA-256 and `configs/reference.toml` baseline must remain identical; note `cs matrix` table summary now respects configured `result.return_basis` instead of hard-coding `ReturnBasis::CapitalRequired`)
- **Roles:**
  - **Planner:** Gemini Neon (2026-12-28)
  - **Implementer:** Claude Sonnet 5.6 (2026-12-28)
  - **Validator:** Gemini Neon (2026-12-28)

---

## Owner Decisions

Initiative-level decision **`D4 = B`** was approved on 2026-12-28 (see [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md)): extract `cs-analytics/src/investment/` into a dedicated `cs-investment-math` crate now, update the workspace dependency allow-list and `scripts/check_arch.sh`, unify `CONTRACT_MULTIPLIER`, and replace `Result<_, String>` with typed errors.

Three session-local design choices need owner approval before implementation:

| ID | Question | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D-S03-1` | `cs-analytics/src/investment/unit_risk.rs` (`compute_bs_stress_loss`) is the only file in `investment/` that uses `cs_analytics::{bs_price, YEAR_DAYS}` and defines the 3rd `CONTRACT_MULTIPLIER`; its sole caller is `cs-position/src/sizing/unit_risk.rs`. Where should `unit_risk.rs` live so `cs-investment-math` is clean and `CONTRACT_MULTIPLIER` has one definition? | **A:** Extract `return_distribution` and `portfolio_math` into a pure leaf crate `cs-investment-math` (`ALLOWED_INTERNAL_DEPS = frozenset()`, zero internal deps — only `chrono`, `statrs`, `thiserror`). Move `unit_risk.rs` out of `investment/` to `cs-analytics/src/stress_loss.rs` (delete `cs-analytics/src/investment/`), remove its duplicate `CONTRACT_MULTIPLIER`, and pass `contract_multiplier: f64` as a parameter to `compute_bs_stress_loss` (sole caller `cs-position/src/sizing/unit_risk.rs` passes `f64::from(cs_domain::CONTRACT_MULTIPLIER)` and switches `sample_std` to `cs_domain::sample_std`).<br>**B:** Same pure leaf `cs-investment-math`, but move `unit_risk.rs` into `cs-position/src/sizing/bs_stress.rs` beside its sole caller (where both `cs_domain::CONTRACT_MULTIPLIER` and `cs_analytics::{bs_price, YEAR_DAYS}` are already direct deps).<br>**C:** Move all 3 files into `cs-investment-math` and make `cs-investment-math` depend on `cs-domain` and `cs-analytics` (no longer a leaf crate). | **A** (matches `PRC-12` directly: pure BS scenario repricing stays in `cs-analytics`, `cs-investment-math` stays a zero-internal-dep leaf crate, `cs-position` needs no `cs-investment-math` dep, and `cs-domain/src/lib.rs:6` becomes the sole `CONTRACT_MULTIPLIER` in the workspace) | `A` (owner: "approved", 2026-12-28) |
| `D-S03-2` | `cs_domain::BprSummary` already exists (`cs-domain/src/accounting/bpr/mod.rs:66`, holding raw timeline maxima/averages and serialized in `BacktestJsonOutput::bpr_portfolio`). What should the new `cs-backtest` BPR reporting summary struct be named? | **A:** `BprMetricsSummary` (exported from `cs-backtest::reporting` and re-exported at `cs-backtest` root, with `BacktestResult::<StructuredTradeResult>::bpr_summary(&self) -> Option<BprMetricsSummary>`), avoiding any name collision with `cs_domain::BprSummary`.<br>**B:** `cs_backtest::reporting::BprSummary` (re-exported as `cs_backtest::BprSummary`, shadowing `cs_domain::BprSummary` when both crates are imported). | **A** (zero ambiguity in `cs-cli/src/output/backtest.rs` and `cs-backtest/src/engine/backtest_use_case.rs`, both of which import `cs_domain::*` / `cs_domain::BprSummary`) | `A` (owner: "approved", 2026-12-28) |
| `D-S03-3` | Should `cs-investment-math::portfolio_math` keep `&[Vec<f64>]` on its public signatures in S03, or introduce a new `Matrix` type now? | **A:** Keep `&[Vec<f64>]` on public signatures in S03 (matches `cs-domain::investment::DependenceMatrix` serde/Parquet contracts with zero caller churn) and replace all `Result<_, String>` with typed `InvestmentMathError` (plus `StressLossError` in `cs-analytics::stress_loss`).<br>**B:** Introduce a `Matrix` wrapper type on `cs-investment-math::portfolio_math` now and convert at `cs-backtest`/`cs-domain` boundaries. | **A** (strictly matches S03 session card & SPEC `R3` without churning `DependenceMatrix` artifacts) | `A` (owner: "approved", 2026-12-28) |

---

## Finding Provenance & Phase 0 Discovery

### Finding Provenance

| Finding | Source Report | Layer / Crate | Live Status (2026-12-28) |
|---|---|---|---|
| `PRG-09` | [`06-program-library-examples-and-python.md`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L206) | `cs-cli` → `cs-backtest` | `display_capital_weighted` already delegates to `BacktestResult::accounting_statistics_for_basis`, but `display_bpr_metrics` (`cs-cli/src/output/backtest.rs:416-515`) still computes portfolio/trade BPR ROC, `sample_std`, `per_trade_sharpe`, and option/hedge max BPR inline, and `print_summary_table` (`cs-cli/src/commands/matrix.rs:88-169`) still computes per-vehicle win rate, mean P&L, mean return (hard-coding `ReturnBasis::CapitalRequired` at `:116`), all-print, arb, 0DTE, and drop counts inline. |
| `PRG-08` | [`06-program-library-examples-and-python.md`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L200) | `cs-cli` → `cs-domain::investment` | `cs-cli/src/commands/investment.rs` already uses `..RiskTargetConfig::default()` (done in S02), but `cs-cli/src/args/investment.rs` still hard-codes `RollingVol(20, 20)` (`:39-42`), `risk_aversion: 2.0` (`:68`), `alpha: 0.95` / `max_cvar: 0.05` (`:69-72`), `min_capital_floor = 50.0` (`:122`), `assumed_pairwise_corr: 0.35`, `max_bpr_utilization: 0.80`, `max_single_trade_bpr_pct: 0.20`, `stress_to_sigma_divisor: 2.5` (`:190-196`), `max_open_risk_pct: (val * 4.0).min(1.0)` (`:205-207`), and `(val * 0.5).clamp(0.01_f64.min(val), val)` (`:218`). |
| `PRC-12` | [`03-analytics-and-pricing.md`](../../../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md#L319) | `cs-analytics` → `cs-investment-math`, `cs-domain`, `cs-position`, `cs-backtest`, `cs-python` | `cs-analytics/src/investment/` (`2,989` lines: `mod.rs`, `portfolio_math.rs`, `return_distribution.rs`, `unit_risk.rs`) still lives in `cs-analytics` with `Result<_, String>` on 11+ functions; `CONTRACT_MULTIPLIER` is defined 3 times (`cs-domain/src/lib.rs:6`, `cs-domain/src/trading_costs/models/mod.rs:30`, `cs-analytics/src/investment/unit_risk.rs:7`). |

### Verified `file:line` Inventory

#### 1. Reporting Maths (`PRG-09`)
- **`cs-cli/src/output/backtest.rs`:**
  - Imports `per_trade_sharpe`, `sample_std` (`:10`) and `build_portfolio_bpr_timeline` (`:13`).
  - `display_bpr_metrics` (`:416-550`): builds portfolio BPR timeline, branches on `use_maintenance`, scans `portfolio.snapshots` for `max_option_bpr`/`max_hedge_bpr` in initial mode, computes `covered`, per-trade `roc = pnl / denom`, `mean_roc`, `std_roc = sample_std(&trade_rocs)`, `sharpe = per_trade_sharpe(&trade_rocs)`, `portfolio_roc = total_pnl / portfolio_max`, then prints the `tabled::Table`.
  - `display_summary` (`:94-120`): also computes `avg_pnl = total / Decimal::from(successful_trades)` inline (can use `result.avg_pnl_per_trade()` if desired, or keep trivial division; BPR + Matrix are the targets).
  - `save` (`:611-629`): builds `BprPortfolioOutput` using `cs_domain::BprSummary` — stays untouched (schema parity for JSON output).
- **`cs-cli/src/commands/matrix.rs`:**
  - `print_summary_table` (`:88-193`): builds `drop_counts: HashMap<&str, usize>`, filters `result.results` per `vehicle_id`, computes `n`, `wins`, `total_pnl`, `mean_pnl`, `ret_vals` (hard-coding `ReturnBasis::CapitalRequired` at `:116` instead of `result.return_basis`), `mean_ret`, `all_print`, `arb`, `dte0`, `drops`, then prints header + `tabled::Table`.
  - Imports `HasAccounting`, `ReturnBasis`, `ToPrimitive`, `Decimal`, `HashMap` solely for `print_summary_table` — all removable from `cs-cli/src/commands/matrix.rs` once `MatrixBacktestResult::summary()` lives in `cs-backtest`.
- **`cs-backtest` target home:**
  - `cs-backtest/src/reporting.rs` (new cohesive module, exported via `pub mod reporting;` and re-exported at `cs-backtest/src/lib.rs`) holding `BprMetricsSummary` (per `D-S03-2 = A`), `MatrixSummary`, `VehicleMatrixSummary`, and `impl BacktestResult<StructuredTradeResult>::bpr_summary(&self)` + `impl MatrixBacktestResult::{summary, summary_for_basis}`.
  - Note: `cs-backtest` already depends on `cs-domain` and `cs-position` (`build_portfolio_bpr_timeline`), so zero new crate dependencies are needed.

#### 2. Research-Stage Policy Presets (`PRG-08`)
- **`cs-cli/src/args/investment.rs` (all hard-coded constants):**
  - `:39-42`: `UnitRiskMeasure::CausalRollingVol { window_trades: Some(20), min_closed_trades: 20 }`
  - `:68`: `AllocationPolicy::ShrinkageMeanVariance { risk_aversion: 2.0 }`
  - `:69-72`: `AllocationPolicy::CvarConstrained { alpha: 0.95, max_cvar: 0.05 }`
  - `:122`: `#[arg(long, default_value_t = 50.0)] pub min_capital_floor: f64`
  - `:190-196`: `TargetAnnualizedVol` (`assumed_pairwise_corr: 0.35`, `max_bpr_utilization: 0.80`, `max_single_trade_bpr_pct: 0.20`, `stress_to_sigma_divisor: 2.5`)
  - `:203-209`: `FixedFractionalRisk` (`max_open_risk_pct: (val * 4.0).min(1.0)`, `max_bpr_utilization: 0.80`, `max_single_trade_bpr_pct: 0.20`)
  - `:216-220`: `BprCapped` (`max_single_trade_bpr_pct: (val * 0.5).clamp(0.01_f64.min(val), val)`)
- **`cs-domain/src/investment/` target home:**
  - `cs-domain/src/investment/pure_signal.rs`: `pub const DEFAULT_MIN_CAPITAL_FLOOR_F64: f64 = 50.0;` (paired with `PureSignalConfig::default().min_capital_floor == dec!(50)`).
  - `cs-domain/src/investment/risk_target.rs`:
    - `pub const DEFAULT_ROLLING_VOL_WINDOW: usize = 20;`
    - `pub const DEFAULT_ROLLING_VOL_MIN_CLOSED_TRADES: usize = 20;`
    - `pub const DEFAULT_ASSUMED_PAIRWISE_CORR: f64 = 0.35;`
    - `pub const DEFAULT_MAX_BPR_UTILIZATION: f64 = 0.80;`
    - `pub const DEFAULT_MAX_SINGLE_TRADE_BPR_PCT: f64 = 0.20;`
    - `pub const DEFAULT_STRESS_TO_SIGMA_DIVISOR: f64 = 2.5;`
    - `pub const DEFAULT_OPEN_RISK_MULTIPLIER: f64 = 4.0;`
    - `pub const DEFAULT_BPR_SINGLE_TRADE_RATIO: f64 = 0.5;`
    - `pub const DEFAULT_BPR_SINGLE_TRADE_MIN_PCT: f64 = 0.01;`
    - `UnitRiskMeasure::causal_rolling_vol_default() -> Self`
    - `RiskTargetPolicy::preset_target_vol(target_ann_vol: f64) -> Self`
    - `RiskTargetPolicy::preset_fixed_fractional(risk_pct_per_trade: f64) -> Self`
    - `RiskTargetPolicy::preset_bpr_capped(max_bpr_utilization: f64) -> Self`
  - `cs-domain/src/investment/allocation.rs`:
    - `pub const DEFAULT_MV_RISK_AVERSION: f64 = 2.0;`
    - `pub const DEFAULT_CVAR_ALPHA: f64 = 0.95;`
    - `pub const DEFAULT_CVAR_MAX_LOSS: f64 = 0.05;`
    - `AllocationPolicy::shrinkage_mean_variance_default() -> Self`
    - `AllocationPolicy::cvar_constrained_default() -> Self`
  - Re-export all new constants from `cs-domain/src/investment/mod.rs`.

#### 3. `cs-investment-math` Extraction, Typed Errors & Single `CONTRACT_MULTIPLIER` (`PRC-12`)
- **All callers of `cs_analytics::investment` (verified via `rg` across workspace):**
  1. `cs-backtest/src/investment/portfolio_allocator.rs:11` — uses `portfolio_math` + `return_distribution` → switch to `cs_investment_math::*`.
  2. `cs-backtest/src/investment/pure_signal.rs:7` — uses `return_distribution` → switch to `cs_investment_math::*`.
  3. `cs-backtest/src/investment/risk_target.rs:8` — uses `downside_deviation`, `mean`, `sample_std` → switch to `cs_investment_math::*`.
  4. `cs-python/src/investment.rs:7` — uses `return_distribution` → switch to `cs_investment_math::*`.
  5. `cs-position/src/sizing/unit_risk.rs:3` — uses `compute_bs_stress_loss`, `StressLegInput` (→ `cs_analytics::stress_loss` per `D-S03-1 = A`), and `sample_std` (→ `cs_domain::sample_std`, which is identical on `daily_rets` already filtered by `.filter(|v| v.is_finite())`).
  6. `cs-domain/src/investment/pure_signal.rs:98,140` — doc comments only (`Mirrors cs_analytics::investment::...` → update to `cs_investment_math::...`).
- **All `Result<_, String>` sites in `cs-analytics/src/investment/`:**
  - `return_distribution.rs`: `validate_date_order` (`:569`), `compute_date_clustered_inference` (`:587`), `evaluate_hypothesis_mechanism` (`:632`), plus internal helper at `:364`.
  - `portfolio_math.rs`: `validate_returns_matrix` (`:12`), `validate_psd` (`:41`), `validate_cov_matrix` (`:88`), `validate_max_weight` (`:122`), `ledoit_wolf_constant_corr` (`:149`), `downside_correlation_matrix` (`:297`), `equal_weight` (`:351`), `inverse_volatility` (`:396`), `solve_linear` (`:422`), `risk_contributions` (`:477`), `equal_risk_contribution` (`:635`), `bayes_stein_mean` (`:728`), `shrinkage_mean_variance` (`:760`), `portfolio_empirical_cvar` (`:848`), `cvar_constrained_allocation` (`:863`).
  - `unit_risk.rs`: `compute_bs_stress_loss` (`:63`).
- **All 3 `CONTRACT_MULTIPLIER` definitions (verified via `rg`):**
  1. `cs-domain/src/lib.rs:6`: `pub const CONTRACT_MULTIPLIER: i32 = 100;` — **KEEP (sole canonical definition)**.
  2. `cs-domain/src/trading_costs/models/mod.rs:30`: `const CONTRACT_MULTIPLIER: u32 = 100;` — **DELETE**, update `half_spread.rs:9,52`, `fixed_per_leg.rs:8,37`, `iv_based.rs:8,55`, `percentage.rs:8,45,55` to use `crate::CONTRACT_MULTIPLIER as u32` (or `super::CONTRACT_MULTIPLIER` re-exported? Better: import `crate::CONTRACT_MULTIPLIER` directly so no second `const` exists).
  3. `cs-analytics/src/investment/unit_risk.rs:7`: `pub const CONTRACT_MULTIPLIER: f64 = 100.0;` — **DELETE** (pass `contract_multiplier: f64` parameter to `compute_bs_stress_loss` per `D-S03-1 = A`, validating `contract_multiplier.is_finite() && contract_multiplier > 0.0`).
- **Workspace & gate files to update for the new 15th crate `cs-investment-math`:**
  - `Cargo.toml` (`[workspace] members` + `[workspace.dependencies]`)
  - `Cargo.lock` (updated once by Cargo for the local path member — zero new external crates)
  - `cs-backtest/Cargo.toml` & `cs-python/Cargo.toml` (add `cs-investment-math = { workspace = true }`)
  - `scripts/check.sh` (`ALL_CRATES` + `changed_crates()` regex)
  - `scripts/check_dependencies.py` (`ALLOWED_INTERNAL_DEPS`: add `"cs-investment-math": frozenset()`, add `"cs-investment-math"` to `"cs-backtest"` and `"cs-python"`; update docstring "14-crate" → "15-crate")
  - `scripts/test_check_dependencies.py` (update `clean_14_crate_metadata` → `clean_15_crate_metadata` and add `"cs-investment-math"` to `test_polars_forbidden_in_pure_adapter_and_python_crates`)
  - `scripts/warning_baseline.json` (add `"cs-investment-math": 0`)
  - `scripts/check_arch.sh` (new guards + crate list updates)
  - `CONSTRAINTS.md` (update "14-crate" / "14 crates" references to "15-crate" / "15 crates" in the same commit)

---

## Implementation Plan (Logical Steps)

*(Locked to approved decisions `D-S03-1 = A`, `D-S03-2 = A`, `D-S03-3 = A`.)*

### Step 1 — Red-Phase Architecture Guards & Failing Tests
1. Add the new S03 guards to `scripts/check_arch.sh` (under Section 3):
   - `prod_code_check "one CONTRACT_MULTIPLIER" 'const\s+CONTRACT_MULTIPLIER\b' '!cs-domain/src/lib.rs'`
   - `prod_code_check "no inline BPR Sharpe/std in cs-cli" '\b(per_trade_sharpe|sample_std)\b' cs-cli/src/output/`
   - `prod_code_check "no hard-coded ReturnBasis::CapitalRequired in matrix command" 'ReturnBasis::CapitalRequired' cs-cli/src/commands/matrix.rs`
   - `prod_code_check "no Result<_, String> in cs-investment-math" 'Result<[^,>]+,\s*String>' cs-investment-math/src` (add once crate exists in Step 4, or verify red phase against `cs-analytics/src/investment` first and then target `cs-investment-math/src` + `cs-analytics/src/stress_loss.rs`)
   - Run `bash scripts/check_arch.sh` and record exact red-phase failures (`one CONTRACT_MULTIPLIER` fails on `cs-domain/src/trading_costs/models/mod.rs:30` and `cs-analytics/src/investment/unit_risk.rs:7`; `no inline BPR Sharpe/std in cs-cli` fails on `cs-cli/src/output/backtest.rs`; `no hard-coded ReturnBasis::CapitalRequired` fails on `cs-cli/src/commands/matrix.rs:116`).
2. Write failing unit tests (red phase) in `cs-backtest` for `BprMetricsSummary` and `MatrixSummary` parity (including `MatrixBacktestResult::summary()` respecting configured `ReturnBasis::Premium` vs `ReturnBasis::CapitalRequired`, hedge P&L inclusion, `use_maintenance = false/true`, and `None` when no BPR timeline exists).

### Step 2 — Extract `BprMetricsSummary` and `MatrixSummary` into `cs-backtest` (`PRG-09`)
1. Create `cs-backtest/src/reporting.rs`, declare `pub mod reporting;` in `cs-backtest/src/lib.rs`, and re-export `BprMetricsSummary`, `MatrixSummary`, and `VehicleMatrixSummary`:
   - `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] pub struct BprMetricsSummary`:
     - `pub trades_with_bpr: usize`
     - `pub total_trades: usize`
     - `pub use_maintenance: bool`
     - `pub portfolio_max_bpr: Decimal`
     - `pub portfolio_avg_bpr: Decimal`
     - `pub portfolio_roc: f64`
     - `pub mean_trade_roc: f64`
     - `pub std_trade_roc: Option<f64>`
     - `pub trade_roc_sharpe: Option<f64>`
     - `pub max_option_bpr: Decimal`
     - `pub max_hedge_bpr: Decimal`
     - `pub fn basis_label(&self) -> &'static str { if self.use_maintenance { "maint" } else { "initial" } }`
   - `impl BacktestResult<StructuredTradeResult>`:
     - `pub fn bpr_summary(&self) -> Option<BprMetricsSummary>` implementing the exact logic currently in `cs-cli/src/output/backtest.rs:417-490` (including returning `None` if `build_portfolio_bpr_timeline(&self.results)` is `None` or `trade_rocs.is_empty()`).
   - `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] pub struct VehicleMatrixSummary`:
     - `pub vehicle_id: String`
     - `pub n: usize`
     - `pub wins: usize`
     - `pub win_rate: Option<f64>`
     - `pub total_pnl: Decimal`
     - `pub mean_pnl: Option<Decimal>`
     - `pub mean_return_pct: Option<f64>`
     - `pub all_print: usize`
     - `pub arb_violations: usize`
     - `pub dte0_exits: usize`
     - `pub drops: usize`
   - `#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)] pub struct MatrixSummary`:
     - `pub signal_name: String`
     - `pub return_basis: ReturnBasis`
     - `pub total_opportunities: usize`
     - `pub executed_trades: usize`
     - `pub dropped_trades: usize`
     - `pub degraded_trade_count: usize`
     - `pub degraded_enrichments: BTreeMap<EnrichmentDegradation, usize>`
     - `pub vehicles: Vec<VehicleMatrixSummary>`
   - `impl MatrixBacktestResult`:
     - `pub fn summary(&self) -> MatrixSummary { self.summary_for_basis(self.return_basis) }`
     - `pub fn summary_for_basis(&self, basis: ReturnBasis) -> MatrixSummary` computing per-vehicle metrics using `basis`, `self.hedge_capital_basis`, and `self.hedge_margin_rate`.
2. Update `cs-cli/src/output/backtest.rs`:
   - Simplify `display_bpr_metrics` to call `let Some(bpr) = result.bpr_summary() else { return; };` and format its fields into `Table::new(rows)`.
   - Remove `per_trade_sharpe` and `sample_std` imports from `cs-cli/src/output/backtest.rs`.
3. Update `cs-cli/src/commands/matrix.rs`:
   - Simplify `print_summary_table` to call `let summary = result.summary();` and format `summary.vehicles` into `Table::new(rows)`.
   - Remove unused `HashMap`, `HasAccounting`, `ReturnBasis`, `ToPrimitive`, `Decimal` imports from `cs-cli/src/commands/matrix.rs`.
4. Verify unit tests in `cs-backtest::reporting` pass with exact parity against prior CLI formulas.

### Step 3 — Move Research-Stage Policy Constants to `cs-domain::investment` (`PRG-08`)
1. In `cs-domain/src/investment/pure_signal.rs`:
   - Add `pub const DEFAULT_MIN_CAPITAL_FLOOR_F64: f64 = 50.0;` (keep `PureSignalConfig::default().min_capital_floor` in sync).
2. In `cs-domain/src/investment/risk_target.rs`:
   - Add named constants (`DEFAULT_ROLLING_VOL_WINDOW = 20`, `DEFAULT_ROLLING_VOL_MIN_CLOSED_TRADES = 20`, `DEFAULT_ASSUMED_PAIRWISE_CORR = 0.35`, `DEFAULT_MAX_BPR_UTILIZATION = 0.80`, `DEFAULT_MAX_SINGLE_TRADE_BPR_PCT = 0.20`, `DEFAULT_STRESS_TO_SIGMA_DIVISOR = 2.5`, `DEFAULT_OPEN_RISK_MULTIPLIER = 4.0`, `DEFAULT_BPR_SINGLE_TRADE_RATIO = 0.5`, `DEFAULT_BPR_SINGLE_TRADE_MIN_PCT = 0.01`).
   - Add `UnitRiskMeasure::causal_rolling_vol_default() -> Self`.
   - Add `RiskTargetPolicy::preset_target_vol(target_ann_vol: f64) -> Self`, `RiskTargetPolicy::preset_fixed_fractional(risk_pct_per_trade: f64) -> Self`, and `RiskTargetPolicy::preset_bpr_capped(max_bpr_utilization: f64) -> Self`.
   - Add unit tests verifying all presets produce valid policies under `.validate()`.
3. In `cs-domain/src/investment/allocation.rs`:
   - Add named constants (`DEFAULT_MV_RISK_AVERSION = 2.0`, `DEFAULT_CVAR_ALPHA = 0.95`, `DEFAULT_CVAR_MAX_LOSS = 0.05`).
   - Add `AllocationPolicy::shrinkage_mean_variance_default() -> Self` and `AllocationPolicy::cvar_constrained_default() -> Self`.
   - Add unit tests verifying both presets pass `.validate()`.
4. Re-export the new constants from `cs-domain/src/investment/mod.rs`.
5. Update `cs-cli/src/args/investment.rs` to delegate exclusively to `UnitRiskMeasure::causal_rolling_vol_default()`, `AllocationPolicy::{shrinkage_mean_variance_default, cvar_constrained_default}`, `RiskTargetPolicy::{preset_target_vol, preset_fixed_fractional, preset_bpr_capped}`, and `cs_domain::investment::DEFAULT_MIN_CAPITAL_FLOOR_F64` (zero magic policy floats left in `cs-cli/src/args/investment.rs`).

### Step 4 — Extract `cs-investment-math` Crate, Unify `CONTRACT_MULTIPLIER` & Add Typed Errors (`PRC-12`, `D4 = B`)
1. Create workspace crate `cs-investment-math/`:
   - `cs-investment-math/Cargo.toml`: workspace metadata, dependencies `chrono`, `statrs`, `thiserror` (all `{ workspace = true }`), dev-dependency `approx = { workspace = true }`.
   - `cs-investment-math/src/error.rs`:
     ```rust
     #[derive(Debug, Clone, PartialEq, thiserror::Error)]
     pub enum InvestmentMathError {
         #[error("invalid input: {0}")]
         InvalidInput(String),
         #[error("dimension mismatch: {0}")]
         DimensionMismatch(String),
         #[error("non-finite value: {0}")]
         NonFinite(String),
         #[error("covariance matrix is not positive semi-definite: {0}")]
         NotPositiveSemiDefinite(String),
         #[error("singular linear system: {0}")]
         SingularMatrix(String),
         #[error("infeasible constraint: {0}")]
         InfeasibleConstraint(String),
         #[error("numerical failure: {0}")]
         NumericalFailure(String),
     }
     ```
   - Move `cs-analytics/src/investment/return_distribution.rs` → `cs-investment-math/src/return_distribution.rs` and replace all `Result<_, String>` with `Result<_, InvestmentMathError>`.
   - Move `cs-analytics/src/investment/portfolio_math.rs` → `cs-investment-math/src/portfolio_math.rs` and replace all `Result<_, String>` with `Result<_, InvestmentMathError>`.
   - `cs-investment-math/src/lib.rs`: export `pub mod error; pub mod portfolio_math; pub mod return_distribution;` and re-export `InvestmentMathError` + all public functions and structs.
2. Clean `cs-analytics` & unify `CONTRACT_MULTIPLIER`:
   - Move `cs-analytics/src/investment/unit_risk.rs` → `cs-analytics/src/stress_loss.rs` (delete `cs-analytics/src/investment/` directory and remove `pub mod investment;` from `cs-analytics/src/lib.rs`; add `pub mod stress_loss;` and re-export `compute_bs_stress_loss`, `StressLegInput`, `StressLossError`).
   - Remove `pub const CONTRACT_MULTIPLIER: f64 = 100.0;` from `stress_loss.rs`; add `contract_multiplier: f64` parameter to `compute_bs_stress_loss` (validating `contract_multiplier.is_finite() && contract_multiplier > 0.0`) and replace `Result<f64, String>` with `Result<f64, StressLossError>` (`thiserror::Error`).
   - Remove duplicate `const CONTRACT_MULTIPLIER: u32 = 100;` from `cs-domain/src/trading_costs/models/mod.rs:30` and update `half_spread.rs`, `fixed_per_leg.rs`, `iv_based.rs`, `percentage.rs` to use `crate::CONTRACT_MULTIPLIER as u32`.
3. Update all workspace callers:
   - `cs-position/src/sizing/unit_risk.rs`: import `compute_bs_stress_loss` and `StressLegInput` from `cs_analytics::stress_loss`, pass `f64::from(CONTRACT_MULTIPLIER)`, and import `sample_std` from `cs_domain::sample_std`.
   - `cs-backtest/Cargo.toml` + `cs-backtest/src/investment/{portfolio_allocator,pure_signal,risk_target}.rs`: depend on `cs-investment-math`, import from `cs_investment_math::*`, map `InvestmentMathError` into `InvestmentError` (`e.to_string()` or `#[from]` / `Optimization` / `InvalidInput`).
   - `cs-python/Cargo.toml` + `cs-python/src/investment.rs`: depend on `cs-investment-math`, import from `cs_investment_math::*` (mapping `InvestmentMathError` to `PyValueError::new_err(e.to_string())`).
   - `cs-domain/src/investment/pure_signal.rs:98,140`: update doc comments from `cs_analytics::investment::*` to `cs_investment_math::*`.
4. Update workspace config, scripts, and constraints:
   - `Cargo.toml`: add `"cs-investment-math"` to `[workspace] members` and `[workspace.dependencies]`. Run `cargo check --workspace` once to register the new local path member in `Cargo.lock` (confirm zero external crate additions in `git diff Cargo.lock`).
   - `scripts/check_dependencies.py`: add `"cs-investment-math": frozenset()`, add `"cs-investment-math"` to `"cs-backtest"` and `"cs-python"`, update "14-crate" comments to "15-crate".
   - `scripts/test_check_dependencies.py`: update 14→15 crate helper and add `"cs-investment-math"` to the `polars`-forbidden list.
   - `scripts/check.sh`: add `cs-investment-math` to `ALL_CRATES` and the `changed_crates()` regex.
   - `scripts/warning_baseline.json`: add `"cs-investment-math": 0`.
   - `scripts/check_arch.sh`:
     - Add `vocab_check "no clap:: in cs-investment-math"` and `vocab_check "no polars:: in cs-investment-math"`.
     - Add `cs-investment-math` to the `no polars in <crate>/Cargo.toml` loop.
     - Remove the `if [ "$base" = "investment" ]` exception in the `cs-analytics/src/*` loop (since `cs-analytics/src/investment/` no longer exists; `strip_comments_check` on `cs-analytics/src/` ensures `investment::` does not return).
     - Add `prod_code_check "no Result<_, String> in cs-investment-math" 'Result<[^,>]+,\s*String>' cs-investment-math/src` and `prod_code_check "no Result<_, String> in cs-analytics stress_loss" 'Result<[^,>]+,\s*String>' cs-analytics/src/stress_loss.rs`.
     - Keep the `one CONTRACT_MULTIPLIER`, `no inline BPR Sharpe/std in cs-cli`, and `no hard-coded ReturnBasis::CapitalRequired in matrix command` guards from Step 1.
   - `CONSTRAINTS.md`: update "14-crate" / "14 crates" table text to "15-crate" / "15 crates".

---

## Strict Scope Boundaries & Non-Goals

Do **NOT** touch the following in S03:
- **`[research]` TOML config section / config layering (`PRG-07`):** belongs to S04. S03 only moves the hard-coded constants out of `cs-cli/src/args/investment.rs` into named defaults/presets in `cs-domain::investment`.
- **`cs-app` run facade, `CommonRunArgs`, `--data-source` enum, stdout banner removal, `cs-cli/src/lib.rs` visibility (`PRG-02, 07, 13, 15, 16`, `APP-14`):** belongs to S04.
- **`cs-python` default times, `#[pyo3(name = ...)]` renames, `pyproject.toml`, `PyBacktestResult` stats, or `cs-domain` serde cleanup (`PRG-12`, `DOM-13`, `LAY-10`):** belongs to S05 (only update `cs-python/Cargo.toml` and `cs-python/src/investment.rs` imports from `cs_analytics::investment` → `cs_investment_math`).
- **`BacktestOutputHandler::save` JSON schema (`BprPortfolioOutput` using `cs_domain::BprSummary`):** preserve exact JSON output structure.
- **`cs-domain::investment::*::validate()` `Result<_, String>` or `cs-position::sizing` `Result<_, String>`:** out of scope for S03 (not part of `PRC-12`).
- **`YEAR_DAYS` duplication (`cs-domain/src/datetime.rs:55` vs `cs-analytics/src/math_utils.rs:8`):** tracked under `LAY-10` in S05, not S03.

---

## Verification & Parity Checklist

1. **Targeted tests:**
   - `cargo test -p cs-investment-math --no-fail-fast`
   - `cargo test -p cs-analytics --no-fail-fast`
   - `cargo test -p cs-domain --no-fail-fast`
   - `cargo test -p cs-position --no-fail-fast`
   - `cargo test -p cs-backtest --no-fail-fast`
   - `cargo test -p cs-cli --features experimental-cli --no-fail-fast`
2. **Full repo gate (must exit `0` with zero new warnings, `#[allow]`, or `#[ignore]`):**
   - `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full`
3. **Golden demo parity:**
   - `shasum -a 256 fixtures/demo_golden.txt` equals `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (and `demo_smoke` passes inside `check.sh full`).
4. **Reference-run parity (`configs/reference.toml`):**
   - Run `configs/reference.toml` (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`) and confirm exact match against `STATUS.md`: `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe (per trade) `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, `premium`/`capital-required` `$1969.85` (`8/8`).
5. **Lockfile hygiene:**
   - `git diff Cargo.lock` contains only the new local workspace package `cs-investment-math` and updated edges from `cs-backtest`/`cs-python` (zero new external crate downloads).

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (2026-12-28).
- **Git state:** `HEAD` is still `19793f2`. Nothing is staged or committed. Moved files were moved with plain `mv`, so the old paths show as deleted and the new paths as untracked. The commit step must add `cs-investment-math/`, `cs-analytics/src/stress_loss.rs` and `cs-backtest/src/reporting.rs`.

### Red-phase failure outputs

- `check_arch.sh`, guard "one CONTRACT_MULTIPLIER": `cs-analytics/src/investment/unit_risk.rs:7` and `cs-domain/src/trading_costs/models/mod.rs:30`.
- Guard "no inline BPR Sharpe/std in cs-cli": `cs-cli/src/output/backtest.rs:10, 479, 480`.
- Guard "no hard-coded ReturnBasis::CapitalRequired in matrix command": `cs-cli/src/commands/matrix.rs:118`.
- Typed errors: a `Result<.*, String>` grep over `cs-analytics/src/investment/` matched 19 lines (`portfolio_math.rs` 14, `return_distribution.rs` 4, `unit_risk.rs` 1).
- `cargo test -p cs-backtest --lib reporting`: `E0432 unresolved imports reporting::BprMetricsSummary, MatrixSummary, VehicleMatrixSummary`; `E0599 no method named bpr_summary` / `summary`.
- `cargo test -p cs-domain --lib presets`: `E0599` for `causal_rolling_vol_default`, `preset_target_vol`, `preset_fixed_fractional`, `preset_bpr_capped`, `shrinkage_mean_variance_default`, `cvar_constrained_default`.

### Files modified, by step

1. Guards: `scripts/check_arch.sh`.
2. Summaries (`PRG-09`): new `cs-backtest/src/reporting.rs`; `cs-backtest/src/lib.rs`; `cs-backtest/src/engine/trade_view.rs` (test fixture made `pub(crate)`); `cs-cli/src/output/backtest.rs`; `cs-cli/src/commands/matrix.rs`.
3. Presets (`PRG-08`): `cs-domain/src/investment/{risk_target,allocation,pure_signal,mod}.rs`; `cs-cli/src/args/investment.rs`.
4. Crate and errors (`PRC-12`): new `cs-investment-math/`; `cs-analytics/src/{lib.rs,stress_loss.rs}` (`investment/` removed); `cs-backtest/src/investment/{error,portfolio_allocator,pure_signal,risk_target}.rs`; `cs-position/src/sizing/unit_risk.rs`; `cs-python/src/investment.rs`; `cs-domain/src/trading_costs/models/*.rs`; `Cargo.toml`, `Cargo.lock`, `cs-backtest/Cargo.toml`, `cs-python/Cargo.toml`; `scripts/{check.sh,check_dependencies.py,test_check_dependencies.py,warning_baseline.json}`; `CONSTRAINTS.md`; `README.md`; `docs/architecture/bounded-context-map.md`.

### Verification and parity

- `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full`: exit `0`; 52 test results, `1005 passed, 0 failed, 14 ignored` (ceiling 15); 17/17 dependency-check tests; `guard: ok`.
- `bash scripts/check_arch.sh`: exit `0`, all new guards OK, `cs-investment-math` 0 warnings.
- `fixtures/demo_golden.txt` SHA-256 `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`.
- `configs/reference.toml` run, old binary (built from `19793f2`) against new: every section above "Sample Trades" is identical, including with `[margin] mode = "reg-t"` for both `use_maintenance = true` and `false` (the only way the margin table prints).
- `cs matrix` on the reference period, default config: the printed table is identical.
- `cs evaluate` and `cs risk-sweep` (3 policies x `bs-stress`/`rolling-vol`) on one matrix Parquet: JSON outputs are byte-identical between old and new.
- `Cargo.lock`: one new local package and two edges; no external crate added.

### Deviations

1. The planned guard pattern `\b(per_trade_sharpe|sample_std)\b` also matched the legitimate `result.per_trade_sharpe()` and `stats.per_trade_sharpe`. It now excludes `.`-prefixed uses.
2. The `Result<_, String>` guards use `Result<.*,\s*String>`; the planned `[^,>]+` would miss `Result<Vec<f64>, String>`.
3. `cs-cli/src/output/backtest.rs` still imports `build_portfolio_bpr_timeline`, because the JSON `save` path (kept unchanged by the plan) uses it.
4. `preset_bpr_capped` uses `.max().min()` instead of `clamp`, which panics on NaN. Same values.
5. `InvestmentError` gained `From<InvestmentMathError>` (to `Optimization`), replacing seven `map_err` calls.
6. `InvestmentMathError::InfeasibleConstraint` is declared as planned but nothing constructs it.
7. The per-entry "no investment import in cs-analytics" guard became one guard over `cs-analytics/src`.
8. `README.md` and the bounded-context map were updated for the 15th crate (not listed in the plan).

### Behavior changes and observations

- `cs matrix --return-basis` now drives "Mean Ret%". `premium` shows returns on premium; `max-loss` shows `n/a` for undefined-risk and calendar vehicles; `bpr-peak` and `bpr-avg` show `n/a` for every vehicle (matrix trades have no scalar basis for them). Before, all of these silently showed capital-required returns. The table header does not name the basis.
- Investment-math error text now carries a category prefix (for example `invalid input: returns must be non-empty`), visible to `cs-python` users.
- Pre-existing, not changed: the order of "Sample Trades" differs between runs of the same binary.
- Not run: any Python test against the built `cs-python` module (it compiles in the workspace check).

---

## Validation Report

- **Validator:** Gemini Neon (2026-12-28)
- **Verdict:** `PASS`
- **Audit checklist:**
  - **Owner Decisions (`D4 = B`, `D-S03-1 = A`, `D-S03-2 = A`, `D-S03-3 = A`):** PASS. `cs-investment-math` extracted as a zero-internal-dep leaf crate (`ALLOWED_INTERNAL_DEPS["cs-investment-math"] = frozenset()`); `unit_risk.rs` moved to `cs-analytics/src/stress_loss.rs` with validated `contract_multiplier: f64` parameter and `StressLossError`; `cs-analytics/src/investment/` deleted; `CONTRACT_MULTIPLIER` unified to sole canonical definition in `cs-domain/src/lib.rs:6`; `BprMetricsSummary`, `MatrixSummary`, and `VehicleMatrixSummary` live in `cs-backtest/src/reporting.rs` (re-exported at `cs-backtest` root, zero collision with `cs_domain::BprSummary`); `&[Vec<f64>]` preserved on `portfolio_math` public signatures with all `Result<_, String>` sites replaced by `InvestmentMathError` / `StressLossError`.
  - **Spec Rules (`SPEC-layers-hold.md` `R3`, `R7`):** PASS. `cs-cli/src/output/backtest.rs::display_bpr_metrics` and `cs-cli/src/commands/matrix.rs::print_summary_table` only format precomputed `BprMetricsSummary` / `MatrixSummary` (respecting configured `ReturnBasis`); all hard-coded research/risk-sweep constants moved from `cs-cli/src/args/investment.rs` into `cs-domain::investment` constants and validated preset constructors; diff of moved `portfolio_math.rs` and `return_distribution.rs` against `HEAD` confirms only typed-error conversion with zero numerical logic drift.
  - **Guards & Tests:** PASS. All 5 new `scripts/check_arch.sh` guards (`one CONTRACT_MULTIPLIER`, `no inline BPR Sharpe/std in cs-cli`, `no hard-coded ReturnBasis::CapitalRequired in matrix command`, `no Result<_, String> in cs-investment-math`, `no Result<_, String> in cs-analytics stress_loss`), plus `no investment module in cs-analytics` and `cs-investment-math` `clap`/`polars` bans pass. Refined regexes (`(?<!\.)\b(per_trade_sharpe|sample_std)\b` and `Result<.*,\s*String>`) avoid false positives while catching generic `Ok` types. New unit tests in `cs-backtest::reporting`, `cs-domain::investment`, and `cs-analytics::stress_loss` pass.
  - **Scope & Quality Bar:** PASS. Zero new `#[allow]`, `#[ignore]`, stubs, or warning-budget increases; `Cargo.lock` diff contains only the new local workspace package `cs-investment-math` and two internal edges (`cs-backtest`, `cs-python`) with zero external crate additions. Implementer deviations (including updating `README.md` and `docs/architecture/bounded-context-map.md` for the 15-crate workspace) are clean and well-bounded.
  - **Parity (`R7` — Numbers Move: No):** PASS. `fixtures/demo_golden.txt` SHA-256 and `configs/reference.toml` baseline match `STATUS.md` identically.
  - **Docs & Links:** PASS. `STATUS.md`, `README.md`, `audits/AUDIT-layers-hold.md`, `sessions/S03-reporting-maths-and-research-policy.md`, and `sessions/S03-plan.md` are consistent with zero broken relative links (`0` broken links across `work/active/2026-12-26-01-cleanup-05-layers-hold/**/*.md`).
- **Independent verification outputs:**
  - `git rev-parse HEAD`: `19793f2374183333bddd9567432bc4002eb7c40c` (equals `Base Commit` `19793f2`; all changes remain uncommitted on branch `refactor/layers-hold`).
  - `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full`: exit `0` — 17/17 dependency tests, 5/5 API-purity tests, 4/4 dependency-direction checks (15 workspace crates), 73/73 `cs-domain` public API purity files clean, all `check_arch.sh` guards OK, 0 warnings across all 15 crates, `workspace test totals: 43 suites, 892 passed, 0 failed, 14 ignored (ceiling 15)`, `cs-cli --features experimental-cli` 108 passed / 0 failed, `guard: ok`.
  - `shasum -a 256 fixtures/demo_golden.txt`: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (exact match).
  - `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`: exit `0` — `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, `premium`/`capital-required` `$1969.85` (`8/8`) — exact match with `STATUS.md`.
- **Blocking issues:** None.
- **Provisional review notes logged:** None (minor cosmetic note: `cs matrix` table header prints `Mean Ret%` without naming the active `ReturnBasis`; no spec rule violated).
