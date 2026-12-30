# %% [markdown]
# # 12 — Pure Signal, Target-Risk Sizing & Capital Allocation Explorer
#
# Strict acyclic 3-stage institutional portfolio pipeline consuming Rust CLI Parquet outputs:
# - **Stage 1 (`cs evaluate`):** Allocation-free pure unit returns on unavoidable 100× min capital ($C_{\min}$),
#   overlapping-date cluster-adjusted inference, PSR/DSR, cost-stress frontier, and provenance splits.
# - **Stage 2 (`cs risk-sweep`):** Strictly causal ex-ante unit risk (`BsStressLoss`), discrete integer
#   100-multiplier lots ($q_i \in \mathbb{Z}_{\ge 0}$), target-risk response curves, and $E_{\min,90\%}$.
# - **Stage 3 (`cs allocate`):** Strategy qualification gates, Ledoit-Wolf shrinkage covariance & downside
#   tail correlations, `EW`/`IVP`/`ERC`/`ShrinkageMV`/`CVaR`, and walk-forward OOS execution.
#
# Zero pricing, covariance shrinkage, optimization, or lot-sizing math is duplicated in Python.
# **Cost Caveat:** Stage-2 `cs risk-sweep` and Stage-3 `cs allocate` P&L curves run on gross option
# marks ($0 comm, 0% half-spread; Polygon minute bars have no NBBO quotes). Always interpret
# Stage-2/3 gross returns alongside Stage-1 breakeven half-spreads.
#
# Runnable interactively in Zed / VS Code (`Python (cs-rs)` kernel) or headlessly:
# ```bash
# MPLBACKEND=Agg ~/.local/share/venvs/cs-rs/bin/ipython notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py
# ```

# %%
from __future__ import annotations

import os
import sys
from pathlib import Path

import matplotlib.pyplot as plt
import pandas as pd

EXPLORER_DIR = (
    Path(__file__).resolve().parent
    if "__file__" in globals()
    else Path.cwd() / "notebooks" / "signal_risk_allocation"
)
if str(EXPLORER_DIR) not in sys.path:
    sys.path.insert(0, str(EXPLORER_DIR))

import portfolio_lib as plib

pd.set_option("display.max_columns", 40)
pd.set_option("display.width", 280)
pd.set_option("display.float_format", lambda x: f"{x:,.3f}")

DEFAULT_RESULTS_DIR = EXPLORER_DIR / "output"
RESULTS_DIR = Path(os.environ.get("PORTFOLIO_RESULTS_DIR", str(DEFAULT_RESULTS_DIR))).expanduser()
SAVE_FIGURES = os.environ.get("SAVE_FIGURES", "1") != "0"
FIG_DIR = RESULTS_DIR / "figures"

print(f"RESULTS_DIR: {RESULTS_DIR}")
print(f"SAVE_FIGURES: {SAVE_FIGURES} -> {FIG_DIR}")


def _maybe_save(sub: str, name: str) -> Path | None:
    return (FIG_DIR / sub / f"{name}.png") if SAVE_FIGURES else None


def _show_and_close(fig: plt.Figure) -> None:
    non_interactive = {"agg", "cairo", "pdf", "pgf", "ps", "svg", "template"}
    if plt.get_backend().lower() in non_interactive:
        plt.close(fig)
    else:
        plt.show()


# %% [markdown]
# ## Helper: Run Full 3-Stage Diagnostic Section for a Dataset Directory

