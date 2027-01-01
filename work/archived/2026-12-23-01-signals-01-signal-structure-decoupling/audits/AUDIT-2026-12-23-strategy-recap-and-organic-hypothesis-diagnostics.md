# Audit Report: Strategy Performance Recap, GLM-Flash Readiness & Organic Hypothesis Diagnostics

- **Date:** `2026-12-23`
- **Branch:** `refactor/signal-structure-decoupling`
- **Base Commit:** `f50bb18` (`refactor/glm-flash`; `main` untouched at `6ab974d`)
- **Implements / Audits Spec:** [`SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md`](../../../specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md)
- **Initiative Home:** [`../README.md`](../README.md) · [`../STATUS.md`](../STATUS.md)

## Linked Data & Interactive Scripts

- **Matrix Parquet & Diagnostic Outputs** *(stored outside git per `CONSTRAINTS.md`)*:
  - Pre-earnings (`7→2d`, 11 standalone vehicles, zero IV-slope filter): [`pre_earnings_matrix.parquet`](file:///Users/mohamedali/cs-rs-defects/results/hypothesis-matrix-q3-2025/pre_earnings_matrix.parquet) · [`pre_earnings_drops.json`](file:///Users/mohamedali/cs-rs-defects/results/hypothesis-matrix-q3-2025/pre_earnings_drops.json)
  - Cross-earnings (`-1→+1d`, 11 standalone vehicles, zero IV-slope filter): [`cross_earnings_matrix.parquet`](file:///Users/mohamedali/cs-rs-defects/results/hypothesis-matrix-q3-2025/cross_earnings_matrix.parquet) · [`cross_earnings_drops.json`](file:///Users/mohamedali/cs-rs-defects/results/hypothesis-matrix-q3-2025/cross_earnings_drops.json)
  - Full explorer stdout dump: [`explorer_output.txt`](file:///Users/mohamedali/cs-rs-defects/results/hypothesis-matrix-q3-2025/explorer_output.txt)
- **Baseline Pre-Refactor Artifacts** *(referenced by `10_strategy_performance_recap.py`)*:
  - `~/cs-rs-defects/results/post-refactor-baseline-2026-11-28/runs/`
  - `~/cs-rs-defects/results/s04-ab-studies/analysis_summary.txt`
- **Interactive Python Scripts (`# %%` percent-format, Zed / VS Code `Python (cs-rs)` kernel):**
  - Recap of legacy baseline runs: [`notebooks/10_strategy_performance_recap.py`](../../../../notebooks/legacy/10_strategy_performance_recap.py)
  - Organic 11-vehicle hypothesis explorer: [`notebooks/11_organic_hypothesis_explorer.py`](../../../../notebooks/11_organic_hypothesis_explorer.py)
  - Standalone diagnostic library: [`notebooks/hypothesis_lib.py`](../../../../notebooks/hypothesis_lib.py)

---

## 1. Initial Q3 2025 Baseline Recap (Pre-Refactor Runs)

Prior baseline runs in `post-refactor-baseline-2026-11-28/runs/` (Q3 2025, `$10B+` market cap) showed only **1 of 4** strategies positive, with combined P&L **-$11,483.19** across 1,298 trades:

| Strategy | Opps | Trades | Win Rate | Option P&L | Hedge P&L | Total P&L | PF | Max DD ($) | t-stat ($) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Pre-Calendar (`7→2d`) | 903 | 312 | 53.2% | +$6,686.43 | $0.00 | **+$6,686.43** | 1.75 | -$1,648.92 | 2.01 |
| Cross-Calendar (`-1→+1d`) | 900 | 322 | 48.4% | -$5,183.68 | +$4,023.98 | **-$1,162.52** | 0.93 | -$4,206.83 | -0.27 |
| Pre-Straddle (`7→2d`) | 903 | 461 | 38.2% | -$14,695.95 | $0.00 | **-$14,695.95** | 0.80 | -$33,517.84 | -0.85 |
| Pre-Iron-Butterfly (`7→2d`, fixed `$10` wing) | 903 | 203 | 52.7% | -$2,311.16 | $0.00 | **-$2,311.16** | 0.87 | -$5,269.58 | -0.67 |
| **TOTAL** | — | **1,298** | **46.6%** | **-$15,504.36** | **+$4,023.98** | **-$11,483.19** | **0.90** | -$32,441.57 | -0.62 |

- Clean S04 (`OFF/Allow`) baselines: Pre-Calendar **+$5,951.11** (303 trades), Cross-Calendar **-$3,486.32** (315 trades, option-only `-$7,507.48`).
- Why earlier studies looked positive: pre-fix expired-option survivorship bias (`144` trades, `+$7,442.58`), `min_iv_ratio = 1.3` filtering (`calendar-arm-2026-09-30`), `fixed_window` vs `density` fill-policy flip (`+$7.86` → `-$0.76` in `fill-policy-2026-10-17`), and multi-year pure-print cross-calendars (`+$8.20/contract`, `n=1,150` in `mcap-2026-09-30`).
- **Volatility P&L driver breakdown:**
  - *Calendars:* Term-structure slope (`iv_ratio_entry`, Spearman `ρ = +0.338`) vs. gap gamma — not outright IV level (`Corr(IV − RV, P&L) = -0.032`; Sinclair weighted vega `-$0.11`).
  - *Straddles:* Theta decay (`-$152.5k`) > realized gamma (`+$68.4k`); surface marks flattered long straddles while pure real prints lost `-$119.25/trade` (`20.8%` WR).
  - *Iron Butterfly:* Fixed `$10` wings shrank below `2%` of spot on 11 high-price stocks (`-$3,164` loss vs `+$853` across all other 192 trades).

---

## 2. GLM-Flash (`refactor/glm-flash` @ `f50bb18`) Merge-Readiness Audit

An independent read-only `pro` audit concluded **DO NOT merge `refactor/glm-flash` into `main` (`6ab974d`) as-is**. Therefore, `main` and `refactor/glm-flash` were both left untouched, and all work in this initiative was isolated on **`refactor/signal-structure-decoupling`** branched off `f50bb18`.

**8 blockers identified on `main..refactor/glm-flash`:**
1. `work/archived/2026-11-28-01-axes-and-strategy-refactor/index.html:1326` contains literal `#[allow]` / `#[ignore]` HTML text breaking `scripts/check.sh guard` (and violates repo no-HTML hygiene).
2. Hardcoded personal `.env` (`CS_RUN_DIR=~/cs-rs-defects/...`) auto-loaded on import by `notebooks/strategy_pattern_lib.py:31-49`.
3. `notebooks/.ipynb_checkpoints/` commits **12,745 lines** of duplicate notebook JSON.
4. `notebooks/strategy_pattern_lib.py` partial-NaN crashes in `ols_robust` (`:594`), `leave_one_stock_out_r2` (`:636`), and `_cluster_matrix` (`:733`).
5. Silent false significance (`p = 0.002`) in `cluster_study` when target `y` contains NaN (`:766,802-814`).
6. Full-dataset standardization leakage and skipped-fold `sst` inflation in `leave_one_stock_out_r2` (`:643-652`).
7. Legacy `cs-position/src/settlement/iron_butterfly_impl.rs` Group E defects (short upper-wing-only `max_loss`, wrong long breakevens `center ± (W - debit)` instead of `center ± debit`, inconsistent `exit_cost` signs).
8. `notebooks/audit_lib.py:222` `LongIronButterfly` `recon_pnl` sign error (`exit_cost - entry_credit` computes `exit_credit + entry_debit`).

Plus major doc/code issues: corrupted markdown & 7 broken links in `notebooks/README.md` / `work/README.md` / `work/archived/2026-11-30-01-backtest-pricing-selection-and-pnl-attribution/README.md`, `halves_agree is True` (`np.bool_` bug), dead `is_numeric_dtype` check, missing `cs-cli/src/output/atm_iv.rs` feature-gating/tests/`.unwrap_or(0.0)`, and untracked `err.txt`.

---

## 3. Refactor, Zero-Fallback Hardening & Legacy Strategy Removal

### 3-Round `pro` Dev → `pro` Review → Improvement Summary
- **Round 1 (`S01`: `cs-domain`, `cs-strategy`):** Added `WingWidthSpec`, `StructureKind`, `SurfaceFeatureSnapshot`, `VerticalSpread`, `StandardButterfly` (`+1/-2/+1`), `StructuredTrade` (exact piecewise-linear `theoretical_max_loss_per_share` & `unclamped_min/max_terminal_pnl_per_share`), `StructuredTradeResult`, `SignalSpec`, `VehicleSpec`, `VehicleBuilder`, `ComposedStrategy`, and `extract_surface_features`. Fixed 7 major review findings (sparse-slice flat extrapolation, `surface.spot_price()` consistency, `TargetDelta` crossing error, apples-to-apples multi-expiry `entry_iv`/`exit_iv`, idempotent `ApplyCosts`, and edge-case tests).
- **Round 2 (`S02`: `cs-pricing`, `cs-position`, `cs-backtest`):** Added `StructuredTradePricer`, `ExecutableTrade for StructuredTrade`, `HasBprTimeline`, and shared-snapshot `execute_vehicle_matrix`. Fixed **3 critical** + 7 major findings (broken-wing long butterfly margin, `ApplyCosts` hedge-cost subtraction, `RegTOptionEngine` `Vertical`/`StandardButterfly`/`Short Strangle`/`Short Calendar` + `qty^2` fix, false-positive static-arb flags on broken-wing butterflies & deep-ITM European put calendars, `wing_width_pct_spot` units, `Density` single-window caching, unhedged attribution guard, partial leg Greeks, `try_capital_required`, `instance_trade_type`).
- **Round 3 (`S03`: `cs-cli`, `notebooks/`):** Added `cs matrix`, atomic Polars Parquet/JSON export (`cs-cli/src/output/structured_df.rs`, `polars` strictly in `cs-cli`), `hypothesis_lib.py`, and `11_organic_hypothesis_explorer.py`. Fixed **2 critical** + 8 major findings (hedged `ret_on_capital_pct` denominator via `return_basis_value_with`, purged ~65% quantile temporal split + `date_group_kfold`, parity/stale/condition provenance columns, `CalendarStraddle` deep-ITM European put arb exclusion, layered TOML `min_exit_dte`, `FORBIDDEN_PREDICTOR_COLS`, `validate="one_to_one"`, `>40%`-missing clustering exclusion & `min_cluster >= 5`).

### Zero-Fallback Hardening & Trading-Cost Unit Validation
All 6 error-hiding fallbacks removed across production code:
- `capital_required_per_contract` → `Option<Decimal>`; `StructuredTradeResult::capital_required_val` → `Option<Decimal>`, `front_expiry` → `Option<NaiveDate>`, `spot_ret_pct` → `Option<f64>`.
- `active_surface` under `FillPolicy::Density` never falls back to `FixedWindow`'s `&data.surface` (still records `dte_front`/`dte_back`/`days_to_earnings`).
- `dec_f64` returns `anyhow::Result<f64>`; `commands/matrix.rs` formats `total_pnl`/`mean_pnl` directly from `Decimal`.
- `surface_features.rs` converts `surface.spot_price()` via `let Ok(...) else { return snap; }`.
- `compose.rs` validates `wing_width` explicitly via `validated_wing_width` for iron butterflies.
- Verified trading costs in `vehicle_matrix_straddle_long_plus_short_equals_negative_commissions` (`$0.65`/contract-leg): `long.pnl + short.pnl == -(long.trading_costs + short.trading_costs) == -$5.20`.

### Legacy-vs-New Parity Validation & Legacy Removal
Before deleting `cs-strategy/src/strategies/`, all 7 legacy `StrategyCatalog` strategies matched `ComposedStrategy` identically on synthetic Black-Scholes chains (`spot 100→105`, front `0.45`, back `0.30`, exit `×0.70`, wing `10.0`) and the canonical NVDA demo (`configs/demo.toml`, `2024-08-14..2024-08-28`):

| Strategy | Strikes / Expiries | Entry ($) | Exit ($) | P&L ($) | `pnl_pct` | Parity Note |
|---|---|---:|---:|---:|---:|---|
| `CalendarSpread` | `100` (`02-28/03-28`) | `63.60` | `76.20` | `+12.60` | `+19.81%` | Exact (`iv_ratio=1.500`; `1.4` pass, `1.6` drop) |
| `ShortIronButterfly` (sym) | `90/100/110` (`02-28`) | `-598.83` | `-553.96` | `+44.87` | `+7.49%` | Exact (`max_loss = $401.17`) |
| `ShortIronButterfly` (asym) | `85/100/110` (`02-28`) | `-640.08` | `-554.34` | `+85.74` | `+13.39%` | P&L exact; `max_loss` fixed `$359.92 → $859.92` |
| `LongIronButterfly` (sym) | `90/100/110` (`02-28`) | `598.83` | `553.96` | `-44.87` | `-7.49%` | P&L exact; fixed legacy sign & BE bugs |
| `LongStraddle` | `100` (`02-28`) | `864.96` | `683.96` | `-181.00` | `-20.93%` | Exact; `max_loss = $864.96` now populated |
| `ShortStraddle` | `100` (`02-28`) | `-864.96` | `-683.96` | `+181.00` | `+20.93%` | Exact (`max_loss = None`) |
| `PostEarningsStraddle` | `100` (`02-28`) | `601.22` | `568.83` | `-32.39` | `-5.39%` | Exact; `max_loss = $601.22` populated |
| `CalendarStraddle` | `100` (`02-28/03-28`) | `89.05` | `114.22` | `+25.17` | `+28.26%` | Exact (`iv_ratio = 1.500`) |
| **NVDA Demo (`configs/demo.toml`)** | `128` (`08-30`) | `1536.00` | `1437.00` | **`-99.00`** | **`-6.45%`** | Exact P&L/Greeks/attribution; `max-loss` `0/1 → 1/1` (`$1536.00`) |

- Deleted `cs-strategy/src/strategies/{calendar_spread,calendar_straddle,catalog,iron_butterfly,mod,straddle}.rs`; unified `UnifiedBacktestResult` to `Structured(BacktestResult<StructuredTradeResult>)`; routed `BacktestUseCase::execute` exclusively through `execute_structured_vehicles` (**0** legacy references in `cs-*/src/` or `cs-*/tests/`).
- Post-review fixes: `PyCalendarSpreadResult::try_from_structured` uses actual leg expirations (fixing `Short` calendar swap) + unit test; `validate_for_matrix()` rejects `min_iv_ratio` + `TradedLegs`; `BacktestResult::accounting_statistics()` skips `None`-capital trades with `warn!` via `try_to_accounting_with()`; `check_entry_metrics` runs before exit simulation.

---

## 4. Final Q3 2025 Organic 11-Vehicle Standalone Results

> **COST CAVEAT:** Engine runs used **zero bid-ask spread and zero commission** (`trading_costs = 0.000`). **Bid-ask spread is unknown/not modeled** (Polygon minute bars have no NBBO quotes). `est_comm_0.65_$` is an indicative `$0.65/contract-leg` commission reference (`n_legs × 2` entry+exit sides per trade). Runs use **no IV-slope filter**, `--min-market-cap 10B`, `--min-exit-dte 1`, `--wing-pct 0.05`, `--attribution`.

### Pre-Earnings (`7→2d` | `2,647` rows | `427` symbols | `pure_print=20.7%` | `any_surface=55.4%` | `arb=12` | `0DTE=0` | `daily_attr=99.9%`)

| Vehicle | n | Win % | Total P&L ($) | Total Capital ($) | Peak Conc. Cap ($) | Cap-Wt Ret | Legs / Sides | Est. `$0.65` Comm | P&L After `$0.65` | Mean ($) | t-stat | Pure-Print n / Mean ($) | Arb |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `strangle-short` | 150 | 76.0% | **+$11,700.39** | $589,115.65 | $193,921.08 | +1.99% | 2 / 600 | $390.00 | **+$11,310.39** | +$78.00 | **+2.95** | 80 / **+$121.06** | 0 |
| `vertical-put-long` | 206 | 44.7% | +$7,007.74 | $73,461.29 | $23,895.58 | +9.54% | 2 / 824 | $535.60 | +$6,472.14 | +$34.02 | +0.90 | 52 / -$38.54 | 1 |
| `straddle-short` | 406 | 59.9% | +$5,734.53 | $2,152,406.04 | $850,227.25 | +0.27% | 2 / 1,624 | $1,055.60 | +$4,678.93 | +$14.12 | +0.50 | 47 / **+$92.26** | 0 |
| `calendar-call` | 296 | 49.7% | -$1,473.30 | $55,528.57 | $28,861.07 | -2.65% | 2 / 1,184 | $769.60 | -$2,242.90 | -$4.98 | -0.27 | 45 / +$1.04 | 4 |
| `straddle-long` | 406 | 40.1% | -$5,734.53 | $591,980.80 | $222,629.02 | -0.97% | 2 / 1,624 | $1,055.60 | -$6,790.13 | -$14.12 | -0.50 | 47 / **-$92.26** | 0 |
| `iron-butterfly-short` | 150 | 57.3% | -$1,542.28 | $62,269.56 | $20,041.54 | -2.74% | 4 / 1,200 | $780.00 | -$2,322.28 | -$10.28 | -0.52 | 32 / +$2.19 | 7 |
| `butterfly-call-long` | 131 | 50.4% | -$2,011.61 | $58,210.77 | $19,695.04 | -3.46% | 4 / 1,048 | $681.20 | -$2,692.81 | -$15.36 | -0.72 | 31 / +$8.29 | 0 |
| `calendar-straddle` | 271 | 48.3% | -$16,499.91 | $118,474.16 | $64,490.83 | -13.93% | 4 / 2,168 | $1,409.20 | -$17,909.11 | -$60.89 | -1.02 | 17 / +$0.82 | 0 |
| `calendar-put` | 261 | 47.1% | -$14,372.17 | $66,625.88 | $37,008.85 | -21.57% | 2 / 1,044 | $678.60 | -$15,050.77 | -$55.07 | -1.29 | 23 / +$13.26 | 0 |
| `vertical-call-long` | 220 | 46.8% | -$8,628.25 | $76,333.00 | $33,096.69 | -11.30% | 2 / 880 | $572.00 | -$9,200.25 | -$39.22 | -1.46 | 93 / +$6.81 | 0 |
| `strangle-long` | 150 | 24.0% | -$11,700.39 | $120,171.77 | $41,633.31 | -9.74% | 2 / 600 | $390.00 | -$12,090.39 | -$78.00 | -2.95 | 80 / **-$121.06** | 0 |

### Cross-Earnings (`-1→+1d` | `3,454` rows | `494` symbols | `pure_print=20.7%` | `any_surface=55.0%` | `arb=77` | `0DTE=0` | `daily_attr=99.9%`)

| Vehicle | n | Win % | Total P&L ($) | Total Capital ($) | Peak Conc. Cap ($) | Cap-Wt Ret | Legs / Sides | Est. `$0.65` Comm | P&L After `$0.65` | Mean ($) | t-stat | Pure-Print n / Mean ($) | Arb |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `iron-butterfly-short` | 236 | 53.4% | **+$25,370.22** | $101,923.25 | $41,022.13 | +22.48% | 4 / 1,888 | $1,227.20 | **+$24,143.02** | +$107.50 | +1.55 | 55 / +$43.09 | 28 |
| `butterfly-call-long` | 206 | 47.1% | +$16,233.46 | $89,964.16 | $40,816.73 | +18.04% | 4 / 1,648 | $1,071.20 | +$15,162.26 | +$78.80 | +1.15 | 46 / +$24.96 | 20 |
| `strangle-short` | 236 | 69.5% | +$8,408.51 | $972,845.04 | $238,386.52 | +0.86% | 2 / 944 | $613.60 | +$7,794.91 | +$35.63 | +0.41 | 100 / +$85.97 | 0 |
| `vertical-put-long` | 300 | 47.3% | +$2,015.75 | $114,127.67 | $30,744.36 | +1.77% | 2 / 1,200 | $780.00 | +$1,235.75 | +$6.72 | +0.19 | 79 / +$42.42 | 10 |
| `straddle-short` | 470 | 62.8% | +$5,271.69 | $2,314,252.49 | $641,696.53 | +0.23% | 2 / 1,880 | $1,222.00 | +$4,049.69 | +$11.22 | +0.17 | 55 / **+$273.13** | 0 |
| `calendar-put` | 322 | 37.0% | -$808.62 | $73,349.97 | $19,458.57 | -1.10% | 2 / 1,288 | $837.20 | -$1,645.82 | -$2.51 | -0.04 | 20 / +$43.50 | 0 |
| `straddle-long` | 470 | 37.2% | -$5,271.69 | $656,968.20 | $172,472.97 | -0.80% | 2 / 1,880 | $1,222.00 | -$6,493.69 | -$11.22 | -0.17 | 55 / **-$273.13** | 0 |
| `calendar-straddle` | 338 | 41.4% | -$5,579.45 | $144,633.68 | $39,836.93 | -3.86% | 4 / 2,704 | $1,757.60 | -$7,337.05 | -$16.51 | -0.31 | 15 / +$20.27 | 0 |
| `strangle-long` | 236 | 30.5% | -$8,408.51 | $166,656.66 | $33,287.07 | -5.05% | 2 / 944 | $613.60 | -$9,022.11 | -$35.63 | -0.41 | 100 / -$85.97 | 0 |
| `calendar-call` | 354 | 46.3% | -$7,305.88 | $80,796.97 | $25,775.86 | -9.04% | 2 / 1,416 | $920.40 | -$8,226.28 | -$20.64 | -1.39 | 58 / +$2.53 | 12 |
| `vertical-call-long` | 286 | 38.5% | -$22,172.17 | $111,403.32 | $30,032.86 | -19.90% | 2 / 1,144 | $743.60 | -$22,915.77 | -$77.53 | -1.84 | 132 / -$65.28 | 7 |

### Engine Sanity Checks (Not Trading Strategies)
- **`straddle_mirror_zero_cost_check` (`straddle-long + straddle-short`):** Exact **$0.000** sum (`corr = -1.000`) on `n=406` pre (`47` pure-print) and `n=470` cross (`55` pure-print), confirming **zero engine costs were active** in the baseline matrix run (commission deduction is validated separately by unit test `vehicle_matrix_straddle_long_plus_short_equals_negative_commissions` = `-$5.20`).
- **`put_call_parity_check` (`butterfly-call-long − iron-butterfly-short`, 100% exact contract match):** Pre-earnings pure-print mean **+$0.50** (median `$0.00`, `t=0.039`, `r=0.921`, `n=16`); cross-earnings pure-print mean **-$14.70** (median `-$2.00`, `t=-1.126`, `r=0.939`, `n=30`).

### Key Takeaways & Honest Caveats
1. **Short vol dominates pure real prints:** On `all_print == True`, `strangle-short` pre-earnings (`n=80`, `+$121.06/trade`, `t=+3.72`) and `straddle-short` (`n=47`, `+$92.26`, `t=+2.63`; cross `n=55`, `+$273.13`, `t=+1.93`) outperform their long mirrors, whereas `any_surface == True` flips `straddle-long` sharply positive (`+$16,058.57` pre, `t=+2.10`).
2. **Capital efficiency favors defined-risk structures (if spread friction stays tolerable):** `straddle-short` ties up **$850k** peak concurrent capital pre-earnings for **+$4.7k** after `$0.65` comm (`+0.27%` cap-wt); `strangle-short` uses **$194k** peak capital for **+$11.3k** (`+1.99%`); cross-earnings `iron-butterfly-short` uses **$41k** peak capital for **+$24.1k** (`+22.48%`, though with 28 arb flags and unknown 4-leg bid-ask spread!).
3. **Organic butterfly feature signal persists under purged temporal & date-grouped CV:** `pre_earnings` `butterfly-call-long` (`theta_pct_spot` `ρ=+0.477`, `butterfly_25d_front` strong negative): purged temporal `logreg/hgb` **`0.741 / 0.685`**, `symbol_group_kfold` **`0.798 / 0.747`**, `date_group_kfold` **`0.742 / 0.692`**, `k=3` clusters `perm_p=0.0033` (`min_cluster=11`); `iron-butterfly-short`: purged temporal `logreg/hgb` **`0.838 / 0.532`**, `symbol_group_kfold` **`0.751 / 0.697`**, `date_group_kfold` **`0.747 / 0.713`**, `perm_p=0.0033` (`min_cluster=10`). Still **single-quarter (`Q3 2025`), unknown spread**, and small `n_test` (`43–50`), so multi-quarter validation is required before treating any pattern as live edge.
4. **Zero `front_expiry`, `spot_ret_pct`, or `capital_required` missing values** across all 6,101 rows (`2,647 + 3,454`).

---

## 5. Verification Gate Summary

- `cargo test --workspace --no-fail-fast`: **694 passed, 0 failed, 16 ignored**
- `cs-python` unit test (`try_from_structured` long & short calendar): **1 passed, 0 failed**
- `cargo test -q -p cs-cli --features experimental-cli --lib --bin cs`: **89 passed, 0 failed**
- `cargo test -q --no-default-features --features demo -p cs-cli --test demo_smoke`: **2 passed, 0 failed**
- `cargo clippy -p cs-domain --offline -- -D warnings`: **0 warnings**
- `bash scripts/check_arch.sh`: **56/56 dependency rules, 86/86 `cs-domain` purity files clean, 0 warnings across all 10 crates**
- Legacy strategy scan (`StrategyCatalog|*Strategy` in `cs-*/src/ cs-*/tests/`): **0 matches**
- `cs matrix` release runs (11 standalone vehicles, Q3 2025 pre & cross) + `ipython notebooks/11_organic_hypothesis_explorer.py`: **exit 0**
