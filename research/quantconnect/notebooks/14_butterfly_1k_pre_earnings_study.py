# %% [markdown]
# # Small-Account ($1,000) Pre-Earnings Symmetric Butterfly Study — Pure Mid Primary (2022–2025)
#
# Apples-to-apples follow-up to `research/quantconnect/notebooks/13_small_account_1k_pre_earnings_study.py`, replacing
# straddles/strangles with **6 strictly symmetric butterflies** (3 Long Iron Butterflies = capped
# long-vol straddles; 3 Long Call Butterflies = short-vol/pin debit flies) on QuantConnect OPRA
# minute `QuoteBar`s (Project `41523834`, FY2022–FY2025, `13,071` rows, ObjectStore prefix
# `pre_earnings_bfly_1k/`).
#
# **Pricing principle:** Every primary result, return table, debit-bin distribution, conditional
# curve, `$1,000` `T+1` portfolio simulation, and capital scaling sweep is reported at **pure
# OPRA mid-to-mid (`k = 0.00`, `$0` fees)**. Commissions (`$5.20` RT for 4 contracts) and real
# OPRA spreads (`k = 0.25 / 0.50 / 1.00`) appear in a dedicated **Fee & Spread Reference** section.

# %%
from __future__ import annotations

import io
import json
import os
from pathlib import Path

import matplotlib

if "get_ipython" not in globals():
    matplotlib.use("Agg")

import matplotlib.pyplot as plt
import matplotlib.ticker as mtick
import numpy as np
import pandas as pd

pd.set_option("display.max_columns", 30)
pd.set_option("display.width", 200)
plt.rcParams.update(
    {
        "figure.dpi": 130,
        "savefig.dpi": 150,
        "figure.facecolor": "white",
        "axes.facecolor": "#fbfcfd",
        "axes.grid": True,
        "grid.alpha": 0.28,
        "grid.linestyle": "--",
        "axes.spines.top": False,
        "axes.spines.right": False,
        "axes.titlesize": 10.5,
        "axes.titleweight": "bold",
        "axes.labelsize": 9.0,
        "xtick.labelsize": 8.0,
        "ytick.labelsize": 8.0,
        "legend.fontsize": 7.6,
        "text.parse_math": False,
    }
)

IN_QC_QUANTBOOK = "QuantBook" in globals()
if IN_QC_QUANTBOOK:
    qb = QuantBook()  # noqa: F821
    RAW_FRAMES = [
        pd.read_csv(io.StringIO(qb.object_store.read(f"pre_earnings_bfly_1k/trades_{y}.csv")))
        for y in (2022, 2023, 2024, 2025)
        if qb.object_store.contains_key(f"pre_earnings_bfly_1k/trades_{y}.csv")
    ]
    QC_RAW_DF = pd.concat(RAW_FRAMES, ignore_index=True) if RAW_FRAMES else pd.DataFrame()
    print(f"[QuantBook mode] Loaded {len(QC_RAW_DF)} raw butterfly rows from QC ObjectStore.")
    SUMMARY = None
    OUT_DIR = Path(".")
else:
    SCRIPT_DIR = Path(__file__).resolve().parent if "__file__" in globals() else Path.cwd() / "research" / "quantconnect" / "notebooks"
    if not (SCRIPT_DIR / "output").exists():
        SCRIPT_DIR = Path.cwd()
    OUT_DIR = Path(os.environ.get("QC_OUT_DIR") or SCRIPT_DIR / "output" / "butterfly_1k")
    SUMMARY_PATH = OUT_DIR / "qc_summary_butterfly_2022_2025.json"
    SUMMARY = json.loads(SUMMARY_PATH.read_text(encoding="utf-8"))
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    REQUIRED = {
        "meta", "funnels", "overview_4yr", "afford", "debit_bins", "cond",
        "port_1k", "monthly_curves", "cap_sweep", "cap_sweep_10pct", "fee_spread_ref", "backtests",
    }
    missing = REQUIRED - set(SUMMARY)
    assert not missing, f"Missing sections in {SUMMARY_PATH}: {missing}"
    print(
        f"[Local mode] Loaded {SUMMARY_PATH.name} | rows={SUMMARY['meta']['total_rows']} "
        f"| lt$50={SUMMARY['meta']['lt50_debit']} | years={SUMMARY['meta']['years']} "
        f"| ref_comm_rt=${SUMMARY['meta']['ref_comm_rt']:.2f}"
    )

