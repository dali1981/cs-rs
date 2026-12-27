# %% [markdown]
# # Strategy Reliability Audit: Pre-Earnings ATM Calendar (Q3 2025)
#
# **Baseline:** `results/post-refactor-baseline-2026-11-28/runs/pre-calendar.json`  
# **Strategy:** Pre-Earnings Calendar Spread (`7 -> 2` trading days before earnings, ATM call, `configs/reference.toml`, `--min-market-cap 10B`, `--attribution`)  
# **Purpose:** Pilot notebook establishing a concrete, repeatable definition of **backtest reliability** before auditing the remaining baseline strategies.
#
# ### Structure of This Audit
# 1. **Provenance & Opportunity Funnel** — exact config, drop reasons, and log-level fatal errors.
# 2. **Reliability Scorecard** — quantitative checks on fill provenance (`print` vs `parity`/`surface`/`stale`), exit look-ahead, hedge & attribution activity, accounting sanity, tail concentration, and calendar clustering.
# 3. **Return Distribution & Moments** — mean, variance, standard deviation, skewness, **excess kurtosis (Fisher)** and **raw kurtosis (Pearson)** on both `%` returns and `$` P&L, plus bootstrap CIs and print-vs-modeled splits.
# 4. **Candidate Selection & Extreme Trades** — ranked winners, losers, and anomalous trades.
# 5. **Winning Trade Deep Trace** — why it was selected, duration, fill provenance, Greek attribution, and mark-to-market P&L shape reconstructed from raw Polygon minute flatfiles.
# 6. **Losing Trade Deep Trace** — identical end-to-end trace on a losing trade.
# 7. **Secondary Traces (Payoff Anomaly & Pure-Print Winner)** — separating genuine market behavior from surface-interpolation artifacts.
# 8. **Protocol Discussion** — open questions before templating across other strategies.

# %%
import json
from pathlib import Path

import matplotlib.dates as mdates
import matplotlib.pyplot as plt
import numpy as np
import pandas as pd
from scipy import stats

pd.set_option("display.max_columns", 40)
pd.set_option("display.max_colwidth", 180)
pd.set_option("display.width", 160)
pd.set_option("display.float_format", lambda x: f"{x:,.4f}")

plt.rcParams.update({
    "figure.dpi": 120,
    "axes.grid": True,
    "grid.alpha": 0.25,
    "axes.spines.top": False,
    "axes.spines.right": False,
    "font.size": 10,
})

# Resolve repository root whether launched from repo root or notebooks/
ROOT = Path.cwd()
if not (ROOT / "results").exists() and (ROOT.parent / "results").exists():
    ROOT = ROOT.parent

RUN_DIR = ROOT / "results/post-refactor-baseline-2026-11-28/runs"
RESULTS_JSON = RUN_DIR / "pre-calendar.json"
RUN_LOG = RUN_DIR / "pre-calendar.log"
FLATFILES_DIR = Path.home() / "polygon/data/flatfiles"

assert RESULTS_JSON.exists(), f"Missing {RESULTS_JSON}. Run results/post-refactor-baseline-2026-11-28/run.sh first."
print(f"Repo root:     {ROOT}")
print(f"Results JSON:  {RESULTS_JSON} ({RESULTS_JSON.stat().st_size / 1024:.1f} KB)")
print(f"Run log:       {RUN_LOG} (exists={RUN_LOG.exists()})")
print(f"Flatfiles dir: {FLATFILES_DIR} (exists={FLATFILES_DIR.exists()})")

# %% [markdown]
# ## 1. Load Backtest Output, Provenance & Opportunity Funnel

# %%
def to_float(val, default=np.nan):
    if val is None:
        return default
    try:
        return float(val)
    except (TypeError, ValueError):
        return default


with open(RESULTS_JSON) as f:
    payload = json.load(f)

run_config = payload.get("run_config", {})
total_opportunities = payload.get("total_opportunities", 0)
dropped_raw = payload.get("dropped_events", [])
trades_raw = payload.get("results", [])

print(f"Total opportunities: {total_opportunities}")
print(f"Trades entered:      {len(trades_raw)} ({len(trades_raw) / max(total_opportunities, 1) * 100:.1f}%)")
print(f"Events dropped:      {len(dropped_raw)} ({len(dropped_raw) / max(total_opportunities, 1) * 100:.1f}%)")

config_highlights = {
    "strategy": run_config.get("spread", run_config.get("strategy")),
    "timing": run_config.get("timing_strategy", run_config.get("timing")),
    "selection": run_config.get("selection"),
    "pricing": run_config.get("pricing"),
    "hedging": run_config.get("hedging"),
    "max_entry_iv": run_config.get("max_entry_iv"),
    "max_leg_iv": run_config.get("max_leg_iv"),
    "return_basis": run_config.get("return_basis", run_config.get("metrics")),
}
print("\nKey resolved run_config sections:")
for k, v in config_highlights.items():
    if v is not None:
        print(f"  {k}: {v}")

dropped_df = pd.DataFrame(dropped_raw)
if not dropped_df.empty:
    drop_summary = (
        dropped_df.groupby(["reason", "phase"], dropna=False)
        .size()
        .rename("count")
        .reset_index()
        .sort_values("count", ascending=False)
    )
    drop_summary["pct_of_opportunities"] = drop_summary["count"] / max(total_opportunities, 1) * 100.0
    display(drop_summary)

fatal_lines = []
error_lines = []
if RUN_LOG.exists():
    for line in RUN_LOG.read_text(errors="replace").splitlines():
        if "FATAL" in line:
            fatal_lines.append(line.strip())
        if "ERROR" in line:
            error_lines.append(line.strip())

print(f"\nLog scan: {len(error_lines)} ERROR lines ({len(fatal_lines)} FATAL lines)")
for sample in fatal_lines[:5]:
    print("  ", sample[:180])

# %%
# Flatten CalendarSpreadResult JSON into an analytical DataFrame.
# Note on units: CalendarSpreadResult stores short_entry_price, long_entry_price, entry_cost,
# short_exit_price, long_exit_price, exit_value, and pnl in CONTRACT DOLLARS (per-share * 100).
CONTRACT_MULT = 100.0

