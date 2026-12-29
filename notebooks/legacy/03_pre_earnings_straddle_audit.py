# %% [markdown]
# # 03 — Pre-Earnings ATM Long Straddle Audit
#
# **Strategy:** Long ATM Straddle (`7 -> 2` days before earnings, unhedged baseline)  
# **Sample:** Q3 2025 (`2025-07-01` to `2025-09-30`), `$10B+` market cap (`903` earnings opportunities)  
# **Artifact:** `results/post-refactor-baseline-2026-11-28/runs/pre-straddle.json`
#
# > **Economic Hypothesis (Sinclair Ch. 11 & 12, Taleb *Dynamic Hedging*):** Buying an ATM straddle before earnings bets that pre-announcement IV expansion plus realized spot movement (long vega + long gamma) will outpace daily theta decay. Classic practitioner evidence (Sinclair Ch. 11) warns that **unhedged long straddles suffer a steep negative median return and positive skewness** — frequent small theta losses punctuated by rare large directional winners.

# %%
import sys
from pathlib import Path
from IPython.display import display

sys.path.insert(0, str(Path.cwd()))
import audit_lib as al

al.configure_style()
RUN_DIR = Path("../../results/post-refactor-baseline-2026-11-28/runs")
art = al.load_run_artifact(RUN_DIR / "pre-straddle.json")
print(f"Loaded pre-straddle: {len(art['trades'])} trades / {art['total_opportunities']} opportunities")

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
# **Gate 1 Verdict — PASS:** Highest conversion of all 4 strategies (`461 / 903`, `51.1%`), `0 FATAL`, `0 ERROR`, `0` IV interpolation failures. All `12` exit-phase drops are genuine missing Polygon option bars within 30 minutes of `19:55 UTC`.

# %% [markdown]
# ## Gate 2 — Fill Provenance, Model Reliance, No-Arbitrage & Pin Risk

# %%
prov_tbl, split_tbl, sanity_tbl = al.gate2_provenance_and_integrity(art)
display(prov_tbl)
display(split_tbl)
display(sanity_tbl)
al.plot_provenance_and_splits(art)

# %% [markdown]
# **Gate 2 Verdict — INTEGRITY PASS, SEVERE PURE-PRINT DETERIORATION:**
# - **Static bounds & look-ahead PASS:** `0` negative exit credits, `0` losses exceeding debit paid, `0` look-ahead exits, `0` tiny debits (`<$25`).
# - **Pure-print vs. model-priced reality check:** The `53` pure-print trades (`11.5%`) perform **dramatically worse** than surface-priced trades: **`-$6,320.00` total (`-$119.25`/trade, `-14.16%` median return, `20.8%` win rate!!)** versus `-$7.30`/trade (`44.5%` WR) on surface-priced trades. Surface interpolation appears to flatter long straddles by over-marking exit IV (`25` trades show exit IV `> 200%`).
# - **0-DTE expiration-day exits (`73` trades, `15.8%`):** Generate `+$2,380.76` mean-positive (`+$32.61`/trade) despite a `-21.15%` median return — pure expiration-day lottery convexity (Sinclair Ch. 12).

# %% [markdown]
# ## Gate 3 — Accounting, Greeks, Attribution & Pre-Earnings IV Expansion

# %%
acct_tbl, attr_tbl, iv_rv_tbl = al.gate3_accounting_hedging_attribution(art)
display(acct_tbl)
display(attr_tbl)
display(iv_rv_tbl)
al.plot_attribution_and_vol(art)

# %% [markdown]
# **Gate 3 Verdict — THETA BLEED VS. SURFACE IV JUMP:**
# - **Accounting PASS:** `Max |engine_pnl - reconstructed_pnl| = $0.00`.
# - **Single-step attribution warning:** Because this baseline ran unhedged (`--attribution` off), only single-step entry-Greek Taylor approximation is available. Notice how `Single-Step Vega (+$420k)` and `Unexplained (-$350k)` cancel wildly because mean exit IV jumps from `47.37%` to `86.25%` (`+38.62` vol pts, inflated by short-DTE / 0-DTE expiries approaching earnings), while `Single-Step Theta (-$152k)` severely dominates `Gamma (+$68k)` — leaving realized P&L at **`-$14,695.95`**.
# - **Gamma exposure:** Unlike calendars (`max delta_drift_1pct = 0.094`), straddles carry genuine gamma (`max = 0.354`, dollar gamma up to `$2,024` per 1% move) — making delta hedging meaningful if tested in future experiments.

# %% [markdown]
# ## Gate 4 — Return Distribution, Moments, Kelly Sizing & Portfolio Clustering

# %%
moments_tbl, sizing_tbl = al.gate4_distribution_and_sizing(art)
display(moments_tbl)
display(sizing_tbl)
al.plot_distribution_and_equity(art)

# %% [markdown]
# **Gate 4 Verdict — CLASSIC LOTTERY PAYOFF WITH NEGATIVE EXPECTANCY:**
# - **Text-book long-gamma skewness (Sinclair Ch. 11):** Return skewness is `+2.19` (dollar skewness `+5.19`), excess kurtosis `+12.97` (dollar `+116.53`), win rate only `38.2%`, median return `-5.09%`.
# - **Negative expectancy & negative Kelly:** Total P&L **`-$14,695.95`** (`-$31.88`/trade, `-1.23%` mean return, PF `0.80`, max drawdown `-$33,518`, **Full Kelly `-0.088` -> zero allocation**).
# - **Extreme tail dependence:** Top-3 winners alone (`+$16,066`, led by model-priced `AZO +$11,829`) offset an ex-top-3 loss of **`-$30,762.40`**.
# - **Massive clustering:** Peak `178` concurrent open positions across `50` entry dates.

# %% [markdown]
# ## Gate 5 — Bottom-Up Polygon Minute-Bar Trade Traces
#
# We trace:
# 1. **Top Pure-Print Winner (`MSTR`)** — clean volatile-stock directional move on observed prints.
# 2. **Worst Loser (`MELI`)** — `-$5,710` loss (`-59.6%`) on a high-dollar sparse-print straddle.
# 3. **Largest Headline Winner (`AZO`)** — `+$11,829` (`+128%`) single trade dominating portfolio P&L on sparse/model-priced legs.

# %%
for label, row in al.select_trace_candidates(art):
    print(f"\n=== {label}: {row['symbol']} (entry={row['entry_time'].date()}, exit={row['exit_time'].date()}) ===")
    leg_tbl = al.inspect_and_plot_trade(row, art["strategy_kind"], label)
    display(leg_tbl)

# %% [markdown]
# ## Summary & Strategy Verdict
#
# - **Engine health:** Clean (`0 FATAL`, `0 ERROR`, `0` IV interpolation failures, `0` arbitrage violations).
# - **Strategy verdict (methodologically honest):** Unhedged pre-earnings long ATM straddles have **negative expectancy (`-$14,696`, PF `0.80`, negative Kelly `-0.088`)**, and are even worse on pure real prints (`20.8%` WR, `-$119`/trade). Pre-earnings IV expansion does **not** overcome theta decay in Q3 2025. Without an explicit vol-cheapness filter (e.g., low IV rank / high historical pre-earnings move) or delta hedging, this strategy is negative-edge.
