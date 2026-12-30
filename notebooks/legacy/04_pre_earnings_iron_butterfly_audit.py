# %% [markdown]
# # 04 — Pre-Earnings Short Iron Butterfly Audit
#
# **Strategy:** Short ATM Iron Butterfly (`7 -> 2` days before earnings, `--wing-width 10`, unhedged baseline)  
# **Sample:** Q3 2025 (`2025-07-01` to `2025-09-30`), `$10B+` market cap (`903` earnings opportunities)  
# **Artifact:** `results/post-refactor-baseline-2026-11-28/runs/pre-iron-butterfly.json`
#
# > **Economic Hypothesis (Sinclair Ch. 3, 9, 11–12 & Baird *Option Market Making*):** Shorting the ATM straddle while buying `+$10 / -$10` protective wings caps tail risk while harvesting pre-earnings theta. However, **4-leg spreads amplify microstructure friction** (asynchronous minute-bar fills across 4 contracts) and **short-gamma negative skewness** means small steady wins can be wiped out by rapid directional moves.

# %%
import sys
from pathlib import Path
from IPython.display import display

sys.path.insert(0, str(Path.cwd()))
import audit_lib as al

al.configure_style()
RUN_DIR = Path("../../results/post-refactor-baseline-2026-11-28/runs")
art = al.load_run_artifact(RUN_DIR / "pre-iron-butterfly.json")
print(f"Loaded pre-iron-butterfly: {len(art['trades'])} trades / {art['total_opportunities']} opportunities")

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
# **Gate 1 Verdict — PASS (High Selection Attrition Expected):** `203 / 903` trades completed (`22.5%` conversion), `0 FATAL`, `0 ERROR`, `0` IV interpolation failures, and only `1` exit pricing drop. High `SELECTION_FAILED` (`362`, `40.1%`) reflects the strict requirement of finding liquid/valid strikes for all 4 legs around `--wing-width 10`.

# %% [markdown]
# ## Gate 2 — Fill Provenance, Asymmetric Wings & Multi-Leg Asynchronous Print Violations
#
# During this audit we uncovered and fixed a Rust settlement bug in `cs-position/src/settlement/iron_butterfly_impl.rs`: previously `max_loss` only measured the **upper wing** (`long_call - short_call`), producing *negative* `max_loss` on asymmetric snapped wings (`NOW`, `RBRK`, `PGR`). After fixing `max_loss` to use `upper_wing.max(lower_wing)` floored at `0`, Gate 2 reveals a **deeper market-microstructure finding** on 4-leg spreads.

# %%
prov_tbl, split_tbl, sanity_tbl = al.gate2_provenance_and_integrity(art)
display(prov_tbl)
display(split_tbl)
display(sanity_tbl)
al.plot_provenance_and_splits(art)

# %% [markdown]
# **Gate 2 Verdict — CRITICAL 4-LEG MICROSTRUCTURE WARNING:**
# - **Extreme 4-leg print scarcity:** Only `12 / 203` trades (`5.9%`) have real Polygon prints on all 8 leg-timestamps (`4` entry + `4` exit). `86.7%` of trades rely on at least one model-surface leg.
# - **Asymmetric wing snapping (`125 / 203` trades, `61.6%`):** Fixed `--wing-width 10` frequently snaps unevenly onto the listed strike grid (making the Fix 6 `upper_wing.max(lower_wing)` calculation essential).
# - **Asynchronous 4-leg print arbitrage violations (`5` trades with `max_loss == 0`, `5` with `loss > max_loss`):** Even on `4/4` real-print entries (e.g., `COIN` `$415` stock with `$10` wings collecting a `$12.08` synthetic credit, or `COST` collecting `$11.32` on `$10` wings), summing independent Polygon minute-bar closes taken at slightly different minutes within the 30-minute window while the underlying moves produces **impossible credits exceeding the wing width** (`credit > $1,000`) and exit debits exceeding `$1,000` (`MSTR` exit `$1,038`). Per Baird (*Option Market Making*) and Sinclair (Ch. 3), multi-leg backtests without synchronous NBBO quotes or a package static-arbitrage filter (`0 <= spread_value <= wing_width`) cannot trust 4-leg trade prints on high-beta stocks.
# - **0-DTE exits (`49` trades, `24.1%`)** and **extreme exit IV `> 200%` (`30` trades)** further contaminate exit marks.

# %% [markdown]
# ## Gate 3 — Accounting, Greeks & Attribution

