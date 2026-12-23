# %% [markdown]
# # 11 — Organic Hypothesis Explorer (`cs matrix`)
#
# Decoupled signal × payoff-structure diagnostics on minimally filtered
# Q3 2025 earnings events (zero `atm-7-30` IV-slope gate; `min_exit_dte >= 1`).
#
# Runnable interactively in Zed / VS Code (`Python (cs-rs)` kernel) or headlessly:
# ```bash
# MPLBACKEND=Agg /Users/mohamedali/.local/share/venvs/cs-rs/bin/ipython notebooks/11_organic_hypothesis_explorer.py
# ```

# %%
from __future__ import annotations

import os
import sys
from pathlib import Path

import pandas as pd

NOTEBOOKS_DIR = Path(__file__).resolve().parent if "__file__" in globals() else Path.cwd() / "notebooks"
if str(NOTEBOOKS_DIR) not in sys.path:
    sys.path.insert(0, str(NOTEBOOKS_DIR))

import hypothesis_lib as hlib

pd.set_option("display.max_columns", 40)
pd.set_option("display.width", 260)
pd.set_option("display.float_format", lambda x: f"{x:,.3f}")

DEFAULT_HYPOTHESIS_DIR = Path.home() / "cs-rs-defects" / "results" / "hypothesis-matrix-q3-2025"
HYPOTHESIS_DIR = Path(os.environ.get("HYPOTHESIS_DIR", str(DEFAULT_HYPOTHESIS_DIR))).expanduser()

PRE_PATH = HYPOTHESIS_DIR / "pre_earnings_matrix.parquet"
CROSS_PATH = HYPOTHESIS_DIR / "cross_earnings_matrix.parquet"

REPRESENTATIVE_VEHICLES = [
    "straddle-long",
    "strangle-long",
    "strangle-short",
    "butterfly-call-long",
    "iron-butterfly-short",
    "calendar-call",
    "calendar-put",
    "calendar-straddle",
    "vertical-call-long",
    "vertical-put-long",
]

print(f"HYPOTHESIS_DIR: {HYPOTHESIS_DIR}")
print(f"COST CAVEAT: {hlib.COST_CAVEAT}")

# %% [markdown]
# ## 1. Load Datasets & Hygiene Summary

# %%
datasets: dict[str, pd.DataFrame] = {}
for label, path in [("pre_earnings", PRE_PATH), ("cross_earnings", CROSS_PATH)]:
    if path.exists():
        datasets[label] = hlib.load_matrix_df(path)
        hs = hlib.hygiene_summary(datasets[label])
        print(f"\n=== Hygiene: {label} ({path.name}) ===")
        print(
            f"rows={hs['rows']} | vehicles={hs['vehicles']} | symbols={hs['symbols']} | "
            f"pure_print={hs['pure_print_pct']:.1f}% | any_surface={hs['any_surface_pct']:.1f}% | "
            f"arb_violations={hs['arb_violations']} | dte0_exits={hs['dte0_exits']} | "
            f"daily_attr={hs['daily_attr_pct']:.1f}%"
        )
        print(
            f"provenance: entry_parity={hs['entry_parity_legs']} | entry_stale={hs['entry_stale_legs']} | "
            f"exit_parity={hs['exit_parity_legs']} | exit_stale={hs['exit_stale_legs']} | "
            f"entry_cond_rows={hs['entry_pricing_conditions_n']} | exit_cond_rows={hs['exit_pricing_conditions_n']}"
        )
        print(f"nullable missing counts (kept as NaN/NA, never filled): {hs['nullable_missing_n']}")
        miss_df = hs["missing_feature_rates"]
        if not miss_df.empty:
            print("Missing surface feature rates:")
            print(miss_df.to_string(index=False))
    else:
        print(f"[MISSING] {label}: {path}")

if not datasets:
    raise FileNotFoundError(
        f"No matrix parquet files found in {HYPOTHESIS_DIR}. "
        "Run `cs matrix` first or set HYPOTHESIS_DIR."
    )

# %% [markdown]
# ## 2. Standalone 11-Vehicle Scorecards (Capital & Indicative `$0.65` Commission)
#
# > **Cost caveat:** Bid-ask spread is unknown/not modeled (Polygon minute bars have no NBBO quotes).
# > `est_comm_0.65_$` is an indicative `$0.65/contract-leg` commission reference (`n_legs × 2`
# > entry+exit sides per trade). Engine `trading_costs` remains `0.000` (baseline).
# >
# > **Capital & denominator warning:** `peak_concurrent_capital_$` uses an exact sweep-line over
# > `[entry_time, exit_time]` on finite positive `capital_required` (missing capital is dropped and
# > counted in `cap_missing_n`, never filled with 0). Low-debit trades (`capital_required < $50`,
# > `cap_lt_50_n`) can distort unweighted returns — always read `cap_wt_ret_%` and `median_ret_cap_%`
# > beside Total P&L and Capital.

