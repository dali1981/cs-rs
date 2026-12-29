# %% [markdown]
# # 10 — Cross-Strategy Performance Recap & Diagnostics (Q3 2025)
#
# Unified percent-format (`# %%`) interactive script replacing notebook hops across
# `01`–`09`. Run in Zed / VS Code with the `Python (cs-rs)` (or `rl-trading-lab`)
# Jupyter kernel, or execute headlessly via:
#
# ```bash
# MPLBACKEND=Agg /Users/mohamedali/.local/share/venvs/cs-rs/bin/ipython notebooks/10_strategy_performance_recap.py
# ```
#
# Reuses `audit_lib.py` (`al`) and `strategy_pattern_lib.py` (`spl`) directly without
# duplicating artifact parsing. Loads `CS_RUN_DIR` from repo-root `.env` (defaulting to
# `~/cs-rs-defects/results/post-refactor-baseline-2026-11-28/runs`).

# %%
import sys
from pathlib import Path

for p in (Path.cwd(), Path.cwd() / "notebooks" / "legacy"):
    if (p / "audit_lib.py").exists() and (p / "strategy_pattern_lib.py").exists():
        sys.path.insert(0, str(p))
        break

import matplotlib.dates as mdates
import matplotlib.pyplot as plt
import numpy as np
import pandas as pd

import audit_lib as al
import strategy_pattern_lib as spl

try:
    display  # type: ignore[name-defined]
except NameError:
    def display(obj):  # noqa: A001
        print(obj)

pd.set_option("display.max_columns", 25)
pd.set_option("display.width", 160)
al.configure_style()

RUN_DIR = spl.find_run_dir()
S04_DIR = RUN_DIR.parent.parent / "s04-ab-studies"
PRE_FIX_DIR = RUN_DIR / "pre-fix-backup"

STRATEGIES = [
    ("Pre-Calendar (7->2d)", "pre-calendar.json"),
    ("Cross-Calendar (-1->+1d)", "cross-calendar.json"),
    ("Pre-Straddle (7->2d)", "pre-straddle.json"),
    ("Pre-Iron-Butterfly (7->2d)", "pre-iron-butterfly.json"),
]

artifacts = {label: al.load_run_artifact(RUN_DIR / fname) for label, fname in STRATEGIES}

comparison_artifacts: dict[str, dict] = {}
if (PRE_FIX_DIR / "pre-calendar.json").exists():
    comparison_artifacts["Pre-Calendar [Pre-Fix Backup]"] = al.load_run_artifact(
        PRE_FIX_DIR / "pre-calendar.json"
    )
comparison_artifacts["Pre-Calendar [Prototype-Fixed runs/]"] = artifacts["Pre-Calendar (7->2d)"]
if (S04_DIR / "pre_baseline.json").exists():
    comparison_artifacts["Pre-Calendar [Clean S04 OFF/Allow]"] = al.load_run_artifact(
        S04_DIR / "pre_baseline.json"
    )
comparison_artifacts["Cross-Calendar [Prototype-Fixed runs/]"] = artifacts["Cross-Calendar (-1->+1d)"]
if (S04_DIR / "cross_baseline.json").exists():
    comparison_artifacts["Cross-Calendar [Clean S04 OFF/Allow]"] = al.load_run_artifact(
        S04_DIR / "cross_baseline.json"
    )

print(f"RUN_DIR : {RUN_DIR}")
print(f"S04_DIR : {S04_DIR} (exists={S04_DIR.is_dir()})")
print(f"PRE_FIX : {PRE_FIX_DIR} (exists={PRE_FIX_DIR.is_dir()})")
for label, art in artifacts.items():
    print(f"  - {label:28s} | kind={art['strategy_kind']:14s} | trades={len(art['trades']):3d} / {art['total_opportunities']}")

# %% [markdown]
# ## 1. Cross-Strategy Performance Recap (Q3 2025 Baseline + Clean S04 Baseline)
#
# Uses `effective_pnl` (`total_pnl_with_hedge` when present, else option `pnl`) for
# headline P&L, mean/median, profit factor, max sequential drawdown, t-stat, and sizing,
# consistent with `audit_lib.gate4_distribution_and_sizing`.

