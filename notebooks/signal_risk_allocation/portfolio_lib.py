"""Loaders, summary tables, and visualizations for Stages 1-3 portfolio Parquet outputs.

Strictly consumes Rust CLI Parquet outputs produced by ``cs evaluate``, ``cs risk-sweep``,
and ``cs allocate`` (plus raw ``cs matrix`` Parquet for trade-level distribution plots only).
Zero pricing, shrinkage covariance, portfolio optimization, or integer-lot sizing math is
duplicated in Python.
"""

from __future__ import annotations

from pathlib import Path

import matplotlib.pyplot as plt
import matplotlib.ticker as mtick
import numpy as np
import pandas as pd

# Clean, readable global plotting style shared across interactive & headless backends.
plt.rcParams.update(
    {
        "figure.dpi": 120,
        "savefig.dpi": 150,
        "axes.spines.top": False,
        "axes.spines.right": False,
        "axes.grid": True,
        "grid.alpha": 0.25,
        "grid.linestyle": "--",
        "axes.titlesize": 11,
        "axes.titleweight": "bold",
        "axes.labelsize": 9.5,
        "xtick.labelsize": 8.5,
        "ytick.labelsize": 8.5,
        "legend.fontsize": 8.5,
        "figure.titlesize": 13,
        "figure.titleweight": "bold",
    }
)

GROSS_SPREAD_NOTE: str = (
    "Gross of bid-ask spread; interpret against Stage-1 breakeven half-spread."
)

POLICY_ORDER: tuple[str, ...] = ("ew", "ivp", "erc", "mv", "cvar")
POLICY_LABELS: dict[str, str] = {
    "ew": "EW",
    "ivp": "IVP",
    "erc": "ERC",
    "mv": "ShrinkageMV",
    "cvar": "CVaR",
}
COST_LADDER_ORDER: list[str] = [
    "gross",
    "comm_0.65",
    "comm_0.65_hs_1pct",
    "comm_0.65_hs_2pct",
    "comm_0.65_hs_5pct",
]
COST_LADDER_LABELS: dict[str, str] = {
    "gross": "Gross\n($0, 0%)",
    "comm_0.65": "Comm\n($0.65, 0%)",
    "comm_0.65_hs_1pct": "+1% hs",
    "comm_0.65_hs_2pct": "+2% hs",
    "comm_0.65_hs_5pct": "+5% hs",
}

REQUIRED_MATRIX_PLOT_COLS: frozenset[str] = frozenset(
    {
        "signal_name",
        "vehicle_id",
        "symbol",
        "total_pnl",
        "min_capital_floor",
        "has_static_arb_violation",
        "is_0dte_exit",
        "all_print",
    }
)
REQUIRED_EVAL_COLS: frozenset[str] = frozenset(
    {
        "signal_name",
        "vehicle_id",
        "total_trades",
        "clean_trades",
        "mean_ret",
        "median_ret",
        "win_rate",
        "date_clustered_t_stat",
        "psr_vs_zero",
        "dsr",
        "calendar_series_mode",
        "breakeven_half_spread_pct",
    }
)
REQUIRED_COST_LADDER_COLS: frozenset[str] = frozenset(
    {
        "signal_name",
        "vehicle_id",
        "label",
        "commission_per_leg_side",
        "half_spread_pct",
        "n_clean",
        "mean_min_capital_return",
        "median_min_capital_return",
        "per_trade_sharpe",
        "win_rate",
    }
)
REQUIRED_CALENDAR_SERIES_COLS: frozenset[str] = frozenset(
    {
        "signal_name",
        "vehicle_id",
        "series_mode",
        "date",
        "active_count",
        "active_ew_return",
        "slot_capacity_return",
    }
)
REQUIRED_SWEEP_COLS: frozenset[str] = frozenset(
    {
        "signal_name",
        "vehicle_id",
        "policy",
        "target_risk",
        "initial_equity",
        "realized_ann_vol",
        "vol_tracking_ratio",
        "cagr",
        "ann_sharpe",
        "calmar",
        "max_drawdown_pct",
        "skip_rate_min_lot_pct",
        "skip_rate_bpr_pct",
        "binding_regime",
        "min_viable_equity_90pct",
    }
)
REQUIRED_ALLOC_COLS: frozenset[str] = frozenset(
    {
        "policy",
        "rebalance_cadence",
        "is_in_sample_only",
        "series_mode",
        "initial_equity",
        "final_equity",
        "total_return_pct",
        "max_drawdown_pct",
    }
)
REQUIRED_STRATEGIES_COLS: frozenset[str] = frozenset(
    {
        "strategy_id",
        "vehicle_id",
        "qualified",
        "reasons",
        "n_clean",
        "net_mean_return",
        "weight",
        "allocated_equity",
        "standalone_ann_vol",
        "risk_contribution_pct",
        "realized_pnl",
        "contribution_to_return_pct",
        "trades_executed",
        "trades_skipped_min_lot",
        "trades_skipped_bpr",
    }
)
REQUIRED_CORRELATIONS_COLS: frozenset[str] = frozenset(
    {
        "strategy_a",
        "strategy_b",
        "sample_cov",
        "shrunk_cov",
        "correlation",
        "downside_correlation",
    }
)
REQUIRED_WEIGHTS_COLS: frozenset[str] = frozenset(
    {
        "rebalance_date",
        "window_end_exclusive",
        "n_observations",
        "strategy_id",
        "weight",
        "allocated_equity",
        "standalone_ann_vol",
        "risk_contribution_pct",
        "diversification_ratio",
        "cash_weight",
    }
)
REQUIRED_EQUITY_CURVE_COLS: frozenset[str] = frozenset(
    {
        "date",
        "equity",
        "daily_return",
        "drawdown_pct",
        "open_positions",
        "bpr_used",
        "bpr_utilization_pct",
    }
)


def _sibling_path(base: Path, suffix: str) -> Path:
    return base.with_name(f"{base.stem}_{suffix}{base.suffix}")


def _validate_columns(df: pd.DataFrame, required: frozenset[str], label: str) -> None:
    missing = sorted(required - set(df.columns))
    if missing:
        raise ValueError(f"{label} is missing required columns: {missing}")


def _to_float(series: pd.Series) -> np.ndarray:
    return pd.to_numeric(series, errors="coerce").to_numpy(dtype=float, na_value=np.nan)


def _to_bool(series: pd.Series) -> np.ndarray:
    return series.fillna(False).astype(bool).to_numpy(dtype=bool)


def _is_multi_signal(df: pd.DataFrame) -> bool:
    return "signal_name" in df.columns and df["signal_name"].nunique(dropna=True) > 1


def _strategy_label_series(df: pd.DataFrame) -> pd.Series:
    """Return ``vehicle_id`` for single-signal frames or ``signal_name:vehicle_id`` for multi-signal."""
    if _is_multi_signal(df):
        sig = df["signal_name"].fillna("<unknown>").astype(str)
        veh = df["vehicle_id"].fillna("<unknown>").astype(str)
        return sig + ":" + veh
    return df["vehicle_id"].fillna("<unknown>").astype(str)


