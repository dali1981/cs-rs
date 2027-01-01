# Plan: Pure Signal Evaluation, Target-Risk Sizing & Capital Allocation (4 Rounds)

- **Implements Spec:** [`SPEC-pure-signal-risk-targeting-and-capital-allocation.md`](../../specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md)
- **Status Tracker:** [`STATUS.md`](STATUS.md)

## Branch & Promotion Checklist (Before Round 1)
1. Approve [`SPEC-pure-signal-risk-targeting-and-capital-allocation.md`](../../specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md) and confirm preferred default risk-target modes (`TargetAnnualizedVol` + `FixedFractionalRisk`) and multi-quarter data range.
2. Cut new branch `feat/pure-signal-risk-allocation` from `refactor/signal-structure-decoupling` (`b48e653`) — keeping `refactor/signal-structure-decoupling` clean as the completed decoupling milestone.
3. Move `work/input/pure-signal-risk-allocation/` → `work/archived/2026-12-23-01-signals-02-pure-signal-risk-allocation/` and update `work/README.md`.

## Execution Sequence (Pro Dev → Pro Review → Improvement per Round)

1. **Round 1 ([S01](sessions/S01-pure-signal-domain-and-analytics.md)) — Pure Domain Contracts & Mathematical Kernels (`cs-domain`, `cs-analytics`):**
   - Add pure value objects for Stage 1 (`UnitEconomics`, `ReturnDistribution`, `CostStressSpec`, `PureSignalReport`), Stage 2 (`RiskTargetPolicy`, `EntryOrdering`, `SizingDecision`, `SkipReason`, `RiskResponseCurve`), Stage 3 (`AllocationPolicy`, `SleeveSpec`, `PortfolioAllocationReport`), and optional `DailyMarkSnapshot` on `StructuredTradeResult`.
   - Implement pure math kernels in `cs-analytics`: return moments/quantiles/VaR/CVaR, date-cluster & Newey-West HAC SE, PSR/DSR, entry-time Black-Scholes 2D scenario stress-loss grid, Ledoit-Wolf constant-correlation shrinkage covariance, Inverse-Vol, Equal Risk Contribution (Risk Parity), Shrinkage Mean-Variance, and CVaR-constrained allocators.
   - Verify mathematical invariants via property/unit tests, `clippy -p cs-domain -- -D warnings`, and `check_arch.sh`.

2. **Round 2 ([S02](sessions/S02-daily-mtm-unit-risk-and-discrete-sizer.md)) — Position Mechanics & Stage 1–2 Simulators (`cs-position`, `cs-backtest`):**
   - Extend `SnapshotCollector` in `cs-position` to capture exact daily mark-to-market option value (`DailyMarkSnapshot`) with conservation test ($\sum \text{daily\_mtm} == \text{total\_pnl}$).
   - Implement `UnitRiskEstimator` (`BsStressLoss`, `MaxLossOrMargin`, `CausalRollingVol`) and discrete 100-multiplier `PositionSizer` (integer contracts $q_i \in \mathbb{Z}_{\ge 0}$, explicit `SkipReason`, `TradingCostContext::with_contracts(q_i)`).
   - Implement `PureSignalEvaluator` (Stage 1) and `RiskTargetSimulator` (Stage 2 single-sleeve causal event-time ledger with `EqualSharePreAllocate` simultaneous-entry handling and 2D `(target_risk × equity)` sweep) in `cs-backtest`.
   - Verify allocation-invariance, zero look-ahead, integer-lot enforcement, and simultaneous-entry permutation symmetry via unit tests.

3. **Round 3 ([S03](sessions/S03-portfolio-allocator-and-cli-commands.md)) — Stage 3 Portfolio Allocator & CLI Parquet Pipeline (`cs-backtest`, `cs-cli`):**
   - Implement `PortfolioAllocator` in `cs-backtest`: sleeve qualification gate, calendar-aligned Ledoit-Wolf shrinkage covariance + downside tail correlation, walk-forward OOS rebalancing (with `is_in_sample_only` guard when `< 2` windows), portfolio risk overlay, and unified multi-sleeve integer-lot BPR ledger.
   - Extend `cs matrix` Parquet schema (`min_capital_floor`, `notional_100x`, `expected_move_100x`, `hold_trading_days`, `ex_ante_stress_loss`) + optional `--daily-marks-output`.
   - Add `cs evaluate`, `cs risk-sweep`, and `cs allocate` CLI subcommands reading matrix Parquet outputs directly (zero re-pricing).
   - Verify full Rust workspace tests, `experimental-cli`, `demo_smoke` (golden unchanged), and `scripts/check_arch.sh` + `guard`.

4. **Round 4 ([S04](sessions/S04-interactive-explorer-and-empirical-validation.md)) — Interactive Explorer & Multi-Quarter Empirical Validation (`notebooks/`, `audits/`):**
   - Implement `notebooks/signal_risk_allocation/portfolio_lib.py` and `notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py` (`# %%`, Zed/VS Code `Python (cs-rs)` kernel) loading Rust `cs evaluate` / `cs risk-sweep` / `cs allocate` Parquet outputs.
   - Re-run Q3 2025 `cs matrix` with `--daily-marks-output` (both pre-earnings and cross-earnings) and run Stage 1–3 diagnostics (with explicit `is_in_sample_only` disclosure for Stage 3).
   - Run a multi-quarter matrix (`2024–2025` or maximum available clean data span) for true walk-forward OOS Stage-2/Stage-3 validation, recording all findings and methodological caveats in an audit report under `audits/`.