# %%
acct_tbl, attr_tbl, iv_rv_tbl = al.gate3_accounting_hedging_attribution(art)
display(acct_tbl)
display(attr_tbl)
display(iv_rv_tbl)
al.plot_attribution_and_vol(art)

# %% [markdown]
# **Gate 3 Verdict — THETA HARVESTED, GAMMA + PRE-EARNINGS VEGA LOST:**
# - **Accounting PASS:** `Max |engine_pnl - reconstructed_pnl| = $0.00`.
# - **Economic drivers:** Short iron butterflies are short gamma (`-$14,797` single-step) and long theta (`+$20,967`), while pre-earnings IV expansion (`54.44% -> 124.77%`, `+70.32` vol pts on short-dated wings/center) creates noisy single-step vega/unexplained swings (`+$161k` vs `-$173k`). Net realized P&L is **`-$2,311.16` (`-$11.39`/trade)**.

# %% [markdown]
# ## Gate 4 — Dual-Basis Return Moments (Credit vs. Max Loss), Kelly & Clustering
#
# Because a short iron butterfly's credit can be tiny relative to its wing width (e.g., `MELI` losing `-1437.8%` on a tiny credit!), **return on credit received** is wildly skewed (`-10.22`). We report **both Return on Credit (%) and Return on Max Loss (%)** alongside dollar P&L.

# %%
moments_tbl, sizing_tbl = al.gate4_distribution_and_sizing(art)
display(moments_tbl)
display(sizing_tbl)
al.plot_distribution_and_equity(art)

# %% [markdown]
# **Gate 4 Verdict — NEGATIVE EXPECTANCY & NEGATIVE DOLLAR SKEW:**
# - **Credit vs. Max-Loss basis:** On a proper **capital-at-risk (`max_loss`) basis** (`n = 198` trades with `max_loss > 0`), mean return is `-1.75%` (`std 58.64%`, `t = -0.42`), far more sensible than the distorted `-21.37%` (`skew -10.22`) credit basis.
# - **Short-vol asymmetry:** Win rate is `52.7%` (median P&L `+$5.55`), yet average loser (`-$178.70`) outweighs average winner (`+$138.73`), yielding dollar skewness `-0.62`, total P&L **`-$2,311.16`** (95% CI `[-$45.12, +$20.77]`, PF `0.87`), max drawdown `-$5,270`, and **negative Full Kelly (`-0.055`)**.
# - **Clustering:** Up to `74` concurrent open positions across `42` entry dates.

# %% [markdown]
# ## Gate 5 — Bottom-Up Polygon Minute-Bar Trade Traces
#
# We reconstruct:
# 1. **Top Pure-Print Winner (`BA`)** — one of the rare `12` trades where all 4 legs had real prints at both entry and exit.
# 2. **Worst Loser (`MELI`)** — `-$1,131` loss (`-1438%` of credit) on a `$2,395` stock where `$10` wings are only `0.4%` wide!
# 3. **Largest Headline Winner (`BLK`)** — `$1,065` stock with model-priced legs (`+$780`).

# %%
for label, row in al.select_trace_candidates(art):
    print(f"\n=== {label}: {row['symbol']} (entry={row['entry_time'].date()}, exit={row['exit_time'].date()}) ===")
    leg_tbl = al.inspect_and_plot_trade(row, art["strategy_kind"], label)
    display(leg_tbl)

# %% [markdown]
# ## Summary & Strategy Verdict
#
# - **Engine health:** `0 FATAL`, `0 ERROR`, `0` IV interpolation failures, and Fix 6 eliminated negative `max_loss` on asymmetric snapped wings (`125 / 203` trades).
# - **Two structural design lessons surfaced by this audit:**
#   1. **Fixed dollar `--wing-width 10` does not scale across stock prices:** On a `$2,395` stock (`MELI`) or `$1,065` stock (`BLK`), `$10` wings are `<1%` wide — effectively turning the iron butterfly into a noisy digital bet with extreme credit-return distortion (`-1438%`). Wing width should be percentage- or delta-based (e.g. `5%` or `25-delta` wings).
#   2. **Asynchronous 4-leg prints violate butterfly bounds:** Without synchronous multi-leg quotes or a static butterfly bound check (`0 <= spread_price <= wing_width`), high-beta stocks (`COIN`, `COST`, `MSTR`) produce `entry_credit > wing_width` (`max_loss = 0`) even on 4/4 real prints.
# - **Strategy verdict:** Negative expectancy (`-$2,311`, PF `0.87`, negative Kelly `-0.055`) with only `5.9%` pure-print coverage; not tradable in current fixed-`$10`-wing form.