def _risk_axis_labels(sweep_df: pd.DataFrame) -> tuple[str, str]:
    """Derive human-readable axis label and symbol from ``sweep_df['policy']``."""
    policies = (
        {str(v).strip().lower() for v in sweep_df["policy"].dropna().unique()}
        if "policy" in sweep_df.columns
        else set()
    )
    if len(policies) == 1:
        pol = next(iter(policies))
        if "fixed" in pol:
            return ("Risk Per Trade (%)", "α*")
        if "bpr" in pol:
            return ("BPR Cap (%)", "u_max")
        if "vol" in pol:
            return ("Target Annualized Volatility (%)", "σ*")
    return ("Target Risk (%)", "target")


def _empty_fig(title: str, message: str, save_path: Path | None = None) -> plt.Figure:
    fig, ax = plt.subplots(figsize=(8.0, 4.2))
    ax.text(0.5, 0.5, message, ha="center", va="center", transform=ax.transAxes, color="#475569")
    ax.set_xticks([])
    ax.set_yticks([])
    ax.grid(False)
    ax.set_title(title)
    fig.tight_layout()
    return _finalize_fig(fig, save_path)


def _finalize_fig(fig: plt.Figure, save_path: Path | None) -> plt.Figure:
    if save_path is not None:
        save_path.parent.mkdir(parents=True, exist_ok=True)
        fig.savefig(save_path, bbox_inches="tight", dpi=150)
    return fig


def _add_in_sample_banner(fig: plt.Figure, text: str = "IN-SAMPLE ONLY — NOT OOS") -> None:
    fig.text(
        0.5,
        0.995,
        text,
        ha="center",
        va="top",
        fontsize=10,
        fontweight="bold",
        color="#9b1c1c",
        bbox={"boxstyle": "round,pad=0.3", "facecolor": "#fee2e2", "edgecolor": "#dc2626"},
    )
    fig.text(
        0.5,
        0.5,
        "IN-SAMPLE ONLY",
        ha="center",
        va="center",
        fontsize=40,
        fontweight="bold",
        color="#dc2626",
        alpha=0.10,
        rotation=22,
        zorder=0,
    )


# ---------------------------------------------------------------------------
# Loaders (zero fallback filling; preserve NaN / NA verbatim)
# ---------------------------------------------------------------------------


def load_matrix_for_plots(
    path: Path | str,
    min_capital_floor: float = 50.0,
    option_only: bool = False,
) -> pd.DataFrame:
    """Load raw ``cs matrix`` Parquet strictly for trade-level distribution plots."""
    if not (np.isfinite(min_capital_floor) and min_capital_floor > 0.0):
        raise ValueError(f"min_capital_floor must be finite and > 0, got {min_capital_floor}")

    p = Path(path)
    df = pd.read_parquet(p)
    _validate_columns(df, REQUIRED_MATRIX_PLOT_COLS, f"matrix({p.name})")

    cap = _to_float(df["min_capital_floor"])
    if option_only:
        if "option_pnl" not in df.columns:
            raise ValueError(f"matrix({p.name}) lacks required column 'option_pnl' for option_only=True")
        has_nonzero_hedge = (
            "hedge_pnl" in df.columns
            and np.any(np.isfinite(_to_float(df["hedge_pnl"])) & (_to_float(df["hedge_pnl"]) != 0.0))
        )
        if has_nonzero_hedge and "hedge_capital" not in df.columns:
            raise ValueError(
                f"matrix({p.name}) has non-zero hedge_pnl but lacks 'hedge_capital'; "
                "cannot compute option-only min_capital_floor safely."
            )
        pnl = _to_float(df["option_pnl"])
        if "hedge_capital" in df.columns:
            hcap = _to_float(df["hedge_capital"])
            cap = cap - np.where(np.isfinite(hcap), hcap, 0.0)
    else:
        pnl = _to_float(df["total_pnl"])

    arb = _to_bool(df["has_static_arb_violation"])
    dte0 = _to_bool(df["is_0dte_exit"])
    clean_mask = (
        np.isfinite(cap)
        & (cap > 0.0)
        & (cap >= min_capital_floor)
        & np.isfinite(pnl)
        & (~arb)
        & (~dte0)
    )

    # Mirror Rust Stage-1 InvalidSpotOrTiming hygiene checks when columns exist.
    if "spot_entry" in df.columns:
        spot = _to_float(df["spot_entry"])
        clean_mask &= np.isfinite(spot) & (spot > 0.0)
    if "n_legs" in df.columns:
        n_legs = _to_float(df["n_legs"])
        clean_mask &= np.isfinite(n_legs) & (n_legs > 0.0)
    if "hold_trading_days" in df.columns:
        hold_days = _to_float(df["hold_trading_days"])
        clean_mask &= np.isfinite(hold_days) & (hold_days > 0.0)
    if "entry_time" in df.columns and "exit_time" in df.columns:
        entry_dt = pd.to_datetime(df["entry_time"], errors="coerce", utc=True)
        exit_dt = pd.to_datetime(df["exit_time"], errors="coerce", utc=True)
        clean_mask &= (entry_dt.notna() & exit_dt.notna() & (exit_dt >= entry_dt)).to_numpy(dtype=bool)

    out = df.copy()
    ret_pct = np.full(len(df), np.nan, dtype=float)
    ret_pct[clean_mask] = (pnl[clean_mask] / cap[clean_mask]) * 100.0
    out["unit_ret_cap_pct"] = ret_pct
    out["is_clean_plot"] = clean_mask
    return out


def load_evaluate_bundle(summary_path: Path | str) -> dict[str, pd.DataFrame]:
    """Load ``cs evaluate`` summary Parquet plus ``_cost_ladder`` and ``_calendar_series`` sidecars."""
    p = Path(summary_path)
    summary = pd.read_parquet(p)
    _validate_columns(summary, REQUIRED_EVAL_COLS, f"evaluate({p.name})")

    cost_path = _sibling_path(p, "cost_ladder")
    cal_path = _sibling_path(p, "calendar_series")
    if not cost_path.exists():
        raise FileNotFoundError(f"Missing evaluate sidecar: {cost_path}")
    if not cal_path.exists():
        raise FileNotFoundError(f"Missing evaluate sidecar: {cal_path}")

    cost_ladder = pd.read_parquet(cost_path)
    _validate_columns(cost_ladder, REQUIRED_COST_LADDER_COLS, f"cost_ladder({cost_path.name})")

    calendar_series = pd.read_parquet(cal_path)
    _validate_columns(calendar_series, REQUIRED_CALENDAR_SERIES_COLS, f"calendar_series({cal_path.name})")
    if not calendar_series.empty:
        calendar_series = calendar_series.copy()
        calendar_series["date"] = pd.to_datetime(calendar_series["date"])
    return {
        "summary": summary,
        "cost_ladder": cost_ladder,
        "calendar_series": calendar_series,
    }


def load_risk_sweep(path: Path | str) -> pd.DataFrame:
    """Load ``cs risk-sweep`` Parquet output."""
    p = Path(path)
    df = pd.read_parquet(p)
    _validate_columns(df, REQUIRED_SWEEP_COLS, f"risk_sweep({p.name})")
    return df


