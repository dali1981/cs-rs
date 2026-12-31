# S01 Plan: ADR-0014, Hygiene Contract, and Checked Numeric Conversions

- **Session Card:** [`S01-adr-parity-pin-and-checked-conversions.md`](S01-adr-parity-pin-and-checked-conversions.md)
- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) (R1)
- **State:** `Committed`
- **Target Branch:** `refactor/sizing-and-allocation-architecture`
- **Base Commit:** `c82de323b48e42378017952b6482aadf7f8573c3`
- **Numbers Move:** None expected (zero changes to default 1-contract engine, `fixtures/demo_golden.txt`, or the 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md); checked numeric conversions only alter error behavior on non-finite/overflowing `f64` or missing gross premiums under non-zero half-spread cost stress)
- **Pre-existing Uncommitted Planning Edits (Locked per `D-S01-1 = A`):** On `refactor/sizing-and-allocation-architecture` at `c82de323b48e42378017952b6482aadf7f8573c3`, the `to-sessions` and `plan S01` planning files are uncommitted (`work/README.md`, `work/specs/SPEC-sizing-and-allocation-architecture.md`, `work/archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/{README.md,STATUS.md,PLAN.md,audits/*,sessions/*}`). They are intentionally folded into the single S01 commit at `commit S01` and are **not** Implementer scope creep.
- **Role Tracker:**
  - **Planner:** Gemini Neon (High) — 2026-12-30
  - **Implementer:** Claude Sonnet 5.6 — 2026-12-30
  - **Validator:** Gemini Neon (High) — 2026-12-30

---

## Owner Decisions

### Spec-Level Decisions (Locked 2026-12-30 in [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md))

| ID | Topic | Locked Choice | Status |
|---|---|---|---|
| **D1** | Engine vs. portfolio/sizing boundary (ADR-0014) | **Path 2 (Unified Causal Engine):** One trading engine (backtest = historical feed, live/paper = live feed). Allocation is one unified concern: risk targeting, fixed dollar allocation, equal weights, inverse volatility, ERC, mean-variance, and CVaR are allocation policies driving one step-driven, strictly causal `Portfolio` — not two separate sibling simulators. | Locked |
| **D2** | Naming: retire `"investment"`, `"PortfolioLedger"`, and `"sleeve"` | **Workspace-wide plain naming (`portfolio` / `evaluation` / `cs-portfolio-math` / `strategy`):** Retire `"investment"` and `"sleeve"` workspace-wide in S03 (`StrategyInput`, `StrategySpec`, `StrategyWeight`, `StrategyAttribution`, `StrategyScreeningConfig`, `StrategyScreeningOutcome`, `strategy_id`, `max_strategy_weight`, `DuplicateStrategyId`). Use `"strategy"` (never `"sleeve"`) in ADR-0014, new docs, new tests, and new error context strings starting in S01. | Locked |
| **D3** | Ex-post vs. entry-only hygiene flags in `pure_signal.rs` | **Confirm & separate:** Stage 1 `PureSignalEvaluator` (later `SignalEvaluator`) intentionally uses ex-post `hygiene_flags_for_snapshot` to audit completed-trade data quality; causal sizing/ledger strictly uses `entry_hygiene_flags_for_snapshot`; walk-forward strategy screening only runs Stage 1 on `exit_date < rebalance_date`. | Locked |
| **D4** | Cost-stress scaling in shared `pnl` helpers | **Single `scale_trade_pnl` helper** (consolidated in S02) with checked error propagation (no silent `.map_or` fallback); `PortfolioAllocator` continues pre-applying `apply_cost_stress_to_snapshot` before screening/alignment/optimization. | Locked |

### Session-Local Decisions (Locked by Owner 2026-12-30)

| ID | Topic | Decision | Status |
|---|---|---|---|
| **D-S01-1** | Pre-existing uncommitted `to-sessions` planning files on `refactor/sizing-and-allocation-architecture` | **A:** Keep `Base Commit = c82de323b48e42378017952b6482aadf7f8573c3` and fold the uncommitted `to-sessions` planning files together with S01 into the single S01 commit. | Locked |
| **D-S01-2** | Single-strategy vs. allocator parity spec | **Dropped:** Removed from S01 and SPEC. Risk targeting is an allocation policy (a way of allocating), not a sibling simulator parallel to portfolio allocation; no cross-simulator parity spec is wanted. | Locked |
| **D-S01-3** | Checked multiplication at the 3 `equity * weight` sites (`portfolio_allocator.rs:1049, :1224, :1314`) | **A:** Use `equity.checked_mul(decimal_from_f64(w, ctx)?).ok_or(InvestmentError::NumericOverflow { context })?` alongside `decimal_from_f64` at `:1318` and `risk_target.rs:310-311`, using plain `"strategy"` context strings (never `"sleeve"`). | Locked |

---

## Finding Provenance & Phase 0 Discovery

### Provenance Table