# %%
def inspect_stage1(run_dir: Path, run_label: str) -> dict[str, dict[str, pd.DataFrame]]:
    """Display Stage-1 summary tables, cost ladders, and charts for pre & cross signals."""
    eval_bundles: dict[str, dict[str, pd.DataFrame]] = {}
    for sig, mat_name, eval_name in [
        ("pre_earnings", "pre_earnings_matrix.parquet", "pre_eval.parquet"),
        ("cross_earnings", "cross_earnings_matrix.parquet", "cross_eval.parquet"),
    ]:
        eval_path = run_dir / eval_name
        mat_path = run_dir / mat_name
        if not eval_path.exists():
            print(f"[SKIP] Missing {eval_path}")
            continue
        bundle = plib.load_evaluate_bundle(eval_path)
        eval_bundles[sig] = bundle
        summary = bundle["summary"]
        ladder = bundle["cost_ladder"]

        print(f"\n{'=' * 95}")
        print(f"[{run_label}] Stage 1 — Pure Signal Report: {sig}")
        print("=" * 95)
        s1_tbl = plib.format_stage1_table(summary)
        print(s1_tbl.to_string(index=False))

        print(f"\n[{run_label}] Stage 1 — Cost-Stress Ladder (mean unit return on C_min, %): {sig}")
        cl_tbl = plib.format_cost_ladder_table(ladder)
        print(cl_tbl.to_string(index=False))

        modes = summary["calendar_series_mode"].dropna().unique().tolist()
        print(
            f"\n[Provenance] series_mode={modes} | "
            f"total_trades={int(summary['total_trades'].sum())} | "
            f"clean={int(summary['clean_trades'].sum())} | "
            f"excluded={int(summary['excluded_trades'].sum())} | "
            f"pure_print_clean={int(summary['pure_print_clean_trades'].sum())}"
        )

        if mat_path.exists():
            floor_val = (
                float(summary["min_capital_floor_threshold"].iloc[0])
                if not summary.empty and "min_capital_floor_threshold" in summary.columns
                else 50.0
            )
            mat_df = plib.load_matrix_for_plots(mat_path, min_capital_floor=floor_val)
            fig = plib.plot_unit_return_distributions(
                mat_df,
                summary_df=summary,
                title=f"[{run_label}] Stage 1: Unit-Return Distributions — {sig}",
                save_path=_maybe_save(run_label, f"s1_dist_{sig}"),
            )
            _show_and_close(fig)

        fig = plib.plot_cluster_t_vs_psr_dsr(
            summary,
            title=f"[{run_label}] Stage 1: Cluster-Adjusted t-stat vs PSR/DSR — {sig}",
            save_path=_maybe_save(run_label, f"s1_inference_{sig}"),
        )
        _show_and_close(fig)

        fig = plib.plot_cost_stress_frontier(
            ladder,
            summary,
            title=f"[{run_label}] Stage 1: Cost-Stress Frontier & Breakeven — {sig}",
            save_path=_maybe_save(run_label, f"s1_cost_frontier_{sig}"),
        )
        _show_and_close(fig)

        fig = plib.plot_provenance_comparison(
            summary,
            title=f"[{run_label}] Stage 1: all_clean vs pure_print_only — {sig}",
            save_path=_maybe_save(run_label, f"s1_provenance_{sig}"),
        )
        _show_and_close(fig)

    return eval_bundles


def inspect_stage2(run_dir: Path, run_label: str) -> dict[str, pd.DataFrame]:
    """Display Stage-2 risk-response curves, skip rates, MVE_90%, and binding regimes."""
    sweeps: dict[str, pd.DataFrame] = {}
    for sig, sweep_name in [
        ("pre_earnings", "pre_sweep.parquet"),
        ("cross_earnings", "cross_sweep.parquet"),
    ]:
        sp = run_dir / sweep_name
        if not sp.exists():
            print(f"[SKIP] Missing {sp}")
            continue
        df = plib.load_risk_sweep(sp)
        sweeps[sig] = df

        print(f"\n{'=' * 95}")
        print(f"[{run_label}] Stage 2 — Target-Risk Sizing & Dependency: {sig}")
        print(f"[Cost Caveat] {plib.GROSS_SPREAD_NOTE}")
        print("=" * 95)
        print("Minimum Viable Equity (90% fill rate, <10% min-lot skip):")
        print(plib.format_min_viable_equity_table(df).to_string(index=False))

        avail_targets = sorted(float(v) for v in df["target_risk"].dropna().unique())
        snap_target = min(avail_targets, key=lambda x: abs(x - 0.15)) if avail_targets else 0.15
        _, risk_sym = plib._risk_axis_labels(df)
        print(f"\nBinding Regime Snapshot ({risk_sym} = {snap_target * 100:g}%):")
        print(plib.format_stage2_regime_table(df, target_risk=snap_target).to_string(index=False))

        max_eq = float(df["initial_equity"].max())
        fig = plib.plot_vol_tracking(
            df,
            equity=max_eq,
            title=f"[{run_label}] Stage 2: Vol Tracking — {sig}",
            save_path=_maybe_save(run_label, f"s2_vol_tracking_{sig}"),
        )
        _show_and_close(fig)

        # Pick top strategy by Sharpe at max equity & snap_target (or first available) for 2x2 curve.
        sub_snap = df.loc[
            (df["initial_equity"] == max_eq) & ((df["target_risk"] - snap_target).abs() < 1e-6)
        ].sort_values("ann_sharpe", ascending=False, na_position="last")
        focus_vehicle = (
            str(sub_snap["vehicle_id"].iloc[0])
            if not sub_snap.empty
            else str(sorted(df["vehicle_id"].unique())[0])
        )
        focus_signal = (
            str(sub_snap["signal_name"].iloc[0])
            if not sub_snap.empty and "signal_name" in sub_snap.columns and df["signal_name"].nunique(dropna=True) > 1
            else None
        )
        fig = plib.plot_risk_dependency_curves(
            df,
            vehicle=focus_vehicle,
            signal_name=focus_signal,
            title=f"[{run_label}] Stage 2: Risk-Response Surface — {sig} ({focus_vehicle})",
            save_path=_maybe_save(run_label, f"s2_response_{sig}_{focus_vehicle}"),
        )
        _show_and_close(fig)

        fig = plib.plot_skip_rates_and_mve(
            df,
            target_risk=snap_target,
            title=f"[{run_label}] Stage 2: Min-Lot Skip Rates & MVE_90% — {sig}",
            save_path=_maybe_save(run_label, f"s2_skip_mve_{sig}"),
        )
        _show_and_close(fig)

    return sweeps