# %%
for label, df in datasets.items():
    print(f"\n=== Standalone Vehicle Scorecard: {label} (baseline zero engine costs + indicative $0.65/side comm) ===")
    sc = hlib.vehicle_scorecard(df)
    print(sc.to_string(index=False))
    tiny_total = int(sc["cap_lt_50_n"].sum()) if not sc.empty else 0
    miss_total = int(sc["cap_missing_n"].sum()) if not sc.empty else 0
    print(
        f"  [Footer] {hlib.COST_CAVEAT} "
        f"cap_lt_50_n_total={tiny_total}; cap_missing_n_total={miss_total}."
    )

# %% [markdown]
# ## 2b. Provenance & Static-Arb Diagnostic Splits
#
# Checks whether apparent performance shifts between pure traded prints (`all_print == True`),
# surface-assisted fills (`any_surface == True`), and static-arb-clean trades
# (`has_static_arb_violation == False`), plus vehicle/symbol static-arb breakdowns and an
# `all_print`-only check on `butterfly-call-long` / `iron-butterfly-short` correlations.

# %%
from scipy import stats as sp_stats

for label, df in datasets.items():
    print(f"\n=== Diagnostic Splits: {label} ===")
    for split_label, mask in [
        ("all_print == True", df["all_print"]),
        ("any_surface == True", df["any_surface"]),
        ("has_static_arb_violation == False", ~df["has_static_arb_violation"]),
    ]:
        sub_df = df.loc[mask]
        print(f"\n--- {label} | {split_label} (rows={len(sub_df)}) ---")
        if sub_df.empty:
            print("(empty)")
        else:
            print(
                hlib.vehicle_scorecard(sub_df)[
                    [
                        "vehicle_id",
                        "n",
                        "win_rate_%",
                        "total_pnl_$",
                        "mean_pnl_$",
                        "t_stat_$",
                        "cap_wt_ret_%",
                        "median_ret_cap_%",
                        "cap_lt_50_n",
                        "arb_violations",
                    ]
                ].to_string(index=False)
            )

    arb_df = df.loc[df["has_static_arb_violation"]]
    print(f"\n--- {label} | Static-Arb Breakdown (total={len(arb_df)}) ---")
    if arb_df.empty:
        print("  (zero static-arb violations)")
    else:
        print("  By vehicle:")
        print(arb_df["vehicle_id"].value_counts().to_string())
        print("  Top symbols:")
        print(arb_df["symbol"].value_counts().head(15).to_string())

    print(f"\n--- {label} | Butterfly all_print-Only Correlation Check ---")
    for vid in ("butterfly-call-long", "iron-butterfly-short"):
        sub_v = df.loc[(df["vehicle_id"] == vid) & df["all_print"]]
        if sub_v.empty:
            print(f"  {vid}: no all_print rows")
            continue
        for feat in ("theta_pct_spot", "butterfly_25d_front"):
            if feat not in sub_v.columns:
                continue
            x = pd.to_numeric(sub_v[feat], errors="coerce").to_numpy(dtype=float, na_value=float("nan"))
            pnl = pd.to_numeric(sub_v["total_pnl"], errors="coerce").to_numpy(dtype=float, na_value=float("nan"))
            roc = pd.to_numeric(sub_v["ret_on_capital_pct"], errors="coerce").to_numpy(dtype=float, na_value=float("nan"))
            m_pnl = pd.notna(x) & pd.notna(pnl)
            m_roc = pd.notna(x) & pd.notna(roc)
            res_p = sp_stats.spearmanr(x[m_pnl], pnl[m_pnl]) if m_pnl.sum() >= 5 else None
            res_r = sp_stats.spearmanr(x[m_roc], roc[m_roc]) if m_roc.sum() >= 5 else None
            rho_p = float(res_p.statistic) if res_p is not None else float("nan")
            p_p = float(res_p.pvalue) if res_p is not None else float("nan")
            rho_r = float(res_r.statistic) if res_r is not None else float("nan")
            p_r = float(res_r.pvalue) if res_r is not None else float("nan")
            print(
                f"  {vid} | {feat}: n_pnl={int(m_pnl.sum())} rho_pnl={rho_p:.3f} (p={p_p:.4g}) | "
                f"n_roc={int(m_roc.sum())} rho_roc={rho_r:.3f} (p={p_r:.4g})"
            )