def load_allocate_bundle(summary_path: Path | str) -> dict[str, pd.DataFrame]:
    """Load ``cs allocate`` summary Parquet plus ``_strategies``, ``_correlations``, ``_weights``, ``_equity_curve``."""
    p = Path(summary_path)
    summary = pd.read_parquet(p)
    _validate_columns(summary, REQUIRED_ALLOC_COLS, f"allocate({p.name})")

    sidecar_schemas = {
        "strategies": REQUIRED_STRATEGIES_COLS,
        "correlations": REQUIRED_CORRELATIONS_COLS,
        "weights": REQUIRED_WEIGHTS_COLS,
        "equity_curve": REQUIRED_EQUITY_CURVE_COLS,
    }
    parts: dict[str, pd.DataFrame] = {"summary": summary}
    for suffix, required_cols in sidecar_schemas.items():
        sp = _sibling_path(p, suffix)
        if not sp.exists():
            raise FileNotFoundError(f"Missing allocate sidecar: {sp}")
        sub = pd.read_parquet(sp)
        _validate_columns(sub, required_cols, f"{suffix}({sp.name})")
        if suffix == "equity_curve" and not sub.empty:
            sub = sub.copy()
            sub["date"] = pd.to_datetime(sub["date"])
        if suffix == "weights" and not sub.empty:
            sub = sub.copy()
            sub["rebalance_date"] = pd.to_datetime(sub["rebalance_date"])
        parts[suffix] = sub
    return parts


def load_allocate_policies(
    directory: Path | str,
    prefix: str,
    policies: tuple[str, ...] = POLICY_ORDER,
) -> dict[str, dict[str, pd.DataFrame]]:
    """Load all existing policy allocation bundles matching ``{prefix}_{policy}.parquet``."""
    d = Path(directory)
    bundles: dict[str, dict[str, pd.DataFrame]] = {}
    for pol in policies:
        p = d / f"{prefix}_{pol}.parquet"
        if p.exists():
            bundles[pol] = load_allocate_bundle(p)
    return bundles


# ---------------------------------------------------------------------------
# Summary & Formatting Tables
# ---------------------------------------------------------------------------


def format_stage1_table(summary_df: pd.DataFrame) -> pd.DataFrame:
    """Format Stage-1 Pure Signal summary table preserving NaN/NA."""
    multi = _is_multi_signal(summary_df)
    data: dict[str, object] = {}
    if multi:
        data["signal_name"] = summary_df["signal_name"]
    data.update(
        {
            "vehicle_id": summary_df["vehicle_id"],
            "total": summary_df["total_trades"].astype("Int64"),
            "clean": summary_df["clean_trades"].astype("Int64"),
            "excl": summary_df["excluded_trades"].astype("Int64"),
            "pure_n": summary_df["pure_print_clean_trades"].astype("Int64"),
            "mean_%": _to_float(summary_df["mean_ret"]) * 100.0,
            "med_%": _to_float(summary_df["median_ret"]) * 100.0,
            "win_%": _to_float(summary_df["win_rate"]) * 100.0,
            "std_%": _to_float(summary_df["std_ret"]) * 100.0,
            "skew": _to_float(summary_df["skewness"]),
            "ex_kurt": _to_float(summary_df["excess_kurtosis"]),
            "cvar95_%": _to_float(summary_df["cvar_95"]) * 100.0,
            "sr_trade": _to_float(summary_df["per_trade_sharpe"]),
            "t_clust": _to_float(summary_df["date_clustered_t_stat"]),
            "psr": _to_float(summary_df["psr_vs_zero"]),
            "dsr": _to_float(summary_df["dsr"]),
            "pure_mean_%": _to_float(summary_df["pure_print_mean_ret"]) * 100.0,
            "slot_sr": _to_float(summary_df["slot_capacity_ann_sharpe"]),
            "nw_t": _to_float(summary_df["newey_west_t_stat"]),
            "be_hs_%": _to_float(summary_df["breakeven_half_spread_pct"]) * 100.0,
            "mode": summary_df["calendar_series_mode"],
        }
    )
    return pd.DataFrame(data).sort_values("mean_%", ascending=False, na_position="last").reset_index(drop=True)


def format_cost_ladder_table(cost_ladder_df: pd.DataFrame) -> pd.DataFrame:
    """Pivot Stage-1 mean unit return (%) across the cost-stress ladder."""
    if cost_ladder_df.empty:
        return pd.DataFrame()
    multi = _is_multi_signal(cost_ladder_df)
    index_cols: list[str] | str = ["signal_name", "vehicle_id"] if multi else "vehicle_id"
    piv = cost_ladder_df.pivot(
        index=index_cols, columns="label", values="mean_min_capital_return"
    )
    ordered = [c for c in COST_LADDER_ORDER if c in piv.columns] + [
        c for c in piv.columns if c not in COST_LADDER_ORDER
    ]
    piv = piv[ordered] * 100.0
    sort_col = ordered[0] if ordered else None
    if sort_col is not None:
        piv = piv.sort_values(sort_col, ascending=False, na_position="last")
    return piv.reset_index()


def format_stage2_regime_table(
    sweep_df: pd.DataFrame, target_risk: float | None = None
) -> pd.DataFrame:
    """Format Stage-2 binding regime summary across vehicles and equity tiers."""
    df = sweep_df.copy()
    if target_risk is not None:
        df = df.loc[np.isclose(_to_float(df["target_risk"]), target_risk, atol=1e-9)].copy()
    multi = _is_multi_signal(df)
    data: dict[str, object] = {}
    if multi:
        data["signal_name"] = df["signal_name"]
    data.update(
        {
            "vehicle_id": df["vehicle_id"],
            "target_%": _to_float(df["target_risk"]) * 100.0,
            "equity_$": _to_float(df["initial_equity"]),
            "real_vol_%": _to_float(df["realized_ann_vol"]) * 100.0,
            "vol_ratio": _to_float(df["vol_tracking_ratio"]),
            "tot_ret_%": _to_float(df["total_return_pct"]),
            "cagr_%": _to_float(df["cagr"]) * 100.0,
            "sharpe": _to_float(df["ann_sharpe"]),
            "max_dd_%": _to_float(df["max_drawdown_pct"]),
            "exec": df["trades_executed"].astype("Int64"),
            "skip_lot_%": _to_float(df["skip_rate_min_lot_pct"]),
            "skip_bpr_%": _to_float(df["skip_rate_bpr_pct"]),
            "mean_qty": _to_float(df["mean_contracts"]),
            "pk_bpr_%": _to_float(df["peak_bpr_util_pct"]),
            "regime": df["binding_regime"],
            "mode": df["series_mode"],
        }
    )
    sort_cols = (["signal_name"] if multi else []) + ["vehicle_id", "target_%", "equity_$"]
    return pd.DataFrame(data).sort_values(sort_cols).reset_index(drop=True)


def format_min_viable_equity_table(sweep_df: pd.DataFrame) -> pd.DataFrame:
    """Pivot minimum viable equity (90% fill rate, <10% min-lot skip) by strategy × target risk."""
    if sweep_df.empty:
        return pd.DataFrame()
    multi = _is_multi_signal(sweep_df)
    index_cols: list[str] | str = ["signal_name", "vehicle_id"] if multi else "vehicle_id"
    subset_cols = (["signal_name", "vehicle_id"] if multi else ["vehicle_id"]) + ["target_risk"]
    dedup = sweep_df[subset_cols + ["min_viable_equity_90pct"]].drop_duplicates(subset=subset_cols)
    piv = dedup.pivot(index=index_cols, columns="target_risk", values="min_viable_equity_90pct")
    piv.columns = [f"mve_{c * 100:g}%" for c in piv.columns]
    return piv.reset_index()