def inspect_stage3(
    run_dir: Path,
    run_label: str,
    prefix: str,
    section_title: str,
) -> dict[str, dict[str, pd.DataFrame]]:
    """Display Stage-3 allocation summaries, gates, correlations, weights, and equity curves."""
    bundles = plib.load_allocate_policies(run_dir, prefix=prefix)
    if not bundles:
        print(f"[SKIP] No allocation parquet files found for {run_dir}/{prefix}_*.parquet")
        return {}

    print(f"\n{'=' * 95}")
    print(f"[{run_label}] Stage 3 — {section_title}")
    print(f"[Cost Caveat] {plib.GROSS_SPREAD_NOTE}")
    print("=" * 95)

    summary_tbl = plib.format_stage3_summary_table(bundles)
    print(summary_tbl.to_string(index=False))

    any_in_sample = bool(summary_tbl["in_sample"].any())
    if any_in_sample:
        print(
            "\n>>> METHODOLOGICAL WARNING: is_in_sample_only == True. "
            "Weights below reflect IN-SAMPLE fit on a single window and MUST NOT be treated as OOS edge."
        )
    else:
        print("\n>>> Walk-forward OOS verified: is_in_sample_only == False.")

    # Surface warnings from ALL policies (not only reference policy).
    for pol_key, pol_bundle in bundles.items():
        if pol_bundle["summary"].empty:
            continue
        warn_val = pol_bundle["summary"]["warnings"].iloc[0]
        if pd.notna(warn_val) and str(warn_val).strip():
            print(f"CLI warnings ({plib.POLICY_LABELS.get(pol_key, pol_key)}): {warn_val}")

    ref_key = "erc" if "erc" in bundles else next(iter(bundles.keys()))
    ref_bundle = bundles[ref_key]

    print(f"\nStrategy Qualification Gate & Attribution ({plib.POLICY_LABELS.get(ref_key, ref_key)}):")
    print(plib.format_strategy_gate_table(ref_bundle).to_string(index=False))

    rebal_dates = sorted(ref_bundle["weights"]["rebalance_date"].dropna().unique())
    print(f"\nPopulated rebalance dates ({plib.POLICY_LABELS.get(ref_key, ref_key)}, n={len(rebal_dates)}): "
          f"{[pd.Timestamp(d).strftime('%Y-%m-%d') for d in rebal_dates]}")

    fig = plib.plot_correlation_heatmaps(
        ref_bundle["correlations"],
        title=f"[{run_label}] {section_title}: Full vs Downside Correlation",
        is_in_sample_only=bool(ref_bundle["summary"]["is_in_sample_only"].iloc[0]),
        save_path=_maybe_save(run_label, f"s3_{prefix}_correlations"),
    )
    _show_and_close(fig)

    fig = plib.plot_allocator_weights_comparison(
        bundles,
        title=f"[{run_label}] {section_title}: Allocator Weights Comparison",
        save_path=_maybe_save(run_label, f"s3_{prefix}_weights_cmp"),
    )
    _show_and_close(fig)

    fig = plib.plot_walk_forward_weights(
        ref_bundle["weights"],
        title=f"[{run_label}] {section_title}: Weight Evolution ({plib.POLICY_LABELS.get(ref_key, ref_key)})",
        is_in_sample_only=bool(ref_bundle["summary"]["is_in_sample_only"].iloc[0]),
        save_path=_maybe_save(run_label, f"s3_{prefix}_wf_weights_{ref_key}"),
    )
    _show_and_close(fig)

    fig = plib.plot_portfolio_equity_and_bpr(
        bundles,
        title=f"[{run_label}] {section_title}: Portfolio Equity & BPR Utilization",
        save_path=_maybe_save(run_label, f"s3_{prefix}_equity_bpr"),
    )
    _show_and_close(fig)

    return bundles