# %% [markdown]
# ## 3. Engine Sanity Checks (Code/Cost Verification — Not Trading Strategies)
#
# - `put_call_parity_check`: `butterfly-call-long - iron-butterfly-short` on exact matched strikes/expiries (verifies payoff equivalence modulo carry/microstructure).
# - `straddle_mirror_zero_cost_check`: `straddle-long + straddle-short` (confirms `trading_costs == 0` produces exact `$0.000` mirror — a code/cost-setting sanity check, not a strategy).

# %%
for label, df in datasets.items():
    print(f"\n=== Engine Sanity Checks: {label} ===")
    checks = hlib.engine_sanity_checks(df)
    if checks.empty:
        print("(no matched sanity-check pairs available)")
    else:
        print(checks.to_string(index=False))

# %% [markdown]
# ## 4. Organic Feature Diagnostics, Zero-Leakage OOS Classification & Dimensionless Clustering

# %%
for label, df in datasets.items():
    available = set(df["vehicle_id"].unique())
    for vehicle_id in REPRESENTATIVE_VEHICLES:
        if vehicle_id not in available:
            continue
        diag = hlib.organic_feature_diagnostics(df, vehicle_id, target="total_pnl", n_perm=300)
        print(f"\n{'=' * 90}")
        print(f"[{label}] {vehicle_id} | n={diag['n']} | features={len(diag.get('usable_features', []))}")
        if diag.get("skipped"):
            print(f"  skipped: {diag.get('reason')}")
            continue

        sp = diag["spearman"]
        if not sp.empty:
            print("\nTop Spearman correlations (dimensionless entry features):")
            print(sp.head(10).to_string(index=False))

        bk = diag["quantile_buckets"]
        if not bk.empty:
            print("\nQuantile buckets (core organic surface features):")
            print(bk.to_string(index=False))

        cls = diag["classification"]
        print("\nOOS classification (predicting total_pnl > 0, zero leakage, purged temporal + date/symbol grouped):")
        for split_name in ("temporal", "symbol_group_kfold", "date_group_kfold"):
            split_res = cls.get(split_name, {})
            if not split_res:
                continue
            if "_note" in split_res:
                print(f"  {split_name}: {split_res['_note']}")
            else:
                for model_name, metrics in split_res.items():
                    if metrics.get("skipped"):
                        print(f"  {split_name}/{model_name}: skipped ({metrics.get('reason')})")
                    elif split_name == "temporal":
                        print(
                            f"  {split_name}/{model_name}: cutoff={metrics['cutoff_date']} "
                            f"n_train={metrics['n_train']} n_purged={metrics['n_purged']} "
                            f"n_test={metrics['n_test']} AUC={metrics['roc_auc']:.3f} "
                            f"bal_acc={metrics['balanced_acc']:.3f} "
                            f"top-bot=${metrics['top_minus_bottom_$']:.2f} "
                            f"q4-q1=${metrics['q4_minus_q1_$']:.2f}"
                        )
                    else:
                        print(
                            f"  {split_name}/{model_name}: folds={metrics['n_folds']} "
                            f"n_test={metrics['n_test']} AUC={metrics['roc_auc']:.3f} "
                            f"bal_acc={metrics['balanced_acc']:.3f} "
                            f"top-bot=${metrics['top_minus_bottom_$']:.2f} "
                            f"q4-q1=${metrics['q4_minus_q1_$']:.2f}"
                        )

        cl = diag["clustering"]
        print("\nDimensionless k-means regime clustering:")
        if cl.get("skipped"):
            print(f"  skipped: {cl.get('reason')}")
            if cl.get("excluded_high_missing"):
                print(f"  excluded (>40% missing): {cl['excluded_high_missing']}")
        else:
            if cl.get("excluded_high_missing"):
                excl = ", ".join(
                    f"{item['feature']} ({item['missing_pct']:.1f}%)"
                    for item in cl["excluded_high_missing"]
                )
                print(f"  excluded (>40% missing): {excl}")
            print(
                f"  k={cl['k']} | min_cluster={cl['min_cluster_size']} | "
                f"z_clip={cl['z_clip_bounds']} | silhouette={cl['silhouette']:.3f} | "
                f"eta^2={cl['eta_squared']:.3f} | perm_p={cl['perm_p_value']:.4f} "
                f"(n_perm={cl['n_perm']}) | max|z|={cl['max_abs_z']:.2f}"
            )
            print(cl["clusters"].to_string(index=False))