# %%
YEARS = ("2022", "2023", "2024", "2025")
YEAR_COLORS = {"2022": "#c0392b", "2023": "#2980b9", "2024": "#27ae60", "2025": "#8e44ad"}
DEBIT_LABELS = ["$0-100", "$100-250", "$250-500", "$500-1k", "$1k+"]
DRAG_LABELS = ["$50-100", "$100-200", "$200-300", "$300-500", "$500-1k", "$1k+"]
VEH_LABELS = {
    "long_ib_5pct_monthly": "Long IB ±5% (Monthly)",
    "long_ib_10pct_monthly": "Long IB ±10% (Monthly)",
    "long_ib_5pct_front": "Long IB ±5% (Front)",
    "long_cfly_5pct_monthly": "Long Call Fly ±5% (Monthly)",
    "long_cfly_10pct_monthly": "Long Call Fly ±10% (Monthly)",
    "long_cfly_5pct_front": "Long Call Fly ±5% (Front)",
}
VEH_COLORS = {
    "long_ib_5pct_monthly": "#1f4e79",
    "long_ib_10pct_monthly": "#2e8b57",
    "long_ib_5pct_front": "#4a90d9",
    "long_cfly_5pct_monthly": "#c0392b",
    "long_cfly_10pct_monthly": "#d97706",
    "long_cfly_5pct_front": "#9b59b6",
}


def _save_show(fig: plt.Figure, name: str) -> None:
    if not IN_QC_QUANTBOOK:
        path = OUT_DIR / name
        fig.savefig(path, bbox_inches="tight", facecolor="white")
        print(f"  saved chart -> {path}")
    if "get_ipython" in globals() or IN_QC_QUANTBOOK:
        plt.show()
    plt.close(fig)


if SUMMARY is not None:
    print("\n=== QUANTCONNECT CLOUD RUNS ===")
    for k, v in SUMMARY["backtests"].items():
        print(f"  {k:14s}: {v['backtest_id']} | {v['status']} | {v['url']}")

    print("\n=== 1. COLLECTION COVERAGE & STATIC-ARB CHECKS (2022-2025) ===")
    f_rows = []
    for yr in YEARS:
        fn = SUMMARY["funnels"][yr]
        ok = fn.get("valid_rows_by_vehicle", {})
        arb = fn.get("static_arb_by_vehicle", {})
        f_rows.append({
            "year": yr, "eodhd": fn.get("eodhd_all"), "events": fn.get("total_events"),
            "rows": fn.get("total_rows"), "csv_B": fn.get("csv_bytes"),
            "ib5m_ok": ok.get("long_ib_5pct_monthly"), "ib5m_arb": arb.get("long_ib_5pct_monthly"),
            "ib10m_ok": ok.get("long_ib_10pct_monthly"), "ib10m_arb": arb.get("long_ib_10pct_monthly"),
            "cf5m_ok": ok.get("long_cfly_5pct_monthly"), "cf5m_arb": arb.get("long_cfly_5pct_monthly"),
            "corp_act": fn.get("skips", {}).get("corp_action"), "errs": fn.get("skips", {}).get("err"),
        })
    print(pd.DataFrame(f_rows).to_string(index=False))

    print("\n=== 2. 4-YEAR PURE MID OVERVIEW (k=0.00, $0 FEES, debit >= $50) ===")
    ov_rows = []
    for lbl, b in SUMMARY["overview_4yr"].items():
        p = b["pooled"]
        rec = {
            "slice": lbl, "n": p["n"], "deb_p50": p.get("deb_p50"), "wing_p50": p.get("wing_p50"),
            "spd_p50%": p.get("spd_p50"), "win%": p.get("win"),
            "mid_mean%": p.get("mid"), "mid_p50%": p.get("p50"),
            "p10/p90%": f"{p.get('p10', 0):.0f}/{p.get('p90', 0):.0f}" if p["n"] else "",
            "mid_$": p.get("pnl"), "t_cl": p.get("t_cl"), "ex3%": p.get("ex3"),
        }
        for yr in YEARS:
            rec[yr] = b["by_year"][yr].get("mid")
        ov_rows.append(rec)
    print(pd.DataFrame(ov_rows).to_string(index=False))

    print("\n=== 2b. GREEK ATTRIBUTION (MID, $/contract) ===")
    g_rows = []
    for lbl in (
        "long_ib_5pct_monthly_t100", "long_ib_10pct_monthly_t100", "long_ib_5pct_front_t100",
        "long_cfly_5pct_monthly_t100", "long_cfly_10pct_monthly_t100", "long_cfly_5pct_front_t100",
    ):
        p = SUMMARY["overview_4yr"][lbl]["pooled"]
        g_rows.append({
            "slice": lbl, "n": p["n"], "Vega_$": p.get("v_pnl"), "Theta_$": p.get("th_pnl"),
            "Gamma_$": p.get("g_pnl"), "mid_mean%": p.get("mid"), "mid_$": p.get("pnl"),
        })
    print(pd.DataFrame(g_rows).to_string(index=False))