def format_stage3_summary_table(
    alloc_bundles: dict[str, dict[str, pd.DataFrame]],
) -> pd.DataFrame:
    """Combine Stage-3 summary rows across allocation policies."""
    rows: list[pd.DataFrame] = []
    for pol, bundle in alloc_bundles.items():
        if bundle["summary"].empty:
            continue
        s = bundle["summary"].iloc[[0]].copy()
        s.insert(0, "policy_key", POLICY_LABELS.get(pol, pol))
        rows.append(s)
    if not rows:
        return pd.DataFrame()
    df = pd.concat(rows, ignore_index=True)
    return pd.DataFrame(
        {
            "policy": df["policy_key"],
            "cadence": df["rebalance_cadence"],
            "in_sample": df["is_in_sample_only"],
            "mode": df["series_mode"],
            "start": df["start_date"],
            "end": df["end_date"],
            "eq_init_$": _to_float(df["initial_equity"]),
            "eq_final_$": _to_float(df["final_equity"]),
            "tot_ret_%": _to_float(df["total_return_pct"]),
            "cagr_%": _to_float(df["cagr"]) * 100.0,
            "ann_vol_%": _to_float(df["ann_vol"]) * 100.0,
            "sharpe": _to_float(df["ann_sharpe"]),
            "sortino": _to_float(df["sortino"]),
            "calmar": _to_float(df["calmar"]),
            "max_dd_%": _to_float(df["max_drawdown_pct"]),
            "cash_%": _to_float(df["cash_weight"]) * 100.0,
            "div_ratio": _to_float(df["diversification_ratio"]),
            "pk_bpr_%": _to_float(df["peak_bpr_util_pct"]),
        }
    )


def format_strategy_gate_table(alloc_bundle: dict[str, pd.DataFrame]) -> pd.DataFrame:
    """Display Stage-3 strategy screening outcomes, weights, and attribution."""
    sl = alloc_bundle["strategies"].copy()
    if sl.empty:
        return pd.DataFrame()
    return pd.DataFrame(
        {
            "strategy_id": sl["strategy_id"],
            "qualified": sl["qualified"],
            "n_clean": sl["n_clean"].astype("Int64"),
            "net_mean_%": _to_float(sl["net_mean_return"]) * 100.0,
            "weight_%": _to_float(sl["weight"]) * 100.0,
            "rc_%": _to_float(sl["risk_contribution_pct"]),
            "pnl_$": _to_float(sl["realized_pnl"]),
            "contrib_%": _to_float(sl["contribution_to_return_pct"]),
            "exec": sl["trades_executed"].astype("Int64"),
            "skip_lot": sl["trades_skipped_min_lot"].astype("Int64"),
            "skip_bpr": sl["trades_skipped_bpr"].astype("Int64"),
            "reasons": sl["reasons"].fillna(""),
        }
    ).sort_values("weight_%", ascending=False, na_position="last").reset_index(drop=True)


# ---------------------------------------------------------------------------
# Stage 1 Visualizations
# ---------------------------------------------------------------------------


def plot_unit_return_distributions(
    matrix_df: pd.DataFrame,
    summary_df: pd.DataFrame | None = None,
    title: str = "Stage 1: Pure Unit-Return Distributions (on C_min)",
    save_path: Path | None = None,
) -> plt.Figure:
    """Horizontal violin + IQR/quantile markers of clean unit returns per strategy."""
    clean = matrix_df.loc[matrix_df["is_clean_plot"] & matrix_df["unit_ret_cap_pct"].notna()].copy()
    if clean.empty:
        return _empty_fig(title, "No clean rows available", save_path)

    clean["_strategy_key"] = _strategy_label_series(clean)
    order = (
        clean.groupby("_strategy_key")["unit_ret_cap_pct"]
        .median()
        .sort_values()
        .index.tolist()
    )
    data = [clean.loc[clean["_strategy_key"] == k, "unit_ret_cap_pct"].to_numpy(dtype=float) for k in order]

    fig, ax = plt.subplots(figsize=(11, max(4.5, 0.55 * len(order) + 1.5)))
    all_vals = np.concatenate(data)
    lo, hi = np.nanpercentile(all_vals, [1, 99])
    span = max(hi - lo, 20.0)
    xlim = (lo - 0.1 * span, hi + 0.15 * span)

    # Draw violins ONLY for strategies with >=2 observations and positive clipped variance.
    for i, arr in enumerate(data, start=1):
        clipped = np.clip(arr, xlim[0], xlim[1])
        finite_clipped = clipped[np.isfinite(clipped)]
        if len(finite_clipped) >= 2 and float(np.nanstd(finite_clipped)) > 1e-12:
            parts = ax.violinplot(
                [finite_clipped],
                positions=[i],
                vert=False,
                showmeans=False,
                showmedians=False,
                showextrema=False,
                widths=0.72,
            )
            for body in parts["bodies"]:
                body.set_facecolor("#3b82f6")
                body.set_edgecolor("#1e40af")
                body.set_alpha(0.45)

    shape_lookup: dict[str, tuple[float, float]] = {}
    if summary_df is not None and not summary_df.empty:
        s_keys = _strategy_label_series(summary_df)
        for key, (_, row) in zip(s_keys, summary_df.iterrows()):
            shape_lookup[str(key)] = (
                float(row["skewness"]) if pd.notna(row["skewness"]) else np.nan,
                float(row["excess_kurtosis"]) if pd.notna(row["excess_kurtosis"]) else np.nan,
            )

    y_positions = np.arange(1, len(order) + 1)
    for i, (key, arr) in enumerate(zip(order, data), start=1):
        p5, p25, p50, p75, p95 = np.nanpercentile(arr, [5, 25, 50, 75, 95])
        ax.plot([np.clip(p5, *xlim), np.clip(p95, *xlim)], [i, i], color="#64748b", lw=1.2)
        ax.plot([np.clip(p25, *xlim), np.clip(p75, *xlim)], [i, i], color="#0f172a", lw=4.0, solid_capstyle="round")
        ax.scatter([np.clip(p50, *xlim)], [i], color="#f59e0b", edgecolor="#0f172a", s=34, zorder=4)
        mean_val = float(np.nanmean(arr))
        ax.scatter([np.clip(mean_val, *xlim)], [i], marker="D", color="#ef4444", s=26, zorder=4)

        skew_k = shape_lookup.get(key)
        if skew_k is not None and np.isfinite(skew_k[0]) and np.isfinite(skew_k[1]):
            label_txt = f"n={len(arr)} | skew={skew_k[0]:+.2f} | exK={skew_k[1]:.1f}"
        else:
            label_txt = f"n={len(arr)}"
        ax.text(xlim[1] + 0.01 * span, i, label_txt, va="center", ha="left", fontsize=7.5, color="#334155")

    ax.axvline(0.0, color="#dc2626", lw=1.0, linestyle="--", alpha=0.7)
    ax.set_yticks(y_positions)
    ax.set_yticklabels(order)
    ax.set_xlim(xlim[0], xlim[1] + 0.34 * span)
    ax.set_xlabel("Unit Return on C_min (%) — display clipped to [p1, p99]; ◆ mean, ● median, thick=IQR, thin=p5–p95")
    ax.set_title(title)
    fig.tight_layout()
    return _finalize_fig(fig, save_path)