rows = []
for idx, t in enumerate(trades_raw):
    entry_ts = pd.Timestamp(t["entry_time"])
    exit_ts = pd.Timestamp(t["exit_time"])
    entry_surf_ts = pd.Timestamp(t["entry_surface_time"]) if t.get("entry_surface_time") else pd.NaT
    exit_surf_ts = pd.Timestamp(t["exit_surface_time"]) if t.get("exit_surface_time") else pd.NaT

    short_exp = pd.Timestamp(t["short_expiry"]).date()
    long_exp = pd.Timestamp(t["long_expiry"]).date()
    earn_date = pd.Timestamp(t["earnings_date"]).date() if t.get("earnings_date") else None

    entry_src = t.get("entry_leg_sources") or {}
    exit_src = t.get("exit_leg_sources") or {}
    hedge_pos = t.get("hedge_position") or {}
    hedges_list = hedge_pos.get("hedges") or []
    pos_attr = t.get("position_attribution") or {}
    daily_attr = pos_attr.get("daily") or []

    short_entry = to_float(t.get("short_entry_price"))
    long_entry = to_float(t.get("long_entry_price"))
    entry_cost = to_float(t.get("entry_cost"))
    short_exit = to_float(t.get("short_exit_price"))
    long_exit = to_float(t.get("long_exit_price"))
    exit_value = to_float(t.get("exit_value"))

    pnl = to_float(t.get("pnl"))
    pnl_per_contract = to_float(t.get("pnl_per_contract"))
    pnl_pct = to_float(t.get("pnl_pct"))
    hedge_pnl = to_float(t.get("hedge_pnl"), 0.0)
    total_pnl = to_float(t.get("total_pnl_with_hedge"), pnl)

    capital_dollars = entry_cost
    recomputed_ret_pct = (total_pnl / capital_dollars * 100.0) if capital_dollars and capital_dollars > 0 else np.nan

    spot_entry = to_float(t.get("spot_at_entry"))
    spot_exit = to_float(t.get("spot_at_exit"))
    spot_move_pct = (spot_exit / spot_entry - 1.0) * 100.0 if spot_entry and spot_entry > 0 else np.nan
    strike = to_float(t.get("strike"))

    entry_modeled = int(entry_src.get("parity", 0)) + int(entry_src.get("surface", 0)) + int(entry_src.get("stale", 0))
    exit_modeled = int(exit_src.get("parity", 0)) + int(exit_src.get("surface", 0)) + int(exit_src.get("stale", 0))

    rows.append({
        "trade_idx": idx,
        "symbol": t["symbol"],
        "earnings_date": earn_date,
        "earnings_time": t.get("earnings_time"),
        "option_type": t.get("option_type"),
        "strike": strike,
        "short_expiry": short_exp,
        "long_expiry": long_exp,
        "entry_time": entry_ts,
        "exit_time": exit_ts,
        "calendar_days": (exit_ts - entry_ts).total_seconds() / 86400.0,
        "short_dte_entry": (short_exp - entry_ts.date()).days,
        "long_dte_entry": (long_exp - entry_ts.date()).days,
        "short_dte_exit": (short_exp - exit_ts.date()).days,
        "spot_entry": spot_entry,
        "spot_exit": spot_exit,
        "spot_move_pct": spot_move_pct,
        "moneyness_pct": (strike / spot_entry - 1.0) * 100.0 if spot_entry else np.nan,
        "short_entry_sh": short_entry / CONTRACT_MULT,
        "long_entry_sh": long_entry / CONTRACT_MULT,
        "entry_cost": entry_cost,
        "entry_cost_sh": entry_cost / CONTRACT_MULT,
        "capital_dollars": capital_dollars,
        "short_exit_sh": short_exit / CONTRACT_MULT,
        "long_exit_sh": long_exit / CONTRACT_MULT,
        "exit_value": exit_value,
        "exit_value_sh": exit_value / CONTRACT_MULT,
        "pnl": pnl,
        "pnl_per_contract": pnl_per_contract,
        "hedge_pnl": hedge_pnl,
        "total_pnl": total_pnl,
        "pnl_pct": pnl_pct,
        "recomputed_ret_pct": recomputed_ret_pct,
        "iv_short_entry": to_float(t.get("iv_short_entry")),
        "iv_long_entry": to_float(t.get("iv_long_entry")),
        "iv_short_exit": to_float(t.get("iv_short_exit")),
        "iv_long_exit": to_float(t.get("iv_long_exit")),
        "iv_ratio_entry": to_float(t.get("iv_ratio_entry")),
        "delta_pnl": to_float(t.get("delta_pnl")),
        "gamma_pnl": to_float(t.get("gamma_pnl")),
        "theta_pnl": to_float(t.get("theta_pnl")),
        "vega_pnl": to_float(t.get("vega_pnl")),
        "unexplained_pnl": to_float(t.get("unexplained_pnl")),
        "entry_print_legs": int(entry_src.get("print", 0)),
        "entry_parity_legs": int(entry_src.get("parity", 0)),
        "entry_surface_legs": int(entry_src.get("surface", 0)),
        "entry_stale_legs": int(entry_src.get("stale", 0)),
        "exit_print_legs": int(exit_src.get("print", 0)),
        "exit_parity_legs": int(exit_src.get("parity", 0)),
        "exit_surface_legs": int(exit_src.get("surface", 0)),
        "exit_stale_legs": int(exit_src.get("stale", 0)),
        "all_print": (entry_modeled == 0) and (exit_modeled == 0),
        "any_surface": (int(entry_src.get("surface", 0)) + int(exit_src.get("surface", 0))) > 0,
        "entry_surface_lag_min": (entry_surf_ts - entry_ts).total_seconds() / 60.0 if pd.notna(entry_surf_ts) else np.nan,
        "exit_surface_lag_min": (exit_surf_ts - exit_ts).total_seconds() / 60.0 if pd.notna(exit_surf_ts) else np.nan,
        "exit_lookahead": bool(pd.notna(exit_surf_ts) and exit_surf_ts > exit_ts),
        "n_hedges": len(hedges_list),
        "n_daily_attr": len(daily_attr),
        "success": bool(t.get("success", True)),
    })

df = pd.DataFrame(rows)
df["entry_week"] = df["entry_time"].dt.tz_convert("America/New_York").dt.strftime("%Y-W%W")
df["pricing_bucket"] = np.where(
    df["all_print"],
    "All 4 legs Print",
    np.where(df["any_surface"], "Contains Surface leg", "Parity (no Surface)"),
)
print(f"Loaded {len(df)} trades. Success={df['success'].sum()}, Winners={(df['total_pnl'] > 0).sum()}, Losers={(df['total_pnl'] <= 0).sum()}")
df.head(5)[["symbol", "entry_time", "exit_time", "strike", "short_expiry", "long_expiry", "entry_cost_sh", "exit_value_sh", "pnl", "pnl_pct", "pricing_bucket"]]

