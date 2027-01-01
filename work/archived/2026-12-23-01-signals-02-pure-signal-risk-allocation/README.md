# Initiative: Pure Signal Evaluation, Target-Risk Sizing & Strategy Capital Allocation

**Where it came from:** Feature work started on 2026-12-23: [signal evaluation, sizing and allocation](../../specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md). It builds on the initiative on [separating signals from structures](../2026-12-23-01-signals-01-signal-structure-decoupling/README.md).

- **State:** `archived` (2027-01-01). Sessions S01–S04 done. What remained of S05 moved to [2027-01-01-01-short-volatility-result-check](../../input/2027-01-01-01-short-volatility-result-check/README.md).
- **Implements Spec:** [`SPEC-pure-signal-risk-targeting-and-capital-allocation.md`](../../specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md)
- **Prerequisite Milestone:** [`work/archived/2026-12-23-01-signals-01-signal-structure-decoupling/`](../2026-12-23-01-signals-01-signal-structure-decoupling/README.md) (`refactor/signal-structure-decoupling` @ `b48e653`)
- **Actionable Plan:** [`PLAN.md`](PLAN.md)
- **Status Tracker:** [`STATUS.md`](STATUS.md)
- **Empirical Audit Report:** [`audits/AUDIT-pure-signal-risk-allocation.md`](audits/AUDIT-pure-signal-risk-allocation.md)

## Goal

Implement a strictly acyclic 3-stage institutional investment pipeline on top of the decoupled `StructuredTradeResult` stream:
1. **Stage 1 — Pure Signal Performance:** Allocation-free return distributions on unavoidable 100-multiplier minimum capital floors ($C_{\min,i}$), notional/expected-move returns, overlapping-date cluster-adjusted Sharpe/t-stat, PSR/DSR, tail risk (VaR/CVaR/skew/kurtosis), daily MTM unit-book series, and parametric cost-stress frontier.
2. **Stage 2 — Target-Risk Sizing & Risk-Dependency:** Strictly causal ex-ante unit risk (`BsStressLoss`, `MaxLossOrMargin`, `CausalRollingVol`), discrete integer contract sizing ($q_i \in \mathbb{Z}_{\ge 0}$, zero fractional lots), simultaneous-entry budget sharing, and `(target_risk × equity)` risk-response surfaces including Minimum Viable Account Equity.
3. **Stage 3 — Strategy Capital Allocation:** Sleeve qualification gate, calendar-aligned Ledoit-Wolf shrinkage covariance & downside correlation, pluggable allocators (`EW`, `IVP`, `ERC`, `ShrinkageMV`, `CvarConstrained`), and walk-forward OOS multi-sleeve integer-lot portfolio execution.

## Branching Decision

**Start on a new branch** (`feat/pure-signal-risk-allocation`, branched from `refactor/signal-structure-decoupling` @ `b48e653` or post-merge `main`). Upstream `SignalSpec × VehicleSpec` decoupling is complete; this initiative adds a distinct downstream quantitative evaluation, risk-targeting, and portfolio allocation layer without touching `cs-strategy`.

## Executable Sessions

| Session | Round | Scope | Status |
|---|---|---|---|
| [S01](sessions/S01-pure-signal-domain-and-analytics.md) | 1 | `cs-domain` Stage 1–3 domain types & `DailyMarkSnapshot` + `cs-analytics` return distribution, cluster SE, PSR/DSR, BS stress-loss, Ledoit-Wolf & ERC/MV/CVaR solvers | Done |
| [S02](sessions/S02-daily-mtm-unit-risk-and-discrete-sizer.md) | 2 | `cs-position` daily MTM capture, ex-ante `UnitRiskEstimator`, discrete 100× `PositionSizer` + `cs-backtest` Stage-1 `PureSignalEvaluator` & Stage-2 `RiskTargetSimulator` | Done |
| [S03](sessions/S03-portfolio-allocator-and-cli-commands.md) | 3 | `cs-backtest` Stage-3 `PortfolioAllocator` walk-forward ledger + `cs-cli` extended `cs matrix` Parquet & `cs evaluate` / `cs risk-sweep` / `cs allocate` subcommands | Done |
| [S04](sessions/S04-interactive-explorer-and-empirical-validation.md) | 4 | `notebooks/signal_risk_allocation/portfolio_lib.py` & `notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py` (`# %%`), empirical Q3 2025 + multi-quarter walk-forward validation, and audit report | Done |
| [S05](sessions/S05-followup-largecap-net-costs-and-win-loss-metrics.md) | 5 | Follow-up: explicit win/loss (`mean_win`, `mean_loss`, `payoff_ratio`), net-of-spread Stage 2/3 CLI flags, `$10B+` large-cap FY2025 run, and feature-conditioned OOS check | Moved to the new initiative |