# %%
def _recap_row(label: str, art: dict) -> dict:
    df = art["trades"]
    moments_tbl, sizing_tbl = al.gate4_distribution_and_sizing(art)
    sz = dict(zip(sizing_tbl["Metric"], sizing_tbl["Value"]))
    mom_ret = moments_tbl.iloc[0]
    mom_usd = moments_tbl[moments_tbl["Series"] == "Trade P&L ($)"].iloc[0]

    opt_pnl = float(df["pnl"].sum())
    hedge_pnl = float(df["hedge_pnl"].fillna(0.0).sum())
    tot_pnl = float(df["effective_pnl"].sum())
    row = {
        "Strategy": label,
        "Opportunities": int(art["total_opportunities"]),
        "Trades": len(df),
        "Conv %": round(100.0 * len(df) / max(art["total_opportunities"], 1), 1),
        "Win Rate %": sz["Win Rate (%)"],
        "Option P&L ($)": round(opt_pnl, 2),
        "Hedge P&L ($)": round(hedge_pnl, 2),
        "Total P&L ($)": round(tot_pnl, 2),
        "Mean P&L ($)": mom_usd["Mean"],
        "Median P&L ($)": mom_usd["Median"],
        "Mean Ret (%)": mom_ret["Mean"],
        "Median Ret (%)": mom_ret["Median"],
        "Profit Factor": sz["Profit Factor"],
        "Max DD ($)": sz["Max Sequential Drawdown ($)"],
        "t-stat ($)": mom_usd["t-stat (mean=0)"],
        "Full Kelly": sz["Empirical Full Kelly f* (mu / var)"],
    }
    return row


recap_rows = [_recap_row(label, art) for label, art in artifacts.items()]
all_trades_concat = pd.concat([art["trades"] for art in artifacts.values()], ignore_index=True)
all_trades_concat = all_trades_concat.sort_values("exit_time").reset_index(drop=True)
tot_opt = float(all_trades_concat["pnl"].sum())
tot_hedge = float(all_trades_concat["hedge_pnl"].fillna(0.0).sum())
tot_eff = float(all_trades_concat["effective_pnl"].sum())
eff_arr = all_trades_concat["effective_pnl"].to_numpy(dtype=float)
wins_all = eff_arr[eff_arr > 0]
losses_all = eff_arr[eff_arr < 0]
cum_all = all_trades_concat["effective_pnl"].cumsum()
max_dd_all = float((cum_all - cum_all.cummax()).min())
t_all = float(eff_arr.mean() / (eff_arr.std(ddof=1) / np.sqrt(len(eff_arr))))

recap_rows.append(
    {
        "Strategy": "TOTAL (4 strategies)",
        "Opportunities": np.nan,
        "Trades": len(all_trades_concat),
        "Conv %": np.nan,
        "Win Rate %": round(100.0 * len(wins_all) / len(eff_arr), 1),
        "Option P&L ($)": round(tot_opt, 2),
        "Hedge P&L ($)": round(tot_hedge, 2),
        "Total P&L ($)": round(tot_eff, 2),
        "Mean P&L ($)": round(float(eff_arr.mean()), 2),
        "Median P&L ($)": round(float(np.median(eff_arr)), 2),
        "Mean Ret (%)": round(float(all_trades_concat["pnl_pct"].mean()), 2),
        "Median Ret (%)": round(float(all_trades_concat["pnl_pct"].median()), 2),
        "Profit Factor": round(float(wins_all.sum() / abs(losses_all.sum())), 2),
        "Max DD ($)": round(max_dd_all, 2),
        "t-stat ($)": round(t_all, 2),
        "Full Kelly": np.nan,
    }
)

recap_df = pd.DataFrame(recap_rows)
print("\n=== Q3 2025 Baseline Scorecard (runs/) ===")
print(recap_df.to_string(index=False))