# %% [markdown]
# ## 2. Defining Reliability: Pre-Flight Audit Scorecard
#
# Before looking at Sharpe or profit factor, we test the run against explicit, falsifiable reliability checks:
# - **Check 1 (Selection Attrition):** How much of the opportunity universe survives?
# - **Check 2 (Engine Log Integrity):** Are there `FATAL` or `ERROR` events during pricing/selection?
# - **Check 3 (Fill Provenance):** How many trades had all 4 legs priced from real option prints vs put-call parity or surface interpolation?
# - **Check 4 (Exit Forward Look-Ahead):** Under `fixed_window`, how often did `exit_surface_time > exit_time` (+30m forward lookup)?
# - **Check 5 (Hedging & Attribution Execution):** Config enables `hedging = true` (`gamma` / `delta_drift = 0.10`) and `--attribution`; did any trade hedge or record daily attribution?
# - **Check 6 (Payoff & Denominator Sanity):** Are there tiny entry debits (`< $0.25/sh = $25/contract`), negative exit values, or losses exceeding 100% of debit paid?
# - **Check 7 (Tail Concentration):** How much of total P&L depends on the top 1, 3, or 5 trades?
# - **Check 8 (Temporal Clustering):** Are trades spread evenly or bunched into a couple of earnings weeks?

# %%
n = len(df)
entry_rate = n / max(total_opportunities, 1)
all_print_pct = df["all_print"].mean() * 100.0
any_surface_pct = df["any_surface"].mean() * 100.0
exit_lookahead_n = int(df["exit_lookahead"].sum())
hedged_trades_n = int((df["n_hedges"] > 0).sum())
daily_attr_trades_n = int((df["n_daily_attr"] > 0).sum())
lost_gt_cap_n = int((df["total_pnl"] < -df["capital_dollars"]).sum())
tiny_debit_n = int((df["entry_cost_sh"] < 0.25).sum())
neg_exit_n = int((df["exit_value"] < 0).sum())
short_exp_before_exit_n = int((df["short_dte_exit"] < 0).sum())
acct_mismatch_max = (df["pnl_pct"] - df["recomputed_ret_pct"]).abs().max()

total_pnl_sum = df["total_pnl"].sum()
sorted_pnl = df["total_pnl"].sort_values(ascending=False).values
top1_share = sorted_pnl[:1].sum() / total_pnl_sum * 100.0 if total_pnl_sum != 0 else np.nan
top3_share = sorted_pnl[:3].sum() / total_pnl_sum * 100.0 if total_pnl_sum != 0 else np.nan
top5_share = sorted_pnl[:5].sum() / total_pnl_sum * 100.0 if total_pnl_sum != 0 else np.nan
ex_top5_pnl = sorted_pnl[5:].sum()

week_counts = df["entry_week"].value_counts()
top2_weeks_share = week_counts.head(2).sum() / n * 100.0 if n > 0 else np.nan

scorecard = pd.DataFrame([
    {
        "Check": "1. Opportunity survival",
        "Measured": f"{n}/{total_opportunities} ({entry_rate*100:.1f}% entered; {len(dropped_raw)} dropped)",
        "Status": "WARN" if entry_rate < 0.30 else "PASS",
        "Why it matters": "84% attrition means results reflect only a surviving subset, not the full $10B universe.",
    },
    {
        "Check": "2. Engine FATAL log errors",
        "Measured": f"{len(fatal_lines)} FATAL / {len(error_lines)} ERROR lines",
        "Status": "FAIL" if len(fatal_lines) > 0 else "PASS",
        "Why it matters": "Expired-option pricing bug drops ~22% of events at exit (PRICING_FAILED).",
    },
    {
        "Check": "3. Fill provenance (all 4 legs Print)",
        "Measured": f"{df['all_print'].sum()}/{n} ({all_print_pct:.1f}%) pure print; {df['any_surface'].sum()} ({any_surface_pct:.1f}%) use Surface",
        "Status": "FAIL" if all_print_pct < 50 else ("WARN" if all_print_pct < 80 else "PASS"),
        "Why it matters": "Surface/parity legs are model-priced, not executable market prints.",
    },
    {
        "Check": "4. Exit forward look-ahead (+30m)",
        "Measured": f"{exit_lookahead_n}/{n} trades ({exit_lookahead_n/max(n,1)*100:.1f}%)",
        "Status": "WARN" if exit_lookahead_n > 0 else "PASS",
        "Why it matters": "Fixed-window policy can peek +30m forward at exit when the chain is empty.",
    },
    {
        "Check": "5. Hedging & daily attribution active",
        "Measured": f"{hedged_trades_n}/{n} hedged (Hedge P&L=${df['hedge_pnl'].sum():,.2f}); {daily_attr_trades_n}/{n} have daily attribution",
        "Status": "WARN" if (hedged_trades_n == 0 or daily_attr_trades_n == 0) else "PASS",
        "Why it matters": "Run was configured as hedged + --attribution, yet neither triggered on any trade.",
    },
    {
        "Check": "6. Payoff & denominator sanity",
        "Measured": f"{lost_gt_cap_n} lost >100% cap; {neg_exit_n} neg exit_value; {tiny_debit_n} entry_cost < $0.25/sh",
        "Status": "FAIL" if (lost_gt_cap_n > 0 or neg_exit_n > 0 or short_exp_before_exit_n > 0) else ("WARN" if tiny_debit_n > 0 else "PASS"),
        "Why it matters": "Debit calendar cannot be worth <$0; tiny debits amplify % returns and kurtosis.",
    },
    {
        "Check": "7. Top-trade P&L concentration",
        "Measured": f"Top1={top1_share:.1f}%, Top3={top3_share:.1f}%, Top5={top5_share:.1f}% (Ex-Top5=${ex_top5_pnl:,.2f})",
        "Status": "WARN" if top5_share > 50 else "PASS",
        "Why it matters": "If a handful of outlier trades drive total P&L, Sharpe is unstable.",
    },
    {
        "Check": "8. Temporal / earnings-week clustering",
        "Measured": f"Top 2 weeks hold {top2_weeks_share:.1f}% of all trades ({week_counts.iloc[0]} max in {week_counts.index[0]})",
        "Status": "WARN" if top2_weeks_share > 40 else "PASS",
        "Why it matters": "Simultaneous trades in one earnings week share regime -> effective N << 144.",
    },
])
display(scorecard)
print(f"Max |pnl_pct - recomputed_ret_pct|: {acct_mismatch_max:.4f} pp")

anomalies = df[(df["total_pnl"] < -df["capital_dollars"]) | (df["exit_value"] < 0) | (df["entry_cost_sh"] < 0.25)]
if not anomalies.empty:
    print(f"\nPayoff / tiny-debit anomalies ({len(anomalies)} trades):")
    display(anomalies[["trade_idx", "symbol", "entry_time", "exit_time", "strike", "short_entry_sh", "long_entry_sh", "entry_cost_sh", "short_exit_sh", "long_exit_sh", "exit_value_sh", "pnl", "pnl_pct", "pricing_bucket"]])

# %% [markdown]
# ### Leg Pricing Provenance Breakdown
# Let's see how each leg (2 at entry, 2 at exit = 4 legs per trade) was priced, and whether modeled legs behave differently from actual prints.