# %%
# --- Question 1: Affordability & Debit-Size Selection Bias (PURE MID) ---
if SUMMARY is not None:
    print("\n=== 3. AFFORDABILITY (% OF VALID EVENTS WITH 1-CONTRACT MID DEBIT <= CAP) ===")
    af_rows = []
    for uni in ("top100_px15", "all_liquid"):
        for qual in ("all_quotes", "spd20"):
            for v, d in SUMMARY["afford"][uni][qual].items():
                af_rows.append({
                    "universe": uni, "quotes": qual, "vehicle": v, "n": d["n"],
                    "<=$100": d["pct_le"]["100"], "<=$250": d["pct_le"]["250"],
                    "<=$500": d["pct_le"]["500"], "<=$1k": d["pct_le"]["1000"],
                    "p25_$": d["q"]["p25"], "p50_$": d["q"]["p50"], "p75_$": d["q"]["p75"], "p90_$": d["q"]["p90"],
                })
    print(pd.DataFrame(af_rows).to_string(index=False))

    print("\n=== 4. DEBIT-SIZE BIN DISTRIBUTIONS (all_liquid, PURE MID, 2022-2025 POOLED) ===")
    for v in VEH_LABELS:
        print(f"\n  [{v}]")
        pb = SUMMARY["debit_bins"][v]["pooled"]
        tot_n = sum(pb[l]["n"] for l in DEBIT_LABELS)
        rows = []
        for lbl in DEBIT_LABELS:
            s = pb[lbl]
            if s["n"] == 0:
                continue
            rows.append({
                "bin": lbl, "n": s["n"], "share%": round(100.0 * s["n"] / max(1, tot_n), 1),
                "deb_p50": s["deb_p50"], "wing_p50": s["wing_p50"], "spd%": s["spd_p50"],
                "mid_mean%": s["mid"], "mid_p50%": s["p50"],
                "p10/p90%": f"{s['p10']:.0f}/{s['p90']:.0f}",
                "win%": s["win"], "t_cl": s["t_cl"], "ex3%": s["ex3"], "mid_$": s["pnl"],
            })
        print(pd.DataFrame(rows).to_string(index=False))

    # --- Figure 1: Affordability CDF & Debit-Bin Returns (Pure Mid) ---
    fig, axes = plt.subplots(2, 2, figsize=(13.6, 9.2))
    fig.suptitle("Q1 — Butterfly Affordability & Debit-Size Distributions (Pure OPRA Mid, 2022–2025)", y=0.985)
    xs = [100, 200, 250, 333, 500, 750, 1000]
    for ax, uni, title in (
        (axes[0, 0], "top100_px15", "Top-100 Liquid Stocks (all valid quotes): 1-Lot Mid Debit CDF"),
        (axes[0, 1], "all_liquid", "All Liquid Incl. Rank 101–300 (all valid quotes): CDF"),
    ):
        for v, lbl in VEH_LABELS.items():
            d = SUMMARY["afford"][uni]["all_quotes"][v]
            ys = [d["pct_le"][str(x)] for x in xs]
            ax.plot(xs, ys, marker="o", lw=1.9, color=VEH_COLORS[v], label=f"{lbl} (p50=${d['q']['p50']:.0f})")
        ax.axvline(250, color="#7f8c8d", ls=":", lw=1.0)
        ax.axvline(500, color="#7f8c8d", ls="--", lw=1.0)
        ax.set_title(title)
        ax.set_xlabel("Max 1-Contract Debit ($)")
        ax.set_ylabel("% of Valid Events Affordable")
        ax.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
        ax.set_ylim(0, 100)
        ax.legend(loc="lower right", fontsize=7.0)

    for ax, veh, title in (
        (axes[1, 0], "long_ib_5pct_monthly", "Long Iron Fly ±5% (Monthly) — Pure Mid Return vs Debit Bin"),
        (axes[1, 1], "long_cfly_5pct_monthly", "Long Call Fly ±5% (Monthly) — Pure Mid Return vs Debit Bin"),
    ):
        pb = SUMMARY["debit_bins"][veh]["pooled"]
        by = SUMMARY["debit_bins"][veh]["by_year"]
        x = np.arange(len(DEBIT_LABELS))
        means = [pb[l]["mid"] if pb[l]["n"] else np.nan for l in DEBIT_LABELS]
        meds = [pb[l]["p50"] if pb[l]["n"] else np.nan for l in DEBIT_LABELS]
        p25s = [pb[l]["p25"] if pb[l]["n"] else np.nan for l in DEBIT_LABELS]
        p75s = [pb[l]["p75"] if pb[l]["n"] else np.nan for l in DEBIT_LABELS]
        ns = [pb[l]["n"] for l in DEBIT_LABELS]
        ax.bar(x, means, width=0.56, color="#cbd5e1", edgecolor="#475569", lw=0.8, label="Mean (pure mid)")
        ax.plot(x, meds, "ko-", lw=1.5, ms=4.5, label="Median")
        for xi, lo, hi, n in zip(x, p25s, p75s, ns):
            if n > 0:
                ax.plot([xi, xi], [lo, hi], color="#334155", lw=1.2, alpha=0.65)
        for yr in YEARS:
            yv = [by[yr][l].get("mid") if by[yr][l]["n"] >= 8 else np.nan for l in DEBIT_LABELS]
            ax.plot(x, yv, marker=".", ms=5, lw=1.0, alpha=0.75, color=YEAR_COLORS[yr], label=yr)
        ax.axhline(0, color="black", lw=1.0)
        ax.axvspan(-0.45, 2.45, color="#fef3c7", alpha=0.28, label="<= $500 zone")
        ax.set_xticks(x)
        ax.set_xticklabels([f"{l}\n(n={n})" for l, n in zip(DEBIT_LABELS, ns)])
        ax.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
        ax.set_ylabel("Pure Mid Return per Trade (k=0, $0 fees)")
        ax.set_title(title)
        ax.legend(ncol=3, loc="upper left", fontsize=6.9)

    plt.tight_layout(rect=[0, 0, 1, 0.96])
    _save_show(fig, "01_butterfly_affordability_and_debit_bins_mid.png")