def plot_cluster_t_vs_psr_dsr(
    summary_df: pd.DataFrame,
    title: str = "Stage 1: Cluster-Adjusted Inference vs PSR / DSR",
    save_path: Path | None = None,
) -> plt.Figure:
    """Side-by-side date-clustered t-stat and PSR/DSR comparison."""
    if summary_df.empty:
        return _empty_fig(title, "No Stage-1 summary rows available", save_path)

    df = summary_df.copy()
    df["_strategy_key"] = _strategy_label_series(df)
    df = df.sort_values("date_clustered_t_stat", ascending=True, na_position="first").reset_index(drop=True)
    y = np.arange(len(df))
    labels = df["_strategy_key"].tolist()

    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(12.5, max(4.2, 0.45 * len(df) + 1.5)), sharey=True)

    t_vals = _to_float(df["date_clustered_t_stat"])
    colors = [
        "#16a34a" if (np.isfinite(v) and v >= 1.96) else ("#dc2626" if (np.isfinite(v) and v <= -1.96) else "#64748b")
        for v in t_vals
    ]
    ax1.barh(y, np.nan_to_num(t_vals, nan=0.0), color=colors, alpha=0.85, height=0.68)
    ax1.axvline(0.0, color="#0f172a", lw=0.8)
    ax1.axvline(1.96, color="#16a34a", lw=1.0, ls="--", label="±1.96")
    ax1.axvline(-1.96, color="#dc2626", lw=1.0, ls="--")
    for idx, v in enumerate(t_vals):
        if np.isfinite(v):
            ha = "left" if v >= 0 else "right"
            off = 0.08 if v >= 0 else -0.08
            ax1.text(v + off, idx, f"{v:+.2f}", va="center", ha=ha, fontsize=7.5)
        else:
            ax1.text(0.08, idx, "n/a", va="center", ha="left", fontsize=7.2, color="#64748b")
    ax1.set_yticks(y)
    ax1.set_yticklabels(labels)
    ax1.set_xlabel("Date-Clustered t-stat (conservative max SE)")
    ax1.set_title("Cluster-Adjusted t-Statistic")
    ax1.legend(loc="lower right")

    psr = _to_float(df["psr_vs_zero"])
    dsr = _to_float(df["dsr"])
    h = 0.34
    ax2.barh(y + h / 2, np.nan_to_num(psr, nan=0.0), height=h, color="#2563eb", alpha=0.85, label="PSR (vs 0)")
    ax2.barh(y - h / 2, np.nan_to_num(dsr, nan=0.0), height=h, color="#7c3aed", alpha=0.85, label="DSR (multi-trial)")
    for idx, (pv, dv) in enumerate(zip(psr, dsr)):
        if not np.isfinite(pv):
            ax2.text(0.015, idx + h / 2, "n/a", va="center", ha="left", fontsize=6.8, color="#64748b")
        if not np.isfinite(dv):
            ax2.text(0.015, idx - h / 2, "n/a", va="center", ha="left", fontsize=6.8, color="#64748b")
    ax2.axvline(0.95, color="#16a34a", lw=1.0, ls="--", label="0.95 gate")
    ax2.set_xlim(0.0, 1.08)
    ax2.set_xlabel("Probability")
    ax2.set_title("PSR vs DSR")
    ax2.legend(loc="lower right")

    fig.suptitle(title, y=1.02)
    fig.tight_layout()
    return _finalize_fig(fig, save_path)


def plot_cost_stress_frontier(
    cost_ladder_df: pd.DataFrame,
    summary_df: pd.DataFrame,
    title: str = "Stage 1: Cost-Stress Frontier & Breakeven Half-Spread",
    save_path: Path | None = None,
) -> plt.Figure:
    """Line frontier from gross to +5% half-spread alongside breakeven half-spread bars."""
    if cost_ladder_df.empty or summary_df.empty:
        return _empty_fig(title, "No cost-ladder rows available", save_path)

    multi = _is_multi_signal(summary_df) or _is_multi_signal(cost_ladder_df)
    cl = cost_ladder_df.copy()
    sm = summary_df.copy()
    if multi:
        cl["_strategy_key"] = cl["signal_name"].fillna("<unknown>").astype(str) + ":" + cl["vehicle_id"].fillna("<unknown>").astype(str)
        sm["_strategy_key"] = sm["signal_name"].fillna("<unknown>").astype(str) + ":" + sm["vehicle_id"].fillna("<unknown>").astype(str)
    else:
        cl["_strategy_key"] = cl["vehicle_id"].fillna("<unknown>").astype(str)
        sm["_strategy_key"] = sm["vehicle_id"].fillna("<unknown>").astype(str)

    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(13.5, 5.4), gridspec_kw={"width_ratios": [1.35, 1.0]})

    levels = [c for c in COST_LADDER_ORDER if c in set(cl["label"].unique())]
    x = np.arange(len(levels))
    cmap = plt.get_cmap("tab20")
    keys = sm.sort_values("mean_ret", ascending=False)["_strategy_key"].tolist()

    for idx, key in enumerate(keys):
        sub = cl.loc[cl["_strategy_key"] == key].set_index("label")
        ys = [float(sub.loc[lv, "mean_min_capital_return"]) * 100.0 if lv in sub.index else np.nan for lv in levels]
        ax1.plot(x, ys, marker="o", ms=4, lw=1.6, color=cmap(idx % 20), label=key)
    ax1.axhline(0.0, color="#dc2626", lw=1.1, ls="--")
    ax1.set_xticks(x)
    ax1.set_xticklabels([COST_LADDER_LABELS.get(lv, lv) for lv in levels])
    ax1.set_ylabel("Mean Unit Return on C_min (%)")
    ax1.set_title("Cost-Stress Frontier")
    ax1.legend(loc="best", fontsize=7, ncol=2)

    s_ord = sm.sort_values("breakeven_half_spread_pct", ascending=True, na_position="first")
    be_vals = _to_float(s_ord["breakeven_half_spread_pct"]) * 100.0
    yy = np.arange(len(s_ord))
    bar_colors = [
        "#16a34a" if (np.isfinite(v) and v >= 2.0) else ("#f59e0b" if (np.isfinite(v) and v > 0.0) else "#dc2626")
        for v in be_vals
    ]
    ax2.barh(yy, np.nan_to_num(be_vals, nan=0.0), color=bar_colors, alpha=0.85, height=0.68)
    ax2.axvline(0.0, color="#0f172a", lw=0.8)
    ax2.axvline(1.0, color="#64748b", lw=0.9, ls=":", label="1% hs")
    ax2.axvline(2.0, color="#16a34a", lw=0.9, ls="--", label="2% hs")

    finite_be = be_vals[np.isfinite(be_vals)]
    lo_x = min(float(np.min(finite_be)), 0.0) if finite_be.size else -0.5
    hi_x = max(float(np.max(finite_be)), 2.2) if finite_be.size else 2.2
    x_span = max(hi_x - lo_x, 1.0)
    pad = max(0.08, x_span * 0.018)
    ax2.set_xlim(lo_x - x_span * 0.16, hi_x + x_span * 0.16)

    for idx, v in enumerate(be_vals):
        if np.isfinite(v):
            if v >= 0.0:
                ax2.text(v + pad, idx, f"{v:.2f}%", va="center", ha="left", fontsize=7.5)
            else:
                ax2.text(v - pad, idx, f"{v:.2f}%", va="center", ha="right", fontsize=7.5)
        else:
            ax2.text(pad, idx, "n/a", va="center", ha="left", fontsize=7.2, color="#64748b")
    ax2.set_yticks(yy)
    ax2.set_yticklabels(s_ord["_strategy_key"].tolist())
    ax2.set_xlabel("Breakeven Half-Spread (% of gross leg premium)")
    ax2.set_title("Breakeven Half-Spread")
    ax2.legend(loc="lower right")

    fig.suptitle(title, y=1.02)
    fig.tight_layout()
    return _finalize_fig(fig, save_path)


