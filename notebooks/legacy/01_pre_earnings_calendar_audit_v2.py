# %% [markdown]
# # 01 — Pre-Earnings ATM Calendar Spread Audit (Post-Fix)
#
# **Strategy:** Long ATM Call Calendar Spread (`7 -> 2` days before earnings, `configs/reference.toml`, `--attribution`)  
# **Sample:** Q3 2025 (`2025-07-01` to `2025-09-30`), `$10B+` market cap (`903` earnings opportunities)  
# **Artifact:** `results/post-refactor-baseline-2026-11-28/runs/pre-calendar.json` (compared against pre-fix backup `pre-fix-backup/pre-calendar.json`)
#
# > **Analytical Framework:** Evaluates the 5 Reliability Protocol gates alongside practitioner diagnostics from Euan Sinclair (*Option Trading*, Ch. 3, 6, 9, 11–13), Jim Gatheral (*The Volatility Surface*, Ch. 3 static calendar no-arbitrage), Nassim Taleb (*Dynamic Hedging*), and Allen Baird (*Option Market Making*). All data plumbing lives in `audit_lib.py` so this notebook focuses on diagnostic evidence and strategy conclusions.

# %%
import sys
from pathlib import Path
from IPython.display import display

sys.path.insert(0, str(Path.cwd()))
import audit_lib as al

al.configure_style()
RUN_DIR = Path("../../results/post-refactor-baseline-2026-11-28/runs")
art = al.load_run_artifact(RUN_DIR / "pre-calendar.json")
art_before = al.load_run_artifact(RUN_DIR / "pre-fix-backup/pre-calendar.json")
print(f"Loaded post-fix run: {len(art['trades'])} trades / {art['total_opportunities']} opportunities (pre-fix: {len(art_before['trades'])} trades)")

# %% [markdown]
# ## 0. Engine Fix Impact (Before vs. After)
#
# The initial audit of this strategy surfaced five concrete Rust engine defects:
# 1. **Expired-option exit pricing (`191 FATAL` errors):** `StrategyContext` did not constrain `short_expiry >= exit_date`, causing strategies to pick options that expired before the scheduled exit.
# 2. **Inactive daily attribution (`0 / 144`):** Daily `PositionAttribution` was gated behind `rehedge_count > 0`, and `SnapshotCollector` queried `09:30:00 ET` before the first 1-minute Polygon bar (`[09:30, 09:31)`) had closed.
# 3. **Missing-quote / moved-market exit failures (`6` IV interpolation failures):** When one option side stopped trading after a spot move, surface lookup did not fall back to opposite-type (put/call parity) surface IV.
# 4. **Deep-ITM IV pollution & calendar static arbitrage (`exit_value < 0` on `B`):** Stale deep-ITM prints distorted the interpolated IV surface, and model-priced calendars did not enforce Gatheral's static calendar no-arbitrage ($\sigma_1^2 T_1 \le \sigma_2^2 T_2$).
#
# The table below measures the exact impact of those fixes on the identical Q3 2025 universe.

# %%
display(al.compare_before_after(art_before, art))

# %% [markdown]
# **What Changed:**
# - **Engine integrity is now clean:** `191 -> 0` `FATAL` / `ERROR` lines, `6 -> 0` IV interpolation failures, `197 -> 2` exit-phase drops (only two genuine missing Polygon close bars remain), and `1 -> 0` static arbitrage violations.
# - **Survivorship bias removed:** Completed trades more than doubled (`144 -> 312`, conversion `15.9% -> 34.6%`). Notice that removing the expired-option survivorship bias *lowered* headline P&L (`$7,443 -> $6,686`) and win rate (`60.4% -> 53.2%`) — a textbook reminder that broken backtests often look flatteringly better before fixes.
# - **Daily attribution is now active on `312 / 312` trades (`100%`).**

# %% [markdown]
# ## Gate 1 — Opportunity Funnel & Log Integrity

# %%
funnel_df, drop_tbl, exit_detail = al.gate1_funnel_and_logs(art)
display(funnel_df)
display(drop_tbl)
if not exit_detail.empty:
    display(exit_detail)
al.plot_funnel(art, drop_tbl)