# Note dual return basis for Iron Butterfly
ib_art = artifacts["Pre-Iron-Butterfly (7->2d)"]
ib_mom, _ = al.gate4_distribution_and_sizing(ib_art)
ib_ml = ib_mom[ib_mom["Series"] == "Return on Max Loss (%)"].iloc[0]
print(
    f"\nNote — Iron Butterfly Return on Max Loss (n={int(ib_ml['N'])} with max_loss>0): "
    f"mean={ib_ml['Mean']:.2f}%, median={ib_ml['Median']:.2f}%, t={ib_ml['t-stat (mean=0)']:.2f}"
)

# Pre-fix vs Prototype-Fixed vs Clean S04 (OFF/Allow) comparison
comp_rows = []
for lbl, art in comparison_artifacts.items():
    df = art["trades"]
    _, split_tbl, sanity_tbl = al.gate2_provenance_and_integrity(art)
    pure_row = split_tbl[split_tbl["Subset"] == "Pure Real Prints (all legs entry+exit)"].iloc[0]
    neg_exit = int(
        sanity_tbl.loc[
            sanity_tbl["Check"].str.contains("exit_value < 0"), "Count"
        ].iloc[0]
    )
    comp_rows.append(
        {
            "Run": lbl,
            "Trades": len(df),
            "Option P&L ($)": round(float(df["pnl"].sum()), 2),
            "Hedge P&L ($)": round(float(df["hedge_pnl"].fillna(0.0).sum()), 2),
            "Total P&L ($)": round(float(df["effective_pnl"].sum()), 2),
            "Win Rate %": round(100.0 * float((df["effective_pnl"] > 0).mean()), 1),
            "Pure-Print n": int(pure_row["Trades"]),
            "Pure-Print P&L ($)": pure_row["Total P&L ($)"],
            "exit_val < 0": neg_exit,
            "Daily Attr n": int(df["has_pos_attr"].sum()),
        }
    )

print("\n=== Calendar Comparison: Pre-Fix vs Prototype-Fixed (runs/) vs Clean S04 (OFF/Allow) ===")
print(pd.DataFrame(comp_rows).to_string(index=False))

# 2-panel recap chart: equity curves + Total vs Pure-Print P&L
fig, axes = plt.subplots(1, 2, figsize=(13, 4.4))
for label, art in artifacts.items():
    by_exit = art["trades"].sort_values("exit_time")
    axes[0].plot(
        by_exit["exit_time"],
        by_exit["effective_pnl"].cumsum(),
        linewidth=1.8,
        label=f"{label} (${art['trades']['effective_pnl'].sum():,.0f})",
    )
axes[0].axhline(0, color="black", linestyle="--", linewidth=0.9, alpha=0.6)
axes[0].xaxis.set_major_formatter(mdates.DateFormatter("%b %d"))
axes[0].set_ylabel("Cumulative Realized P&L ($)")
axes[0].set_title("Q3 2025 Cumulative Realized P&L ($) by Strategy")
axes[0].legend(fontsize=8)

labels_short = [lbl.split(" (")[0] for lbl in artifacts]
tot_vals = [art["trades"]["effective_pnl"].sum() for art in artifacts.values()]
pure_vals = [
    art["trades"].loc[art["trades"]["all_print"], "effective_pnl"].sum()
    for art in artifacts.values()
]
x = np.arange(len(labels_short))
w = 0.36
axes[1].bar(x - w / 2, tot_vals, width=w, label="All Trades ($)", color="#1f77b4", alpha=0.88)
axes[1].bar(x + w / 2, pure_vals, width=w, label="Pure Real Prints ($)", color="#2ca02c", alpha=0.88)
axes[1].axhline(0, color="black", linewidth=0.9)
axes[1].set_xticks(x)
axes[1].set_xticklabels(labels_short, rotation=15)
axes[1].set_ylabel("Total Realized P&L ($)")
axes[1].set_title("Headline P&L vs Pure Real-Print P&L ($)")
axes[1].legend(fontsize=8)

plt.tight_layout()
plt.show()

# %% [markdown]
# ## 2. Diagnostic 1 — Fill Provenance & Model-Surface Reliance
#
# Decomposes each strategy into pure real-print trades (every leg entry + exit from an
# observed Polygon bar) vs trades with at least one interpolated `Surface` leg.