# %%
leg_counts = pd.DataFrame({
    "Entry Legs": [
        df["entry_print_legs"].sum(),
        df["entry_parity_legs"].sum(),
        df["entry_surface_legs"].sum(),
        df["entry_stale_legs"].sum(),
    ],
    "Exit Legs": [
        df["exit_print_legs"].sum(),
        df["exit_parity_legs"].sum(),
        df["exit_surface_legs"].sum(),
        df["exit_stale_legs"].sum(),
    ],
}, index=["Print", "Parity", "Surface", "StalePrint"])
leg_counts["Entry %"] = leg_counts["Entry Legs"] / leg_counts["Entry Legs"].sum() * 100.0
leg_counts["Exit %"] = leg_counts["Exit Legs"] / leg_counts["Exit Legs"].sum() * 100.0
display(leg_counts)

bucket_stats = (
    df.groupby("pricing_bucket")
    .agg(
        trades=("total_pnl", "count"),
        win_rate_pct=("total_pnl", lambda s: (s > 0).mean() * 100.0),
        total_pnl=("total_pnl", "sum"),
        pnl_share_pct=("total_pnl", lambda s: s.sum() / df["total_pnl"].sum() * 100.0),
        mean_pnl=("total_pnl", "mean"),
        mean_ret_pct=("pnl_pct", "mean"),
        median_ret_pct=("pnl_pct", "median"),
        std_ret_pct=("pnl_pct", "std"),
    )
    .sort_values("trades", ascending=False)
)
print("\nPerformance split by pricing provenance:")
display(bucket_stats)

# %% [markdown]
# ## 3. Distribution of Trade Returns & Statistical Moments
#
# We compute the first four moments on **percentage return (`pnl_pct`, in % and decimal)** and **dollar P&L (`total_pnl`, in $)**, split by All Trades vs **All-Print Only** vs **Has Modeled Leg**:
# - **Mean** (1st raw moment)
# - **Variance** (2nd central moment, sample `ddof=1`, plus std dev)
# - **Skewness** (3rd standardized moment, bias-corrected)
# - **Excess Kurtosis (Fisher, normal = 0)** and **Raw Kurtosis (Pearson, normal = 3)**
#
# We also compute 10,000-draw bootstrap 95% CIs on the mean and formal normality tests (Jarque-Bera and Shapiro-Wilk).

# %%
def compute_moments(series: pd.Series, label: str, n_boot: int = 10000, seed: int = 42) -> dict:
    x = series.dropna().to_numpy(dtype=float)
    n_obs = len(x)
    rng = np.random.default_rng(seed)
    boot_means = rng.choice(x, size=(n_boot, n_obs), replace=True).mean(axis=1)
    ci_lo, ci_hi = np.percentile(boot_means, [2.5, 97.5])
    jb_stat, jb_p = stats.jarque_bera(x)
    sw_stat, sw_p = stats.shapiro(x) if n_obs <= 5000 else (np.nan, np.nan)
    excess_kurt = float(stats.kurtosis(x, fisher=True, bias=False))
    return {
        "Series": label,
        "N": n_obs,
        "Mean": float(np.mean(x)),
        "Median": float(np.median(x)),
        "Variance (ddof=1)": float(np.var(x, ddof=1)),
        "Std Dev (ddof=1)": float(np.std(x, ddof=1)),
        "Skewness": float(stats.skew(x, bias=False)),
        "Excess Kurtosis (Fisher)": excess_kurt,
        "Raw Kurtosis (Pearson)": excess_kurt + 3.0,
        "Min": float(np.min(x)),
        "P05": float(np.percentile(x, 5)),
        "P25": float(np.percentile(x, 25)),
        "P75": float(np.percentile(x, 75)),
        "P95": float(np.percentile(x, 95)),
        "Max": float(np.max(x)),
        "Boot 95% CI Lo": float(ci_lo),
        "Boot 95% CI Hi": float(ci_hi),
        "JB p-val": float(jb_p),
        "Shapiro p-val": float(sw_p),
    }


moments_list = [
    compute_moments(df["pnl_pct"], "Return % (All)"),
    compute_moments(df["pnl_pct"] / 100.0, "Return dec (All)"),
    compute_moments(df["total_pnl"], "Dollar P&L $ (All)"),
]
if df["all_print"].sum() >= 10:
    moments_list.append(compute_moments(df.loc[df["all_print"], "pnl_pct"], "Return % (All-Print)"))
if (~df["all_print"]).sum() >= 10:
    moments_list.append(compute_moments(df.loc[~df["all_print"], "pnl_pct"], "Return % (Modeled Leg)"))

moments_df = pd.DataFrame(moments_list).set_index("Series")
display(moments_df.T)

# %%
fig, axes = plt.subplots(2, 2, figsize=(14, 9.5))

# Panel 1: Return % histogram + Normal overlay
ax = axes[0, 0]
ret = df["pnl_pct"].dropna()
mu, sd = ret.mean(), ret.std(ddof=1)
med = ret.median()
ax.hist(ret, bins=35, density=True, alpha=0.65, color="#2b6cb0", edgecolor="white", label="Observed returns")
xs = np.linspace(ret.min(), ret.max(), 300)
ax.plot(xs, stats.norm.pdf(xs, mu, sd), "r--", lw=1.8, label=f"Normal($\\mu$={mu:.1f}%, $\\sigma$={sd:.1f}%)")
ax.axvline(mu, color="#c53030", lw=1.5, ls="-", label=f"Mean: {mu:.1f}%")
ax.axvline(med, color="#2f855a", lw=1.5, ls=":", label=f"Median: {med:.1f}%")
ax.axvline(0, color="black", lw=0.9, alpha=0.6)
ax.set_title(f"Trade Return (%) Distribution (N={len(ret)}, Excess Kurt={stats.kurtosis(ret, bias=False):.2f})")
ax.set_xlabel("Trade Return (%)")
ax.set_ylabel("Density")
ax.legend(fontsize=8.5)

# Panel 2: Q-Q Plot against Normal
ax = axes[0, 1]
(osm, osr), (slope, intercept, r) = stats.probplot(ret, dist="norm")
ax.scatter(osm, osr, s=22, alpha=0.75, color="#2b6cb0")
ax.plot(osm, slope * osm + intercept, "r--", lw=1.5, label=f"Normal line (R={r:.3f})")
ax.set_title("Normal Q-Q Plot of Trade Returns (%)")
ax.set_xlabel("Theoretical Normal Quantiles")
ax.set_ylabel("Observed Return (%)")
ax.legend(fontsize=8.5)

# Panel 3: Dollar P&L distribution
ax = axes[1, 0]
pnl_s = df["total_pnl"].dropna()
ax.hist(pnl_s, bins=35, alpha=0.7, color="#4a5568", edgecolor="white")
ax.axvline(pnl_s.mean(), color="#c53030", lw=1.5, label=f"Mean: ${pnl_s.mean():,.2f}")
ax.axvline(pnl_s.median(), color="#2f855a", lw=1.5, ls=":", label=f"Median: ${pnl_s.median():,.2f}")
ax.axvline(0, color="black", lw=0.9, alpha=0.6)
ax.set_title(f"Dollar P&L Distribution (Total=${pnl_s.sum():,.2f}, Excess Kurt={stats.kurtosis(pnl_s, bias=False):.2f})")
ax.set_xlabel("Trade P&L ($ / contract)")
ax.set_ylabel("Trade Count")
ax.legend(fontsize=8.5)

