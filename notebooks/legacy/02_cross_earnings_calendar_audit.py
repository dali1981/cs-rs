# %% [markdown]
# # 02 — Cross-Earnings ATM Calendar Spread Audit
#
# **Strategy:** Long ATM Call Calendar Spread across earnings (`-1 -> +1` trading days around announcement, `configs/reference.toml`)  
# **Sample:** Q3 2025 (`2025-07-01` to `2025-09-30`), `$10B+` market cap (`900` earnings opportunities)  
# **Artifact:** `results/post-refactor-baseline-2026-11-28/runs/cross-calendar.json`
#
# > **Economic Hypothesis (Sinclair Ch. 11 & 13, Gatheral Ch. 3):** Selling the front expiry across the earnings announcement captures severe front-month IV crush while holding the back expiry as a hedge. The core risk is **earnings-gap gamma**: if the stock gaps far from the strike, the front-month short loses its remaining time value *and* the back-month long collapses toward intrinsic value, causing the calendar spread to implode.

# %%
import sys
from pathlib import Path
from IPython.display import display

sys.path.insert(0, str(Path.cwd()))
import audit_lib as al

al.configure_style()
RUN_DIR = Path("../../results/post-refactor-baseline-2026-11-28/runs")
art = al.load_run_artifact(RUN_DIR / "cross-calendar.json")
print(f"Loaded cross-calendar: {len(art['trades'])} trades / {art['total_opportunities']} opportunities")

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
# **Gate 1 Verdict — PASS:** `322 / 900` trades completed (`35.8%` conversion), `0` `FATAL`, `0` `ERROR`, `0` IV interpolation failures. Only `2` exit-phase pricing drops and `2` hedge failures occurred across the full quarter.

# %% [markdown]
# ## Gate 2 — Fill Provenance, Model Reliance, No-Arbitrage & Pin Risk

# %%
prov_tbl, split_tbl, sanity_tbl = al.gate2_provenance_and_integrity(art)
display(prov_tbl)
display(split_tbl)
display(sanity_tbl)
al.plot_provenance_and_splits(art)

# %% [markdown]
# **Gate 2 Verdict — HONEST MICROSTRUCTURE FINDINGS:**
# - **Zero 0-DTE exits & zero look-ahead:** Unlike pre-earnings (`65` 0-DTE exits), cross-earnings cleanly avoids expiration-day exits (`0 / 322`).
# - **Two real-print static arbitrage inversions (`PLTR`, `HL`):** After huge post-earnings spot gaps (`PLTR +13.7%`, `HL +21.4%`), both legs went deep ITM and traded on **2/2 real Polygon prints** at slightly different minutes, yielding negative exit spread values (`-$42` and `-$6`). Because our calendar no-arbitrage guard intentionally protects observed market prints (only clamping model/surface exits), these two asynchronous-print inversions are surfaced transparently rather than hidden.
# - **Pure-print vs. model-priced:** The `53` pure-print trades (`16.5%`) are essentially breakeven (`+$7.00` total, `$0.13`/trade, `58.5%` WR), while the `248` trades with a surface leg lose `-$1,810.83` (`-$7.30`/trade, `46.0%` WR).
# - **Tiny-debit distortion (`37` trades `< $25`):** Small entry debits inflate simple percentage returns (`+28.85%` mean return despite negative dollar P&L of `-$3.61`/trade!).

# %% [markdown]
# ## Gate 3 — Accounting, Hedging Activity, Attribution & Event IV Crush

# %%
acct_tbl, attr_tbl, iv_rv_tbl = al.gate3_accounting_hedging_attribution(art)
display(acct_tbl)
display(attr_tbl)
display(iv_rv_tbl)
al.plot_attribution_and_vol(art)

# %% [markdown]
# **Gate 3 Verdict — TEXTBOOK EARNINGS-GAP GAMMA VS. IV CRUSH:**
# - **Accounting PASS:** `Max |engine_pnl - reconstructed_pnl| = $0.00`.
# - **Hedging fired on `1 / 322` trades (`URI`):** Only `URI` exceeded the ADR-0006 `delta_drift = 0.10` threshold (`max = 0.10723`), executing `19` rehedges that earned **`+$4,023.98`** hedge P&L (`$2.82` cost) against `-$2,047.95` option P&L (`+$1,973.22` net). Without that single hedged trade, total cross-earnings option P&L is **`-$5,183.68` (`-$16.10`/trade)**.
# - **Front-month IV crush vs. gap gamma:** Short-leg IV crushed by **`-15.45` vol pts** on average (`64.35% -> 48.73%`), and raw theta contributed `+$25,362`. However, earnings-gap gamma (`-$28,596`) completely overwhelmed theta and IV-crush gains. Meanwhile, Sinclair Ch. 13 weighted vega averaged `-$0.27/vol pt` (near zero despite `+$8.64` raw net vega).

# %% [markdown]
# ## Gate 4 — Return Distribution, Moments, Kelly Sizing & Portfolio Clustering

# %%
moments_tbl, sizing_tbl = al.gate4_distribution_and_sizing(art)
display(moments_tbl)
display(sizing_tbl)
al.plot_distribution_and_equity(art)

# %% [markdown]
# **Gate 4 Verdict — NO RELIABLE EDGE (NEGATIVE DOLLAR EXPECTANCY):**
# - **Percentage-vs-dollar paradox:** Simple mean `%` return looks deceptively positive (`+28.85%`, `t = 2.28`) **solely because of tiny entry debits** (`37` spreads `< $25`, creating `+7.50` skew and `+67.03` excess kurtosis, e.g. `ACN +1471%` on a `$14` debit). In dollars, expectancy is **negative (`-$3.61`/trade, 95% CI `[-$27.89, +$23.21]`, `t = -0.27`, PF `0.93`, total `-$1,162.52`)**.
# - **Extreme winner dependence:** Top-3 winners (`+$5,497`, led by model-priced `MELI` and hedged `URI`) mask an ex-top-3 loss of **`-$6,659.39`**.
# - **Clustering:** Up to `78` concurrent open positions across `48` entry dates.

# %% [markdown]
# ## Gate 5 — Bottom-Up Polygon Minute-Bar Trade Traces
#
# We inspect:
# 1. **Top Pure-Print Winner (`ACN`)** — shows how a tiny `$14` entry debit generates `+1471%` return on `+$206` profit.
# 2. **Worst Loser (`SNPS`)** — severe post-earnings gap destroying a `$600`-strike calendar.
# 3. **Largest Headline Winner (`MELI`)** — high-priced, sparse-print underlying dominated by surface marks.

# %%
for label, row in al.select_trace_candidates(art):
    print(f"\n=== {label}: {row['symbol']} (entry={row['entry_time'].date()}, exit={row['exit_time'].date()}) ===")
    leg_tbl = al.inspect_and_plot_trade(row, art["strategy_kind"], label)
    display(leg_tbl)

# %% [markdown]
# ## Summary & Strategy Verdict
#
# - **Engine health:** Clean (`0 FATAL`, `0 ERROR`, `0` IV interpolation failures).
# - **Strategy verdict (methodologically honest):** Unfiltered cross-earnings ATM calendars have **negative dollar expectancy (`-$1,162.52`, PF `0.93`, `t = -0.27`)** — and `-$5,183.68` before `URI`'s lone active hedge. Headline `%` return (`+28.85%`) is a tiny-denominator artifact (`37` debits `< $25`). Any further research on cross-earnings calendars should enforce minimum debit / liquidity filters and active delta hedging (not the inactive `0.10` gamma-drift rule).
