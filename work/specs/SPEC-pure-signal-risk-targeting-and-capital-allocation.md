# SPEC: Pure Signal Evaluation, Target-Risk Sizing & Strategy Capital Allocation

- **Status:** Implemented except the follow-up (archived 2027-01-01) (in [`work/archived/2026-12-23-01-signals-02-pure-signal-risk-allocation/`](../archived/2026-12-23-01-signals-02-pure-signal-risk-allocation/README.md) on branch `feat/pure-signal-risk-allocation`)
- **Date:** 2026-12-23
- **Prerequisite Spec:** [`SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md`](SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md) (implemented on `refactor/signal-structure-decoupling` @ `b48e653`)
- **Related ADRs:** ADR-0001 (bounded contexts), ADR-0003 (CLI DTOs), ADR-0008 (capital basis), ADR-0010 (fill policy), ADR-0012 (pure strategy & position axes)

---

## 1. Motivation & Core Invariant

### Why Unallocated 1-Contract P&L and Sum-of-Capital Distort Research
With `SignalSpec × VehicleSpec → StructuredTradeResult` in place, `cs matrix` produces clean 1-contract (`100`-multiplier) trade streams across elementary option vehicles. However, current reporting (`TradeStatistics`, `PnlStatistics`, `hypothesis_lib.py::vehicle_scorecard`) still conflates three distinct institutional investment stages:

1. **Stock-price / margin weighting masquerading as signal quality:** Summing 1-contract dollar P&L ($\sum \text{PnL}_i$) or dividing by cumulative deployed capital ($\sum \text{PnL}_i / \sum C_i$) weights a `$500` stock `10×–15×` more heavily than a `$40` stock purely because of the 100-share option multiplier and Reg-T margin scale.
2. **Conflating allocation with signal edge:** Total capital deployed ($\sum C_i$) mixes signal frequency, holding duration, stock price dispersion, and margin regime into a single denominator. In a standard investment process, **capital allocation must depend on pure signal performance — never the reverse**.
3. **Missing target-risk translation & discrete 100-multiplier realism:** Options cannot be traded in fractional lots (`0.14` contracts). Applying a portfolio risk target ($\sigma^*$ or max-loss/CVaR budget) on finite equity $E$ produces integer contracts $q_i \in \{0, 1, 2, \dots\}$ where high-price stocks or tight risk targets cause minimum-lot skips ($q_i = 0$) and peak earnings weeks cause margin/BPR saturation.
4. **Overlapping earnings clusters & non-Gaussian option tails:** Standard per-trade Sharpe assumes i.i.d. Gaussian draws and drops trades losing `>100%` of margin (`trades_beyond_total_loss`). Earnings trades cluster tightly in 3–4 weeks per quarter and exhibit strong skewness and excess kurtosis (especially short volatility).

### The Strict Acyclic 3-Stage Investment Pipeline

Information flows **strictly downward** (`Stage 1 → Stage 2 → Stage 3`), with zero circular dependencies:

```text
StructuredTradeResult stream (1 contract = 100-share minimum lot)
   │
   ▼
STAGE 1 — Pure Signal Performance (Allocation-Free, Min-Capital Unit Economics)
   • Pure return distribution on unavoidable minimum capital per unit lot (C_min,i)
   • Margin-free price-move returns (notional & expected-move normalized)
   • Overlapping-date cluster-adjusted Sharpe/t-stat, PSR/DSR, skew/kurtosis, VaR/CVaR
   • Calendar-time daily MTM unit-book series & parametric cost-stress frontier
   • INVARIANT: 0 dependency on account equity E, target risk σ*, or portfolio weights w
   │
   ▼
STAGE 2 — Target-Risk Sizing & Risk-Dependency (Causal, Discrete 100× Lots)
   • Ex-ante unit risk estimate (BS scenario stress-loss / max-loss / causal rolling vol)
   • Pluggable RiskTargetPolicy (TargetAnnualizedVol, FixedFractionalRisk, BprCapped)
   • Integer contracts q_i ∈ {0, 1, 2, ...} with explicit MinLot vs BPR skip attribution
   • Deterministic simultaneous-entry budget allocation (EqualSharePreAllocate)
   • Risk-Response Curve over (target_risk × account_equity) + Minimum Viable Equity E_min
   • INVARIANT: Strictly causal (no look-ahead); ZERO fractional contracts
   │
   ▼
STAGE 3 — Strategy Capital Allocation (Standard Institutional Procedure)
   • Stage-1 sleeve qualification gate (explicit pass/fail reasons)
   • Calendar-aligned Ledoit-Wolf shrinkage covariance & downside tail correlation
   • Pluggable AllocationPolicy (EW, IVP, ERC/Risk Parity, Shrinkage-MV, CVaR-Constrained)
   • Walk-forward OOS weight estimation + portfolio risk overlay
   • Shared multi-sleeve integer-lot ledger enforcing sleeve budgets & unified broker BPR
```