# %% [markdown]
# ## PART A — Q3 2025 Empirical Run (`2025-07-01` to `2025-09-30`)
#
# Single-quarter diagnostic run matching the universe & timing of `11_organic_hypothesis_explorer.py`
# (`pre-earnings-7-2` and `cross-earnings-1-1`, zero `atm-7-30` IV-slope gate, `min_exit_dte >= 1`).
# **Note:** Stage 3 on a single quarter is **strictly in-sample** (`is_in_sample_only = true`).
# Stage-2/3 P&L curves are **gross of bid-ask spread**; interpret against Stage-1 breakeven half-spreads.

# %%
Q3_DIR = RESULTS_DIR / "q3-2025"
q3_eval: dict[str, dict[str, pd.DataFrame]] = {}
q3_sweep: dict[str, pd.DataFrame] = {}
q3_alloc: dict[str, dict[str, pd.DataFrame]] = {}

if Q3_DIR.exists():
    q3_eval = inspect_stage1(Q3_DIR, "q3-2025")
    q3_sweep = inspect_stage2(Q3_DIR, "q3-2025")
    q3_alloc = inspect_stage3(
        Q3_DIR,
        "q3-2025",
        prefix="q3_alloc",
        section_title="Q3 2025 Single-Quarter Allocation (Pre-Earnings)",
    )
    q3_alloc_cross = inspect_stage3(
        Q3_DIR,
        "q3-2025",
        prefix="q3_alloc_cross",
        section_title="Q3 2025 Single-Quarter Allocation (Cross-Earnings)",
    )
else:
    print(f"[SKIP] Q3 2025 directory not found: {Q3_DIR}")

# %% [markdown]
# ## PART B — Multi-Quarter Walk-Forward OOS Run (`2025-01-01` to `2025-12-31`)
#
# Full contiguous 4-quarter year of Polygon minute-bar options data (250 trading days, zero gaps).
# Evaluates Stage 1 stability, Stage 2 vol-targeting & MVE across all 4 quarters, and Stage 3
# **quarterly walk-forward out-of-sample** capital allocation (`is_in_sample_only = false`).
# Both strict default screening and `--diagnostic-all` modes are reported honestly when both exist.
# Stage-2/3 P&L curves are **gross of bid-ask spread**; interpret against Stage-1 breakeven half-spreads.

# %%
MQ_DIR = RESULTS_DIR / "multi-quarter"
mq_eval: dict[str, dict[str, pd.DataFrame]] = {}
mq_sweep: dict[str, pd.DataFrame] = {}
mq_alloc_screened: dict[str, dict[str, pd.DataFrame]] = {}
mq_alloc_diag: dict[str, dict[str, pd.DataFrame]] = {}

if MQ_DIR.exists():
    mq_eval = inspect_stage1(MQ_DIR, "multi-quarter")
    mq_sweep = inspect_stage2(MQ_DIR, "multi-quarter")
    mq_alloc_screened = inspect_stage3(
        MQ_DIR,
        "multi-quarter",
        prefix="mq_alloc_pre_screened",
        section_title="Multi-Quarter Walk-Forward OOS (Pre-Earnings, Screened)",
    )
    mq_alloc_diag = inspect_stage3(
        MQ_DIR,
        "multi-quarter",
        prefix="mq_alloc_pre_diag",
        section_title="Multi-Quarter Walk-Forward OOS (Pre-Earnings, --diagnostic-all)",
    )
    mq_alloc_cross_screened = inspect_stage3(
        MQ_DIR,
        "multi-quarter",
        prefix="mq_alloc_cross_screened",
        section_title="Multi-Quarter Walk-Forward OOS (Cross-Earnings, Screened)",
    )
    mq_alloc_cross_diag = inspect_stage3(
        MQ_DIR,
        "multi-quarter",
        prefix="mq_alloc_cross_diag",
        section_title="Multi-Quarter Walk-Forward OOS (Cross-Earnings, --diagnostic-all)",
    )
else:
    print(f"[SKIP] Multi-quarter directory not found: {MQ_DIR}")

if not q3_eval and not mq_eval:
    raise FileNotFoundError(
        f"No portfolio stage outputs found under {RESULTS_DIR}. "
        "Run `cs evaluate` / `cs risk-sweep` / `cs allocate` first or set PORTFOLIO_RESULTS_DIR."
    )

print("\nExplorer complete.")
