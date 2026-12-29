# Research Notebooks

Percent-format Python scripts (`# %%` cells) that Zed and VS Code run against a Jupyter kernel.
`.ipynb` files are banned by `scripts/check_arch.sh`, which also checks that every script here
compiles and that nothing loads `.env` at import.

## Convention: keep the research visible in Python

Loading, filtering, feature columns and plotting are plain `pandas` and `matplotlib` in the notebook.
Exact statistics (distributions, date-clustered inference, cost stress) are direct `cs_rust` calls.
No wrapper library that hides a whole study behind a `.plot()` call. The template is
[01_h1_pre_earnings_iv_ramp_v2.py](hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py).

Build `cs_rust` into your venv with `bash scripts/install_cs_rust.sh`, and rebuild it after a Rust change.

## Active notebooks

The hypothesis notebooks read `hypothesis_mechanism/output/<universe>/{pre,cross}_earnings_matrix.parquet`, produced by `cs matrix`.

| Script | Question |
|---|---|
| [01_h1](hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py) | Does IV ramp before earnings? |
| [02_h2](hypothesis_mechanism/02_h2_pre_earnings_calm_drift.py) | Are stocks calmer than implied before earnings? |
| [03_h3](hypothesis_mechanism/03_h3_cross_earnings_iv_crush.py) | Does IV crush beat the earnings jump? |
| [04_h4](hypothesis_mechanism/04_h4_cross_earnings_big_jumps.py) | Do big jumps pay for long volatility? |
| [05_h5](hypothesis_mechanism/05_h5_cross_earnings_calendar_crush.py) | Do cross-earnings calendars collect the front-IV collapse? |
| [06_h6](hypothesis_mechanism/06_h6_earnings_directional_drift.py) | Is there directional drift around earnings? |
| [11_organic_hypothesis_explorer.py](11_organic_hypothesis_explorer.py) | Signal x structure diagnostics. Reads `HYPOTHESIS_DIR` (default `notebooks/output/hypothesis-matrix-q3-2025`). Library: [hypothesis_lib.py](hypothesis_lib.py). |
| [12_signal_risk_allocation_explorer.py](signal_risk_allocation/12_signal_risk_allocation_explorer.py) | Signal, sizing and allocation outputs of the `cs` CLI. Library: [portfolio_lib.py](signal_risk_allocation/portfolio_lib.py). |
| [interactive_iv_viewer.py](interactive_iv_viewer.py) | Interactive IV viewer. It calls `./target/release/cs atm-iv`, so build with `cargo build --release -p cs-cli --features experimental-cli`. |

## Legacy audit notebooks ([legacy/](legacy/))

These read the JSON run artifacts from before the engines were unified
(`results/post-refactor-baseline-2026-11-28/runs`). Run them from `notebooks/legacy/`. If the
artifacts are elsewhere, the scripts that use `strategy_pattern_lib` read `CS_RUN_DIR` from the shell.

- `01_v2` to `04`: one reliability audit per strategy, using [audit_lib.py](legacy/audit_lib.py).
- `05`: iron butterfly wing selection and `max_loss` anomalies.
- `06` to `09`: per-stock persistence, features, regression and clustering, using [strategy_pattern_lib.py](legacy/strategy_pattern_lib.py).
- `10`: performance recap across strategies.

A backtest run is not treated as reliable on headline metrics alone. Each audit checks five gates:

1. **Funnel & Engine Integrity**
   - Opportunity-to-entry conversion rate and drop breakdown by `reason` / `phase`.
   - Zero fatal pricing/selection errors in run logs (e.g., expired-option pricing attempts, IV interpolation failures).
2. **Fill Provenance, No-Arbitrage & Expiration Risk**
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

## QuantConnect studies

The QuantConnect plans, results, runners and studies live in [research/quantconnect/](../research/quantconnect/).
