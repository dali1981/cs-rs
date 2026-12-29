# %% [markdown]
# # Small-Account ($1,000) Pre-Earnings Long-Volatility Viability Study (2022–2025)
#
# Distributions-first evaluation of whether pre-earnings long volatility (`W10_monthly` ATM straddle,
# `W10_front` ATM straddle, `±5%` / `±10%` monthly strangles, `±5%` front strangle) is viable with
# **$1,000 total starting capital** on real QuantConnect OPRA minute `QuoteBar`s (Project `41523834`,
# FY2022–FY2025, `11,105` trade rows across `2,425` events, zero upfront debit/spread/IV-RV cutoffs).
#
# Dual-mode execution:
# - **Local / Zed Jupyter kernel / CLI:** loads aggregated results from
#   `research/quantconnect/notebooks/output/small_account_1k/qc_summary_2022_2025.json` (no raw OPRA export).
# - **QuantConnect Research (`QuantBook`):** reads `pre_earnings_1k/trades_{2022..2025}.csv` directly
#   from `qb.object_store` and renders row-level histograms & diagnostics.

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
        "legend.fontsize": 7.8,
        "text.parse_math": False,
    }
)

IN_QC_QUANTBOOK = "QuantBook" in globals()
if IN_QC_QUANTBOOK:
    qb = QuantBook()  # noqa: F821
    RAW_FRAMES = []
    for _yr in (2022, 2023, 2024, 2025):
        _key = f"pre_earnings_1k/trades_{_yr}.csv"
        if qb.object_store.contains_key(_key):
            RAW_FRAMES.append(pd.read_csv(io.StringIO(qb.object_store.read(_key))))
    QC_RAW_DF = pd.concat(RAW_FRAMES, ignore_index=True) if RAW_FRAMES else pd.DataFrame()
    print(f"[QuantBook mode] Loaded {len(QC_RAW_DF)} raw trade rows from QC ObjectStore.")
    SUMMARY = None
    OUT_DIR = Path(".")
else:
    SCRIPT_DIR = Path(__file__).resolve().parent if "__file__" in globals() else Path.cwd() / "research" / "quantconnect" / "notebooks"
    if not (SCRIPT_DIR / "output").exists():
        SCRIPT_DIR = Path.cwd()
    OUT_DIR = Path(os.environ.get("QC_OUT_DIR") or SCRIPT_DIR / "output" / "small_account_1k")
    SUMMARY_PATH = OUT_DIR / "qc_summary_2022_2025.json"
    SUMMARY = json.loads(SUMMARY_PATH.read_text(encoding="utf-8"))
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    REQUIRED = {
        "meta", "funnels", "baseline_4yr", "afford", "debit_bins", "drag",
        "cond", "hists", "port_1k", "monthly_curves", "cap_sweep", "cap_sweep_10pct", "backtests",
    }
    missing = REQUIRED - set(SUMMARY)
    assert not missing, f"Missing sections in {SUMMARY_PATH}: {missing}"
    print(
        f"[Local mode] Loaded {SUMMARY_PATH.name} | rows={SUMMARY['meta']['total_rows']} "
        f"| lt$50={SUMMARY['meta']['lt50_debit']} | years={SUMMARY['meta']['years']} "
        f"| fb_meta_overlap_2022={SUMMARY['meta'].get('fb_meta_overlap_2022')}"
    )