# %%
prov_split_rows = []
leg_prov_rows = []
for label, art in artifacts.items():
    prov_tbl, split_tbl, _ = al.gate2_provenance_and_integrity(art)
    for _, r in prov_tbl.iterrows():
        leg_prov_rows.append(
            {
                "Strategy": label,
                "Side": r["Side"],
                "Print %": r["Print %"],
                "Parity %": r["Parity %"],
                "Surface %": r["Surface %"],
                "Stale": r["Stale"],
                "Total Legs": r["Total Legs"],
            }
        )
    for subset_name in (
        "All Trades",
        "Pure Real Prints (all legs entry+exit)",
        "Any Surface-Priced Leg",
    ):
        r = split_tbl[split_tbl["Subset"] == subset_name].iloc[0]
        prov_split_rows.append(
            {
                "Strategy": label,
                "Subset": subset_name,
                "Trades": int(r["Trades"]),
                "Share %": r["Share %"],
                "Total P&L ($)": r["Total P&L ($)"],
                "P&L Share %": r["P&L Share %"],
                "Mean P&L ($)": r["Mean P&L ($)"],
                "Median Ret (%)": r["Median Ret (%)"],
                "Win Rate (%)": r["Win Rate (%)"],
            }
        )

print("\n=== Leg-Level Pricing Provenance (%) ===")
print(pd.DataFrame(leg_prov_rows).to_string(index=False))
print("\n=== Trade P&L Split: All vs Pure Real Prints vs Any Surface Leg ===")
print(pd.DataFrame(prov_split_rows).to_string(index=False))

# %% [markdown]
# ## 3. Diagnostic 2 — Microstructure, Expiration, Hedging & Sizing Traps
#
# Surfaces non-return risks that distort headline P&L and `%` returns: 0-DTE exits,
# tiny-debit denominators (`<$25`), winner concentration, inactive ADR-0006 hedging,
# static-arbitrage / `max_loss` violations, and concurrent trade clustering.

# %%
diag2_rows = []
for label, art in artifacts.items():
    df = art["trades"]
    kind = art["strategy_kind"]
    acct_tbl, _, _ = al.gate3_accounting_hedging_attribution(art)
    _, sizing_tbl = al.gate4_distribution_and_sizing(art)
    acct = dict(zip(acct_tbl["Metric"], acct_tbl["Value"]))
    sz = dict(zip(sizing_tbl["Metric"], sizing_tbl["Value"]))

    dte0 = df[df["is_0dte_exit"]]
    tiny_n = int((df["entry_capital"] < 25.0).sum()) if kind != "iron_butterfly" else 0
    top_row = df.sort_values("effective_pnl", ascending=False).iloc[0]
    sorted_pnl = np.sort(df["effective_pnl"].to_numpy(dtype=float))[::-1]
    top3_sum = float(sorted_pnl[:3].sum())
    ex_top3_sum = float(df["effective_pnl"].sum() - top3_sum)

    if kind == "calendar":
        violations = f"exit<0: {int((df['exit_value'] < 0).sum())}"
    elif kind == "iron_butterfly":
        ml0 = int((df["max_loss"] <= 0).sum())
        ex_ml = int((df["pnl"] < -df["max_loss"] - 1.0).sum())
        asym = int(df["is_asymmetric_wings"].sum())
        violations = f"ml<=0: {ml0}, loss>ml: {ex_ml}, asym: {asym}/{len(df)}"
    else:
        violations = f"exit<0: {int((df['exit_value'] < 0).sum())}"

    diag2_rows.append(
        {
            "Strategy": label,
            "0-DTE Exits (n / %)": f"{len(dte0)} / {100.0 * len(dte0) / len(df):.1f}%",
            "0-DTE P&L ($)": round(float(dte0["effective_pnl"].sum()), 2),
            "Tiny Debits <$25": tiny_n,
            "Top-3 Winners ($)": round(top3_sum, 2),
            "Ex-Top-3 P&L ($)": round(ex_top3_sum, 2),
            "Top Winner": f"{top_row['symbol']} (${top_row['effective_pnl']:,.0f})",
            "Hedge (on / tr / tx)": f"{acct['Hedging Configured Enabled']} / {acct['Trades with >=1 Rehedge']} / {acct['Total Rehedge Transactions']}",
            "Max delta_drift_1%": acct["Max |net_gamma| * S * 1% (delta_drift trigger)"],
            "Violations": violations,
            "Peak Open / Dates": f"{sz['Peak Concurrent Open Positions (Clustering)']} / {sz['Distinct Entry Dates']}",
        }
    )