# Panel 4: Return % vs Entry Debit ($) colored by pricing provenance
ax = axes[1, 1]
palette = {"All 4 legs Print": "#2b6cb0", "Parity (no Surface)": "#d69e2e", "Contains Surface leg": "#c53030"}
for bucket, grp in df.groupby("pricing_bucket"):
    ax.scatter(
        grp["capital_dollars"],
        grp["pnl_pct"],
        alpha=0.75,
        s=34,
        color=palette.get(bucket, "gray"),
        label=f"{bucket} (n={len(grp)})",
    )
ax.axhline(0, color="black", lw=0.9, alpha=0.6)
ax.axhline(-100, color="#c53030", lw=1.0, ls="--", alpha=0.7, label="-100% capital line")
ax.set_xscale("log")
ax.set_title("Return (%) vs Capital Debit ($ log scale) by Fill Source")
ax.set_xlabel("Entry Debit / Capital ($ per contract, log scale)")
ax.set_ylabel("Trade Return (%)")
ax.legend(fontsize=8.5)

plt.tight_layout()
plt.show()

# %% [markdown]
# ## 4. Ranked Winners, Losers & Selection of Trades to Trace
#
# Before tracing individual trades, we rank the top 8 winners and top 8 losers by **dollar P&L** and top 5 winners by **% return**.

# %%
cols_preview = [
    "trade_idx", "symbol", "earnings_date", "entry_time", "exit_time", "calendar_days",
    "strike", "short_expiry", "long_expiry", "entry_cost_sh", "exit_value_sh",
    "total_pnl", "pnl_pct", "spot_move_pct", "pricing_bucket"
]

print("=== Top 8 Winners by Dollar P&L ===")
display(df.sort_values("total_pnl", ascending=False).head(8)[cols_preview])

print("=== Top 8 Losers by Dollar P&L ===")
display(df.sort_values("total_pnl", ascending=True).head(8)[cols_preview])

print("=== Top 5 Winners by % Return ===")
display(df.sort_values("pnl_pct", ascending=False).head(5)[cols_preview])

# %% [markdown]
# ### Reusable Trade-Trace Pipeline
#
# `trace_trade(trade_idx)` reconstructs any trade end-to-end:
# 1. **Selection & Eligibility Audit:** earnings event, `7 -> 2` trading-day schedule, ATM strike vs entry spot, DTE bounds (`[3, 45]` short, `[14, 90]` long), IV filter headroom (`max_entry_iv = 150%`, `max_leg_iv = 200%`), and exact fill provenance.
# 2. **Economics & Greek Attribution:** leg prices (both per-share and contract `$`), realized P&L, hedge execution, and Greek attribution (`Delta`, `Gamma`, `Theta`, `Vega`, `Unexplained`).
# 3. **Intraday Path & P&L Shape from Raw Polygon Flatfiles:** loads `stocks/minute_aggs` and `options/minute_aggs` for every trading day between `entry_time` and `exit_time`, reconciles engine fill prices against the nearest actual market prints (in per-share dollars), plots the raw mark-to-market spread P&L curve, and displays daily option print counts alongside the Greek attribution breakdown.

# %%
def _normalize_ts(series: pd.Series) -> pd.Series:
    if pd.api.types.is_datetime64_any_dtype(series):
        return pd.to_datetime(series, utc=True)
    return pd.to_datetime(series, unit="ns", utc=True)


def load_raw_trade_bars(trade: dict, flatfiles_dir: Path = FLATFILES_DIR):
    """Load raw Polygon minute stock and option bars for the exact contracts across the holding window."""
    symbol = trade["symbol"]
    entry_ts = pd.Timestamp(trade["entry_time"])
    exit_ts = pd.Timestamp(trade["exit_time"])
    strike = to_float(trade["strike"])
    long_strike = to_float(trade.get("long_strike")) if trade.get("long_strike") is not None else strike
    short_exp = pd.Timestamp(trade["short_expiry"]).date()
    long_exp = pd.Timestamp(trade["long_expiry"]).date()
    opt_type_norm = str(trade.get("option_type", "call")).strip().lower()
    valid_types = {"call", "c"} if opt_type_norm in {"call", "c"} else {"put", "p"}

    dates = pd.date_range(entry_ts.date(), exit_ts.date(), freq="D")
    stock_frames, short_frames, long_frames = [], [], []

    for d in dates:
        ymd = d.strftime("%Y-%m-%d")
        yr = d.strftime("%Y")

        stock_path = flatfiles_dir / "stocks/minute_aggs" / yr / ymd / f"{symbol}.parquet"
        if stock_path.exists():
            sdf = pd.read_parquet(stock_path)
            if not sdf.empty and "timestamp" in sdf.columns and "close" in sdf.columns:
                sdf = sdf.copy()
                sdf["ts"] = _normalize_ts(sdf["timestamp"])
                sdf["ts_et"] = sdf["ts"].dt.tz_convert("America/New_York")
                hm = sdf["ts_et"].dt.hour * 60 + sdf["ts_et"].dt.minute
                sdf = sdf[(hm >= 9 * 60 + 30) & (hm <= 16 * 60)]
                stock_frames.append(sdf[["ts", "ts_et", "close"]])

        opt_path = flatfiles_dir / "options/minute_aggs" / yr / ymd / f"{symbol}.parquet"
        if opt_path.exists():
            odf = pd.read_parquet(opt_path)
            if not odf.empty:
                odf = odf.copy()
                odf["ts"] = _normalize_ts(odf["timestamp"])
                odf["ts_et"] = odf["ts"].dt.tz_convert("America/New_York")
                odf["exp_date"] = pd.to_datetime(odf["expiration"]).dt.date
                odf["opt_norm"] = odf["option_type"].astype(str).str.strip().str.lower()
                keep_cols = [c for c in ["ts", "ts_et", "close", "volume", "transactions"] if c in odf.columns]

                m_short = (
                    (odf["exp_date"] == short_exp)
                    & np.isclose(odf["strike"].astype(float), strike, atol=1e-4)
                    & (odf["opt_norm"].isin(valid_types))
                )
                if m_short.any():
                    short_frames.append(odf.loc[m_short, keep_cols])

                m_long = (
                    (odf["exp_date"] == long_exp)
                    & np.isclose(odf["strike"].astype(float), long_strike, atol=1e-4)
                    & (odf["opt_norm"].isin(valid_types))
                )
                if m_long.any():
                    long_frames.append(odf.loc[m_long, keep_cols])

    stock_df = pd.concat(stock_frames, ignore_index=True).sort_values("ts") if stock_frames else pd.DataFrame(columns=["ts", "ts_et", "close"])
    short_df = pd.concat(short_frames, ignore_index=True).sort_values("ts") if short_frames else pd.DataFrame(columns=["ts", "ts_et", "close"])
    long_df = pd.concat(long_frames, ignore_index=True).sort_values("ts") if long_frames else pd.DataFrame(columns=["ts", "ts_et", "close"])

    win_start = entry_ts - pd.Timedelta(minutes=15)
    win_end = exit_ts + pd.Timedelta(minutes=35)
    stock_w = stock_df[(stock_df["ts"] >= win_start) & (stock_df["ts"] <= win_end)].copy()
    short_w = short_df[(short_df["ts"] >= win_start) & (short_df["ts"] <= win_end)].copy()
    long_w = long_df[(long_df["ts"] >= win_start) & (long_df["ts"] <= win_end)].copy()

    return stock_w, short_w, long_w