# %% [markdown]
# **Gate 1 Verdict — PASS:** Zero `FATAL`, zero `ERROR`, zero IV interpolation failures. Only `2` trades drop at exit (genuine missing Polygon option bars at `19:55 UTC`). Most attrition occurs upstream in `NO_MARKET_DATA` (`335`) and `SELECTION_FAILED` (`236`) where no valid pair of front/back expirations satisfies DTE and exit-date constraints.

# %% [markdown]
# ## Gate 2 — Fill Provenance, Model Reliance, No-Arbitrage & Pin Risk
#
# Following Sinclair (*Option Trading*, Ch. 3 & Ch. 12) and Baird (*Option Market Making*), headline P&L must be decomposed into **pure real-print trades** (all legs priced from observed Polygon minute bars) versus **model-surface trades**, and checked for expiration-day (`0-DTE`) pin/gamma exposure and Gatheral static no-arbitrage bounds.

# %%
prov_tbl, split_tbl, sanity_tbl = al.gate2_provenance_and_integrity(art)
display(prov_tbl)
display(split_tbl)
display(sanity_tbl)
al.plot_provenance_and_splits(art)

# %% [markdown]
# **Gate 2 Verdict — MIXED (Integrity PASS, Liquidity/Model-Reliance WARN):**
# - **Static no-arbitrage & look-ahead PASS:** `0` negative calendar exit values, `0` losses exceeding debit paid, and `0` exit surface look-ahead violations.
# - **Heavy model reliance remains:** Only `51 / 312` trades (`16.3%`) have real Polygon prints on all 4 leg-timestamps. Those `51` pure-print trades generate `+$717.00` (`$14.06`/trade, `54.9%` WR), whereas the `240` trades with at least one `Surface` leg generate `+$5,853.16` (`87.5%` of total P&L). This is an open strategy/data-policy choice: should entry require traded prints on both legs?
# - **0-DTE expiration-day exits (`65` trades, `20.8%`):** `min_expiration_for_exit` prevents pricing *expired* options (`short_expiry < exit_date`), but still allows exiting at `15:55 ET` on `short_expiry == exit_date` (5 minutes before expiration, generating `+$2,943` of headline P&L under extreme pin/gamma risk — Sinclair Ch. 12).

# %% [markdown]
# ## Gate 3 — Accounting, Hedging Activity, Daily Attribution & Term-Structure Vega
#
# Per Sinclair (*Option Trading*, Ch. 6, 11, 13) and Taleb (*Dynamic Hedging*), a calendar spread's raw net vega (`long_vega - short_vega`) is misleading because front-month IV moves roughly in proportion to $1/\sqrt{\text{DTE}}$ faster than back-month IV. We therefore report both **separate leg vegas** and **time-weighted vega** ($w = \sqrt{30/\text{DTE}}$), alongside ADR-0006 gamma-drift hedge triggers, daily Greek attribution, and entry IV vs. realized volatility.

# %%
acct_tbl, attr_tbl, iv_rv_tbl = al.gate3_accounting_hedging_attribution(art)
display(acct_tbl)
display(attr_tbl)
display(iv_rv_tbl)
al.plot_attribution_and_vol(art)

# %% [markdown]
# **Gate 3 Verdict — HONEST DIAGNOSTICS:**
# - **Accounting PASS:** `Max |engine_pnl - reconstructed_pnl| = $0.00`.
# - **Hedging still inactive (`0 / 312` trades):** Even though `configs/reference.toml` enables `strategy = "gamma"` with `delta_drift = 0.10`, a calendar spread's short and long gammas partially cancel: the *maximum* `|net_gamma| * S * 1%` across all `312` trades is `0.09356 < 0.10`. Hedging is effectively off for calendars unless switched to delta-based triggers or a lower threshold.
# - **Sinclair Ch. 13 Weighted Vega insight:** Raw net entry vega averages `+$5.19/vol pt` (`long $16.94 - short $11.75`), creating the illusion of a clean long-vega trade. On a time-weighted basis, **mean weighted vega is `-$0.11/vol pt` (essentially zero)** — front-month vol movement neutralizes the longer-dated leg.
# - **Daily PositionAttribution (`312 / 312` populated):** Aggregate daily theta (`+$29.7k`) and daily vega (`+$42.5k`) are large positive drivers, partially offset by gamma (`-$6.4k`) and a large unexplained residual (`-$58.9k`). That residual reflects discrete quote/surface jumps, cross-expiry IV term-structure shifts not captured by single-IV approximations, and 0-DTE convexity.
# - **IV vs. RV (Sinclair Ch. 11):** Entry IV exceeds realized volatility over the hold on `91.3%` of trades (`+18.98` vol pts average spread), yet `Corr(IV - RV, P&L) = -0.032` — confirming the trade's P&L is driven by term-structure/theta and surface-mark dynamics rather than simple IV-RV harvesting.