print("\n=== Microstructure, Expiration, Hedging & Concentration Traps ===")
print(pd.DataFrame(diag2_rows).to_string(index=False))

# %% [markdown]
# ## 4. Diagnostic 3 — Missing Strategy Filters
#
# Tests two candidate structural filters that are absent from the baseline configs:
# 1. `iv_ratio_entry` (`short_iv / long_iv`) on **Pre-Calendar** and **Cross-Calendar**
#    (baseline runs omitted `min_iv_ratio`, whereas earlier 2024–2025 studies filtered on it).
# 2. Actual wider wing width as `% of spot` on **Pre-Iron-Butterfly**
#    (baseline used fixed `--wing-width 10` across `$90`–`$2,400` stocks).

# %%
IV_BINS = [-np.inf, 1.0, 1.2, 1.5, np.inf]
IV_LABELS = ["< 1.0", "1.0 - 1.2", "1.2 - 1.5", ">= 1.5"]


def _iv_ratio_slice(df: pd.DataFrame) -> pd.DataFrame:
    d = df.copy()
    d["iv_bucket"] = pd.cut(d["iv_ratio_entry"], bins=IV_BINS, labels=IV_LABELS, right=False)
    rows = []
    for bucket in IV_LABELS:
        sub = d[d["iv_bucket"] == bucket]
        pure = sub[sub["all_print"]]
        ex0 = sub[~sub["is_0dte_exit"]]
        rows.append(
            {
                "iv_ratio_bucket": bucket,
                "n": len(sub),
                "Total P&L ($)": round(float(sub["effective_pnl"].sum()), 2),
                "Mean P&L ($)": round(float(sub["effective_pnl"].mean()), 2) if len(sub) else np.nan,
                "Median P&L ($)": round(float(sub["effective_pnl"].median()), 2) if len(sub) else np.nan,
                "Win Rate %": round(100.0 * float((sub["effective_pnl"] > 0).mean()), 1) if len(sub) else np.nan,
                "Pure-Print n": len(pure),
                "Pure-Print P&L ($)": round(float(pure["effective_pnl"].sum()), 2),
                "Ex-0-DTE P&L ($)": round(float(ex0["effective_pnl"].sum()), 2),
            }
        )
    return pd.DataFrame(rows)


pre_iv_tbl = _iv_ratio_slice(artifacts["Pre-Calendar (7->2d)"]["trades"])
cross_iv_tbl = _iv_ratio_slice(artifacts["Cross-Calendar (-1->+1d)"]["trades"])
print("\n=== Pre-Calendar (7->2d) by iv_ratio_entry ===")
print(pre_iv_tbl.to_string(index=False))
print("\n=== Cross-Calendar (-1->+1d) by iv_ratio_entry ===")
print(cross_iv_tbl.to_string(index=False))

# Iron Butterfly relative wing width
ib_df = artifacts["Pre-Iron-Butterfly (7->2d)"]["trades"].copy()
ib_df["upper_wing"] = ib_df["raw"].apply(lambda r: float(r["upper_strike"]) - float(r["center_strike"]))
ib_df["lower_wing"] = ib_df["raw"].apply(lambda r: float(r["center_strike"]) - float(r["lower_strike"]))
ib_df["wider_wing_pct"] = 100.0 * np.maximum(ib_df["upper_wing"], ib_df["lower_wing"]) / ib_df["spot_entry"]
ib_df["nominal_10_pct"] = 100.0 * 10.0 / ib_df["spot_entry"]
ib_df["wing_violation"] = (ib_df["max_loss"] <= 0) | (ib_df["pnl"] < -ib_df["max_loss"] - 1.0)