### Non-Goals
- Do not modify `cs-strategy` (`SignalSpec`, `VehicleSpec`, `ComposedStrategy` remain untouched).
- Do not add a new workspace crate unless module size exceeds ~3,500 LOC; respect the existing 10-crate DAG (ADR-0012, 56/56 rules in `scripts/check_dependencies.py`).
- Do not add `polars` or `clap` to any library crate; Parquet read/write and CLI DTOs stay strictly in `cs-cli`.
- Do not change `fixtures/demo_golden.txt` or default fill/pricing policies.
- Do not treat single-quarter (`Q3 2025`) optimized allocation weights as live edge; enforce explicit in-sample vs. walk-forward OOS labeling.

---

## 2. Architectural Placement & Layered Module Isolation (10-Crate DAG)

To prevent the investment-process layer from mixing with fundamental option/trade domain primitives, all new types and kernels live in dedicated layered subdirectories and are **not** wildcard-re-exported into crate roots:

### `cs-domain/src/investment/` Internal Layering (Strictly Acyclic)
```text
cs-domain/src/
├── position/daily_snapshot.rs     # Fundamental position primitive: DailyMarkSnapshot (next to PositionSnapshot)
└── investment/                    # Isolated investment layer (exposed ONLY as `pub mod investment;`, NO root `pub use`)
    ├── mod.rs                     # Explicit submodule exports
    ├── common.rs                  # Shared investment primitives (UnitLot, HygieneFlag, CostStressSpec, CalendarSeriesMode, TradeUnitSnapshot)
    ├── pure_signal.rs             # Stage 1: UnitEconomics, ReturnBasisKind, ReturnDistribution, PureSignalConfig, PureSignalReport
    ├── risk_target.rs             # Stage 2: UnitRiskMeasure, RiskTargetPolicy, EntryOrdering, SizingDecision, SkipReason, RiskResponseCurve
    └── allocation.rs              # Stage 3: AllocationPolicy, SleeveSpec, SleeveScreeningConfig, PortfolioAllocationReport
```
**Enforced Domain Layering Invariants (`scripts/check_arch.sh`):**
1. Fundamental `cs-domain` modules (`entities/`, `value_objects/`, `accounting/`, `trade/`, `hedging.rs`, `strategy/`, `rules/`, `position/`, `pnl/`) MUST NEVER import `investment::*`.
2. Inside `cs-domain/src/investment/`, imports flow strictly downward: `common` !→ `pure_signal|risk_target|allocation`; `pure_signal` !→ `risk_target|allocation`; `risk_target` !→ `allocation`.
3. `cs-domain/src/lib.rs` exposes `pub mod investment;` ONLY — no root-level `pub use investment::*`.
4. `cs-strategy` MUST NEVER import `investment::*`.

### Crate Responsibilities Across the 10-Crate DAG