def plot_provenance_comparison(
    summary_df: pd.DataFrame,
    title: str = "Stage 1: all_clean vs pure_print_only Mean Unit Return",
    save_path: Path | None = None,
) -> plt.Figure:
    """Grouped bar chart contrasting all-clean vs pure-print-only unit returns."""
    if summary_df.empty:
        return _empty_fig(title, "No Stage-1 summary rows available", save_path)

    df = summary_df.copy()
    df["_strategy_key"] = _strategy_label_series(df)
    df = df.sort_values("mean_ret", ascending=True, na_position="first").reset_index(drop=True)
    y = np.arange(len(df))
    h = 0.36
    all_m = _to_float(df["mean_ret"]) * 100.0
    pp_m = _to_float(df["pure_print_mean_ret"]) * 100.0
    pp_n = df["pure_print_clean_trades"].to_numpy()

    fig, ax = plt.subplots(figsize=(10.5, max(4.2, 0.45 * len(df) + 1.4)))
    ax.barh(y + h / 2, np.nan_to_num(all_m, nan=0.0), height=h, color="#2563eb", alpha=0.85, label="all_clean")
    ax.barh(y - h / 2, np.nan_to_num(pp_m, nan=0.0), height=h, color="#ea580c", alpha=0.85, label="pure_print_only")
    ax.axvline(0.0, color="#0f172a", lw=0.9)

    for idx, (pv, n_pp) in enumerate(zip(pp_m, pp_n)):
        if np.isfinite(pv):
            ha = "left" if pv >= 0 else "right"
            off = 0.15 if pv >= 0 else -0.15
            ax.text(pv + off, idx - h / 2, f"n={int(n_pp)}", va="center", ha=ha, fontsize=7, color="#9a3412")
        else:
            ax.text(0.15, idx - h / 2, f"n={int(n_pp)} (n/a)", va="center", ha="left", fontsize=7, color="#64748b")

    ax.set_yticks(y)
    ax.set_yticklabels(df["_strategy_key"].tolist())
    ax.set_xlabel("Mean Unit Return on C_min (%)")
    ax.set_title(title)
    ax.legend(loc="best")
    fig.tight_layout()
    return _finalize_fig(fig, save_path)


# ---------------------------------------------------------------------------
# Stage 2 Visualizations
# ---------------------------------------------------------------------------


def plot_vol_tracking(
    sweep_df: pd.DataFrame,
    title: str = "Stage 2: Realized vs Target Annualized Volatility",
    equity: float | None = None,
    vehicles: list[str] | None = None,
    save_path: Path | None = None,
) -> plt.Figure:
    """Plot realized annualized vol against target risk with a 45-degree ideal line."""
    if sweep_df.empty:
        return _empty_fig(title, "No risk-sweep rows available", save_path)

    df = sweep_df.copy()
    df["_strategy_key"] = _strategy_label_series(df)
    if equity is None:
        equity = float(np.sort(df["initial_equity"].unique())[-1])
    df = df.loc[np.isclose(_to_float(df["initial_equity"]), equity, rtol=1e-6)].copy()
    if vehicles is not None:
        df = df.loc[df["vehicle_id"].isin(vehicles) | df["_strategy_key"].isin(vehicles)].copy()
    if df.empty:
        return _empty_fig(title, f"No risk-sweep rows for E₀=${equity:,.0f}", save_path)

    xlabel, _ = _risk_axis_labels(df)
    fig, ax = plt.subplots(figsize=(8.4, 6.4))
    cmap = plt.get_cmap("tab20")
    skeys = sorted(df["_strategy_key"].unique())
    t_arr = _to_float(df["target_risk"]) * 100.0
    r_arr = _to_float(df["realized_ann_vol"]) * 100.0
    max_val = float(np.nanmax(t_arr)) if np.any(np.isfinite(t_arr)) else 30.0
    max_real = float(np.nanmax(r_arr)) if np.any(np.isfinite(r_arr)) else max_val
    lim = max(max_val, min(max_real, max_val * 2.5), 5.0) * 1.08

    ax.plot([0, lim], [0, lim], color="#0f172a", lw=1.2, ls="--", label="Ideal 45° (ratio = 1.0)")
    for idx, key in enumerate(skeys):
        sub = df.loc[df["_strategy_key"] == key].sort_values("target_risk")
        xs = _to_float(sub["target_risk"]) * 100.0
        ys = _to_float(sub["realized_ann_vol"]) * 100.0
        if np.any(np.isfinite(ys)):
            ax.plot(xs, ys, marker="o", ms=4.5, lw=1.6, color=cmap(idx % 20), label=key)

    ax.set_xlim(0, lim)
    ax.set_ylim(0, lim)
    ax.set_xlabel(xlabel)
    ax.set_ylabel("Realized Annualized Volatility (%)")
    ax.set_title(f"{title} (E₀ = ${equity:,.0f})\n{GROSS_SPREAD_NOTE}", fontsize=10.5)
    ax.legend(loc="best", fontsize=7.5, ncol=2)
    fig.tight_layout()
    return _finalize_fig(fig, save_path)


def plot_risk_dependency_curves(
    sweep_df: pd.DataFrame,
    vehicle: str,
    signal_name: str | None = None,
    title: str | None = None,
    save_path: Path | None = None,
) -> plt.Figure:
    """2×2 risk-response grid (CAGR, Sharpe, Calmar, MaxDD) vs target risk across equity tiers."""
    if sweep_df.empty:
        return _empty_fig(title or f"Stage 2: Target-Risk Dependency — {vehicle}", "No risk-sweep rows available", save_path)

    df = sweep_df.copy()
    df["_strategy_key"] = _strategy_label_series(df)
    if signal_name is not None and "signal_name" in df.columns:
        df = df.loc[df["signal_name"] == signal_name].copy()
    df = df.loc[(df["_strategy_key"] == vehicle) | (df["vehicle_id"] == vehicle)].copy()
    if df.empty:
        return _empty_fig(title or f"Stage 2: Target-Risk Dependency — {vehicle}", f"No rows for '{vehicle}'", save_path)

    xlabel, _ = _risk_axis_labels(df)
    equities = sorted(df["initial_equity"].unique())

    fig, axes = plt.subplots(2, 2, figsize=(11.5, 7.8), sharex=True)
    panels = [
        (axes[0, 0], "cagr", "CAGR (%)", 100.0),
        (axes[0, 1], "ann_sharpe", "Annualized Sharpe", 1.0),
        (axes[1, 0], "calmar", "Calmar Ratio", 1.0),
        (axes[1, 1], "max_drawdown_pct", "Max Drawdown (%)", 1.0),
    ]
    cmap = plt.get_cmap("viridis")

    for ax, col, ylabel, scale in panels:
        for idx, eq in enumerate(equities):
            sub = df.loc[np.isclose(_to_float(df["initial_equity"]), eq)].sort_values("target_risk")
            xs = _to_float(sub["target_risk"]) * 100.0
            ys = _to_float(sub[col]) * scale
            color = cmap(idx / max(len(equities) - 1, 1))
            ax.plot(xs, ys, marker="o", ms=4.5, lw=1.8, color=color, label=f"${eq:,.0f}")
        ax.axhline(0.0, color="#64748b", lw=0.8, ls=":")
        ax.set_ylabel(ylabel)
        ax.set_title(ylabel)
    axes[1, 0].set_xlabel(xlabel)
    axes[1, 1].set_xlabel(xlabel)
    axes[0, 0].legend(title="Initial Equity", loc="best", fontsize=7.5)

    display_name = f"{signal_name}:{vehicle}" if signal_name else vehicle
    fig.suptitle(f"{title or f'Stage 2: Target-Risk Dependency — {display_name}'}\n{GROSS_SPREAD_NOTE}", y=1.03, fontsize=11.5)
    fig.tight_layout()
    return _finalize_fig(fig, save_path)