# %%
# --- Conditional Distributions Across Regimes (PURE MID) ---
if SUMMARY is not None:
    print("\n=== 5. CONDITIONAL DISTRIBUTIONS (PURE MID, 2022-2025) ===")
    for veh in ("long_ib_5pct_monthly", "long_ib_10pct_monthly", "long_cfly_5pct_monthly"):
        for feat in ("combo_spd_pct", "spot_e", "iv_e", "iv_rv_ratio", "wing_pct"):
            print(f"\n  [{veh} | {feat}]")
            pm = SUMMARY["cond"][veh][feat]["pooled"]
            by = SUMMARY["cond"][veh][feat]["by_year"]
            rows = []
            for lbl, p in pm.items():
                if p["n"] == 0:
                    continue
                rec = {"bin": lbl, "n": p["n"], "deb_p50": p["deb"], "spd%": p["spd"], "win%": p["win"], "mid%": p["mid"], "p50%": p["p50"]}
                for yr in YEARS:
                    rec[yr] = by[yr].get(lbl)
                rows.append(rec)
            print(pd.DataFrame(rows).to_string(index=False))

    fig, axes = plt.subplots(2, 2, figsize=(13.6, 8.8))
    fig.suptitle("Butterfly Conditional Curves Across Regimes (Pure OPRA Mid, 2022–2025)", y=0.985)
    panels = [
        (axes[0, 0], "long_ib_5pct_monthly", "combo_spd_pct", "Long IB ±5% (Monthly): Combo Spread %"),
        (axes[0, 1], "long_cfly_5pct_monthly", "combo_spd_pct", "Long Call Fly ±5% (Monthly): Combo Spread %"),
        (axes[1, 0], "long_ib_5pct_monthly", "spot_e", "Long IB ±5% (Monthly): Underlying Spot ($)"),
        (axes[1, 1], "long_ib_5pct_monthly", "iv_rv_ratio", "Long IB ±5% (Monthly): Entry IV / RV_20d"),
    ]
    for ax, veh, feat, title in panels:
        pm = SUMMARY["cond"][veh][feat]["pooled"]
        by = SUMMARY["cond"][veh][feat]["by_year"]
        labels = list(pm.keys())
        x = np.arange(len(labels))
        pooled = [pm[l].get("mid") if pm[l]["n"] > 0 else np.nan for l in labels]
        ns = [pm[l]["n"] for l in labels]
        for yr in YEARS:
            yv = [by[yr].get(l) if by[yr].get(l) is not None else np.nan for l in labels]
            ax.plot(x, yv, marker="o", ms=4, lw=1.25, alpha=0.80, color=YEAR_COLORS[yr], label=yr)
        ax.plot(x, pooled, marker="s", ms=6, lw=2.5, color="#111827", label="Pooled 22–25")
        ax.axhline(0, color="black", lw=1.0, ls="--")
        ax.set_xticks(x)
        ax.set_xticklabels([f"{l}\n(n={n})" for l, n in zip(labels, ns)], fontsize=7.6)
        ax.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
        ax.set_ylabel("Mean Pure Mid Return (%)")
        ax.set_title(title)
        ax.legend(ncol=3, fontsize=7.2)

    plt.tight_layout(rect=[0, 0, 1, 0.96])
    _save_show(fig, "02_butterfly_conditional_by_year_mid.png")