def trace_trade(trade_idx: int, label: str = "Trade Trace"):
    trade = trades_raw[trade_idx]
    row = df.loc[df["trade_idx"] == trade_idx].iloc[0]

    symbol = trade["symbol"]
    entry_ts = pd.Timestamp(trade["entry_time"])
    exit_ts = pd.Timestamp(trade["exit_time"])
    entry_et = entry_ts.tz_convert("America/New_York")
    exit_et = exit_ts.tz_convert("America/New_York")

    print(f"================ {label}: {symbol} (idx={trade_idx}) ================")

    entry_src = trade.get("entry_leg_sources") or {}
    exit_src = trade.get("exit_leg_sources") or {}
    selection_summary = pd.DataFrame([
        ("Symbol / Earnings Event", f"{symbol} | earnings={trade.get('earnings_date')} ({trade.get('earnings_time')})"),
        ("Schedule (ET)", f"Entry {entry_et.strftime('%Y-%m-%d %H:%M ET')} -> Exit {exit_et.strftime('%Y-%m-%d %H:%M ET')} ({row['calendar_days']:.2f} cal days)"),
        ("Contract Structure", f"{trade.get('option_type')} Calendar @ Strike ${row['strike']:.2f} (Entry Spot ${row['spot_entry']:.2f}, Moneyness {row['moneyness_pct']:+.2f}%)"),
        ("Expirations & DTE", f"Short {row['short_expiry']} ({row['short_dte_entry']} DTE -> {row['short_dte_exit']} DTE) | Long {row['long_expiry']} ({row['long_dte_entry']} DTE)"),
        ("IVs & Entry Guards", f"Short IV {row['iv_short_entry']*100:.1f}% -> {row['iv_short_exit']*100:.1f}% | Long IV {row['iv_long_entry']*100:.1f}% -> {row['iv_long_exit']*100:.1f}% | Ratio={row['iv_ratio_entry']:.3f} (guards: <=150% / <=200%)"),
        ("Entry Fill Provenance", f"sources={entry_src} | surface_time={trade.get('entry_surface_time')} (lag {row['entry_surface_lag_min']:+.1f}m)"),
        ("Exit Fill Provenance", f"sources={exit_src} | surface_time={trade.get('exit_surface_time')} (lag {row['exit_surface_lag_min']:+.1f}m, lookahead={row['exit_lookahead']})"),
        ("Entry Prices (per sh | ctr)", f"Short=${row['short_entry_sh']:.2f} | Long=${row['long_entry_sh']:.2f} -> Debit=${row['entry_cost_sh']:.2f}/sh (${row['entry_cost']:,.2f}/ctr)"),
        ("Exit Prices (per sh | ctr)", f"Short=${row['short_exit_sh']:.2f} | Long=${row['long_exit_sh']:.2f} -> Value=${row['exit_value_sh']:.2f}/sh (${row['exit_value']:,.2f}/ctr)"),
        ("Spot Move & Realized P&L", f"Spot ${row['spot_entry']:.2f} -> ${row['spot_exit']:.2f} ({row['spot_move_pct']:+.2f}%) | Option=${row['pnl']:,.2f}, Hedge=${row['hedge_pnl']:,.2f} ({row['n_hedges']} hedges) -> Total=${row['total_pnl']:,.2f} ({row['pnl_pct']:+.2f}%)"),
    ], columns=["Field", "Value"])
    display(selection_summary)

    net_delta = to_float(trade.get("long_delta")) - to_float(trade.get("short_delta"))
    net_gamma = to_float(trade.get("long_gamma")) - to_float(trade.get("short_gamma"))
    net_theta = to_float(trade.get("long_theta")) - to_float(trade.get("short_theta"))
    net_vega = to_float(trade.get("long_vega")) - to_float(trade.get("short_vega"))

    greeks_tbl = pd.DataFrame([
        {"Leg": "Short (sold)", "Delta": to_float(trade.get("short_delta")), "Gamma": to_float(trade.get("short_gamma")), "Theta": to_float(trade.get("short_theta")), "Vega": to_float(trade.get("short_vega"))},
        {"Leg": "Long (bought)", "Delta": to_float(trade.get("long_delta")), "Gamma": to_float(trade.get("long_gamma")), "Theta": to_float(trade.get("long_theta")), "Vega": to_float(trade.get("long_vega"))},
        {"Leg": "Net (Long - Short)", "Delta": net_delta, "Gamma": net_gamma, "Theta": net_theta, "Vega": net_vega},
    ])
    print("\nEntry Greeks (per share):")
    display(greeks_tbl)

    pos_attr = trade.get("position_attribution") or {}
    daily_attr_df = pd.DataFrame(pos_attr.get("daily") or [])
    attr_rows = [{
        "Source": "Entry-Greek Approx (trade-level)",
        "Delta P&L": row["delta_pnl"],
        "Gamma P&L": row["gamma_pnl"],
        "Theta P&L": row["theta_pnl"],
        "Vega P&L": row["vega_pnl"],
        "Unexplained": row["unexplained_pnl"],
        "Total": row["pnl"],
    }]
    if not daily_attr_df.empty:
        attr_rows.append({
            "Source": "Position Attribution (daily sum)",
            "Delta P&L": to_float(pos_attr.get("total_net_delta_pnl")),
            "Gamma P&L": to_float(pos_attr.get("total_gamma_pnl")),
            "Theta P&L": to_float(pos_attr.get("total_theta_pnl")),
            "Vega P&L": to_float(pos_attr.get("total_vega_pnl")),
            "Unexplained": to_float(pos_attr.get("total_unexplained")),
            "Total": row["total_pnl"],
        })
    print("\nP&L Attribution ($ / contract):")
    display(pd.DataFrame(attr_rows))

    # Load raw minute bars from Polygon flatfiles
    stock_w, short_w, long_w = load_raw_trade_bars(trade)
    print(f"\nRaw minute bars loaded across holding window: stock={len(stock_w)}, short_leg={len(short_w)}, long_leg={len(long_w)}")

    def nearest_print_info(leg_df: pd.DataFrame, target_ts: pd.Timestamp, engine_px_sh: float, name: str):
        if leg_df.empty:
            return f"{name}: engine=${engine_px_sh:.4f}/sh | NO raw minute prints in entire holding window!"
        prior = leg_df[leg_df["ts"] <= target_ts - pd.Timedelta(minutes=1)]
        if not prior.empty:
            last = prior.iloc[-1]
            age_min = (target_ts - (last["ts"] + pd.Timedelta(minutes=1))).total_seconds() / 60.0
            return f"{name}: engine=${engine_px_sh:.4f}/sh | last raw print=${last['close']:.4f} ({age_min:.1f}m before target, diff={engine_px_sh - last['close']:+.4f})"
        first = leg_df.iloc[0]
        lead_min = ((first["ts"] + pd.Timedelta(minutes=1)) - target_ts).total_seconds() / 60.0
        return f"{name}: engine=${engine_px_sh:.4f}/sh | NO prior print; first raw print=${first['close']:.4f} (+{lead_min:.1f}m AFTER target)"

    print("Raw print reconciliation (per share):")
    print("  Entry ->", nearest_print_info(short_w, entry_ts, row["short_entry_sh"], "Short"))
    print("  Entry ->", nearest_print_info(long_w, entry_ts, row["long_entry_sh"], "Long"))
    print("  Exit  ->", nearest_print_info(short_w, exit_ts, row["short_exit_sh"], "Short"))
    print("  Exit  ->", nearest_print_info(long_w, exit_ts, row["long_exit_sh"], "Long"))

    # Build mark-to-market spread path from raw option prints (contract dollars)
    mtm_df = pd.DataFrame()
    if not short_w.empty and not long_w.empty:
        s_ser = short_w.set_index("ts")["close"].rename("short_px")
        l_ser = long_w.set_index("ts")["close"].rename("long_px")
        s_ser = s_ser[~s_ser.index.duplicated(keep="last")]
        l_ser = l_ser[~l_ser.index.duplicated(keep="last")]
        mtm_df = pd.concat([s_ser, l_ser], axis=1).sort_index()
        mtm_df["both_printed"] = mtm_df["short_px"].notna() & mtm_df["long_px"].notna()
        mtm_df["short_ffill"] = mtm_df["short_px"].ffill()
        mtm_df["long_ffill"] = mtm_df["long_px"].ffill()
        mtm_df = mtm_df.dropna(subset=["short_ffill", "long_ffill"])
        mtm_df["spread_val_sh"] = mtm_df["long_ffill"] - mtm_df["short_ffill"]
        mtm_df["mtm_pnl"] = mtm_df["spread_val_sh"] * CONTRACT_MULT - row["entry_cost"]
        mtm_df["ts_et"] = mtm_df.index.tz_convert("America/New_York")
        mtm_df = mtm_df[(mtm_df.index >= entry_ts) & (mtm_df.index <= exit_ts)]

    # 4-Panel Diagnostic Plot
    fig, axes = plt.subplots(2, 2, figsize=(15, 9.5))
    fig.suptitle(
        f"{label}: {symbol} {trade.get('option_type')} Calendar @ \\${row['strike']:.2f} "
        f"({row['short_expiry']} / {row['long_expiry']}) | P&L = \\${row['total_pnl']:,.2f} ({row['pnl_pct']:+.1f}%)",
        fontsize=12.5,
        fontweight="bold",
    )

    def et_naive(ts_series):
        return pd.to_datetime(ts_series).dt.tz_convert("America/New_York").dt.tz_localize(None)

    entry_x = entry_et.tz_localize(None)
    exit_x = exit_et.tz_localize(None)

    # Panel 1: Underlying Spot Price
    ax = axes[0, 0]
    if not stock_w.empty:
        ax.plot(et_naive(stock_w["ts"]), stock_w["close"], color="#1a365d", lw=1.3, label="Raw stock minute close")
    ax.axhline(row["strike"], color="#c53030", ls="--", lw=1.2, label=f"ATM Strike (${row['strike']:.2f})")
    ax.scatter([entry_x, exit_x], [row["spot_entry"], row["spot_exit"]], color=["#2f855a", "#9b2c2c"], s=65, zorder=5, label="Engine Entry/Exit Spot")
    ax.set_title(f"1. Underlying Spot Trajectory ({row['spot_move_pct']:+.2f}%)")
    ax.set_ylabel("Spot Price ($)")
    ax.legend(fontsize=8.5)
    ax.xaxis.set_major_formatter(mdates.DateFormatter("%m-%d"))

    # Panel 2: Raw Option Leg Prints vs Engine Entry/Exit Fills (per share)
    ax = axes[0, 1]
    if not short_w.empty:
        ax.plot(et_naive(short_w["ts"]), short_w["close"], "o-", ms=2.5, lw=1.0, alpha=0.8, color="#dd6b20", label=f"Short raw prints (n={len(short_w)})")
    if not long_w.empty:
        ax.plot(et_naive(long_w["ts"]), long_w["close"], "o-", ms=2.5, lw=1.0, alpha=0.8, color="#2b6cb0", label=f"Long raw prints (n={len(long_w)})")
    ax.scatter([entry_x, exit_x], [row["short_entry_sh"], row["short_exit_sh"]], marker="D", s=75, color="#9c4221", edgecolor="black", zorder=6, label="Engine Short Fill ($/sh)")
    ax.scatter([entry_x, exit_x], [row["long_entry_sh"], row["long_exit_sh"]], marker="s", s=75, color="#1a365d", edgecolor="black", zorder=6, label="Engine Long Fill ($/sh)")
    ax.set_title("2. Option Leg Prints vs Engine Fills ($ / share)")
    ax.set_ylabel("Option Price ($ / share)")
    ax.legend(fontsize=8)
    ax.xaxis.set_major_formatter(mdates.DateFormatter("%m-%d"))

    # Panel 3: Reconstructed Mark-to-Market P&L Shape (contract dollars)
    ax = axes[1, 0]
    if not mtm_df.empty:
        mtm_x = mtm_df["ts_et"].dt.tz_localize(None)
        ax.plot(mtm_x, mtm_df["mtm_pnl"], color="#2b6cb0", lw=1.5, alpha=0.85, label="Raw prints MTM P&L (ffill)")
        both = mtm_df[mtm_df["both_printed"]]
        if not both.empty:
            ax.scatter(both["ts_et"].dt.tz_localize(None), both["mtm_pnl"], color="#1a365d", s=20, zorder=5, label=f"Simultaneous prints (n={len(both)})")
        max_dd = mtm_df["mtm_pnl"].min()
        max_up = mtm_df["mtm_pnl"].max()
        subtitle_mtm = f"MTM Peak=\\${max_up:,.1f}, Trough=\\${max_dd:,.1f}"
    else:
        subtitle_mtm = "No raw MTM curve (at least one leg has 0 prints)"
        ax.text(0.5, 0.52, "Cannot build raw MTM curve:\n>=1 option leg had 0 prints", ha="center", va="center", transform=ax.transAxes, fontsize=9.5, color="#9b2c2c", bbox=dict(boxstyle="round", facecolor="#fff5f5", edgecolor="#feb2b2"))

    ax.scatter([entry_x, exit_x], [0.0, row["total_pnl"]], color=["#2f855a", "#c53030"], s=85, zorder=7, label=f"Engine Realized (${row['total_pnl']:,.2f})")
    ax.axhline(0, color="black", lw=0.9, alpha=0.6)
    ax.set_title(f"3. P&L Trajectory Shape ({subtitle_mtm})")
    ax.set_ylabel("Cumulative P&L ($ / contract)")
    ax.legend(fontsize=8)
    ax.xaxis.set_major_formatter(mdates.DateFormatter("%m-%d"))

    # Panel 4: Trade-Level Greek Attribution + Daily Liquidity
    ax = axes[1, 1]
    comp_names = ["Delta", "Gamma", "Theta", "Vega", "Unexplained", "Realized"]
    comp_vals = [row["delta_pnl"], row["gamma_pnl"], row["theta_pnl"], row["vega_pnl"], row["unexplained_pnl"], row["total_pnl"]]
    bar_colors = ["#3182ce", "#38a169", "#d69e2e", "#e53e3e", "#718096", "#1a202c"]
    bars = ax.bar(comp_names, comp_vals, color=bar_colors, alpha=0.85, edgecolor="white")
    ax.axhline(0, color="black", lw=0.9)
    for bar, val in zip(bars, comp_vals):
        if np.isfinite(val):
            va = "bottom" if val >= 0 else "top"
            ax.text(bar.get_x() + bar.get_width() / 2, val, f"${val:,.0f}", ha="center", va=va, fontsize=8)

    # Annotate daily liquidity summary in corner
    trading_days = sorted(stock_w["ts_et"].dt.date.unique()) if not stock_w.empty else []
    s_by_day = short_w.groupby(short_w["ts_et"].dt.date).size() if not short_w.empty else pd.Series(dtype=int)
    l_by_day = long_w.groupby(long_w["ts_et"].dt.date).size() if not long_w.empty else pd.Series(dtype=int)
    liq_lines = [f"{d.strftime('%m-%d')}: S={int(s_by_day.get(d,0))}, L={int(l_by_day.get(d,0))}" for d in trading_days]
    if liq_lines:
        ax.text(
            0.02, 0.97, "Prints/day (Short, Long):\n" + "\n".join(liq_lines),
            transform=ax.transAxes, va="top", ha="left", fontsize=7.8,
            family="monospace", bbox=dict(boxstyle="round", facecolor="#f7fafc", edgecolor="#cbd5e0", alpha=0.9),
        )
    ax.set_title("4. Trade-Level Greek Attribution ($) & Daily Leg Prints")
    ax.set_ylabel("P&L ($ / contract)")

    plt.tight_layout()
    plt.show()

    return {"row": row, "mtm": mtm_df, "short_bars": short_w, "long_bars": long_w}