W_BINS = [0.0, 2.0, 5.0, 10.0, np.inf]
W_LABELS = ["< 2%", "2% - 5%", "5% - 10%", ">= 10%"]
ib_df["wing_bucket"] = pd.cut(ib_df["wider_wing_pct"], bins=W_BINS, labels=W_LABELS, right=False)

ib_wing_rows = []
for bucket in W_LABELS:
    sub = ib_df[ib_df["wing_bucket"] == bucket]
    ib_wing_rows.append(
        {
            "wider_wing_%_spot": bucket,
            "n": len(sub),
            "Mean Nom $10/%": round(float(sub["nominal_10_pct"].mean()), 2) if len(sub) else np.nan,
            "Total P&L ($)": round(float(sub["effective_pnl"].sum()), 2),
            "Mean P&L ($)": round(float(sub["effective_pnl"].mean()), 2) if len(sub) else np.nan,
            "Win Rate %": round(100.0 * float((sub["effective_pnl"] > 0).mean()), 1) if len(sub) else np.nan,
            "Asymmetric %": round(100.0 * float(sub["is_asymmetric_wings"].mean()), 1) if len(sub) else np.nan,
            "Violations (ml<=0|loss>ml)": int(sub["wing_violation"].sum()),
        }
    )

print("\n=== Pre-Iron-Butterfly (7->2d) by Wider Wing Width (% of Spot) ===")
print(pd.DataFrame(ib_wing_rows).to_string(index=False))

fig, axes = plt.subplots(1, 2, figsize=(13, 4.2))
bx = np.arange(len(IV_LABELS))
bw = 0.36
axes[0].bar(bx - bw / 2, pre_iv_tbl["Mean P&L ($)"].fillna(0), width=bw, label="Pre-Calendar", color="#1f77b4", alpha=0.88)
axes[0].bar(bx + bw / 2, cross_iv_tbl["Mean P&L ($)"].fillna(0), width=bw, label="Cross-Calendar", color="#ff7f0e", alpha=0.88)
axes[0].axhline(0, color="black", linewidth=0.9)
axes[0].set_xticks(bx)
axes[0].set_xticklabels(IV_LABELS)
axes[0].set_xlabel("Entry IV Ratio (short_iv / long_iv)")
axes[0].set_ylabel("Mean Trade P&L ($)")
axes[0].set_title("Calendar Mean P&L ($) by iv_ratio_entry Bucket")
axes[0].legend(fontsize=8)

colors_ib = ["#d62728" if v else "#1f77b4" for v in ib_df["wing_violation"]]
axes[1].scatter(ib_df["wider_wing_pct"], ib_df["effective_pnl"], c=colors_ib, alpha=0.65, edgecolors="white", linewidth=0.4)
axes[1].axhline(0, color="black", linestyle="--", linewidth=0.9, alpha=0.6)
axes[1].set_xlabel("Actual Wider Wing Width (% of Entry Spot)")
axes[1].set_ylabel("Trade P&L ($)")
axes[1].set_title("Iron Butterfly P&L ($) vs Relative Wing Width (red = violation)")

plt.tight_layout()
plt.show()

# %% [markdown]
# ## 5. Diagnostic 4 — Audit of Pattern/Clustering Scripts (`06`–`09`) & `strategy_pattern_lib.py`
#
# Runs the exact `strategy_pattern_lib` pipeline on all four Q3 2025 artifacts to show
# why scripts `06`–`09` cannot establish per-stock persistence or vol-regime clusters on
# the current single-quarter baseline.
#
# **Latent code bugs identified in `notebooks/strategy_pattern_lib.py` (not edited here):**
# 1. `_design_matrix` drops NaN rows from `X` without returning the boolean keep-mask,
#    causing row-length mismatch crashes in `ols_robust`, `leave_one_stock_out_r2`, and
#    `_cluster_matrix` whenever any partial NaNs appear (e.g., once `PRICE_HISTORY_DIR` is enabled).
# 2. `per_stock_stats` checks `row["halves_agree"] is True`, which fails on `np.bool_(True)`
#    (identity comparison returns `False` for NumPy booleans).
# 3. `trades_df` uses raw `pnl` rather than `total_pnl_with_hedge`, drops non-calendar
#    IV/capital columns (`iv_entry`, `entry_debit`, `entry_credit`, `max_loss`), and
#    `_strategy_kind` fails to inspect `run_config.spread`.