| Crate | New Module Directory & Responsibility | Forbidden |
|---|---|---|
| `cs-domain` | `position/daily_snapshot.rs` (`DailyMarkSnapshot`) + `investment/{common,pure_signal,risk_target,allocation}.rs` (pure value objects & contracts, namespaced under `cs_domain::investment::*`) | `cs-analytics`, `polars`, `clap`, infra, upward leakage into fundamental domain |
| `cs-analytics` | `investment/{return_distribution,unit_risk,portfolio_math}.rs` (exposed as `pub mod investment;`, kept separate from `black_scholes.rs`/`svi.rs`/`greeks.rs`) | `cs-data`, `cs-pricing`, `cs-position`, `cs-backtest`, `polars`, `clap` |
| `cs-position` | `attribution/` (exact daily MTM capture into `DailyMarkSnapshot`) + `sizing/{unit_risk,position_sizer}.rs` (ex-ante `UnitRiskEstimator`, discrete 100× `PositionSizer`, contract-scaled costs) | `cs-strategy`, `cs-backtest`, `polars`, `clap` |
| `cs-backtest` | `investment/{pure_signal,risk_target,portfolio_allocator}.rs` (Stage 1 `PureSignalEvaluator`, Stage 2 `RiskTargetSimulator`, Stage 3 `PortfolioAllocator`) | `cs-data`, `cs-cli`, `polars`, `clap` |
| `cs-cli` | Extended `cs matrix` Parquet schema (`min_capital_floor`, `notional_100x`, `expected_move_100x`, `ex_ante_stress_loss`, optional `*_daily_marks.parquet`); new subcommands `cs evaluate`, `cs risk-sweep`, `cs allocate` operating directly on matrix Parquet outputs | Duplicating math/sizing/allocation logic |
| `notebooks/` | `portfolio_lib.py` + `12_signal_risk_allocation_explorer.py` (`# %%`) consuming Rust CLI Parquet outputs and visualizing return distributions, risk-response surfaces, min-viable equity, and sleeve correlation/allocations | Duplicating Rust pricing or silent fallbacks |

---

## 3. Stage 1 — Pure Signal Performance (Allocation-Free)

### 3.1 Minimum Capital Floor per 1-Contract Lot ($C_{\min,i}$)
Every `StructuredTradeResult` represents 1 minimum tradeable lot (`CONTRACT_MULTIPLIER = 100`). Its unavoidable minimum capital floor $C_{\min,i}$ is:

- **Long debit / defined-risk (`entry_net_cost >= 0`):**
  $$C_{\min,i} = \max\big(\text{entry\_net\_cost}_i,\; \text{theoretical\_max\_loss}_i\big) + C_{\text{hedge},i}$$
  *(Handles broken-wing asymmetric long butterflies where max loss can exceed debit.)*
- **Short defined-risk credit (`IronButterfly`, `Vertical`, `StandardButterfly` short):**
  $$C_{\min,i} = \text{theoretical\_max\_loss}_i + C_{\text{hedge},i}$$
  *(Exact CBOE spread margin = wider wing $\times 100 - \text{credit}$.)*
- **Short undefined-risk (`Straddle-Short`, `Strangle-Short`, `Calendar-Short`, `CalendarStraddle-Short`):**
  $$C_{\min,i} = \max\big(\text{RegT\_Initial}_i,\; \text{BPR\_Peak}_i\big) + C_{\text{hedge},i}$$
  *(Never `|credit|` alone, which hides tail margin and inflates short-vol returns. Undefined-risk shorts with $C_{\min,i} < \$50$ are flagged `BelowMinCapitalFloor` rather than clamped up to `$50`.)*

**Hygiene Filter & Transparency (Zero Silent Distortion):**
A trade is tagged with `UnitHygieneFlag` if any of the following hold:
1. `MissingMinCapital` (`capital_required_val.is_none()` or $C_{\min,i} \le 0$)
2. `BelowMinCapitalFloor` ($C_{\min,i} < C_{\text{floor}}$, default `$50.00` — prevents `$2` near-zero credit spreads from creating `+5,000%` sub-lot-like ratio artifacts)
3. `StaticArbViolation` (`has_static_arb_violation == true`)
4. `ZeroDteExit` (`is_0dte_exit == true`)

Stage-1 reports emit metrics on `clean_only` (excluding flagged rows) as the canonical investment metric, alongside an explicit `hygiene_audit` table counting every excluded row and its impact.

### 3.2 Allocation-Free Unit Return Definitions
For each clean unit trade $i$, compute four complementary allocation-free returns:

| Return Series | Formula | Economic Meaning |
|---|---|---|
| **Min-Capital Return** *(Primary)* | $r_i^{\text{cap}} = \text{NetPnL}_i / C_{\min,i}$ | Pure return per `$1` of unavoidable minimum collateral for 1 contract |
| **Underlying-Notional Return** | $r_i^{\text{not}} = \text{NetPnL}_i / (100 \cdot S_{0,i})$ | Pure option price performance stripped of Reg-T vs spread margin differences |
| **Expected-Move Return** | $r_i^{\text{em}} = \text{NetPnL}_i / \big(100 \cdot S_{0,i} \cdot \sigma_{\text{ATM},i}\sqrt{H_i / 252}\big)$ | Dimensionless signal edge per 1-sigma expected underlying move (price- & vol-invariant) |
| **Max-Loss Return** *(Defined-Risk)* | $r_i^{\text{ml}} = \text{NetPnL}_i / \text{MaxLoss}_i$ | Fraction of maximum possible loss realized (`None` for undefined-risk) |

*(Where $H_i \ge 1$ is trading days held between `entry_time` and `exit_time`.)*

### 3.3 Distribution, Cluster-Adjusted & Calendar-Time Metrics
Instead of `sum(PnL) / sum(Capital)`, `PureSignalReport` computes:

1. **Per-Trade Equal-Capital Distribution (on $r_i^{\text{cap}}$, plus summary on $r_i^{\text{not}}, r_i^{\text{em}}$):**
   - Location/Scale: `n`, `win_rate`, `mean`, `median`, `trimmed_mean_5pct`, `std`, `mad`, `downside_dev` (target `0`).
   - Non-Gaussian Shape & Tails: `skewness`, `excess_kurtosis`, quantiles (`p1, p5, p10, p25, p50, p75, p90, p95, p99`), `var_95`, `cvar_95`, `var_99`, `cvar_99`, `worst_trade`, `best_trade`, `gain_to_pain` ($\sum r_i^+ / \sum |r_i^-|$), `tail_ratio` ($p_{95} / |p_5|$).
   - **No silent dropping of `r < -1` trades:** Losses exceeding initial margin (possible on gap-through naked shorts) remain in the distribution and are explicitly counted (`losses_beyond_min_capital_n`).

2. **Overlapping-Event & Multiple-Testing Inference:**
   - `per_trade_sharpe` ($\bar{r} / s_r$), `per_trade_sortino` ($\bar{r} / \sigma_-$), `naive_t_stat`.
   - **`date_clustered_t_stat`:** Cluster-robust standard error grouped by `entry_date` and by `exit_date` (reporting the conservative larger SE), preventing 35 simultaneous earnings releases from inflating t-stats.
   - **Probabilistic Sharpe Ratio (PSR)** and **Deflated Sharpe Ratio (DSR)** (Bailey & López de Prado, 2012/2014) using sample skewness $\hat{\gamma}_3$, raw kurtosis $\hat{\gamma}_4$, effective independent sample size $N_{\text{eff}}$ (date clusters or daily observations), and trial count $M$ (number of tested vehicles):
     $$\text{SE}(\widehat{\text{SR}}) = \sqrt{\frac{1 - \hat{\gamma}_3 \widehat{\text{SR}} + \frac{\hat{\gamma}_4 - 1}{4} \widehat{\text{SR}}^2}{N_{\text{eff}} - 1}}$$

3. **Calendar-Time Unit-Book Return Series (for Annualized Sharpe & Cross-Sleeve Correlation):**
   - Built on a trading-day grid $t \in \mathcal{T}$:
     - **`daily_mtm` mode (preferred, via `DailyMarkSnapshot`):** Each open trade $i$ contributes exact daily MTM return $r_{i,t} = (V_{i,t} - V_{i,t-1} + \Delta \text{HedgePnL}_{i,t} - \text{Cost}_{i,t}) / C_{\min,i}$.
     - **`cohort_realized` mode (fallback when daily marks were not captured):** Trade return $r_i^{\text{cap}}$ is booked on `exit_date` (explicitly labeled `series_mode = "cohort_realized"`, never disguised as daily MTM).
   - Two complementary calendar series (both allocation-free):
     - **Active-Day Equal-Weight Series:** $R_t^{\text{active}} = \frac{1}{K_t} \sum_{i \in \mathcal{O}_t} r_{i,t}$ on days with $K_t > 0$ → yields **Active-Day Sharpe** + **Activity Rate** ($|\{t: K_t > 0\}| / |\mathcal{T}|$) + `mean_concurrent` / `peak_concurrent`.
     - **Unit-Slot Capacity Series:** $R_t^{\text{slot}} = \frac{1}{K_{\text{ref}}} \sum_{i \in \mathcal{O}_t} r_{i,t}$ (with $0$ on inactive days, where $K_{\text{ref}}$ is a fixed reference concurrency such as median/p90 active trades — reported explicitly) → yields **Calendar Annualized Sharpe** ($\bar{R} / s_R \cdot \sqrt{252}$) with Newey-West HAC standard errors, capturing cash drag and firing cadence honestly.

