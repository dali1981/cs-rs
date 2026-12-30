# S02 — Daily MTM Marks, Ex-Ante Unit Risk, Discrete 100× Sizer & Stage 1–2 Simulators (`cs-position`, `cs-backtest`)

- **Implements Spec:** [`SPEC-pure-signal-risk-targeting-and-capital-allocation.md`](../../../specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md) (§3, §4, §7)
- **Status Tracker:** [`../STATUS.md`](../STATUS.md)
- **Status:** Done

## Scope
1. `cs-position/src/attribution/snapshot_collector.rs` (and daily mark collector):
   - Capture exact daily mark-to-market option value (`DailyMarkSnapshot`) alongside daily Greeks when enabled, enforcing conservation ($\sum_t \text{daily\_mtm\_pnl}_{i,t} == \text{total\_pnl}_i$).
2. `cs-position/src/sizing/`:
   - `UnitRiskEstimator` (`BsStressLoss`, `MaxLossOrMargin`, `CausalRollingVol` with explicit warmup tag — zero look-ahead).
   - `PositionSizer`: enforces integer contracts $q_i \in \mathbb{Z}_{\ge 0}$ (100-multiplier min lot), BPR & single-trade concentration caps, explicit `SkipReason` (`MinLotExceedsRiskBudget`, `InsufficientBpr`, `HygieneExcluded`, `MissingRiskEstimate`), and contract-scaled costs via `TradingCostContext::with_contracts(q_i)`.
3. `cs-backtest/src/investment/pure_signal.rs`:
   - `PureSignalEvaluator::evaluate(&[StructuredTradeResult], PureSignalConfig) -> PureSignalReport`:
     - Computes $C_{\min,i}$ hygiene flags (`< $50` floor, static arb, missing capital, 0-DTE).
     - Computes all 4 allocation-free unit return series ($r^{\text{cap}}, r^{\text{not}}, r^{\text{em}}, r^{\text{ml}}$), distribution stats, cluster-adjusted t-stats, PSR/DSR, active-day & unit-slot calendar series (`daily_mtm` or explicitly tagged `cohort_realized`), cost-stress frontier (`gross`, `$0.65`, `1%/2%/5%` half-spread, breakeven friction), and `all_clean` vs `pure_print_only` split.
4. `cs-backtest/src/investment/risk_target.rs`:
   - `RiskTargetSimulator`: single-sleeve causal event-time ledger with `EqualSharePreAllocate` simultaneous-entry budget sharing, realized calendar equity curve, and 2D `(target_risk × initial_equity)` `RiskResponseCurve` sweep + `min_viable_equity_90pct`.
5. Invariant tests: allocation-invariance of Stage 1, zero look-ahead of Stage 2, zero fractional lots, daily MTM conservation, and simultaneous-entry permutation symmetry.

## Verification
- `cargo test -p cs-position -p cs-backtest --no-fail-fast`
- `bash scripts/check_arch.sh`
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check.sh task`