def plot_skip_rates_and_mve(
    sweep_df: pd.DataFrame,
    target_risk: float = 0.15,
    title: str = "Stage 2: Integer-Lot Skip Rates & Minimum Viable Equity",
    save_path: Path | None = None,
) -> plt.Figure:
    """2-panel plot: min-lot skip rate vs initial equity (log scale) and MVE_90% bar chart."""
    if sweep_df.empty:
        return _empty_fig(title, "No risk-sweep rows available", save_path)

    all_df = sweep_df.copy()
    all_df["_strategy_key"] = _strategy_label_series(all_df)
    _, sym = _risk_axis_labels(all_df)

    df = all_df.loc[np.isclose(_to_float(all_df["target_risk"]), target_risk, atol=1e-9)].copy()
    if df.empty:
        avail = np.sort(all_df["target_risk"].dropna().unique())
        if avail.size == 0:
            return _empty_fig(title, "No valid target_risk values", save_path)
        target_risk = float(avail[np.argmin(np.abs(avail - target_risk))])
        df = all_df.loc[np.isclose(_to_float(all_df["target_risk"]), target_risk, atol=1e-9)].copy()

    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(13.0, 5.4))
    cmap = plt.get_cmap("tab20")
    skeys = sorted(df["_strategy_key"].unique())

    for idx, key in enumerate(skeys):
        sub = df.loc[df["_strategy_key"] == key].sort_values("initial_equity")
        xs = _to_float(sub["initial_equity"])
        ys = _to_float(sub["skip_rate_min_lot_pct"])
        ax1.plot(xs, ys, marker="o", ms=4, lw=1.6, color=cmap(idx % 20), label=key)
    ax1.axhline(10.0, color="#dc2626", lw=1.0, ls="--", label="10% skip threshold")
    ax1.set_xscale("log")
    ax1.xaxis.set_major_formatter(mtick.StrMethodFormatter("${x:,.0f}"))
    ax1.set_ylim(-2, 105)
    ax1.set_xlabel("Initial Equity ($, log scale)")
    ax1.set_ylabel("Min-Lot Skip Rate (%)")
    ax1.set_title(f"Min-Lot Skip Rate vs Equity ({sym}={target_risk * 100:g}%)")
    ax1.legend(loc="best", fontsize=6.8, ncol=2)

    mve_df = df[["_strategy_key", "min_viable_equity_90pct"]].drop_duplicates(subset=["_strategy_key"]).copy()
    mve_df["mve_val"] = _to_float(mve_df["min_viable_equity_90pct"])
    mve_df = mve_df.sort_values("mve_val", ascending=True, na_position="last").reset_index(drop=True)
    y = np.arange(len(mve_df))
    vals = mve_df["mve_val"].to_numpy(dtype=float)
    finite_max = float(np.nanmax(vals)) if np.any(np.isfinite(vals)) else 1.0
    plot_vals = np.where(np.isfinite(vals), vals, 0.0)
    ax2.barh(y, plot_vals, color="#0284c7", alpha=0.85, height=0.68)
    for idx, v in enumerate(vals):
        if np.isfinite(v):
            ax2.text(v + finite_max * 0.02, idx, f"${v:,.0f}", va="center", ha="left", fontsize=7.5)
        else:
            ax2.text(finite_max * 0.02, idx, "> max grid", va="center", ha="left", fontsize=7, color="#dc2626")
    ax2.set_yticks(y)
    ax2.set_yticklabels(mve_df["_strategy_key"].tolist())
    ax2.set_xlim(0, finite_max * 1.22)
    ax2.xaxis.set_major_formatter(mtick.StrMethodFormatter("${x:,.0f}"))
    ax2.set_xlabel("Minimum Viable Equity for <10% Skip ($)")
    ax2.set_title(f"MVE_90% by Strategy ({sym}={target_risk * 100:g}%)")

    fig.suptitle(f"{title}\n{GROSS_SPREAD_NOTE}", y=1.03, fontsize=11.5)
    fig.tight_layout()
    return _finalize_fig(fig, save_path)


# ---------------------------------------------------------------------------
# Stage 3 Visualizations
# ---------------------------------------------------------------------------


def plot_correlation_heatmaps(
    corr_df: pd.DataFrame,
    title: str = "Stage 3: Full-Sample vs Downside Tail Strategy Correlations",
    is_in_sample_only: bool = False,
    save_path: Path | None = None,
) -> plt.Figure:
    """Side-by-side full-sample and downside tail correlation heatmaps."""
    if corr_df.empty:
        fig = _empty_fig(title, "No correlation matrix (insufficient qualified strategies/days)")
        if is_in_sample_only:
            _add_in_sample_banner(fig)
        return _finalize_fig(fig, save_path)

    full_piv = corr_df.pivot(index="strategy_a", columns="strategy_b", values="correlation")
    down_piv = corr_df.pivot(index="strategy_a", columns="strategy_b", values="downside_correlation")
    n = len(full_piv)
    side = max(5.2, 0.52 * n + 2.0)

    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(side * 2.15, side))
    for ax, piv, subtitle in [
        (ax1, full_piv, "Full-Sample Correlation"),
        (ax2, down_piv, "Downside Tail Correlation"),
    ]:
        mat = piv.to_numpy(dtype=float)
        im = ax.imshow(mat, vmin=-1.0, vmax=1.0, cmap="RdBu_r", aspect="auto")
        ax.set_xticks(np.arange(n))
        ax.set_yticks(np.arange(n))
        ax.set_xticklabels(piv.columns.tolist(), rotation=45, ha="right", fontsize=7.5)
        ax.set_yticklabels(piv.index.tolist(), fontsize=7.5)
        if n <= 14:
            for i in range(n):
                for j in range(n):
                    val = mat[i, j]
                    if np.isfinite(val):
                        txt_col = "white" if abs(val) > 0.55 else "#0f172a"
                        ax.text(j, i, f"{val:.2f}", ha="center", va="center", fontsize=6.5, color=txt_col)
        ax.grid(False)
        ax.set_title(subtitle)
        fig.colorbar(im, ax=ax, fraction=0.046, pad=0.04)

    fig.suptitle(title, y=1.02 if not is_in_sample_only else 0.96)
    if is_in_sample_only:
        _add_in_sample_banner(fig)
    fig.tight_layout(rect=(0, 0, 1, 0.92 if is_in_sample_only else 0.98))
    return _finalize_fig(fig, save_path)