4. **Parametric Cost-Stress Frontier (Honest Spread Sensitivity):**
   Because Polygon minute bars have no NBBO quotes, Stage 1 evaluates every vehicle across an explicit cost ladder:
   - `gross` (`$0` comm, `0%` half-spread)
   - `comm_0.65` (`$0.65/leg-side`, `0%` half-spread)
   - `comm_0.65_hs_1pct`, `comm_0.65_hs_2pct`, `comm_0.65_hs_5pct` (half-spread applied to gross leg premiums at entry + exit)
   - **`breakeven_half_spread_pct`** and **`breakeven_dollars_per_leg_side`**: exact friction level where mean unit return crosses zero.

5. **Execution-Provenance Split:**
   Every Stage-1 scorecard reports `all_clean` alongside `pure_print_only` (`all_print == true`) so surface-mark artifacts cannot pass for real-print edge.

---

## 4. Stage 2 — Target-Risk Sizing & Risk-Dependency Analysis

### 4.1 Strictly Causal Ex-Ante Unit Risk ($\hat{\rho}_i$)
At entry timestamp $t_i$, the sizer computes 1-contract risk $\hat{\rho}_i > 0$ using **strictly entry-time or prior-closed (`exit_time <= t_i`) information**:

1. **`BsStressLoss` (Default for all vehicles):**
   Evaluate exact Black-Scholes leg repricing at entry across a 2D scenario grid:
   - Spot shocks: $S_{\text{scen}} = S_0 \exp(k \cdot \sigma_{\text{ATM}}\sqrt{H_i / 252})$ for $k \in \{-3, -2, -1, 0, +1, +2, +3\}$
   - IV shocks: $\sigma_{\text{scen}} = \sigma_{\text{leg}} \cdot (1 + \delta)$ for $\delta \in \{-0.35, 0.0, +0.35\}$ (floored at `0.05`)
   - Time elapsed: $H_i$ trading days (remaining DTE $\ge 0$)
   - $\text{StressLoss}_i = \max(0,\; \text{EntryValue}_i - \min_{(k,\delta)} V_{\text{BS}}(S_{\text{scen}}, \sigma_{\text{scen}}, T_{\text{exit}}))$, capped at `theoretical_max_loss` when defined-risk.
   - *Advantage:* Valid from trade #1 (no warm-up bias), captures short-vol convexity/gamma & vega blowups directly!
2. **`MaxLossOrMargin`:** `theoretical_max_loss` if defined-risk, else $C_{\min,i}$ (Reg-T margin).
3. **`CausalRollingVol`:** Expanding/rolling sample std of prior closed unit returns (`exit_time <= t_i`, requiring $\ge 20$ closed trades) times $C_{\min,i}$, explicitly falling back to `BsStressLoss` during warm-up with `risk_est_source = "warmup_stress"`.

### 4.2 Target-Risk Policies (`RiskTargetPolicy`)

1. **`TargetAnnualizedVol`:**
   - Parameters: `target_ann_vol` ($\sigma^*$), `assumed_pairwise_corr` ($\bar{\rho} \in [0,1]$, default `0.35`), `max_bpr_utilization` ($u_{\max}$, default `0.80`), `max_single_trade_bpr_pct` ($c_{\max}$, default `0.20`), `stress_to_sigma_divisor` (e.g. `2.5` when converting stress-loss to 1-sigma dollar vol, or direct `CausalRollingVol`).
   - Daily portfolio dollar vol target: $\sigma_{\$,\text{day}}^* = \frac{\sigma^*}{\sqrt{252}} E_t$.
   - Effective concurrent risk slots (causal expected concurrency $\hat{K}_t$): $K_{\text{eff}} = \hat{K}_t (1 + (\hat{K}_t - 1)\bar{\rho})$.
   - Per-trade dollar vol budget over $H_i$ holding days: $\sigma_{\$,i}^* = \sigma_{\$,\text{day}}^* \sqrt{H_i / K_{\text{eff}}}$.
   - Continuous contract count: $q_i^* = \sigma_{\$,i}^* / \hat{\sigma}_{\$,i}$.

