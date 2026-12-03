# Strategy Audit Notebooks

This directory contains per-strategy diagnostic notebooks for auditing backtest outputs before trusting headline metrics (Sharpe, profit factor, total P&L, or win rate), backed by a shared reusable diagnostic library ([audit_lib.py](audit_lib.py)).

## Per-Stock Pattern & Feature-Clustering Studies (percent-format scripts)

Companion studies to the audit notebooks, answering two different questions: _does the strategy's edge repeat per underlying stock?_ and _can stock-history features (momentum over the last quarter/semester, realized vol, distance from 52-week high) separate trades into regimes with distinct P&L?_

These are **not** `.ipynb` files — they are percent-format Python scripts (`# %%` cells) that Zed renders and runs natively against a Jupyter kernel (e.g. `rl-trading-lab`). Open the file, pick a kernel, Shift+Enter through the cells.

| Script                                                                           | Strategy                                       | Run Artifact              |
| -------------------------------------------------------------------------------- | ---------------------------------------------- | ------------------------- |
| [06_stock_pattern_pre_calendar.py](06_stock_pattern_pre_calendar.py)             | Pre-Earnings ATM Calendar (`7 -> 2` d)         | `pre-calendar.json`       |
| [07_stock_pattern_cross_calendar.py](07_stock_pattern_cross_calendar.py)         | Cross-Earnings ATM Calendar (`-1 -> +1` d)     | `cross-calendar.json`     |
| [08_stock_pattern_pre_straddle.py](08_stock_pattern_pre_straddle.py)             | Pre-Earnings ATM Long Straddle (`7 -> 2` d)    | `pre-straddle.json`       |
| [09_stock_pattern_pre_iron_butterfly.py](09_stock_pattern_pre_iron_butterfly.py) | Pre-Earnings Short Iron Butterfly (`7 -> 2` d) | `pre-iron-butterfly.json` |

Shared library: [strategy_pattern_lib.py](strategy_pattern_lib.py) (standalone — does not require `audit_lib.py`).

Each script runs four parts:

1. **Per-stock pattern persistence** — per-symbol t-stats, first-half vs second-half sign agreement, bootstrap CIs, and a classification (`persistent winner / persistent loser / inconsistent / noise / insufficient`), plus P&L concentration across symbols. A big mean with a low |t-stat| or disagreeing halves is noise, not a repeating pattern.
2. **Features** — artifact features (entry IVs, IV ratio, DTE, days to earnings, net greeks) plus optional price-history features (momentum ~63d/~126d, realized vol, distance from 52-week high) when `PRICE_HISTORY_DIR` is set to a directory of `{SYMBOL}.csv|parquet` daily bars (`date`, `close`).
3. **Regression** — robust (HC1) OLS of `pnl_pct` on standardized features, univariate Spearman ranks, and a **leave-one-stock-out OOS R²** (in-sample R² is optimistic on correlated per-stock trades; OOS ≤ 0 means no out-of-sample predictability).
4. **Clustering** — k-means on standardized features (k by silhouette), per-cluster strategy statistics (mean/median P&L, win rate, t-stat), a feature profile per cluster, and a **permutation test** comparing between-cluster P&L dispersion against random partitions. Low regression R² does not preclude cluster structure — this part finds regimes the linear model cannot.