# %% [markdown]
# ## 5. Deep Trace: Winning Trade
#
# We trace the **#1 largest dollar winner** (`MELI`, `+$2,281.01`, which alone accounts for **30.6%** of the strategy's total P&L).

# %%
WINNER_RANK = 0  # 0 = largest dollar winner
winner_idx = int(df.sort_values("total_pnl", ascending=False).iloc[WINNER_RANK]["trade_idx"])
winner_trace = trace_trade(winner_idx, label="Winning Trade (#1 Dollar P&L)")

# %% [markdown]
# ## 6. Deep Trace: Losing Trade
#
# We run the exact same trace on the **#1 largest dollar loser** (`BLK`, `-$987.54`, `-57.2%`).

# %%
LOSER_RANK = 0  # 0 = largest dollar loser
loser_idx = int(df.sort_values("total_pnl", ascending=True).iloc[LOSER_RANK]["trade_idx"])
loser_trace = trace_trade(loser_idx, label="Losing Trade (#1 Dollar P&L)")

# %% [markdown]
# ## 7. Secondary Sanity Traces: Payoff Anomaly (>100% Loss) & Largest Pure-Print Winner
#
# Because both #1 dollar trades above relied heavily on `Surface`-interpolated legs (with `MELI` having **zero** raw prints on its long leg across the entire holding period), we also trace:
# 1. **Payoff anomaly (`B`, `-116.46%`):** how a debit calendar spread produced a negative exit value.
# 2. **Largest All-Print winner (`RCL`, `+$254.00`, `+35.5%`):** what a genuine, liquid, 4-print calendar spread trace looks like.