2. **`FixedFractionalRisk`:**
   - Parameters: `risk_pct_per_trade` ($\alpha^*$), `max_open_risk_pct` ($R_{\max}$), `max_bpr_utilization` ($u_{\max}$), `max_single_trade_bpr_pct` ($c_{\max}$).
   - Available portfolio risk budget: $\text{AvailRisk}_t = \max(0,\; R_{\max} E_t - \sum_{j \in \mathcal{O}_t} q_j \hat{\rho}_j)$.
   - Continuous contract count: $q_i^* = \min(\alpha^* E_t,\; \text{AvailRisk}_t) / \hat{\rho}_i$.

### 4.3 Discrete 100-Multiplier Lot Sizing & Simultaneous-Entry Budget Sharing
For any batch of trades sharing an identical `entry_time` $t$:

- **Simultaneous-Entry Ordering (`EntryOrdering`):**
  - `EqualSharePreAllocate` *(default)*: If $B$ trades trigger simultaneously at timestamp $t$, pre-allocate $\text{AvailBPR}_t / B$ and $\text{AvailRisk}_t / B$ per trade (with one optional water-filling pass for unused remainder), eliminating arbitrary alphabetical bias (`AAPL` starving `ZTS`)!
  - `Alphabetical` / `EntryScoreDesc`: selectable for sensitivity checks.
- **Integer Contract Enforcement (ZERO Sub-Lot Artifacts):**
  $$q_i^{\text{risk}} = \lfloor q_i^* \rfloor, \qquad q_i^{\text{bpr}} = \left\lfloor \frac{\min(\text{AvailBPR}_{t,i},\; c_{\max} E_t)}{C_{\min,i}} \right\rfloor, \qquad q_i = \min\big(q_i^{\text{risk}},\; q_i^{\text{bpr}},\; q_{\max}\big) \in \mathbb{Z}_{\ge 0}$$
- **Explicit Skip Attribution (`SkipReason`):**
  - `MinLotExceedsRiskBudget` ($q_i^{\text{risk}} = 0$): 1 contract exceeds target risk at equity $E_t$.
  - `InsufficientBpr` ($q_i^{\text{risk}} \ge 1$ and $q_i^{\text{bpr}} = 0$): broker margin/BPR cap binds.
  - `HygieneExcluded` / `MissingRiskEstimate`.
- **Contract-Scaled P&L & Costs:**
  - Gross P&L scales by $q_i$; trading costs are computed via `TradingCostContext::with_contracts(q_i)` (respecting per-leg commission caps and spread scaling); equity updates strictly at mark/exit timestamps ($E_t = E_0 + \text{RealizedPnL}_{\le t} + \text{UnrealizedMTM}_t$).

### 4.4 Target-Risk Dependency Sweep (`RiskResponseCurve`)
Sweep a 2D grid of `(target_risk × initial_equity)` (e.g., $\sigma^* \in \{5\%, 10\%, 15\%, 20\%, 30\%, 40\%\}$ × $E_0 \in \{\$25\text{k}, \$100\text{k}, \$500\text{k}, \$2\text{M}\}$) and report per grid point:
- `realized_ann_vol`, `vol_tracking_ratio = realized / target`
- `cagr`, `total_return_pct`, `ann_sharpe`, `sortino`, `calmar`, `max_drawdown_pct`, `worst_day_pct`
- `trades_executed`, `skip_rate_min_lot_pct`, `skip_rate_bpr_pct`, `mean_contracts`, `mean_bpr_util_pct`, `peak_bpr_util_pct`
- `binding_regime` (`min_lot_quantized` | `linear_risk_targeted` | `bpr_saturated` | `over_kelly_drag`)
- **`min_viable_equity_90pct`:** minimum $E_0$ at which `< 10%` of clean signals are skipped due to the 100-multiplier min-lot floor at target risk $\sigma^*$.