Requires the run artifacts (see [Running Notebooks](#running-notebooks)); `scikit-learn` is needed for part 4.

## Why One Notebook Per Strategy

Each strategy structure (`calendar`, `straddle`, `iron-butterfly`) and timing regime (`pre-earnings`, `cross-earnings`, `post-earnings`) has distinct failure modes—selection attrition, option liquidity/staleness, fill-policy fallbacks, margin/capital denominators, asynchronous multi-leg prints, and hedging behavior. Breaking down results **one strategy per notebook** keeps diagnostics concrete and prevents cross-strategy aggregation from hiding structural bugs.

## Reliability Protocol && PractitionerPractitioner FrameworkFramework

A backtest run is **not** treated as reliable on headline metrics alone. Every strategy audit notebook evaluates five explicit gates informed by practitioner option-trading literature—Euan Sinclair (_Option Trading_, Ch. 3, 6, 9, 11–13), Jim Gatheral (_The Volatility Surface_, Ch. 3 static calendar no-arbitrage), Nassim Taleb (_Dynamic Hedging_), and Allen Baird (_Option Market Making_):

1. **Funnel & Engine Integrity**
   - Opportunity-to-entry conversion rate and drop breakdown by `reason` / `phase`.
   - Zero fatal pricing/selection errors in run logs (e.g., expired-option pricing attempts, IV interpolation failures).
2. **Fill Provenance, No-Arbitrage & ExpirationExpiration RiskRisk**
   - Share of legs priced from traded `print` vs modeled (`parity`, `surface`, `stale`).
   - Return and P&L split between **pure real-print trades** and **model-surface trades**.
   - Static no-arbitrage bounds (calendar `exit_value >= 0`, debit loss `>= -entry_cost`, iron butterfly `max_loss > 0` and loss `<= max_loss`), exit forward look-ahead, and `0-DTE` expiration-day pin risk (Sinclair Ch. 12).
3. **Accounting, Hedging, Attribution & Term-Structure Vega**
   - Consistency between leg prices, capital/credit basis, `pnl`, and `pnl_pct`.
   - Verification that configured hedging actually triggered (`hedge_position.hedges`, `delta_drift` trigger vs `ADR-0006` threshold).
   - Daily `PositionAttribution` (when `--attribution` is enabled) vs single-step Greek attribution, separate front/back vegas + Sinclair Ch. 13 time-weighted vega, and entry IV vs realized volatility (Sinclair Ch. 11).
4. **Return Distribution, Moments, Kelly Sizing & Clustering**
   - Full moments on `%` returns (both credit and `max_loss` basis for iron butterflies) and `$` P&L: count, **mean**, median, **variance**, std dev, skewness, **excess kurtosis (Fisher)**, and **raw kurtosis (Pearson)**.
   - Shapiro normality check, bootstrap 95% CI on the mean, empirical Full/Half-Kelly sizing, sequential drawdown, tail concentration (top-`k` winners share), and peak concurrent open positions (Sinclair Ch. 9).
5. **Bottom-Up Trade Traces (Winner, Loser & Model-Priced Check)**
   - End-to-end reconstruction directly from raw Polygon minute flatfiles (`stocks/minute_aggs` and `options/minute_aggs`) alongside engine leg prices and daily Greek attribution.

## Shared Library

- [audit_lib.py](audit_lib.py): Normalizes `CalendarSpreadResult`, `StraddleResult`, and `IronButterflyResult` artifacts (including per-share Greek normalization, ANSI-stripped log parsing, Before-vs-After fix comparison, all 5 gates, plots, and Polygon minute-bar trade reconstruction) so each notebook stays concise and narrative-focused.
  - Return and P&L breakdown sliced by leg provenance (`print` vs `surface`).
  - Static no-arbitrage bounds (calendar `exit_value >= 0`, debit loss `>= -entry_cost`, iron butterfly `max_loss > 0` and loss `<= max_loss`), exit forward look-ahead, and `0-DTE` expiration-day pin risk (Sinclair Ch. 12).

3. **Accounting, Hedging, Attribution & Term-Structure Vega**
   - Consistency between leg prices, capital/credit basis, `pnl`, and `pnl_pct`.
   - Verification that configured hedging actually triggered (`hedge_position.hedges`, `delta_drift` trigger vs `ADR-0006` threshold).
   - Daily `PositionAttribution` (when `--attribution` is enabled) vs single-step Greek attribution, separate front/back vegas + Sinclair Ch. 13 time-weighted vega, and entry IV vs realized volatility (Sinclair Ch. 11).
4. **Return Distribution, Moments, Kelly Sizing & Clustering**
   - Full moments on `%` returns (both credit and `max_loss` basis for iron butterflies) and `$` P&L: count, **mean**, median, **variance**, std dev, skewness, **excess kurtosis (Fisher)**, and **raw kurtosis (Pearson)**.
   - Shapiro normality check, bootstrap 95% CI on the mean, empirical Full/Half-Kelly sizing, sequential drawdown, tail concentration (top-`k` winners share), and peak concurrent open positions (Sinclair Ch. 9).
5. **Bottom-Up Trade Traces (Winner, Loser & Model-Priced Check)**
   - End-to-end reconstruction directly from raw Polygon minute flatfiles (`stocks/minute_aggs` and `options/minute_aggs`) alongside engine leg prices and daily Greek attribution.

## Shared Library

- [audit_lib.py](audit_lib.py): Normalizes `CalendarSpreadResult`, `StraddleResult`, and `IronButterflyResult` artifacts (including per-share Greek normalization, ANSI-stripped log parsing, Before-vs-After fix comparison, all 5 gates, plots, and Polygon minute-bar trade reconstruction) so each notebook stays concise and narrative-focused.

## Baseline Coverage (`results/post-refactor-baseline-2026-11-28`)

| Notebook                                                                                                                                    | Strategy                                                                          | Run Artifact                                                             | Status                                 |
| ------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | -------------------------------------- |
| [01_pre_earnings_calendar_audit_v2.ipynb](01_pre_earnings_calendar_audit_v2.ipynb)                                                          | Pre-Earnings ATM Calendar (`7 -> 2` d, `configs/reference.toml`, `--attribution`) | `results/post-refactor-baseline-2026-11-28/runs/pre-calendar.json`       | **Complete (post-fix + before/after)** |
| [02_cross_earnings_calendar_audit.ipynb](02_cross_earnings_calendar_audit.ipynb)                                                            | Cross-Earnings ATM Calendar (`-1 -> +1` d, `configs/reference.toml`)              | `results/post-refactor-baseline-2026-11-28/runs/cross-calendar.json`     | **Complete**                           |
| [03_pre_earnings_straddle_audit.ipynb](03_pre_earnings_straddle_audit.ipynb)                                                                | Pre-Earnings ATM Long Straddle (`7 -> 2` d)                                       | `results/post-refactor-baseline-2026-11-28/runs/pre-straddle.json`       | **Complete**                           |
| [04_pre_earnings_iron_butterfly_audit.ipynb](04_pre_earnings_iron_butterfly_audit.ipynb)                                                    | Pre-Earnings Short Iron Butterfly (`7 -> 2` d, `--wing-width 10`)                 | `results/post-refactor-baseline-2026-11-28/runs/pre-iron-butterfly.json` | **Complete**                           |
| / Study                                                                                                                                     |
| _(Legacy pre-fix pilot [01_pre_earnings_calendar_audit.ipynb](01_pre_earnings_calendar_audit.ipynb) is retained for historical reference.)_ |
| [01_pre_earnings_calendar_audit_v2.ipynb](01_pre_earnings_calendar_audit_v2.ipynb)                                                          | Pre-Earnings ATM Calendar (`7 -> 2` d, `configs/reference.toml`, `--attribution`) | `results/post-refactor-baseline-2026-11-28/runs/pre-calendar.json`       | **Complete (post-fix + before/after)** |
| [02_cross_earnings_calendar_audit.ipynb](02_cross_earnings_calendar_audit.ipynb)                                                            | Cross-Earnings ATM Calendar (`-1 -> +1` d, `configs/reference.toml`)              | `results/post-refactor-baseline-2026-11-28/runs/cross-calendar.json`     | **Complete**                           |
| [03_pre_earnings_straddle_audit.ipynb](03_pre_earnings_straddle_audit.ipynb)                                                                | Pre-Earnings ATM Long Straddle (`7 -> 2` d)                                       | `results/post-refactor-baseline-2026-11-28/runs/pre-straddle.json`       | **Complete**                           |
| [04_pre_earnings_iron_butterfly_audit.ipynb](04_pre_earnings_iron_butterfly_audit.ipynb)                                                    | Pre-Earnings Short Iron Butterfly (`7 -> 2` d, `--wing-width 10`)                 | `results/post-refactor-baseline-2026-11-28/runs/pre-iron-butterfly.json` | **Complete**                           |
| [05_iron_butterfly_max_loss_study.ipynb](05_iron_butterfly_max_loss_study.ipynb)                                                            | **Focused Study:** Iron Butterfly Wing Selection & Unclamped `max_loss` Anomalies | `results/post-refactor-baseline-2026-11-28/runs/pre-iron-butterfly.json` | **Complete (Dedicated Investigation)** |

_(Legacy pre-fix pilot [01_pre_earnings_calendar_audit.ipynb](01_pre_earnings_calendar_audit.ipynb) is retained for historical reference.)_

## Running Notebooks

Re-generate the baseline strategy JSON artifacts if needed:

```bash
bash results/post-refactor-baseline-2026-11-28/run.sh
```

Execute or open with a Python environment that has `pandas`, `numpy`, `scipy`, `matplotlib`, `pyarrow`, and `nbconvertnbconvert` (e.g., the `rlrl-trading-labtrading-lab` Jupyter kernel):

```bash
jupyter nbconvert --to notebook --execute --inplace \
  --ExecutePreprocessor.kernel_name=rlrl-trading-labtrading-lab \
  notebooks/01_pre_earnings_calendar_audit_v2.ipynb \
  notebooks/02_cross_earnings_calendar_audit.ipynb \
  notebooks/03_pre_earnings_straddle_audit.ipynb \
  notebooks/04_pre_earnings_iron_butterfly_audit01_pre_earnings_calendar_audit_v2.ipynb \
  notebooks/02_cross_earnings_calendar_audit.ipynb \
  notebooks/03_pre_earnings_straddle_audit.ipynb \
  notebooks/04_pre_earnings_iron_butterfly_audit.ipynb \
  notebooks/05_iron_butterfly_max_loss_study.ipynb
```