# %%
# --- $1,000 Cash-Account (T+1) Survival (PURE MID PRIMARY) ---
if SUMMARY is not None:
    print("\n=== 6. $1,000 CASH-ACCOUNT (T+1) PORTFOLIO SURVIVAL — PURE MID PRIMARY (2022-2025) ===")
    p_rows = []
    for r in SUMMARY["port_1k"]:
        if r.get("n_pool", 0) == 0:
            continue
        bt = r.get("boot", {})
        yr = r.get("t_yr", {})
        p_rows.append({
            "strategy": r["label"], "c": r["conc"], "pool": r["n_pool"],
            "taken": r["t_taken"], "miss$": r["t_miss_c"], "missS": r["t_miss_s"],
            "end_mid_$": r["t_final"], "ann_mid_$": r["t_ann"], "cagr%": r["t_cagr"],
            "dd%": r["t_dd"], "st": r["t_st"],
            "22_$": yr.get("2022"), "23_$": yr.get("2023"), "24_$": yr.get("2024"), "25_$": yr.get("2025"),
            "mc50_$": r["mc_p50"], "bt_dd95%": bt.get("dd_p95"), "bt_st95": bt.get("st_p95"),
            "bt_dd50%": bt.get("p_dd50"), "bt_l500%": bt.get("p_l500"),
            "ref_comm_$": r["ref_comm"], "ref_end_c_$": r["ref_end_c"],
        })
    p_df = pd.DataFrame(p_rows)
    print(p_df.to_string(index=False))

    fig, axes = plt.subplots(1, 2, figsize=(14.2, 5.4), gridspec_kw={"width_ratios": [1.35, 1.0]})
    fig.suptitle("Q3 — $1,000 Cash-Account (T+1) Survival at Pure OPRA Mid (2022–2025, $0 Fees)", y=1.01)

    ax = axes[0]
    styles = {
        "IB5m_t100_c2": ("Long IB ±5% Top100 (c=2)", "#1f4e79", "-"),
        "IB5m_all_c2": ("Long IB ±5% All (c=2)", "#4a90d9", "--"),
        "IB10m_t100_c1": ("Long IB ±10% Top100 (c=1)", "#2e8b57", "-"),
        "IB5f_all_c2": ("Long IB ±5% Front All (c=2)", "#16a085", ":"),
        "CF5m_t100_c2": ("Long Call Fly ±5% Top100 (c=2)", "#c0392b", "-"),
        "CF5m_all_c2": ("Long Call Fly ±5% All (c=2)", "#e67e22", "--"),
        "CF5f_all_c2": ("Long Call Fly ±5% Front All (c=2)", "#9b59b6", ":"),
    }
    for key, (lbl, col, ls) in styles.items():
        mc = SUMMARY["monthly_curves"].get(key)
        if not mc:
            continue
        dts = pd.to_datetime(["2021-12-31"] + [f"{m}-28" for m in sorted(mc)])
        vals = [1000.0] + [mc[m] for m in sorted(mc)]
        ax.plot(dts, vals, color=col, ls=ls, lw=1.9, label=f"{lbl} (end ${vals[-1]:,.0f})")
    ax.axhline(1000, color="black", lw=1.0, ls="--", alpha=0.6)
    ax.axhline(500, color="#dc2626", lw=0.9, ls=":", alpha=0.7, label="50% Lockout ($500)")
    ax.set_yscale("log")
    ax.set_yticks([100, 250, 500, 1000, 1500, 2000])
    ax.yaxis.set_major_formatter(mtick.StrMethodFormatter("${x:,.0f}"))
    ax.yaxis.set_minor_formatter(mtick.NullFormatter())
    ax.set_title("Monthly Equity Trajectories (Log Scale, Pure Mid)")
    ax.set_ylabel("Account Equity ($)")
    ax.legend(fontsize=7.1, loc="lower left")

    ax = axes[1]
    show_s = ["IB5m_t100_c2", "IB5m_all_c2", "IB5m_le500_c2", "IB10m_t100_c1", "IB5f_all_c2", "CF5m_t100_c2", "CF5m_all_c2", "CF5f_all_c2"]
    sub_p = p_df[p_df["strategy"].isin(show_s)].set_index("strategy").loc[show_s]
    y = np.arange(len(show_s))
    ax.barh(y - 0.18, sub_p["bt_dd50%"], height=0.35, color="#dc2626", alpha=0.82, label="Boot P(MaxDD >= 50%)")
    ax.barh(y + 0.18, sub_p["bt_l500%"], height=0.35, color="#f59e0b", alpha=0.85, label="Boot P(Equity < $500)")
    for yi, dd50, l500 in zip(y, sub_p["bt_dd50%"], sub_p["bt_l500%"]):
        ax.text(dd50 + 1.0, yi - 0.18, f"{dd50:.1f}%", va="center", fontsize=6.9)
        ax.text(l500 + 1.0, yi + 0.18, f"{l500:.1f}%", va="center", fontsize=6.9)
    ax.set_yticks(y)
    ax.set_yticklabels(show_s, fontsize=7.8)
    ax.invert_yaxis()
    ax.set_xlim(0, 112)
    ax.xaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    ax.set_title("Weekly-Block Bootstrap Risk of Ruin (Pure Mid, 1,000 Paths)")
    ax.set_xlabel("Probability Across 4-Year Path (%)")
    ax.legend(fontsize=7.3, loc="upper center", bbox_to_anchor=(0.5, -0.14), ncol=2)

    plt.tight_layout(rect=[0, 0.05, 1, 0.98])
    _save_show(fig, "03_butterfly_1k_survival_mid.png")