def plot_allocator_weights_comparison(
    alloc_bundles: dict[str, dict[str, pd.DataFrame]],
    title: str = "Stage 3: Latest Strategy Weight Allocation Across Policies",
    save_path: Path | None = None,
) -> plt.Figure:
    """Stacked bar comparison of strategy weights + cash reserve across EW/IVP/ERC/MV/CVaR."""
    valid_bundles = {pk: b for pk, b in alloc_bundles.items() if not b["summary"].empty}
    if not valid_bundles:
        return _empty_fig(title, "No valid allocation bundles available", save_path)

    any_in_sample = any(bool(b["summary"]["is_in_sample_only"].iloc[0]) for b in valid_bundles.values())
    pol_keys = list(valid_bundles.keys())
    all_strategies: list[str] = []
    for b in valid_bundles.values():
        for sid in b["strategies"]["strategy_id"].tolist():
            if sid not in all_strategies:
                all_strategies.append(sid)

    fig, ax = plt.subplots(figsize=(10.5, 5.4))
    cmap = plt.get_cmap("tab20")
    x = np.arange(len(pol_keys))
    bottoms = np.zeros(len(pol_keys), dtype=float)

    for idx, sid in enumerate(all_strategies):
        vals = []
        for pk in pol_keys:
            sl = valid_bundles[pk]["strategies"].set_index("strategy_id")
            vals.append(float(sl.loc[sid, "weight"]) * 100.0 if sid in sl.index else 0.0)
        arr = np.asarray(vals, dtype=float)
        if np.any(arr > 0.01):
            ax.bar(x, arr, bottom=bottoms, color=cmap(idx % 20), label=sid, width=0.58)
            bottoms += arr

    cash_vals = np.array([float(valid_bundles[pk]["summary"]["cash_weight"].iloc[0]) * 100.0 for pk in pol_keys])
    if np.any(cash_vals > 0.01):
        ax.bar(x, cash_vals, bottom=bottoms, color="#cbd5e1", edgecolor="#64748b", hatch="//", label="Cash Reserve", width=0.58)

    ax.set_xticks(x)
    ax.set_xticklabels([POLICY_LABELS.get(pk, pk) for pk in pol_keys])
    ax.set_ylabel("Allocation Weight (%)")
    ax.set_ylim(0, 105)
    ax.set_title(f"{title}\n{GROSS_SPREAD_NOTE}", fontsize=10.5)
    ax.legend(bbox_to_anchor=(1.01, 1.0), loc="upper left", fontsize=7.5)
    if any_in_sample:
        _add_in_sample_banner(fig)
    fig.tight_layout(rect=(0, 0, 1, 0.93 if any_in_sample else 1.0))
    return _finalize_fig(fig, save_path)


def plot_walk_forward_weights(
    weights_df: pd.DataFrame,
    title: str = "Stage 3: Walk-Forward Rebalance Weight Evolution",
    is_in_sample_only: bool = False,
    save_path: Path | None = None,
) -> plt.Figure:
    """Stacked bar evolution of strategy weights across rebalance dates."""
    if weights_df.empty:
        fig = _empty_fig(title, "No rebalance weight records")
        if is_in_sample_only:
            _add_in_sample_banner(fig)
        return _finalize_fig(fig, save_path)

    fig, ax = plt.subplots(figsize=(10.5, 4.8))
    piv = weights_df.pivot_table(
        index="rebalance_date", columns="strategy_id", values="weight", aggfunc="last", fill_value=0.0
    ).sort_index()
    cash = weights_df.groupby("rebalance_date")["cash_weight"].last().reindex(piv.index).fillna(0.0)
    dates = [d.strftime("%Y-%m-%d") for d in piv.index]
    x = np.arange(len(dates))
    cmap = plt.get_cmap("tab20")
    bottoms = np.zeros(len(dates), dtype=float)

    for idx, col in enumerate(piv.columns):
        arr = piv[col].to_numpy(dtype=float) * 100.0
        if np.any(arr > 0.01):
            ax.bar(x, arr, bottom=bottoms, color=cmap(idx % 20), width=0.56, label=col)
            bottoms += arr
    cash_arr = cash.to_numpy(dtype=float) * 100.0
    if np.any(cash_arr > 0.01):
        ax.bar(x, cash_arr, bottom=bottoms, color="#cbd5e1", edgecolor="#64748b", hatch="//", width=0.56, label="Cash Reserve")

    ax.set_xticks(x)
    ax.set_xticklabels(dates, rotation=20, ha="right")
    ax.set_ylabel("Weight (%)")
    ax.set_ylim(0, 105)
    ax.set_title(title)
    ax.legend(bbox_to_anchor=(1.01, 1.0), loc="upper left", fontsize=7.5)
    if is_in_sample_only:
        _add_in_sample_banner(fig)
    fig.tight_layout(rect=(0, 0, 1, 0.92 if is_in_sample_only else 1.0))
    return _finalize_fig(fig, save_path)


def plot_portfolio_equity_and_bpr(
    alloc_bundles: dict[str, dict[str, pd.DataFrame]],
    title: str = "Stage 3: Portfolio Equity Curve & BPR Utilization",
    bpr_cap_pct: float = 80.0,
    save_path: Path | None = None,
) -> plt.Figure:
    """Two-panel time series of portfolio equity and broker BPR utilization across policies."""
    valid_bundles = {pk: b for pk, b in alloc_bundles.items() if not b["summary"].empty}
    if not valid_bundles:
        return _empty_fig(title, "No valid allocation bundles available", save_path)

    any_in_sample = any(bool(b["summary"]["is_in_sample_only"].iloc[0]) for b in valid_bundles.values())
    fig, (ax1, ax2) = plt.subplots(2, 1, figsize=(11.5, 7.0), sharex=True, gridspec_kw={"height_ratios": [1.5, 1.0]})
    palette = {"ew": "#0f172a", "ivp": "#2563eb", "erc": "#16a34a", "mv": "#ea580c", "cvar": "#7c3aed"}

    for pk, bundle in valid_bundles.items():
        eq = bundle["equity_curve"]
        if eq.empty:
            continue
        col = palette.get(pk, "#475569")
        lbl = POLICY_LABELS.get(pk, pk)
        ax1.plot(eq["date"], _to_float(eq["equity"]), lw=1.8, color=col, label=lbl)
        ax2.plot(eq["date"], _to_float(eq["bpr_utilization_pct"]), lw=1.4, color=col, alpha=0.85, label=lbl)

    ax1.yaxis.set_major_formatter(mtick.StrMethodFormatter("${x:,.0f}"))
    ax1.set_ylabel("Portfolio Equity ($)")
    ax1.set_title("Portfolio Equity Curve")
    ax1.legend(loc="best", ncol=5)

    ax2.axhline(bpr_cap_pct, color="#dc2626", lw=1.0, ls="--", label=f"BPR cap ({bpr_cap_pct:.0f}%)")
    ax2.set_ylabel("BPR Utilization (%)")
    ax2.set_xlabel("Date")
    ax2.set_title("Unified Broker BPR Utilization")
    ax2.legend(loc="best", ncol=6, fontsize=7.5)

    fig.suptitle(f"{title}\n{GROSS_SPREAD_NOTE}", y=1.02 if not any_in_sample else 0.96, fontsize=11.5)
    if any_in_sample:
        _add_in_sample_banner(fig)
    fig.tight_layout(rect=(0, 0, 1, 0.91 if any_in_sample else 0.96))
    return _finalize_fig(fig, save_path)