# %%
beyond_cap = df[df["total_pnl"] < -df["capital_dollars"]]
for idx in beyond_cap["trade_idx"].tolist()[:2]:
    if idx not in {winner_idx, loser_idx}:
        _ = trace_trade(int(idx), label="Anomaly: Lost > 100% Capital")

pure_print_winners = df[df["all_print"] & (df["total_pnl"] > 0)].sort_values("total_pnl", ascending=False)
if not pure_print_winners.empty:
    pp_win_idx = int(pure_print_winners.iloc[0]["trade_idx"])
    if pp_win_idx != winner_idx:
        _ = trace_trade(pp_win_idx, label="Largest Pure-Print Winner")

# %% [markdown]
# ## 8. Template Checklist & Open Questions Before Scaling to Other Strategies
#
# Before cloning this audit template to `cross-calendar`, `pre-straddle`, and `pre-iron-butterfly`, confirm:
# 1. **Reliability gates:** Are these 8 checks (attrition, log errors, fill provenance, exit look-ahead, hedge/attribution activity, payoff sanity, tail concentration, calendar clustering) the right definition of "reliable", or should we add/tighten thresholds (e.g., `fixed_window` vs `density` fill comparison, minimum raw print count per leg, bid-ask slippage haircut)?
# 2. **Return basis & moments:** Are `%` return (`capital-required`) + `$` P&L moments (mean, variance, skewness, excess & raw kurtosis, bootstrap CI, pure-print split) the exact set you want, or should we also add winsorized moments?
# 3. **Trade trace selection:** Should every strategy notebook trace the #1 dollar winner & #1 dollar loser plus the largest pure-print winner / payoff anomaly, or would you prefer a **typical (median)** winner & loser?
# 4. **Shared helper extraction:** Once we agree on the template, we can extract the shared loader/moments/trace plotting code so all strategy notebooks stay thin and consistent.