# %%
# --- Capital Scaling Sweep (PURE MID PRIMARY) ---
if SUMMARY is not None:
    print("\n=== 7. CAPITAL SCALING SWEEP — PURE MID PRIMARY (DYNAMIC 1..5 SLOTS, 2022-2025) ===")
    for strat, items in SUMMARY["cap_sweep"].items():
        print(f"\n  [{strat}]")
        rows = [{
            "cap_$": int(r["cap"]), "c": r["conc"], "slot%": round(r["frac"] * 100), "aff%": r["aff"],
            "taken": r["t_taken"], "miss$": r["t_miss_c"], "end_mid_$": r["t_final"], "ann_mid_$": r["t_ann"],
            "cagr%": r["t_cagr"], "dd%": r["t_dd"], "22-23_$": r["p22_23"], "24-25_$": r["p24_25"],
            "bt_dd50%": r["boot"]["p_dd50"], "mc50_$": r["mc_p50"], "ref_comm_$": r["ref_comm"], "ref_end_c_$": r["ref_end_c"],
        } for r in items]
        print(pd.DataFrame(rows).to_string(index=False))

    print("\n=== 7b. CONSERVATIVE 10%-PER-TRADE CAP — PURE MID PRIMARY (c=5, max 50% deployed) ===")
    for strat, items in SUMMARY["cap_sweep_10pct"].items():
        print(f"\n  [{strat} | 10% cap]")
        rows = [{
            "cap_$": int(r["cap"]), "aff%": r["aff"], "taken": r["t_taken"],
            "end_mid_$": r["t_final"], "ann_mid_$": r["t_ann"], "cagr%": r["t_cagr"],
            "dd%": r["t_dd"], "22-23_$": r["p22_23"], "24-25_$": r["p24_25"],
            "bt_dd50%": r["boot"]["p_dd50"], "mc50_$": r["mc_p50"], "ref_comm_$": r["ref_comm"], "ref_end_c_$": r["ref_end_c"],
        } for r in items]
        print(pd.DataFrame(rows).to_string(index=False))

    fig, axes = plt.subplots(1, 3, figsize=(15.0, 4.9))
    fig.suptitle("Q4 — Butterfly Capital Scaling at Pure OPRA Mid ($500 → $50k, $0 Fees)", y=1.01)
    cstyles = {
        "IB5m_t100": ("Long IB ±5% Top100", "#1f4e79", "o"),
        "IB10m_t100": ("Long IB ±10% Top100", "#2e8b57", "s"),
        "CF5m_t100": ("Long Call Fly ±5% Top100", "#c0392b", "^"),
    }
    for strat, (lbl, col, mk) in cstyles.items():
        sub = SUMMARY["cap_sweep"][strat]
        caps = [r["cap"] for r in sub]
        axes[0].plot(caps, [r["aff"] for r in sub], marker=mk, lw=1.9, color=col, label=lbl)
        axes[1].plot(caps, [r["t_cagr"] for r in sub], marker=mk, lw=1.9, color=col, label=lbl)
        axes[2].plot(caps, [r["boot"]["p_dd50"] for r in sub], marker=mk, lw=1.9, color=col, label=lbl)
    axes[0].set_title("Universe Reachable Within Slot Budget")
    axes[0].set_ylabel("% of Eligible Trades <= Slot Cap")
    axes[0].yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    axes[0].set_ylim(0, 105)
    axes[1].axhline(0, color="black", lw=1.0, ls="--")
    axes[1].set_title("4-Year Pure Mid CAGR")
    axes[1].set_ylabel("CAGR (%)")
    axes[1].yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    axes[2].axhline(20, color="#dc2626", lw=0.9, ls=":", label="20% DD50 line")
    axes[2].set_title("Bootstrap P(MaxDD >= 50%) — Pure Mid")
    axes[2].set_ylabel("Probability (%)")
    axes[2].yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    axes[2].set_ylim(0, 105)
    for ax in axes:
        ax.set_xscale("log")
        ax.set_xticks([500, 1000, 2000, 5000, 10000, 25000, 50000])
        ax.set_xticklabels(["$0.5k", "$1k", "$2k", "$5k", "$10k", "$25k", "$50k"])
        ax.set_xlabel("Starting Capital")
        ax.legend(fontsize=7.3)
    plt.tight_layout()
    _save_show(fig, "04_butterfly_capital_scaling_mid.png")