# %%
import contextlib
import io

spl_rows = []
for label, fname in STRATEGIES:
    art_spl = spl.load_run_artifact(RUN_DIR / fname)
    df_spl = spl.trades_df(art_spl)
    st = spl.per_stock_stats(df_spl)
    insuff_pct = 100.0 * float((st["classification"] == "insufficient").mean())

    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        feats = spl.build_features(df_spl, price_dir=None)
        reg = spl.regression_study(feats)
        cl = spl.cluster_study(feats, n_perm=500)
    log_txt = buf.getvalue()

    dropped_line = ""
    for ln in log_txt.splitlines():
        if "Dropping all-NaN features:" in ln:
            dropped_line = ln.split("Dropping all-NaN features:")[-1].strip()

    max_spot_z = np.nan
    if cl is not None:
        prof = spl.cluster_feature_profile(cl)
        if "spot_at_entry" in prof.index:
            max_spot_z = float(prof.loc["spot_at_entry"].abs().max())

    spl_rows.append(
        {
            "Strategy": label,
            "spl strategy_kind": art_spl["strategy_kind"],
            "Trades": len(df_spl),
            "Symbols": int(df_spl["symbol"].nunique()),
            "Insufficient %": round(insuff_pct, 1),
            "Dropped All-NaN Features": dropped_line or "none",
            "OLS R2": round(reg["fit"]["r2"], 3) if reg else np.nan,
            "LOSO OOS R2": round(reg["oos_r2"], 3) if reg else np.nan,
            "KMeans k": int(cl["k"]) if cl else np.nan,
            "Perm p-val": round(cl["perm_pval"], 3) if cl else np.nan,
            "Max |spot z|": round(max_spot_z, 2) if np.isfinite(max_spot_z) else np.nan,
        }
    )

print("\n=== Diagnostic Audit of scripts 06-09 (strategy_pattern_lib) ===")
print(pd.DataFrame(spl_rows).to_string(index=False))

# %% [markdown]
# ## 6. Summary & Prioritized Next Steps
#
# - **Why headline P&L is negative across 3 of 4 strategies (combined `-$11,483.20`):**
#   Unfiltered entries (no `min_iv_ratio`, no liquidity/print gate, fixed `$10` iron butterfly
#   wings), heavy model-surface reliance (`58%`–`87%` of trades), `0-DTE` pin-risk exits,
#   tiny-debit `%` distortion on calendars, and inactive ADR-0006 `delta_drift = 0.10` hedging.
# - **Why `06`–`09` show no repeating edge or valid clusters yet:** Single-quarter data gives
#   ~1 trade per stock (`100%` `insufficient`), `PRICE_HISTORY_DIR` is `None`, straddle and iron
#   butterfly schema columns are dropped, and raw-dollar features cause k-means to isolate
#   high-price stock outliers (`max |spot z|` up to `~10`).
# - **Prioritized next steps:**
#   1. Run multi-year (2024–2025+) backtests with explicit `min_iv_ratio` (e.g. `1.2` / `1.3` on
#      both `atm-7-30` and `traded-legs`), `min_entry_cost >= $25`, and `min_exit_dte >= 1`.
#   2. Separate pure real-print evaluation from model-surface marks, and compare `fixed_window`
#      vs `density` fill policies (no silent fallbacks).
#   3. Replace fixed `--wing-width 10` on iron butterflies with `%` of spot or delta-based wings,
#      and add package static-arbitrage checks (`0 <= value <= wider_wing`).
#   4. Re-test hedging with delta-based triggers or a calibrated `delta_drift` threshold.
#   5. Fix the 3 latent bugs in `strategy_pattern_lib.py` and enable `PRICE_HISTORY_DIR` before
#      re-running `06`–`09` on multi-year outputs.