---

## 5. Stage 3 — Strategy Capital Allocation (Standard Investment Procedure)

### 5.1 Sleeve Qualification Gate
Each candidate sleeve $s = (\text{signal}, \text{vehicle})$ enters allocation only if it passes explicit, configurable Stage-1 gates (default diagnostic gates logged per sleeve):
- Minimum clean trades & active date clusters (`n_clean >= 30`, `n_active_dates >= 10`)
- Positive net mean unit return under chosen cost scenario (and optional `pure_print_mean > 0` check)
- PSR / DSR threshold (configurable; diagnostic mode allows passing all sleeves with warning tags so correlation/risk-parity properties can still be studied).

### 5.2 Calendar Alignment & Shrinkage Dependence Matrix
- Align qualified sleeves onto a common trading-day calendar $\mathcal{T}$ (using Stage-1 daily MTM or cohort-aligned series).
- Compute:
  - Sample covariance $S$ and **Ledoit-Wolf constant-correlation shrunk covariance** $\hat{\Sigma} = (1 - \lambda) S + \lambda F$ (essential when $T$ is 60–250 trading days).
  - Full-sample correlation matrix AND **downside correlation matrix** (conditioned on portfolio or market negative-return days) to expose short-vol tail-clustering.

### 5.3 Pluggable Institutional Allocators (`AllocationPolicy`)
Every allocator produces non-negative weights $w \in \mathbb{R}_{\ge 0}^M$ with $\sum_s w_s \le 1$ (unallocated remainder held in cash/T-bill reserve) and sleeve cap $w_s \le w_{\max}$:

| Policy | Mathematical Objective | Strengths / Caveats for Options |
|---|---|---|
| `EqualWeight` | $w_s = 1 / M$ | Zero estimation error baseline |
| `InverseVolatility` | $w_s \propto 1 / \hat{\sigma}_s$ | Equalizes standalone risk; ignores short-vol cross-correlation |
| `EqualRiskContribution` *(Risk Parity)* | $w_s (\hat{\Sigma} w)_s = \frac{1}{M} w^\top \hat{\Sigma} w$ | Directly penalizes redundant correlated sleeves (e.g., short straddle + short strangle) |
| `ShrinkageMeanVariance` | $\max_w \hat{\mu}_{\text{shrunk}}^\top w - \frac{\gamma}{2} w^\top \hat{\Sigma} w$ | Incorporates Stage-1 edge via Bayes-Stein shrinkage; requires multi-quarter OOS validation |
| `CvarConstrained` | $\max_w \hat{\mu}_{\text{shrunk}}^\top w$ s.t. $\text{CVaR}_{95}(w) \le \text{tail\_cap}$ | Directly controls non-Gaussian option crash tails (negative skew & kurtosis) |

### 5.4 Walk-Forward OOS Evaluation & Top-Down Integer Execution
1. **Strict Walk-Forward Discipline:** Weights $w_s^{(k)}$ for rebalance period $k$ are estimated **strictly on history $< t_k$**. If total history has `< 2` rebalance windows (e.g., single-quarter Q3 2025), the report MUST set `is_in_sample_only = true` and emit a prominent methodological warning — never presenting in-sample Q3 weights as OOS performance.
2. **Portfolio Risk Overlay:** Given portfolio target vol $\sigma_{\text{port}}^*$ and weights $w$, portfolio diversification scalar is $d = \frac{\sum w_s \hat{\sigma}_s}{\sqrt{w^\top \hat{\Sigma} w}} \ge 1$; each sleeve receives allocated equity $E_s = w_s E_{\text{port}}$ and risk budget scaled by $w_s$ (capped by BPR & tail limits).
3. **Unified Multi-Sleeve Integer-Lot Ledger:** All sleeves trade against a shared portfolio equity & BPR pool (`total_bpr_t <= max_bpr_utilization * E_t`), emitting portfolio equity curve, sleeve P&L/risk contribution attribution, and combined skip diagnostics.

---

## 6. CLI & Parquet Output Contracts (`cs-cli`)