| Item / Finding | Origin | Crate / Module | Live Status (Verified 2026-12-30) |
|---|---|---|---|
| **ADR-0014** | Prerequisite for `APP-17` ([`05-application-layer-usecases-and-data-adapters.md#L359`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L359)) & [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) (D1–D4) | `docs/adr/` (`0001`–`0013` exist; `0014` not yet created) | Live — ready to author |
| **Silent `f64 -> Decimal` zero/fallback conversions (6 sites)** | Triaged 2026-12-29 [`portfolio-allocator-f64-to-decimal-zero-fallback.md`](../../../review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md) + live audit ([`AUDIT-sizing-and-allocation-architecture.md`](../audits/AUDIT-sizing-and-allocation-architecture.md) F3) | `cs-backtest/src/investment/{error,portfolio_allocator,risk_target}.rs` | Confirmed live at all 6 sites (listed below) |
| **Silent cost-stress `.map_or` fallback (1 site)** | Live audit ([`AUDIT-sizing-and-allocation-architecture.md`](../audits/AUDIT-sizing-and-allocation-architecture.md) F3 #7) | `cs-backtest/src/investment/risk_target.rs:903-925` | Confirmed live (`scale_unit_pnl_for_history`) |
| **Ex-post vs. entry-only hygiene contract (D3)** | [`04-strategy-and-position.md#L385`](../../../review/2026-12-26/01-cleanup/04-strategy-and-position.md#L385) & `REVIEW-POINTS.md` | `cs-backtest/src/investment/pure_signal.rs:31-66` | Confirmed live — `hygiene_flags_for_snapshot` used intentionally in Stage 1, `entry_hygiene_flags_for_snapshot` in Stages 2–3; lacks doc contract and cross-stage unit test |

### Exact `file:line` Inventory

1. **Checked numeric conversions & cost-stress propagation (7 live sites):**
   - `cs-backtest/src/investment/error.rs:44-47` — currently defines `pub(crate) fn money_f64(value: Decimal, context: &'static str) -> Result<f64, InvestmentError>`. No `decimal_from_f64` exists anywhere in the workspace (`rg "decimal_from_f64"` across `cs-domain/`, `cs-position/`, `cs-backtest/`, `cs-investment-math/`: 0 hits).
   - **Site 1:** `cs-backtest/src/investment/portfolio_allocator.rs:1049` (inside `estimate_window_weights`, returns `Result<RebalanceWeightRecord, InvestmentError>`):
     `let allocated_equity = initial_equity * Decimal::try_from(w).unwrap_or(Decimal::ZERO);`
   - **Site 2:** `cs-backtest/src/investment/portfolio_allocator.rs:1224` (inside `simulate_unified_ledger`, returns `Result<..., InvestmentError>`):
     `sw.allocated_equity = equity * Decimal::try_from(sw.weight).unwrap_or(Decimal::ZERO);`
   - **Site 3:** `cs-backtest/src/investment/portfolio_allocator.rs:1314` (inside `simulate_unified_ledger`):
     `let sleeve_equity = equity * Decimal::try_from(w_s).unwrap_or(Decimal::ZERO);`
   - **Site 4:** `cs-backtest/src/investment/portfolio_allocator.rs:1318` (inside `simulate_unified_ledger`):
     `let sleeve_avail_bpr = Decimal::try_from(sleeve_avail_bpr_f64).unwrap_or(Decimal::ZERO);`
   - **Site 5:** `cs-backtest/src/investment/risk_target.rs:310-311` (inside `RiskTargetSimulator::simulate`, returns `Result<RiskSimulationOutput, InvestmentError>`):
     `total_avail_bpr: Decimal::try_from(total_avail_bpr).unwrap_or(Decimal::ZERO),`
   - **Site 6:** `cs-backtest/src/investment/risk_target.rs:28` (`const MAX_BISECTION_EQUITY: f64 = 100_000_000.0;`) and `risk_target.rs:672` (`let max_eq = Decimal::try_from(MAX_BISECTION_EQUITY).unwrap_or(Decimal::from(100000000));` inside `probe_upward`). Note: `cs-backtest/Cargo.toml` does not depend on `rust_decimal_macros`, so use `Decimal::from_parts(100_000_000, 0, 0, false, 0)` (zero new dependencies).
   - **Site 7:** `cs-backtest/src/investment/risk_target.rs:903-925` (`scale_unit_pnl_for_history`, single caller at `risk_target.rs:328`):
     `.map_or(unit_net_realized, |unit_cost| unit_gross - unit_cost)` silently swallows `Err` from `stress_round_trip_cost_for_contracts` (e.g., missing `gross_leg_premium_entry` / `gross_leg_premium_exit` under `half_spread_pct > 0.0`, negative premiums, or `Decimal` overflow).

2. **Hygiene contract (`pure_signal.rs` vs. `unit_risk.rs`):**
   - `cs-backtest/src/investment/pure_signal.rs:62-66` calls `cs_position::sizing::hygiene_flags_for_snapshot` (`cs-position/src/sizing/unit_risk.rs:252-295`), which intentionally checks ex-post fields (`NonFinitePnl`, `compute_min_capital_floor` with realized peak BPR / `hedge_capital`, and `has_static_arb_violation`).
   - `cs-backtest/src/investment/risk_target.rs:730` and `portfolio_allocator.rs:1361` call `cs_position::sizing::entry_hygiene_flags_for_snapshot` (`cs-position/src/sizing/unit_risk.rs:302-335`), which inspects strictly entry-observable fields (`entry_initial_margin`, `entry_static_arb_violation`, spot/timing, `is_0dte_exit`).
   - `portfolio_allocator.rs:407-420` invokes `PureSignalEvaluator` during walk-forward screening strictly on snapshots with `snap.exit_date < rebal_date`.

3. **Honest Reproducibility Notes & Out-of-Scope Observations:**
   - **End-to-end reproducible red-phase bugs (Sites 4, 5, 7):**
     - **Sites 4 & 5 (`strategy_avail_bpr` & `total_avail_bpr`):** Passing `initial_equity = Decimal::MAX` (`79228162514264337593543950335`) with `max_bpr_utilization = 1.0` converts `Decimal::MAX` to `7.922816251426434e28_f64` (strictly greater than `Decimal::MAX`). Today `Decimal::try_from(...)` returns `Err(Overflow)` and `.unwrap_or(Decimal::ZERO)` silently substitutes `$0` BPR, causing both simulators to return `Ok` with `SkipReason::InsufficientBpr`. After S01, both return `Err(InvestmentError::NumericOverflow { context })`.
     - **Site 7 (`scale_unit_pnl_for_history`):** Passing a clean snapshot with `gross_leg_premium_entry: None`, `cost_stress = Some(CostStressSpec::new("hs", Decimal::ZERO, 0.01))`, and low equity so `q == 0` (preventing `scale_trade_pnl` from running) currently returns `Ok` with unstressed history because `.map_or` swallows the `CostModel` error. After S01, `simulate()` returns `Err(InvestmentError::CostModel(_))`.
   - **Mathematically bounded sites (Sites 1, 2, 3 — `w`, `sw.weight`, `w_s`):** `optimize_weights` (`portfolio_allocator.rs:953-973`) already rejects non-finite weights and clamps every weight into `[0.0, w_max]` (`w_max <= 1.0`), so Sites 1–3 cannot be triggered with `NaN`/`Inf`/`> Decimal::MAX` via `PortfolioAllocator::allocate`'s public API alone. They are defended by `decimal_from_f64` (unit-tested directly in `error.rs`) + `checked_mul`, removing the silent zero-fallback pattern honestly without contrived mocking.
   - **Out-of-scope observation discovered during scan:** Two unrelated `Decimal::try_from(...).unwrap_or(Decimal::ZERO)` calls exist outside `cs-backtest` in `cs-domain/src/trading_costs/models/half_spread.rs:86` and `cs-domain/src/trading_costs/models/iv_based.rs:106`. Per scope discipline, S01 does **not** touch `cs-domain`; the Validator can log a provisional review note during `validate S01`.

---

## Design (`clean-design` Six-Question Check)

1. **Modules (R3, R10):**
   - `docs/adr/0014-unified-engine-and-portfolio-boundary.md`: records the unified engine / causal `Portfolio` architectural decision (D1–D4), framing risk targeting as an allocation policy and retiring `"investment"` and `"sleeve"`.
   - `cs-backtest/src/investment/error.rs`: owns `InvestmentError` and the checked conversion pair `money_f64` (`Decimal -> f64`) and `decimal_from_f64` (`f64 -> Decimal`).
   - `cs-backtest/src/investment/portfolio_allocator.rs`: removes its 4 silent `f64 -> Decimal` zero-fallbacks and adds `checked_mul` at the 3 `equity * weight` sites (ledger merge in S02; god-file split and `"sleeve"` → `"strategy"` rename in S03 per `PLAN.md`).
   - `cs-backtest/src/investment/risk_target.rs`: removes its 2 silent `f64 -> Decimal` fallbacks (`total_avail_bpr`, `MAX_BISECTION_EQUITY`) and fixes `scale_unit_pnl_for_history` error propagation (ledger merge in S02, split in S03).
   - `cs-backtest/src/investment/pure_signal.rs`: documents and unit-tests the D3 ex-post vs. entry-only hygiene boundary on `PureSignalEvaluator::evaluate_snapshots` (split in S03).

2. **Boundaries and dependency direction (R3, R4):**
   - Zero crate-graph or `Cargo.toml` changes. All code edits stay inside `cs-backtest` (plus `docs/adr/0014-*.md`).
   - No entry points (`cs-cli`, `cs-python`), adapters (`cs-data*`), or domain/position crates are touched.

3. **Interfaces (R5, R7, R8, R11):**
   - New crate-internal function in `cs-backtest/src/investment/error.rs`:
     ```rust
     pub(crate) fn decimal_from_f64(
         value: f64,
         context: &'static str,
     ) -> Result<Decimal, InvestmentError>
     ```
     - Production callers: `portfolio_allocator.rs` (`estimate_window_weights`, `simulate_unified_ledger` ×3) and `risk_target.rs` (`RiskTargetSimulator::simulate`).
     - Units: dimensionless strategy weights (`0.0..=1.0`) or USD buying power (`total_avail_bpr`, `strategy_avail_bpr`), symmetric with `money_f64`.
   - Changed private function in `cs-backtest/src/investment/risk_target.rs`:
     ```rust
     fn scale_unit_pnl_for_history(
         snap: &TradeUnitSnapshot,
         config: &RiskTargetConfig,
     ) -> Result<Decimal, InvestmentError>
     ```
     - Production caller: `RiskTargetSimulator::simulate` (`risk_target.rs:328`).
   - Changed private constant in `cs-backtest/src/investment/risk_target.rs`:
     ```rust
     const MAX_BISECTION_EQUITY: Decimal = Decimal::from_parts(100_000_000, 0, 0, false, 0);
     ```
     - Production caller: `probe_upward` (`risk_target.rs:672`).
   - Zero new public items without production callers; zero breaking public API changes.

4. **Error handling (R6):**
   - `decimal_from_f64` rejects `!value.is_finite()` and any `Decimal::try_from(value)` failure with `Err(InvestmentError::NumericOverflow { context })` — never `Decimal::ZERO`.
   - `equity.checked_mul(weight_dec).ok_or(InvestmentError::NumericOverflow { context })?` (`D-S01-3 = A`) guarantees no multiplication panic on extreme equity.
   - `scale_unit_pnl_for_history` maps `stress_round_trip_cost_for_contracts` errors to `Err(InvestmentError::CostModel(...))` and propagates via `?` into `RiskTargetSimulator::simulate`.
   - `MAX_BISECTION_EQUITY` is an exact compile-time `Decimal`, removing the runtime conversion failure path altogether.

5. **Reuse and removal (R1, R2, R9):**
   - Reuses existing `InvestmentError::NumericOverflow`, `InvestmentError::CostModel`, and `cs_position::sizing::stress_round_trip_cost_for_contracts`.
   - Removes all 6 `Decimal::try_from(...).unwrap_or(...)` fallbacks in `cs-backtest/src/investment/` and the `.map_or(unit_net_realized, ...)` fallback in `scale_unit_pnl_for_history`.
   - Removal of duplicate capital ledgers, `can_use_marks`, `scale_trade_pnl`, and batch sizers is explicitly assigned to **S02** (`APP-17`); god-file split and workspace-wide `"investment"` / `"sleeve"` rename to `portfolio` / `evaluation` / `strategy` are assigned to **S03** (`APP-18`, D2).

6. **Tests and checks (R12):**
   - Red-phase tests for Sites 4, 5, 7, `MAX_BISECTION_EQUITY`, and `decimal_from_f64` must fail before the code edits and pass after.
   - D3 hygiene contract unit test in `pure_signal.rs` pins the ex-post vs. entry-only boundary.
   - Full gate (`CARGO_LOCKED=1 CHECK_BASE=c82de323b48e42378017952b6482aadf7f8573c3 bash scripts/check.sh full`) and all 4 reference runs must pass with zero regressions and zero new suppressions/warnings/ignored tests.
   - Permanent `scripts/check_arch.sh` guard banning `Decimal::try_from(...).unwrap_or` in `cs-backtest/src/{portfolio,evaluation}/` is scheduled in S05 (per SPEC R5).

---

## Implementation Plan (Logical Steps)

### Step 1 — Author ADR-0014 (`docs/adr/0014-unified-engine-and-portfolio-boundary.md`)
- **File to add:** `docs/adr/0014-unified-engine-and-portfolio-boundary.md` (matching the format of [`docs/adr/0013-vendors-only-at-the-boundary.md`](../../../../docs/adr/0013-vendors-only-at-the-boundary.md): `Status`, `Date`, `## Context`, `## Decision`, `## Consequences`).
- **Terminology rule:** Do **not** use the term `"sleeve"` anywhere in ADR-0014 except in the one sentence explicitly recording its retirement in favor of `"strategy"` (D2).
- **Required content:**
  1. `Status: Accepted; R1 implemented in S01, R2–R5 planned in SPEC-sizing-and-allocation-architecture.md (S02–S05)` and `Date: 2026-12-30`.
  2. Context: stateless 1-contract `cs-backtest/src/engine/` vs. two disconnected capital ledgers in `cs-backtest/src/investment/`; live/paper trading readiness (`SPEC-live-paper-trading-and-historical-replay.md`).
  3. Decision covering all 4 locked owner decisions:
     - **D1 (Path 2 — Unified Causal Engine & Unified Allocation Model):** One trading engine (backtest = historical feed, live/paper = live feed). Allocation is one unified concern: risk targeting, fixed dollar allocation, equal weights, inverse volatility, ERC, mean-variance, and CVaR are allocation policies driving one step-driven, strictly causal `Portfolio` (`settle_exits`, `size_entries`, `open_position`, `book_daily_marks`, `record_eod`) — not two separate sibling simulators. Both chronological engine execution and offline snapshot sweeps drive that same `Portfolio`, while stateless 1-contract execution (`cs backtest`, `cs matrix`) remains unchanged.
     - **D2 (Plain Naming & Separation):** Retire both `"investment"` and `"sleeve"` workspace-wide in favor of `cs-portfolio-math`, `cs-domain::portfolio`, `cs-backtest::portfolio` (`Portfolio`, `PortfolioError`), `cs-backtest::evaluation` (`SignalEvaluator`, `cost_stress`), and `strategy` (`StrategyInput`, `StrategySpec`, `StrategyWeight`, `StrategyAttribution`, `strategy_id`). Keep offline research diagnostics separated from the live-capable `Portfolio` core.
     - **D3 (Hygiene Boundary):** Offline `SignalEvaluator` intentionally uses ex-post `hygiene_flags_for_snapshot` to audit completed trades; causal `Portfolio` strictly uses `entry_hygiene_flags_for_snapshot`; walk-forward strategy screening invokes `SignalEvaluator` only on already-closed trades (`exit_date < rebalance_date`).
     - **D4 (Checked Conversions & Cost-Stress Scaling):** Checked `f64 -> Decimal` error propagation (`NumericOverflow`) plus `checked_mul` for equity-weight scaling, exact `Decimal` constants, and one shared `scale_trade_pnl` helper propagating `CostModel` errors (with `PortfolioAllocator` pre-applying `CostStressSpec` to snapshots).
  4. Consequences: Engine-vs-Replay parity invariant (S04), single `Portfolio` across historical/live/sweep drivers, and architecture guards in `scripts/check_arch.sh` (S05).

### Step 2 — Red-Phase Tests for Silent Conversions & Cost-Stress Error Swallowing
Write the failing tests **first** (before modifying production code), run `cargo test --locked -p cs-backtest`, and record the exact failure outputs in `## Implementation Report`:
1. In `cs-backtest/src/investment/risk_target.rs` (`mod tests`):
   - `simulate_returns_numeric_overflow_when_avail_bpr_exceeds_decimal_max`: construct 1 clean trade (`make_trade`), `TargetAnnualizedVol` with `max_bpr_utilization: 1.0`, `max_single_trade_bpr_pct: 1.0`, call `RiskTargetSimulator::default().simulate(&[t], Decimal::MAX, &cfg)`, assert `matches!(res, Err(InvestmentError::NumericOverflow { context: "total_avail_bpr" }))`. *(Must FAIL before fix because `.unwrap_or(Decimal::ZERO)` returns `Ok` with `SkipReason::InsufficientBpr`.)*
   - `simulate_propagates_cost_stress_error_in_causal_history_even_when_skipped`: construct 1 clean trade with `gross_leg_premium_entry: None`, `cost_stress: Some(CostStressSpec::new("hs", Decimal::ZERO, 0.01).unwrap())`, `initial_equity = Decimal::from(100)` (so `q == 0` and `scale_trade_pnl` is never reached — only `scale_unit_pnl_for_history`), call `RiskTargetSimulator::default().simulate(&[t], Decimal::from(100), &cfg)`, assert `matches!(res, Err(InvestmentError::CostModel(_)))`. *(Must FAIL before fix because `.map_or` swallows the error and returns `Ok`.)*
   - `max_bisection_equity_is_exact_decimal_constant`: assert `MAX_BISECTION_EQUITY == Decimal::from(100_000_000)`. *(Fails to compile before `MAX_BISECTION_EQUITY` becomes `Decimal`.)*
2. In `cs-backtest/src/investment/portfolio_allocator.rs` (`mod tests`):
   - `allocate_returns_numeric_overflow_when_avail_bpr_exceeds_decimal_max`: build 1 strategy input (using the existing `SleeveInput` / `SleeveSpec` types prior to S03's rename) with `>= 2` clean trades of non-zero return variance, `PortfolioAllocatorConfig` with `policy: AllocationPolicy::EqualWeight`, `rebalance_cadence: RebalanceCadence::StaticDiagnostic`, `max_bpr_utilization: 1.0`, `max_single_trade_bpr_pct: 1.0`, `screening: SleeveScreeningConfig { min_clean_trades: 1, min_active_dates: 2, require_positive_net_mean: false, diagnostic_pass_all: true, ..Default::default() }`, call `PortfolioAllocator.allocate(&[strategy], Decimal::MAX, &cfg)`, assert `matches!(res, Err(InvestmentError::NumericOverflow { context: "strategy_avail_bpr" }))`. *(Must FAIL before fix because `.unwrap_or(Decimal::ZERO)` returns `Ok` with `SkipReason::InsufficientBpr`.)*
3. In `cs-backtest/src/investment/error.rs` (new `#[cfg(test)] mod tests`):
   - `decimal_from_f64_rejects_non_finite_and_overflow`: verify `f64::NAN`, `f64::INFINITY`, `f64::NEG_INFINITY`, and `1e30` return `Err(InvestmentError::NumericOverflow { context: "ctx" })`, while `0.0`, `1.0`, and `1234.5` return `Ok(Decimal)`. *(Fails to compile before `decimal_from_f64` is added.)*

### Step 3 — Implement Checked Conversions, Checked Multiplication & Cost-Stress Propagation (Green Phase)
1. **`cs-backtest/src/investment/error.rs`:**
   - Add `pub(crate) fn decimal_from_f64(value: f64, context: &'static str) -> Result<Decimal, InvestmentError>` directly beneath `money_f64`:
     ```rust
     /// Checked float-to-Decimal conversion: a non-finite or out-of-range value is an error, not zero.
     pub(crate) fn decimal_from_f64(
         value: f64,
         context: &'static str,
     ) -> Result<Decimal, InvestmentError> {
         if !value.is_finite() {
             return Err(InvestmentError::NumericOverflow { context });
         }
         Decimal::try_from(value).map_err(|_| InvestmentError::NumericOverflow { context })
     }
     ```
2. **`cs-backtest/src/investment/portfolio_allocator.rs`:**
   - Import `decimal_from_f64` alongside `money_f64` from `super::error`.
   - Replace all 4 silent fallback sites using plain `"strategy"` context names (no `"sleeve"` in any new string):
     - Line 1049 (`estimate_window_weights`):
       ```rust
       let weight_dec = decimal_from_f64(w, "allocated_equity_weight")?;
       let allocated_equity = initial_equity
           .checked_mul(weight_dec)
           .ok_or(InvestmentError::NumericOverflow {
               context: "allocated_equity",
           })?;
       ```
     - Line 1224 (`simulate_unified_ledger` rebalance stamp):
       ```rust
       let weight_dec = decimal_from_f64(sw.weight, "rebalance_strategy_weight")?;
       sw.allocated_equity = equity
           .checked_mul(weight_dec)
           .ok_or(InvestmentError::NumericOverflow {
               context: "rebalance_allocated_equity",
           })?;
       ```
     - Line 1314 (`simulate_unified_ledger` entry sizing):
       ```rust
       let weight_dec = decimal_from_f64(w_s, "strategy_weight")?;
       let sleeve_equity = equity
           .checked_mul(weight_dec)
           .ok_or(InvestmentError::NumericOverflow {
               context: "strategy_equity",
           })?;
       ```
     - Line 1318 (`simulate_unified_ledger` entry sizing):
       ```rust
       let sleeve_avail_bpr = decimal_from_f64(sleeve_avail_bpr_f64, "strategy_avail_bpr")?;
       ```
3. **`cs-backtest/src/investment/risk_target.rs`:**
   - Import `decimal_from_f64` alongside `money_f64` from `super::error`.
   - Line 28: replace `const MAX_BISECTION_EQUITY: f64 = 100_000_000.0;` with `const MAX_BISECTION_EQUITY: Decimal = Decimal::from_parts(100_000_000, 0, 0, false, 0);`.
   - Line 672 (`probe_upward`): replace `let max_eq = Decimal::try_from(MAX_BISECTION_EQUITY).unwrap_or(Decimal::from(100000000));` with `while probe <= MAX_BISECTION_EQUITY`.
   - Lines 310–311 (`RiskTargetSimulator::simulate`): replace `Decimal::try_from(total_avail_bpr).unwrap_or(Decimal::ZERO)` with `decimal_from_f64(total_avail_bpr, "total_avail_bpr")?`.
   - Lines 903–925 (`scale_unit_pnl_for_history`): change return type from `Decimal` to `Result<Decimal, InvestmentError>`, propagate `stress_round_trip_cost_for_contracts(...).map_err(InvestmentError::CostModel)?`, and update its single call site at lines 326–339 to propagate `?` cleanly (replacing `.and_then(...)` with `if let Some(c_min) = unit_min_cap { ... }`).
4. Verify all Step 2 tests now pass (`cargo test --locked -p cs-backtest --lib investment::`).

### Step 4 — Document & Test `pure_signal.rs` Ex-Post vs. Entry-Only Hygiene Contract (D3)
- **File to edit:** `cs-backtest/src/investment/pure_signal.rs`
  1. Expand the rustdoc comment on `PureSignalEvaluator::evaluate_snapshots` (lines 31–36) to explicitly state the D3 contract (using `"strategy"` rather than `"sleeve"`):
     - Stage 1 (`PureSignalEvaluator`) intentionally calls `hygiene_flags_for_snapshot`, which audits completed-trade data quality using ex-post fields (`NonFinitePnl`, realized peak capital floor via `compute_min_capital_floor`, and exit-derived `has_static_arb_violation`).
     - Causal sizing and ledger execution strictly call `entry_hygiene_flags_for_snapshot` and `compute_entry_min_capital_floor` so exit-side information never leaks into entry eligibility or sizing.
     - Multi-strategy walk-forward screening invokes `PureSignalEvaluator` strictly on already-closed trades (`exit_date < rebalance_date`).
  2. Add unit test `exit_side_hygiene_flag_audits_in_stage1_without_leaking_into_causal_sizing` in `cs-backtest/src/investment/pure_signal.rs` (`mod tests`):
     - Construct a snapshot with clean entry observables (`entry_initial_margin: Some(Decimal::from(2000))`, `entry_static_arb_violation: false`, valid spot/timing, `is_0dte_exit: false`) and an exit-side defect (`has_static_arb_violation: true`).
     - Assert `PureSignalEvaluator.evaluate_snapshots(&[snap.clone()], &PureSignalConfig::default())` flags `UnitHygieneFlag::StaticArbViolation` (`hygiene_audit.static_arb_violation_n == 1`, `hygiene_audit.excluded_trades == 1`, `hygiene_audit.clean_trades == 0`).
     - Assert `cs_position::sizing::entry_hygiene_flags_for_snapshot(&snap, Decimal::from(50))` is empty.
     - Assert `RiskTargetSimulator::default().simulate(&[snap], Decimal::from(100_000), &RiskTargetConfig::default())` executes the trade (`decisions[0].skip_reason == None`, `decisions[0].final_contracts > 0`), confirming zero leakage of exit-side hygiene flags into causal sizing.

### Step 5 — Update Initiative Docs (Uncommitted) & Fill `## Implementation Report`
- Update status to `Implemented (uncommitted, awaiting validation)` in:
  - `work/archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S01-adr-parity-pin-and-checked-conversions.md`
  - `work/archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/STATUS.md`
  - `work/archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S01-plan.md` (`## Implementation Report` + `- **State:** Implemented (uncommitted, awaiting validation)`).
- Do **not** run `git add` or `git commit`.

---

## Strict Scope Boundaries & Non-Goals

The Implementer MUST NOT touch:
- **No single-strategy vs. allocator parity test** (dropped per `D-S01-2`).
- **Ledger consolidation or duplicate helper removal** (`RiskTargetSimulator::simulate`, `simulate_unified_ledger`, `size_simultaneous_batch`, `size_sleeve_batch`, `can_use_marks`, `scale_trade_pnl`) → deferred to **S02** (`APP-17`).
- **God-file splits or `"investment"` / `"sleeve"` workspace-wide renames** (`cs-investment-math`, `cs-domain::investment`, `cs-backtest/src/investment/`, `Sleeve*` types) → deferred to **S03** (`APP-18`, D2).
- **Engine integration** (`cs-backtest/src/engine/*`) → deferred to **S04** (Path 2, D1).
- **App/CLI wiring, `scripts/check_arch.sh` guards, and bounded-context / README / `REVIEW-POINTS.md` / triaged-note closeout** → deferred to **S05** (R5).
- **`cs-domain/src/trading_costs/models/{half_spread,iv_based}.rs`** (out-of-scope `Decimal::try_from(...).unwrap_or(Decimal::ZERO)` sites in `cs-domain`, unrelated to Initiative 7).
- **`Cargo.toml`, `Cargo.lock`, `CONSTRAINTS.md`, `fixtures/demo_golden.txt`, or `scripts/warning_baseline.json`**.

---

## Verification & Parity Checklist

1. **Targeted unit tests:**
   - Red-phase run (before code fixes) capturing exact failures of Step 2 tests.
   - Green-phase run:
     ```bash
     cargo test --locked -p cs-backtest --lib investment::
     ```
2. **Executable artifacts outside unit tests:**
   - S01 adds no new scripts, notebooks, examples, or CLI commands. Existing hermetic library examples (`price_and_greeks`, `run_backtest`, `run_matrix_and_evaluate`) and `demo_smoke` execute automatically inside `scripts/check.sh full`.
3. **Full quality & architecture gate:**
   ```bash
   CARGO_LOCKED=1 CHECK_BASE=c82de323b48e42378017952b6482aadf7f8573c3 bash scripts/check.sh full
   ```
   Confirm:
   - `cargo fmt --all -- --check` passes
   - `cargo machete` passes
   - `scripts/test_check_dependencies.py` and `scripts/check_dependencies.py` pass
   - `tools/api-purity` and `scripts/check_public_api.sh` pass
   - `scripts/check_arch.sh` passes (0 production `.unwrap()`, warning budget 0 in all 15 crates)
   - `cargo test --locked --workspace --no-fail-fast` passes with `<= 15` ignored tests
   - `experimental-cli`, `demo_smoke`, `library_examples`, `cs-domain` clippy, and `guard` all pass
4. **Reference runs (before first edit AND after final edit, exact equality required — expected movement: `none`):**
   - **Demo:** `bash scripts/demo_command.sh` (matches `fixtures/demo_golden.txt`)
   - **Reference config:** `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`
   - **Attribution, sticky strike:** same command with `--pricing-model sticky-strike --attribution --output "$OUT"` plus the `jq` total aggregation from [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md)
   - **Matrix, all default vehicles:** `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- matrix --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Claude Code), 2026-12-30.
- **HEAD / Uncommitted Status:** `HEAD` is `c82de32`, equal to `Base Commit`. Nothing was staged or committed.
- **Red-Phase Failure Outputs:**
  - With all new tests added and no production edit, `cs-backtest` did not compile: four `E0425: cannot find function decimal_from_f64` in `error.rs`, and `E0277: can't compare f64 with rust_decimal::Decimal` for `max_bisection_equity_is_exact_decimal_constant`.
  - With the two compile-only tests set aside for one run, `25 passed; 3 failed`, each failing because the call returned `Ok`:
    - `allocate_returns_numeric_overflow_when_avail_bpr_exceeds_decimal_max` (`Ok(PortfolioAllocationResult …)`)
    - `simulate_returns_numeric_overflow_when_avail_bpr_exceeds_decimal_max` (`Ok(RiskSimulationOutput …)`)
    - `simulate_propagates_cost_stress_error_in_causal_history_even_when_skipped` (`Ok(RiskSimulationOutput …)`)
  - The D3 hygiene test pins existing behaviour, so it has no red phase.
  - Green: `cargo test --locked -p cs-backtest --lib investment::` gives `31 passed; 0 failed`.
- **Files Modified (Grouped by Step):**
  - Step 1: `docs/adr/0014-unified-engine-and-portfolio-boundary.md` (new).
  - Steps 2–3: `cs-backtest/src/investment/{error,portfolio_allocator,risk_target}.rs`.
  - Step 4: `cs-backtest/src/investment/pure_signal.rs`.
  - Step 5: `work/README.md` and the initiative's `README.md`, `STATUS.md`, session card and this plan.
- **Verification & Gate Outputs:** `CARGO_LOCKED=1 CHECK_BASE=c82de32… bash scripts/check.sh full` exited 0: 43 suites, 918 passed, 0 failed, 14 ignored (ceiling 15); architecture checks, warning baselines, `library_examples` and `guard` passed.
- **Reference Runs (Before vs. After):** identical line for line. Demo `Results:` section (Total P&L `$-99.00`), reference config tables, attribution tables and `jq` totals, and matrix results.
- **Significant-Result Entries:** none.
- **Checks Not Run:** none.
- **Deviations / Out-of-Scope Observations:**
  - `unit_history` in `risk_target.rs` uses `zip`/`and_then` inside `if let`, because `?` cannot be used in the former closure.
  - The two `unwrap_or(Decimal::ZERO)` sites in `cs-domain/src/trading_costs/models/{half_spread,iv_based}.rs` named in the plan were left alone.

---

## Validation Report

- **Validator:** Gemini Neon (High) — 2026-12-30
- **Verdict:** `PASS`
- **Audit Checklist:**
  - **Owner Decisions (`D1`–`D4`, `D-S01-1`–`D-S01-3`):**
    - `D1` (Path 2 unified causal engine & unified allocation policy model): accurately recorded in [`docs/adr/0014-unified-engine-and-portfolio-boundary.md`](../../../../docs/adr/0014-unified-engine-and-portfolio-boundary.md) (Context + Decision #1 + Consequences).
    - `D2` (Plain naming — retire `"investment"` & `"sleeve"`): accurately recorded in ADR-0014 Decision #2; `"sleeve"` appears in ADR-0014 solely in the retirement sentence (line 13), and all new error context strings (`"allocated_equity_weight"`, `"allocated_equity"`, `"rebalance_strategy_weight"`, `"rebalance_allocated_equity"`, `"strategy_weight"`, `"strategy_equity"`, `"strategy_avail_bpr"`, `"total_avail_bpr"`) and new rustdoc (`pure_signal.rs:36-43`) use `"strategy"` rather than `"sleeve"`.
    - `D3` (Hygiene boundary): recorded in ADR-0014 Decision #3, documented on `PureSignalEvaluator::evaluate_snapshots` (`cs-backtest/src/investment/pure_signal.rs:36-43`), and pinned by `exit_side_hygiene_flag_audits_in_stage1_without_leaking_into_causal_sizing` (`pure_signal.rs:1533-1569`).
    - `D4` (Checked conversions & cost-stress propagation): recorded in ADR-0014 Decision #4; all 6 `Decimal::try_from(...).unwrap_or(...)` sites in `cs-backtest/src/investment/` are replaced (`rg "Decimal::try_from" cs-backtest/src/investment/` hits only `error.rs:57` inside `decimal_from_f64`), `MAX_BISECTION_EQUITY` is an exact `Decimal` constant (`risk_target.rs:28`), and `scale_unit_pnl_for_history` (`risk_target.rs:905-931`) propagates `InvestmentError::CostModel` via `?` at `risk_target.rs:327`.
    - `D-S01-1`: `HEAD` (`c82de323b48e42378017952b6482aadf7f8573c3`) equals `Base Commit`; all code, ADR, and `to-sessions`/S01 planning edits remain uncommitted and ready for a single S01 commit.
    - `D-S01-2`: Single-strategy vs. allocator parity spec properly omitted.
    - `D-S01-3`: All 3 `equity * weight` sites (`portfolio_allocator.rs:1050-1055`, `:1230-1235`, `:1326-1331`) use `checked_mul(weight_dec).ok_or(InvestmentError::NumericOverflow { context })?`.
  - **Spec Rules (`SPEC-sizing-and-allocation-architecture.md` R1):** All R1 invariants hold.
  - **Guards / Tests:** Zero new `#[ignore]`, `#[allow(..)]`, `#![allow(..)]`, `todo!()`, `unimplemented!()`, or weakened assertions/baselines (`guard: ok`; 14 ignored tests vs. ceiling 15; 0 compiler warnings in all 15 crates). All 6 new tests pass (`31 passed; 0 failed` in `cs-backtest::investment`).
  - **Scope:** Strictly held to `docs/adr/0014-unified-engine-and-portfolio-boundary.md`, `cs-backtest/src/investment/{error,portfolio_allocator,pure_signal,risk_target}.rs`, and the planned initiative docs. Zero edits to `Cargo.toml`, `Cargo.lock`, `CONSTRAINTS.md`, `fixtures/demo_golden.txt`, `scripts/`, or `cs-domain`.
  - **Parity & Significant Results:** Zero number movement across `fixtures/demo_golden.txt` and all 4 reference runs; no significant-result entry required.
  - **Docs & Links:** Checked all 13 initiative/spec/ADR/README files plus the newly logged provisional note — `0` broken relative links; consistent `Implemented (uncommitted, awaiting validation)` / `Validated: PASS` status tracking.
- **`clean-design` Checklist (R1–R12):**
  - **R1 (One owner per concept):** **yes** — `decimal_from_f64` (`cs-backtest/src/investment/error.rs:50-58`) is the sole `f64 -> Decimal` checked helper in the workspace (verified via `rg "fn .*(decimal|f64)" cs-domain/src/ cs-position/src/ cs-backtest/src/ cs-investment-math/src/` and `rg "decimal_from_f64" .`); `MAX_BISECTION_EQUITY` (`cs-backtest/src/investment/risk_target.rs:28`) is defined once.
  - **R2 (Replacing means removing):** **yes** — all 6 `Decimal::try_from(...).unwrap_or(...)` sites (`portfolio_allocator.rs:1049, :1229, :1325, :1335`, `risk_target.rs:310, :675`) and `.map_or(unit_net_realized, ...)` (`risk_target.rs:927-928`) were removed in place; ledger consolidation and god-file split/renames are explicitly assigned to S02 and S03 in `PLAN.md`.
  - **R3 (Entry points only parse, call and print):** **n/a** — no CLI, Python binding, script, or notebook code was touched.
  - **R4 (Dependencies point inward):** **yes** — zero crate-graph changes; all added imports (`portfolio_allocator.rs:5`, `risk_target.rs:4`, test-only `pure_signal.rs:1560-1564`) stay inside `cs-backtest::investment`, and `scripts/check_dependencies.py` passed 4/4.
  - **R5 (Invalid values cannot be built):** **yes** — `decimal_from_f64` (`error.rs:50-58`) rejects non-finite and out-of-range `f64` values; `checked_mul` (`portfolio_allocator.rs:1050-1055, :1230-1235, :1326-1331`) prevents multiplication overflow; `MAX_BISECTION_EQUITY` (`risk_target.rs:28`) is a compile-time `Decimal`; context strings identify the quantity/unit.
  - **R6 (Failures stay visible):** **yes** — every changed failure path returns `Err(InvestmentError::NumericOverflow { context })` (`error.rs:50-58`, `portfolio_allocator.rs:1049-1055, :1229-1235, :1325-1335`, `risk_target.rs:310`) or `Err(InvestmentError::CostModel(_))` (`risk_target.rs:905-931`, propagated via `?` at `risk_target.rs:327`), with zero substituted defaults.
  - **R7 (Everything offered works):** **yes** — all changed helpers enforce their documented contracts; ADR-0014 (`docs/adr/0014-unified-engine-and-portfolio-boundary.md:3, :21`) accurately distinguishes S01's implemented R1 from planned S02–S05 work.
  - **R8 (Implementations are interchangeable):** **n/a** — no trait or multi-implementation interface was added or changed.
  - **R9 (A new case cannot be half added):** **yes** — `scale_unit_pnl_for_history` (`risk_target.rs:918-930`) matches `Option<CostStressSpec>` exhaustively (`Some`/`None`) with no catch-all branch.
  - **R10 (One reason to change):** **yes** — `docs/adr/0014-unified-engine-and-portfolio-boundary.md` records the single unified engine/portfolio architectural decision; `cs-backtest/src/investment/error.rs` owns typed investment errors and checked `Decimal <-> f64` conversions. Existing god-file scope in `portfolio_allocator.rs`, `risk_target.rs`, and `pure_signal.rs` is scheduled for S02–S03 (`APP-17`, `APP-18`).
  - **R11 (Nothing without a caller):** **yes** — `decimal_from_f64` (`error.rs:50`) has 5 production callers (`portfolio_allocator.rs:1049, :1229, :1325, :1335`, `risk_target.rs:310`), `MAX_BISECTION_EQUITY` (`risk_target.rs:28`) is used in `probe_upward` (`risk_target.rs:675`), and `scale_unit_pnl_for_history` (`risk_target.rs:905`) is called in `RiskTargetSimulator::simulate` (`risk_target.rs:327`); `cargo machete` reports zero unused dependencies.
  - **R12 (Rules are checked by a machine that fails closed):** **yes** — all 5 numeric/cost-stress tests (`error.rs:65-75`, `portfolio_allocator.rs:2344-2386`, `risk_target.rs:2034-2068`) failed before the fix and pass after; the D3 hygiene test (`pure_signal.rs:1533-1569`) pins the existing contract deterministically; full gate (`scripts/check.sh full`) fails closed and passes (permanent `check_arch.sh` ban on `Decimal::try_from(...).unwrap_or` in `portfolio/` + `evaluation/` scheduled for S05 per SPEC R5).
- **Independent Verification Re-Run:**
  - `cargo test --locked -p cs-backtest --lib investment::` → `31 passed; 0 failed; 0 ignored` (exit 0).
  - `CARGO_LOCKED=1 CHECK_BASE=c82de323b48e42378017952b6482aadf7f8573c3 bash scripts/check.sh full` → exit 0 (53s): `cargo machete` clean; `test_check_dependencies.py` 17/17 OK; `api-purity` 5/5 OK; `check_dependencies.py` 4/4 OK; `check_public_api.sh` 89 files clean; `check_arch.sh` + warning budget (0 warnings across all 15 crates) OK; `workspace test totals: 43 suites, 918 passed, 0 failed, 14 ignored (ceiling 15)`; `experimental-cli`, `demo_smoke`, `library_examples`, `cs-domain` clippy, and `guard` all OK.
- **Reference Runs (Independently Re-Run, Zero Movement):**
  - **Demo (`bash scripts/demo_command.sh`):** matches `fixtures/demo_golden.txt` (`Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return (simple) -6.45%`, `premium`/`capital-required`/`max-loss` `$1536.00 (1/1)`, `Mean Daily Return -1.1043%`).
  - **Reference config (`configs/reference.toml`, 2025-07-21..2025-07-25, 10 symbols):** `Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Total P&L (with hedge) $66.55`, `Mean Return -11.00%`, `Std Dev 93.70%`, `Sharpe -0.12`, `Profit Factor 1.11`, `total_basis $1969.85 (8/8)`, `Daily-Normalized Sharpe -1.37`, `Mean Daily Return -4.1027%`.
  - **Attribution, sticky strike:** `Total P&L (with hedge) $60.82`, `Mean Return -11.27%`, `Std Dev 93.49%`, `Sharpe -0.12`, `Profit Factor 1.10`, `total_basis $1974.70 (8/8)`, `Daily-Normalized Sharpe -1.43`, `Mean Daily Return -4.2822%`; `jq` totals: `total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`.
  - **Matrix, all default vehicles (11 vehicles):** `Opportunities: 99 | Executed: 91 | Dropped: 8`; all 11 vehicle totals unchanged (`straddle-long $-3034.08`, `straddle-short $3016.00`, `strangle-long $-1268.29`, `strangle-short $1268.29`, `butterfly-call-long $897.90`, `iron-butterfly-short $824.38`, `vertical-call-long $-1301.84`, `vertical-put-long $453.22`, `calendar-call $66.55`, `calendar-put $-23.91`, `calendar-straddle $1036.34`).
- **Disposition of Implementer Deviations:**
  - `unit_history` in `cs-backtest/src/investment/risk_target.rs:326-340` (`if let Some(c_min) = unit_min_cap` with `zip`/`and_then` so `?` propagates `InvestmentError::CostModel`): **Approved** — directly matches Step 3 of the plan and preserves identical non-error semantics.
  - Leaving `cs-domain/src/trading_costs/models/{half_spread,iv_based}.rs` untouched: **Approved** — strictly respects S01 scope; logged below as an open provisional review note.
- **Checks Still Not Run:** none.
- **Provisional Notes Logged:**
  - [`work/review/2026-12-30/trading-cost-models-f64-to-decimal-zero-fallback.md`](../../../review/2026-12-30/trading-cost-models-f64-to-decimal-zero-fallback.md) (`**State:** Open`) — tracks the two out-of-scope `Decimal::try_from(...).unwrap_or(Decimal::ZERO)` sites in `cs-domain/src/trading_costs/models/{half_spread,iv_based}.rs`.
- **Blocking Issues (if any):** none.