# %% [markdown]
# ## Gate 4 — Return Distribution, Moments, Kelly Sizing & Portfolio Clustering
#
# Per Sinclair (*Option Trading*, Ch. 9 & 11), non-normal option payoffs require higher moments (skewness, Fisher/Pearson kurtosis), bootstrap confidence intervals, tail-concentration checks, Half-Kelly sizing, and concurrent position clustering (breadth).

# %%
moments_tbl, sizing_tbl = al.gate4_distribution_and_sizing(art)
display(moments_tbl)
display(sizing_tbl)
al.plot_distribution_and_equity(art)

# %% [markdown]
# **Gate 4 Verdict — POSITIVE EXPECTANCY, HIGH CONCENTRATION & CLUSTERING:**
# - **Distributional shape:** Strongly non-normal (`Shapiro p = 0.0`, dollar skewness `+5.57`, Fisher excess kurtosis `+71.06`). Mean P&L (`+$21.43`, 95% bootstrap CI `[+$2.75, +$43.97]`, `t = 2.01`) is modestly positive, while median P&L is small (`+$4.44`).
# - **Tail concentration:** Top-3 winners contribute `$3,766.79` (`56.3%` of total P&L; ex-top-3 = `+$2,919.64`).
# - **Breadth & clustering (Sinclair Ch. 9):** Peak concurrent open positions reaches **`122` simultaneous trades** during peak Q3 earnings weeks across only `46` distinct entry dates — meaning trades are **not** independent draws, so raw `t`-stats and full Kelly (`0.175`) overstate true effective sample size.

# %% [markdown]
# ## Gate 5 — Bottom-Up Polygon Minute-Bar Trade Traces
#
# We reconstruct three representative trades directly from raw Polygon minute flatfiles (`stocks/minute_aggs` and `options/minute_aggs`) and inspect their daily Greek attribution:
# 1. **Top Pure-Print Winner (`RCL`)** — every entry and exit leg backed by observed market prints.
# 2. **Worst Loser (`BLK`)** — surface-priced loss on a high-priced underlying.
# 3. **Largest Headline Winner (`MELI`)** — illustrates how model-priced legs can dominate headline P&L when selected contracts do not trade.

# %%
for label, row in al.select_trace_candidates(art):
    print(f"\n=== {label}: {row['symbol']} (entry={row['entry_time'].date()}, exit={row['exit_time'].date()}) ===")
    leg_tbl = al.inspect_and_plot_trade(row, art["strategy_kind"], label)
    display(leg_tbl)
    pa_tbl = al.trade_daily_attribution_df(row)
    if not pa_tbl.empty:
        display(pa_tbl)

# %% [markdown]
# ## Summary & Open Design Decisions
#
# 1. **Fixes verified:** Expired-option crashes (`191 -> 0`), IV interpolation exit failures (`6 -> 0`), static calendar arbitrage on modeled exits (`1 -> 0`), and missing daily attribution (`0 -> 312/312`) are all resolved.
# 2. **Remaining structural caveats (requiring explicit policy decisions):**
#    - **Hedging trigger (`ADR-0006`):** `strategy = "gamma"` with `delta_drift = 0.10` never fires on pre-earnings calendars (`max = 0.0936`).
#    - **Entry liquidity gate:** `87.5%` of total P&L comes from trades with at least one model-surface leg (`MELI` alone is `+$2,281` with sparse prints). Adding an optional `require_entry_prints` filter would separate tradable edge from surface-model artifacts.
#    - **0-DTE exit guard (`Sinclair Ch. 12`):** `65` trades exit 5 minutes before short-leg expiration; adding a configurable `min_exit_dte >= 1` would eliminate expiration-day pin risk.