### 6.1 Extended `cs matrix` Schema
Add entry-time Stage-1 fields to `StructuredMatrixRow` (additive, backward-compatible):
- `min_capital_floor: Option<f64>`
- `notional_100x: f64` (`100.0 * spot_entry`)
- `expected_move_100x: Option<f64>` (`100.0 * spot_entry * atm_iv_front * sqrt(hold_trading_days / 252.0)`)
- `hold_trading_days: u32`
- `ex_ante_stress_loss: Option<f64>`
- Optional `--daily-marks-output <PATH>.parquet`: tidy daily MTM sidecar (`trade_id`, `vehicle_id`, `symbol`, `date`, `spot`, `option_mark_value`, `hedge_cum_pnl`, `daily_mtm_pnl`, `bpr_required`).

### 6.2 New `cs` Subcommands (Fast Post-Matrix Execution)
All three read `cs matrix` Parquet files directly (millisecond runtime, zero market-data re-pricing):

1. `cs evaluate --matrix <PATH> [--daily-marks <PATH>] [--cost-ladder] [--min-capital-floor 50] [--output <PATH>]`
2. `cs risk-sweep --matrix <PATH> [--daily-marks <PATH>] --vehicles <LIST> --policy <target-vol|fixed-fractional> --target-grid 0.05,0.10,0.15,0.20,0.30 --equity-grid 25000,100000,500000,2000000 [--output <PATH>]`
3. `cs allocate --matrix <PATH> [--daily-marks <PATH>] --policy <ew|ivp|erc|mv|cvar> --target-vol 0.15 --equity 500000 [--rebalance quarterly|monthly|static-diagnostic] [--output <PATH>]`

---

## 7. Verification & Acceptance Criteria

1. **Mathematical Invariants (Unit & Property Tests):**
   - **Allocation invariance (Stage 1):** Changing `initial_equity`, `target_vol`, or other sleeves' results does NOT alter any field of `PureSignalReport`.
   - **Scale linearity vs. integer quantization (Stage 2):** At $E_0 \to \infty$, `RiskTargetSimulator` converges smoothly to continuous vol targeting (`vol_tracking_ratio → 1.0`, `skip_rate_min_lot → 0%`); at small $E_0$, `contracts` is strictly integer $\in \mathbb{Z}_{\ge 0}$, zero fractional contracts ever occur, and `min_lot` skips match exact threshold.
   - **Zero look-ahead (Stages 2 & 3):** Perturbing any trade with `entry_time > t` or `exit_time > t` produces **bit-identical** sizing decisions and allocation weights at timestamp $t$.
   - **ERC identity (Stage 3):** For any SPD covariance matrix $\hat{\Sigma}$, `EqualRiskContribution` satisfies $\max_s |w_s (\hat{\Sigma} w)_s / (w^\top \hat{\Sigma} w) - 1/M| < 10^{-8}$.
   - **Daily MTM conservation:** $\sum_{t} \text{daily\_mtm\_pnl}_{i,t} == \text{total\_pnl}_i$ within numerical tolerance (`1e-6`).
   - **Simultaneous-entry symmetry:** Under `EqualSharePreAllocate`, permuting input row order of identical-timestamp trades produces identical allocations and P&L.
2. **Repository Gates (`CONSTRAINTS.md`):**
   - `cargo test --workspace --no-fail-fast` (0 failures, `<= 19` ignored)
   - `cargo test -p cs-cli --features experimental-cli --lib --bin cs`
   - `cargo test --no-default-features --features demo -p cs-cli --test demo_smoke` (`fixtures/demo_golden.txt` unchanged)
   - `cargo clippy -p cs-domain -- -D warnings` (0 warnings)
   - `bash scripts/check_arch.sh` (56/56 dependency rules, 0 domain purity violations, 0 warnings across all 10 crates)
   - `scripts/check.sh guard` clean on diff
3. **Empirical Honesty Gate:**
   - Run Stage 1–3 on Q3 2025 matrices (explicitly flagged single-quarter / `is_in_sample_only = true` for Stage 3) AND prepare multi-quarter (`2024 Q1 – 2025 Q4` or available dataset span) matrix run for true walk-forward OOS validation before drawing allocation conclusions.