# %%
# --- Helper: Print & Assert QuantConnect Cloud Backtest Provenance + Coverage ---
YEARS = ("2022", "2023", "2024", "2025")
YEAR_COLORS = {"2022": "#c0392b", "2023": "#2980b9", "2024": "#27ae60", "2025": "#8e44ad"}
DEBIT_LABELS = ["$0-100", "$100-250", "$250-500", "$500-1k", "$1k-2.5k", "$2.5k+"]
DRAG_LABELS = ["$50-100", "$100-200", "$200-300", "$300-500", "$500-1k", "$1k+"]
VEH_LABELS = {
    "straddle_monthly": "ATM Straddle (Monthly)",
    "straddle_front": "ATM Straddle (Front)",
    "strangle_5pct_monthly": "±5% Strangle (Monthly)",
    "strangle_10pct_monthly": "±10% Strangle (Monthly)",
    "strangle_5pct_front": "±5% Strangle (Front)",
}
VEH_COLORS = {
    "straddle_monthly": "#1f4e79",
    "straddle_front": "#4a90d9",
    "strangle_5pct_monthly": "#2e8b57",
    "strangle_10pct_monthly": "#d97706",
    "strangle_5pct_front": "#9b59b6",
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

    print("\n=== 1. COLLECTION COVERAGE & FUNNELS (2022-2025) ===")
    f_rows = []
    for yr in YEARS:
        fn = SUMMARY["funnels"][yr]
        te = fn.get("tier_events_sampled", {})
        ok = fn.get("valid_rows_by_vehicle", {})
        f_rows.append({
            "year": yr,
            "eodhd_all": fn.get("eodhd_all"),
            "events": fn.get("total_events"),
            "top100_px15": te.get("top100_px15"),
            "top100_lowpx": te.get("top100_lowpx"),
            "r101_300_lowpx": te.get("rank101_300_lowpx"),
            "total_rows": fn.get("total_rows"),
            "sm_ok": ok.get("straddle_monthly"),
            "st5m_ok": ok.get("strangle_5pct_monthly"),
            "corp_act": fn.get("skips", {}).get("corp_action"),
            "errs": fn.get("skips", {}).get("err"),
        })
    print(pd.DataFrame(f_rows).to_string(index=False))

    print("\n=== 2. 4-YEAR BASELINE & SELECTION-BIAS CANDIDATES (k=0.25 / 0.50 / 1.00, +$2.60 RT) ===")
    b_rows = []
    for rn, b in SUMMARY["baseline_4yr"].items():
        p = b["pooled"]
        rec = {
            "rule": rn,
            "n": p["n"],
            "deb_p50": p.get("deb_p50"),
            "spd_p50%": p.get("spd_p50"),
            "win%": p.get("win_k025"),
            "k025%": p.get("k025"),
            "p50%": p.get("k025_p50"),
            "k050%": p.get("k050"),
            "k100%": p.get("k100"),
            "pnl_$": p.get("pnl_k025"),
            "t_cl": p.get("t_cl"),
            "ex3%": p.get("ex3_k025"),
            "be_k": p.get("be_k"),
        }
        for yr in YEARS:
            rec[yr] = b["by_year"][yr].get("k025")
        b_rows.append(rec)
    print(pd.DataFrame(b_rows).to_string(index=False))

    print("\n=== 2b. GREEK ATTRIBUTION ON 4-YEAR BASELINE RULES ($/contract, mid) ===")
    g_rows = []
    for rn in ("R3_W10m_spd<=3%", "R5_W10m_tight10", "CAND_ST5m_spd5_all", "CAND_ST5m_spd5_le500", "CAND_ST5m_spd5_gt500", "CAND_SM_spd5_le500"):
        b = SUMMARY["baseline_4yr"][rn]["pooled"]
        g_rows.append({
            "rule": rn, "n": b["n"],
            "Vega_$": b.get("v_pnl"), "Theta_$": b.get("th_pnl"), "Gamma_$": b.get("g_pnl"),
            "gr_mean%": b.get("gr_mean"), "pnl_k025_$": b.get("pnl_k025"),
        })
    print(pd.DataFrame(g_rows).to_string(index=False))

# %%
# --- Question 1: Affordability & Debit-Size Selection Bias ---
if SUMMARY is not None:
    print("\n=== 3. AFFORDABILITY (% OF VALID EVENTS WITH 1-CONTRACT DEBIT <= CAP) ===")
    af_rows = []
    for uni in ("top100_px15", "all_liquid"):
        for qual in ("all_quotes", "tight10"):
            for v, d in SUMMARY["afford"][uni][qual].items():
                af_rows.append({
                    "universe": uni,
                    "quotes": qual,
                    "vehicle": v,
                    "n": d["n"],
                    "<=$100": d["pct_le"]["100"],
                    "<=$250": d["pct_le"]["250"],
                    "<=$500": d["pct_le"]["500"],
                    "<=$1k": d["pct_le"]["1000"],
                    "p25_$": d["q"]["p25"],
                    "p50_$": d["q"]["p50"],
                    "p75_$": d["q"]["p75"],
                    "p90_$": d["q"]["p90"],
                })
    print(pd.DataFrame(af_rows).to_string(index=False))

    print("\n=== 4. DEBIT-SIZE BIN DISTRIBUTIONS (all_liquid, 2022-2025 POOLED) ===")
    for v in ("straddle_monthly", "straddle_front", "strangle_5pct_monthly", "strangle_10pct_monthly", "strangle_5pct_front"):
        print(f"\n  [{v}]")
        rows = []
        pb = SUMMARY["debit_bins"]["all_liquid"][v]["pooled"]
        tot_n = sum(pb[lbl]["n"] for lbl in DEBIT_LABELS)
        for lbl in DEBIT_LABELS:
            s = pb[lbl]
            if s["n"] == 0:
                continue
            rows.append({
                "bin": lbl, "n": s["n"], "share%": round(100.0 * s["n"] / max(1, tot_n), 1),
                "S_p50": s["spot_p50"], "spd%": s["spd_p50"], "hs_c": s["hs_c_p50"], "comm%": s["comm_pct"],
                "gr%": s["gr_mean"], "k025%": s["k025"], "p50%": s["k025_p50"],
                "p10/p90%": f"{s['k025_p10']:.0f}/{s['k025_p90']:.0f}",
                "win%": s["win_k025"], "t_cl": s["t_cl"], "ex3%": s["ex3_k025"],
                "k050%": s["k050"], "k100%": s["k100"], "$k025": s["pnl_k025"],
            })
        print(pd.DataFrame(rows).to_string(index=False))

    # --- Figure 1: Affordability CDF & Debit-Bin Selection Bias ---
    fig, axes = plt.subplots(2, 2, figsize=(13.5, 9.2))
    fig.suptitle("Q1 — Affordability & Debit-Size Selection Bias (2022–2025 Real OPRA, W10)", y=0.985)

    ax = axes[0, 0]
    xs = [100, 200, 250, 333, 500, 750, 1000]
    for v, lbl in VEH_LABELS.items():
        d_t = SUMMARY["afford"]["top100_px15"]["tight10"][v]
        ys = [d_t["pct_le"][str(x)] for x in xs]
        ax.plot(xs, ys, marker="o", lw=2.0, color=VEH_COLORS[v], label=f"{lbl} (p50=${d_t['q']['p50']:.0f})")
    ax.axvline(250, color="#7f8c8d", ls=":", lw=1.0)
    ax.axvline(500, color="#7f8c8d", ls="--", lw=1.0)
    ax.set_title("Top-100 Liquid Stocks (tight <=10% quotes): 1-Contract CDF")
    ax.set_xlabel("Max 1-Contract Debit ($)")
    ax.set_ylabel("% of Valid Events Affordable")
    ax.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    ax.set_ylim(0, 100)
    ax.legend(loc="lower right")

    ax = axes[0, 1]
    for v, lbl in VEH_LABELS.items():
        d_a = SUMMARY["afford"]["all_liquid"]["tight10"][v]
        ys = [d_a["pct_le"][str(x)] for x in xs]
        ax.plot(xs, ys, marker="o", lw=2.0, color=VEH_COLORS[v], label=f"{lbl} (p50=${d_a['q']['p50']:.0f})")
    ax.axvline(250, color="#7f8c8d", ls=":", lw=1.0)
    ax.axvline(500, color="#7f8c8d", ls="--", lw=1.0)
    ax.set_title("All Liquid Incl. Rank 101–300 Lower-Priced (tight <=10%): CDF")
    ax.set_xlabel("Max 1-Contract Debit ($)")
    ax.set_ylabel("% of Valid Events Affordable")
    ax.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    ax.set_ylim(0, 100)
    ax.legend(loc="lower right")

    for ax, veh, title in (
        (axes[1, 0], "straddle_monthly", "ATM Straddle (Monthly) — Return Distribution vs Debit Bin"),
        (axes[1, 1], "strangle_5pct_monthly", "±5% Strangle (Monthly) — Return Distribution vs Debit Bin"),
    ):
        pb = SUMMARY["debit_bins"]["all_liquid"][veh]["pooled"]
        by = SUMMARY["debit_bins"]["all_liquid"][veh]["by_year"]
        x = np.arange(len(DEBIT_LABELS))
        means = [pb[l]["k025"] if pb[l]["n"] else np.nan for l in DEBIT_LABELS]
        meds = [pb[l]["k025_p50"] if pb[l]["n"] else np.nan for l in DEBIT_LABELS]
        p25s = [pb[l]["k025_p25"] if pb[l]["n"] else np.nan for l in DEBIT_LABELS]
        p75s = [pb[l]["k025_p75"] if pb[l]["n"] else np.nan for l in DEBIT_LABELS]
        ns = [pb[l]["n"] for l in DEBIT_LABELS]
        ax.bar(x, means, width=0.58, color="#cbd5e1", edgecolor="#475569", lw=0.8, label="Mean ret (k=0.25)")
        ax.plot(x, meds, "ko-", lw=1.5, ms=4.5, label="Median ret")
        for xi, lo, hi, n in zip(x, p25s, p75s, ns):
            if n > 0:
                ax.plot([xi, xi], [lo, hi], color="#334155", lw=1.2, alpha=0.65)
        for yr in YEARS:
            yv = [by[yr][l].get("k025") if by[yr][l]["n"] >= 8 else np.nan for l in DEBIT_LABELS]
            ax.plot(x, yv, marker=".", ms=5, lw=1.0, alpha=0.75, color=YEAR_COLORS[yr], label=yr)
        ax.axhline(0, color="black", lw=1.0)
        ax.axvspan(-0.45, 2.45, color="#fef3c7", alpha=0.28, label="<= $500 ($1k zone)")
        ax.set_xticks(x)
        ax.set_xticklabels([f"{l}\n(n={n})" for l, n in zip(DEBIT_LABELS, ns)])
        ax.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
        ax.set_ylabel("Net Return per Trade (k=0.25, +$2.60)")
        ax.set_ylim(-28, 32)
        ax.set_title(title)
        ax.legend(ncol=3, loc="upper left", fontsize=6.9)

    plt.tight_layout(rect=[0, 0, 1, 0.96])
    _save_show(fig, "01_affordability_and_debit_bins.png")

# %%
# --- Conditional Distributions by Continuous Features (03_distributions-first) ---
if SUMMARY is not None:
    print("\n=== 5. CONDITIONAL DISTRIBUTIONS ACROSS YEARS (k=0.25, +$2.60 RT) ===")
    for veh in ("straddle_monthly", "strangle_5pct_monthly"):
        for feat in ("combo_spd_pct", "spot_e", "iv_e", "iv_rv_ratio", "term_ratio"):
            print(f"\n  [{veh} | {feat}]")
            pd_m = SUMMARY["cond"][veh][feat]["pooled"]
            by_y = SUMMARY["cond"][veh][feat]["by_year"]
            rows = []
            for lbl, p in pd_m.items():
                if p["n"] == 0:
                    continue
                rec = {"bin": lbl, "n": p["n"], "deb_p50": p["deb"], "spd%": p["spd"], "win%": p["win"], "k025%": p["k025"], "p50%": p["p50"], "k050%": p["k050"], "k100%": p["k100"]}
                for yr in YEARS:
                    rec[yr] = by_y[yr].get(lbl)
                rows.append(rec)
            print(pd.DataFrame(rows).to_string(index=False))

    print("\n  [straddle_monthly | combo_spd_pct WHERE debit <= $500]")
    r_s = [{"bin": k, "n": v["n"], "deb": v.get("deb"), "win%": v.get("win"), "k025%": v.get("k025"), "k050%": v.get("k050"), "k100%": v.get("k100")}
           for k, v in SUMMARY["cond"]["straddle_monthly"]["combo_spd_le500"].items() if v["n"] > 0]
    print(pd.DataFrame(r_s).to_string(index=False))

    print("\n  [strangle_5pct_monthly | combo_spd_pct WHERE debit <= $500]")
    r_st = [{"bin": k, "n": v["n"], "deb": v.get("deb"), "win%": v.get("win"), "k025%": v.get("k025"), "k050%": v.get("k050"), "k100%": v.get("k100")}
            for k, v in SUMMARY["cond"]["strangle_5pct_monthly"]["combo_spd_le500"].items() if v["n"] > 0]
    print(pd.DataFrame(r_st).to_string(index=False))

    # --- Figure 2: Multi-year Conditional Feature Curves ---
    fig, axes = plt.subplots(2, 2, figsize=(13.5, 8.8))
    fig.suptitle("Distributions-First Conditional Curves Across Regimes (2022–2025, k=0.25)", y=0.985)
    panels = [
        (axes[0, 0], "straddle_monthly", "combo_spd_pct", "ATM Straddle (Monthly): Combo Spread %"),
        (axes[0, 1], "strangle_5pct_monthly", "combo_spd_pct", "±5% Strangle (Monthly): Combo Spread %"),
        (axes[1, 0], "straddle_monthly", "spot_e", "ATM Straddle (Monthly): Underlying Spot Price ($)"),
        (axes[1, 1], "straddle_monthly", "iv_rv_ratio", "ATM Straddle (Monthly): Entry IV / RV_20d"),
    ]
    for ax, veh, feat, title in panels:
        pd_m = SUMMARY["cond"][veh][feat]["pooled"]
        by_y = SUMMARY["cond"][veh][feat]["by_year"]
        labels = list(pd_m.keys())
        x = np.arange(len(labels))
        pooled = [pd_m[l].get("k025") if pd_m[l]["n"] > 0 else np.nan for l in labels]
        ns = [pd_m[l]["n"] for l in labels]
        for yr in YEARS:
            yv = [by_y[yr].get(l) if by_y[yr].get(l) is not None else np.nan for l in labels]
            ax.plot(x, yv, marker="o", ms=4, lw=1.25, alpha=0.80, color=YEAR_COLORS[yr], label=yr)
        ax.plot(x, pooled, marker="s", ms=6, lw=2.5, color="#111827", label="Pooled 22–25")
        ax.axhline(0, color="black", lw=1.0, ls="--")
        ax.set_xticks(x)
        ax.set_xticklabels([f"{l}\n(n={n})" for l, n in zip(labels, ns)], fontsize=7.6)
        ax.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
        ax.set_ylabel("Mean Net Return (k=0.25)")
        ax.set_title(title)
        ax.legend(ncol=3, fontsize=7.2)

    plt.tight_layout(rect=[0, 0, 1, 0.96])
    _save_show(fig, "02_conditional_distributions_by_year.png")

# %%
# --- Question 2: Exact Small-Ticket Fee & OPRA Spread Drag ---
if SUMMARY is not None:
    print("\n=== 6. FEE ($2.60 RT) & OPRA SPREAD DRAG WATERFALL (ALL QUOTES vs TIGHT<=10%) ===")
    for qual in ("all_quotes", "tight10"):
        for v in ("straddle_monthly", "strangle_5pct_monthly", "straddle_front"):
            print(f"\n  [{qual} | {v}]")
            dm = SUMMARY["drag"][qual][v]
            rows = []
            for lbl in DRAG_LABELS:
                d = dm[lbl]
                if d["n"] == 0:
                    continue
                rows.append({
                    "bin": lbl, "n": d["n"], "deb_p50": d["deb_p50"],
                    "gross%": d["gr_p"], "comm%": -d["comm_p"],
                    "spd_k25%": -d["spd025_p"], "net_k25%": d["net025_p"],
                    "spd_k50%": -d["spd050_p"], "net_k50%": d["net050_p"],
                    "spd_k100%": -d["spd100_p"], "net_k100%": d["net100_p"],
                    "gr_$": d["gr_u"], "spd25_$": -d["spd025_u"], "net25_$": d["net025_u"], "be_k": d["be_k"],
                })
            print(pd.DataFrame(rows).to_string(index=False))

    # --- Figure 3: Fee & Spread Drag Decomposition ---
    fig, axes = plt.subplots(1, 3, figsize=(15.0, 5.0), sharey=True)
    fig.suptitle("Q2 — Exact Fee ($2.60 RT) & OPRA Spread Drag by Ticket Size (2022–2025, All Valid Quotes)", y=1.01)
    for ax, veh in zip(axes, ("straddle_monthly", "straddle_front", "strangle_5pct_monthly")):
        dm = SUMMARY["drag"]["all_quotes"][veh]
        x = np.arange(len(DRAG_LABELS))
        w = 0.25
        comm_d = np.array([dm[l]["comm_p"] if dm[l]["n"] else 0.0 for l in DRAG_LABELS])
        s025_d = np.array([dm[l]["spd025_p"] if dm[l]["n"] else 0.0 for l in DRAG_LABELS])
        s050_d = np.array([dm[l]["spd050_p"] if dm[l]["n"] else 0.0 for l in DRAG_LABELS])
        s100_d = np.array([dm[l]["spd100_p"] if dm[l]["n"] else 0.0 for l in DRAG_LABELS])
        ax.bar(x - w, comm_d, width=w, color="#64748b", label="Commission ($2.60 RT)")
        ax.bar(x - w, s025_d, width=w, bottom=comm_d, color="#2563eb", label="Spread (k=0.25)")
        ax.bar(x, comm_d, width=w, color="#64748b")
        ax.bar(x, s050_d, width=w, bottom=comm_d, color="#d97706", label="Spread (k=0.50)")
        ax.bar(x + w, comm_d, width=w, color="#64748b")
        ax.bar(x + w, s100_d, width=w, bottom=comm_d, color="#dc2626", label="Spread (k=1.00 natural)")
        gross_line = np.array([dm[l]["gr_p"] if dm[l]["n"] else np.nan for l in DRAG_LABELS])
        ax.plot(x, gross_line, "ko--", lw=1.6, ms=5, label="Gross mid edge %")
        ax.set_xticks(x)
        ax.set_xticklabels(DRAG_LABELS, rotation=20, ha="right")
        ax.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
        ax.set_ylim(-5, 28)
        ax.set_title(VEH_LABELS[veh])
        if ax is axes[0]:
            ax.set_ylabel("Round-Trip Cost Drag / Gross Edge (% of Debit)")
        ax.legend(fontsize=7.3, loc="upper right")

    plt.tight_layout()
    _save_show(fig, "03_small_ticket_fee_spread_drag.png")

# %%
# --- Question 3: Portfolio Survival at $1,000 (T+1 Cash Account) ---
if SUMMARY is not None:
    print("\n=== 7. $1,000 CASH-ACCOUNT (T+1 SETTLEMENT) PORTFOLIO SURVIVAL (2022-2025) ===")
    p_rows = []
    for r in SUMMARY["port_1k"]:
        if r.get("n_pool", 0) == 0:
            continue
        bt = r.get("boot", {})
        yr = r.get("t_yr", {})
        p_rows.append({
            "strategy": r["label"], "k": r["k"], "c": r["conc"], "pool": r["n_pool"],
            "taken": r["t_taken"], "miss$": r["t_miss_cash"], "missS": r["t_miss_slot"],
            "final_$": r["t_final"], "ann_$": r["t_ann_pnl"], "cagr%": r["t_cagr"],
            "dd%": r["t_dd"], "streak": r["t_streak"],
            "comm_$": r["t_comm"], "spd_$": r["t_spread"],
            "22_$": yr.get("2022"), "23_$": yr.get("2023"), "24_$": yr.get("2024"), "25_$": yr.get("2025"),
            "mc50_$": r["mc_p50"], "mc10/90": f"{r['mc_p10']:.0f}/{r['mc_p90']:.0f}",
            "mc_dd50%": r["mc_p_dd50"],
            "bt_p50": bt.get("eq_p50"), "bt_dd95%": bt.get("dd_p95"),
            "bt_st95": bt.get("streak_p95"), "bt_dd50%": bt.get("p_dd50"), "bt_l500%": bt.get("p_lock500"),
        })
    p_df = pd.DataFrame(p_rows)
    for kv in (0.25, 0.50, 1.00):
        print(f"\n  --- k = {kv:.2f} ---")
        print(p_df[p_df["k"] == kv].drop(columns=["k"]).to_string(index=False))

    # --- Figure 4: $1,000 Equity Curves & Survival Risk ---
    fig, axes = plt.subplots(1, 2, figsize=(14.0, 5.2), gridspec_kw={"width_ratios": [1.35, 1.0]})
    fig.suptitle("Q3 — $1,000 Cash-Account (T+1) Survival & Risk of Ruin (2022–2025, k=0.25)", y=1.01)

    ax = axes[0]
    curve_labels = {
        "SM_t100_spd3_c1": ("W10m Top100 spd<=3% (c=1)", "#1f4e79", "-"),
        "SM_all_spd5_c2": ("W10m All spd<=5% (c=2)", "#c0392b", "--"),
        "ST5m_all_spd5_c2": ("±5% Strangle All spd<=5% (c=2)", "#2e8b57", "-"),
        "ST5m_all_spd5_le500_c2": ("±5% Strangle <=$500 cap (c=2)", "#16a085", "-."),
        "ST5m_all_spd10_c2": ("±5% Strangle All spd<=10% (c=2)", "#d97706", ":"),
        "SF_all_spd10_c2": ("W10f All spd<=10% (c=2)", "#7f8c8d", ":"),
    }
    for key, (lbl, col, ls) in curve_labels.items():
        mc = SUMMARY["monthly_curves"].get(key)
        if not mc:
            continue
        dts = pd.to_datetime(["2021-12-31"] + [f"{m}-28" for m in sorted(mc)])
        vals = [1000.0] + [mc[m] for m in sorted(mc)]
        ax.plot(dts, vals, color=col, ls=ls, lw=1.9, label=f"{lbl} (end ${vals[-1]:,.0f})")
    ax.axhline(1000, color="black", lw=1.0, ls="--", alpha=0.6)
    ax.axhline(500, color="#dc2626", lw=0.9, ls=":", alpha=0.7, label="50% Lockout ($500)")
    ax.set_yscale("log")
    ax.set_yticks([250, 500, 1000, 2000, 4000, 8000])
    ax.yaxis.set_major_formatter(mtick.StrMethodFormatter("${x:,.0f}"))
    ax.yaxis.set_minor_formatter(mtick.NullFormatter())
    ax.set_title("Monthly Equity Trajectories (Log Scale, Tightest-Spread Priority)")
    ax.set_ylabel("Account Equity ($)")
    ax.legend(fontsize=7.3, loc="upper left")

    ax = axes[1]
    show_strats = [
        "SM_t100_spd3_c1", "SM_t100_spd5_c1", "SM_all_spd5_c2",
        "ST5m_all_spd5_c2", "ST5m_all_spd5_le500_c2", "ST5m_all_spd10_c2",
        "ST10m_all_spd10_c3", "SF_all_spd10_c2",
    ]
    sub_p = p_df[(p_df["k"] == 0.25) & (p_df["strategy"].isin(show_strats))].set_index("strategy").loc[show_strats]
    y = np.arange(len(show_strats))
    ax.barh(y - 0.18, sub_p["bt_dd50%"], height=0.35, color="#dc2626", alpha=0.82, label="Boot P(MaxDD >= 50%)")
    ax.barh(y + 0.18, sub_p["bt_l500%"], height=0.35, color="#f59e0b", alpha=0.85, label="Boot P(Equity < $500)")
    for yi, dd50, l500 in zip(y, sub_p["bt_dd50%"], sub_p["bt_l500%"]):
        ax.text(dd50 + 1.0, yi - 0.18, f"{dd50:.0f}%", va="center", fontsize=7.0)
        ax.text(l500 + 1.0, yi + 0.18, f"{l500:.0f}%", va="center", fontsize=7.0)
    ax.set_yticks(y)
    ax.set_yticklabels(show_strats, fontsize=7.8)
    ax.invert_yaxis()
    ax.set_xlim(0, 105)
    ax.xaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    ax.set_title("Weekly-Block Bootstrap Risk of Ruin (1,000 Paths)")
    ax.set_xlabel("Probability Across 4-Year Path (%)")
    ax.legend(fontsize=7.4, loc="upper center", bbox_to_anchor=(0.5, -0.14), ncol=2)

    plt.tight_layout(rect=[0, 0.05, 1, 0.98])
    _save_show(fig, "04_1k_portfolio_survival_and_equity.png")

# %%
# --- Question 4: Minimum Capital Scaling Sweep ($500 -> $50,000) ---
if SUMMARY is not None:
    print("\n=== 8. MINIMUM CAPITAL SCALING SWEEP (DYNAMIC 1..5 SLOTS, 2022-2025) ===")
    for strat, items in SUMMARY["cap_sweep"].items():
        print(f"\n  [{strat} | k=0.25]")
        rows = []
        for r in items:
            if r["k"] != 0.25:
                continue
            bt = r.get("boot", {})
            rows.append({
                "cap_$": int(r["cap"]), "conc": r["conc"], "slot%": round(r["frac"] * 100),
                "aff%": r["aff_pct_slot"], "taken": r["t_taken"], "miss$": r["t_miss_cash"],
                "final_$": r["t_final"], "ann_$": r["t_ann_pnl"], "cagr%": r["t_cagr"],
                "dd%": r["t_dd"], "22-23_$": r["pnl_22_23"], "24-25_$": r["pnl_24_25"],
                "bt_dd50%": bt.get("p_dd50"), "bt_l500%": bt.get("p_lock500"),
                "mc50_$": r["mc_p50"],
            })
        print(pd.DataFrame(rows).to_string(index=False))
        print(f"  [{strat} | k=0.50]")
        rows50 = [{
            "cap_$": int(r["cap"]), "taken": r["t_taken"], "final_$": r["t_final"],
            "ann_$": r["t_ann_pnl"], "cagr%": r["t_cagr"], "dd%": r["t_dd"],
            "22-23_$": r["pnl_22_23"], "24-25_$": r["pnl_24_25"], "mc50_$": r["mc_p50"],
        } for r in items if r["k"] == 0.50]
        print(pd.DataFrame(rows50).to_string(index=False))

    print("\n=== 8b. CONSERVATIVE 10%-PER-TRADE RISK-CAPPED SWEEP (c=5, max 10%/slot = 50% max deployed) ===")
    for strat, items in SUMMARY["cap_sweep_10pct"].items():
        print(f"\n  [{strat} | 10% cap]")
        rows = [{
            "k": r["k"], "cap_$": int(r["cap"]), "aff%": r["aff_pct_slot"], "taken": r["t_taken"],
            "final_$": r["t_final"], "ann_$": r["t_ann_pnl"], "cagr%": r["t_cagr"],
            "dd%": r["t_dd"], "22-23_$": r["pnl_22_23"], "24-25_$": r["pnl_24_25"],
            "bt_dd50%": r.get("boot", {}).get("p_dd50"), "mc50_$": r["mc_p50"],
        } for r in items]
        print(pd.DataFrame(rows).to_string(index=False))

    # --- Figure 5: Minimum Capital Scaling ---
    fig, axes = plt.subplots(1, 3, figsize=(15.0, 4.9))
    fig.suptitle("Q4 — Capital Scaling: Affordability, CAGR & Risk of 50% Drawdown ($500 → $50k, k=0.25)", y=1.01)
    cap_styles = {
        "SM_t100_spd3": ("W10m Top100 spd<=3%", "#1f4e79", "o"),
        "SM_all_spd5": ("W10m All spd<=5%", "#c0392b", "s"),
        "ST5m_all_spd5": ("±5% Strangle All spd<=5%", "#2e8b57", "^"),
        "ST5m_all_spd10": ("±5% Strangle All spd<=10%", "#d97706", "d"),
    }
    for strat, (lbl, col, mk) in cap_styles.items():
        sub = [r for r in SUMMARY["cap_sweep"][strat] if r["k"] == 0.25]
        caps = [r["cap"] for r in sub]
        aff = [r["aff_pct_slot"] for r in sub]
        cagr = [r["t_cagr"] for r in sub]
        dd50 = [r["boot"]["p_dd50"] for r in sub]
        axes[0].plot(caps, aff, marker=mk, lw=1.9, color=col, label=lbl)
        axes[1].plot(caps, cagr, marker=mk, lw=1.9, color=col, label=lbl)
        axes[2].plot(caps, dd50, marker=mk, lw=1.9, color=col, label=lbl)

    axes[0].set_title("Universe Reachable Within Slot Budget")
    axes[0].set_ylabel("% of Eligible Trades <= Slot Cap")
    axes[0].yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    axes[0].set_ylim(0, 105)

    axes[1].axhline(0, color="black", lw=1.0, ls="--")
    axes[1].set_title("4-Year CAGR (Tightest-Spread Priority)")
    axes[1].set_ylabel("CAGR (%)")
    axes[1].yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))

    axes[2].axhline(20, color="#dc2626", lw=0.9, ls=":", label="20% DD50 comfort line")
    axes[2].set_title("Bootstrap P(Max Drawdown >= 50%)")
    axes[2].set_ylabel("Probability (%)")
    axes[2].yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
    axes[2].set_ylim(0, 100)

    for ax in axes:
        ax.set_xscale("log")
        ax.set_xticks([500, 1000, 2000, 5000, 10000, 25000, 50000])
        ax.set_xticklabels(["$0.5k", "$1k", "$2k", "$5k", "$10k", "$25k", "$50k"])
        ax.set_xlabel("Starting Capital")
        ax.legend(fontsize=7.3)

    plt.tight_layout()
    _save_show(fig, "05_minimum_capital_scaling.png")

print("\nDone.")