# %%
# --- SEPARATE REFERENCE SECTION: Fees ($5.20 RT) & Real OPRA Spreads ---
if SUMMARY is not None:
    print("\n=== 8. [REFERENCE ONLY] FEE ($5.20 RT, 4 LOTS) & REAL OPRA SPREAD DRAG ===")
    for qual in ("all_quotes", "spd20"):
        for v in ("long_ib_5pct_monthly", "long_ib_10pct_monthly", "long_cfly_5pct_monthly", "long_cfly_5pct_front"):
            print(f"\n  [REF | {qual} | {v}]")
            dm = SUMMARY["fee_spread_ref"][qual][v]
            rows = [{
                "bin": l, "n": d["n"], "mid%": d["mid_p"], "comm%": -d["comm_p"], "mid-comm%": d["mc_p"],
                "spd25%": -d["s25_p"], "net_k25%": d["n25_p"], "net_k50%": d["n50_p"], "net_k100%": d["n100_p"], "be_k": d["be_k"],
            } for l in DRAG_LABELS for d in (dm[l],) if d["n"] > 0]
            print(pd.DataFrame(rows).to_string(index=False))

    fig, axes = plt.subplots(1, 3, figsize=(15.0, 4.9), sharey=True)
    fig.suptitle("[Reference Only] $5.20 RT Commission & OPRA Spread Drag vs. Pure Mid Return (All Quotes)", y=1.01)
    for ax, veh in zip(axes, ("long_ib_5pct_monthly", "long_ib_10pct_monthly", "long_cfly_5pct_monthly")):
        dm = SUMMARY["fee_spread_ref"]["all_quotes"][veh]
        x = np.arange(len(DRAG_LABELS))
        w = 0.28
        comm_d = np.array([dm[l]["comm_p"] if dm[l]["n"] else 0.0 for l in DRAG_LABELS])
        s25 = np.array([dm[l]["s25_p"] if dm[l]["n"] else 0.0 for l in DRAG_LABELS])
        mid_l = np.array([dm[l]["mid_p"] if dm[l]["n"] else np.nan for l in DRAG_LABELS])
        ax.bar(x - w / 2, comm_d, width=w, color="#64748b", label="Commission ($5.20 RT)")
        ax.bar(x + w / 2, comm_d, width=w, color="#64748b")
        ax.bar(x + w / 2, s25, width=w, bottom=comm_d, color="#2563eb", label="Comm + Spread (k=0.25)")
        ax.plot(x, mid_l, "ko--", lw=1.6, ms=5, label="Pure Mid return (%)")
        ax.axhline(0, color="black", lw=0.8)
        ax.set_xticks(x)
        ax.set_xticklabels(DRAG_LABELS, rotation=20, ha="right")
        ax.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
        ax.set_ylim(-10, 22)
        ax.set_title(VEH_LABELS[veh])
        if ax is axes[0]:
            ax.set_ylabel("Pure Mid Return / Cost Drag (% of Debit)")
        ax.legend(fontsize=7.2, loc="upper right")
    plt.tight_layout()
    _save_show(fig, "05_butterfly_fee_and_spread_reference.png")

print("\nDone.")
