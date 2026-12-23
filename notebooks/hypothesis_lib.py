"""Organic hypothesis diagnostics for decoupled `cs matrix` outputs.

Enforces three methodological guardrails:
1. Entry-time features only in predictors (zero target leakage).
2. Dimensionless features only for clustering & classification (no raw spot,
   net cost, dollar Greeks, or absolute dollar wing width).
3. Explicit NaN masks and pure-Python ``bool(...)`` flags to avoid silent
   nullable-dtype or pandas-3.x pitfalls.
"""

from __future__ import annotations

from pathlib import Path
from typing import Any

import numpy as np
import pandas as pd
from scipy import stats
from sklearn.cluster import KMeans
from sklearn.ensemble import HistGradientBoostingClassifier
from sklearn.impute import SimpleImputer
from sklearn.linear_model import LogisticRegression
from sklearn.metrics import balanced_accuracy_score, roc_auc_score, silhouette_score
from sklearn.model_selection import GroupKFold
from sklearn.pipeline import Pipeline
from sklearn.preprocessing import StandardScaler

DEFAULT_FEATURE_COLS: list[str] = [
    "dte_front",
    "dte_back",
    "days_to_earnings",
    "atm_iv_front",
    "atm_iv_back",
    "iv_term_ratio",
    "iv_term_diff",
    "skew_25d_front",
    "butterfly_25d_front",
    "wing_width_pct_spot",
    "vega_pct_spot",
    "theta_pct_spot",
    "gamma_1pct_delta_drift",
]

FORBIDDEN_PREDICTOR_COLS: frozenset[str] = frozenset(
    {
        "spot_entry",
        "spot_exit",
        "spot_ret_pct",
        "entry_net_cost",
        "exit_net_cost",
        "net_delta",
        "net_gamma",
        "net_theta",
        "net_vega",
        "front_vega",
        "back_vega",
        "weighted_vega",
        "wing_width_abs",
        "center_strike",
        "lower_strike",
        "upper_strike",
        "iv_exit",
        "iv_change",
        "gross_pnl",
        "trading_costs",
        "option_pnl",
        "hedge_pnl",
        "total_pnl",
        "ret_on_capital_pct",
        "ret_on_max_loss_pct",
        "delta_pnl",
        "gamma_pnl",
        "theta_pnl",
        "vega_pnl",
        "unexplained_pnl",
        "capital_required",
        "theoretical_max_loss",
        "exit_time",
        "exit_dt",
        "is_0dte_exit",
        "exit_print_legs",
        "exit_surface_legs",
        "exit_parity_legs",
        "exit_stale_legs",
        "all_exit_print",
        "all_print",
        "any_surface",
        "has_static_arb_violation",
        "rehedge_count",
        "realized_vol",
        "has_daily_attr",
        "success",
        "option_ret_on_capital_pct",
        "entry_pricing_conditions",
        "exit_pricing_conditions",
    }
)

REQUIRED_COLUMNS: frozenset[str] = frozenset(
    {
        "signal_name",
        "vehicle_id",
        "symbol",
        "entry_time",
        "exit_time",
        "n_legs",
        "gross_pnl",
        "trading_costs",
        "option_pnl",
        "total_pnl",
        "capital_required",
        "all_print",
        "any_surface",
        "has_static_arb_violation",
        "is_0dte_exit",
        "has_daily_attr",
    }
)

CORE_BUCKET_FEATURES: list[str] = [
    "atm_iv_front",
    "iv_term_ratio",
    "skew_25d_front",
    "butterfly_25d_front",
    "dte_front",
]

ENGINE_SANITY_CHECKS: list[tuple[str, str, str, str]] = [
    (
        "put_call_parity_check",
        "butterfly-call-long",
        "iron-butterfly-short",
        "diff",
    ),
    (
        "straddle_mirror_zero_cost_check",
        "straddle-long",
        "straddle-short",
        "sum",
    ),
]

INDICATIVE_COMM_PER_SIDE: float = 0.65
COST_CAVEAT: str = (
    "Bid-ask spread is unknown/not modeled (Polygon minute bars have no NBBO quotes). "
    "`est_comm_0.65_$` is an indicative `$0.65/contract-leg` commission reference "
    "(`n_legs × 2` entry+exit sides per trade)."
)


def _to_float_array(series: pd.Series) -> np.ndarray:
    return pd.to_numeric(series, errors="coerce").to_numpy(dtype=float, na_value=np.nan)


def _to_bool_array(series: pd.Series) -> np.ndarray:
    return series.fillna(False).astype(bool).to_numpy(dtype=bool)


def _safe_t_stat(values: np.ndarray) -> float:
    finite = values[np.isfinite(values)]
    if finite.size < 2:
        return np.nan
    sd = float(np.std(finite, ddof=1))
    if not np.isfinite(sd) or sd <= 0.0:
        return np.nan
    return float(np.mean(finite) / (sd / np.sqrt(finite.size)))


def _profit_factor(values: np.ndarray) -> float:
    finite = values[np.isfinite(values)]
    gains = float(np.sum(finite[finite > 0.0]))
    losses = float(-np.sum(finite[finite < 0.0]))
    if losses <= 0.0:
        return np.inf if gains > 0.0 else np.nan
    return gains / losses


def load_matrix_df(path: str | Path) -> pd.DataFrame:
    """Load a tidy matrix export (`.parquet` or `.json`) and validate schema."""
    p = Path(path).expanduser()
    if not p.exists():
        raise FileNotFoundError(f"Matrix file not found: {p}")

    suffix = p.suffix.lower()
    if suffix == ".parquet":
        df = pd.read_parquet(p)
    elif suffix == ".json":
        df = pd.read_json(p)
    else:
        raise ValueError(f"Unsupported matrix format {suffix!r}: expected .parquet or .json")

    missing = sorted(REQUIRED_COLUMNS - set(df.columns))
    if missing:
        raise ValueError(f"Matrix file {p} is missing required columns: {missing}")

    df = df.copy()
    bool_cols = [
        "is_asymmetric_wings",
        "has_static_arb_violation",
        "is_0dte_exit",
        "all_entry_print",
        "all_exit_print",
        "all_print",
        "any_surface",
        "has_daily_attr",
        "success",
    ]
    for col in bool_cols:
        if col in df.columns:
            df[col] = df[col].fillna(False).astype(bool)

    df["entry_dt"] = pd.to_datetime(df["entry_time"], utc=True, errors="coerce")
    df["exit_dt"] = pd.to_datetime(df["exit_time"], utc=True, errors="coerce")
    df["entry_date"] = df["entry_dt"].dt.strftime("%Y-%m-%d").astype("string")
    if "earnings_date" in df.columns:
        df["earnings_date"] = df["earnings_date"].astype("string")
    return df


def _sum_optional_int(df: pd.DataFrame, col: str) -> int | None:
    if col not in df.columns:
        return None
    arr = _to_float_array(df[col])
    finite = arr[np.isfinite(arr)]
    return int(np.sum(finite))


def _count_nonempty_str(df: pd.DataFrame, col: str) -> int | None:
    if col not in df.columns:
        return None
    s = df[col].astype("string")
    return int((s.notna() & (s.str.len() > 0)).sum())


def hygiene_summary(df: pd.DataFrame) -> dict[str, Any]:
    """Summarize execution quality, static-arb flags, provenance, and surface feature coverage."""
    n = int(len(df))
    if n == 0:
        return {"rows": 0, "vehicles": 0, "missing_feature_rates": pd.DataFrame()}

    all_print = _to_bool_array(df["all_print"])
    any_surface = _to_bool_array(df["any_surface"])
    arb = _to_bool_array(df["has_static_arb_violation"])
    dte0 = _to_bool_array(df["is_0dte_exit"])
    daily_attr = _to_bool_array(df["has_daily_attr"])

    miss_rows = []
    for col in DEFAULT_FEATURE_COLS:
        if col in df.columns:
            arr = _to_float_array(df[col])
            miss_rows.append(
                {
                    "feature": col,
                    "missing_n": int(np.sum(~np.isfinite(arr))),
                    "missing_pct": float(np.mean(~np.isfinite(arr)) * 100.0),
                }
            )
    nullable_counts: dict[str, int] = {}
    for col in ("front_expiry", "spot_ret_pct", "capital_required"):
        if col in df.columns:
            if col == "front_expiry":
                s = df[col].astype("string")
                nullable_counts[col] = int((s.isna() | (s.str.len() == 0)).sum())
            else:
                nullable_counts[col] = int(np.sum(~np.isfinite(_to_float_array(df[col]))))
    return {
        "rows": n,
        "vehicles": int(df["vehicle_id"].nunique()),
        "symbols": int(df["symbol"].nunique()),
        "pure_print_pct": float(np.mean(all_print) * 100.0),
        "any_surface_pct": float(np.mean(any_surface) * 100.0),
        "arb_violations": int(np.sum(arb)),
        "dte0_exits": int(np.sum(dte0)),
        "daily_attr_pct": float(np.mean(daily_attr) * 100.0),
        "entry_parity_legs": _sum_optional_int(df, "entry_parity_legs"),
        "entry_stale_legs": _sum_optional_int(df, "entry_stale_legs"),
        "exit_parity_legs": _sum_optional_int(df, "exit_parity_legs"),
        "exit_stale_legs": _sum_optional_int(df, "exit_stale_legs"),
        "entry_pricing_conditions_n": _count_nonempty_str(df, "entry_pricing_conditions"),
        "exit_pricing_conditions_n": _count_nonempty_str(df, "exit_pricing_conditions"),
        "nullable_missing_n": nullable_counts,
        "missing_feature_rates": pd.DataFrame(miss_rows),
    }


def _peak_concurrent_capital(
    entry_dt: pd.Series,
    exit_dt: pd.Series,
    cap: np.ndarray,
) -> float:
    """Exact sweep-line peak concurrent capital over `[entry_time, exit_time]`.

    Drops rows with missing timestamps, non-finite/non-positive capital, or `exit < entry`.
    Exits (`-1`) are processed before entries (`+1`) at identical timestamps so closing
    and reopening at the same timestamp does not double-count capital.
    """
    valid = (
        entry_dt.notna().to_numpy(dtype=bool)
        & exit_dt.notna().to_numpy(dtype=bool)
        & np.isfinite(cap)
        & (cap > 0.0)
        & (exit_dt >= entry_dt).fillna(False).to_numpy(dtype=bool)
    )
    if not np.any(valid):
        return np.nan

    events: list[tuple[pd.Timestamp, int, float]] = []
    for t_en, t_ex, amount in zip(
        entry_dt.loc[valid].tolist(),
        exit_dt.loc[valid].tolist(),
        cap[valid].tolist(),
    ):
        events.append((t_en, 1, float(amount)))
        events.append((t_ex, -1, float(amount)))

    events.sort(key=lambda item: (item[0], item[1]))
    running = 0.0
    peak = 0.0
    for _, delta, amount in events:
        running += delta * amount
        if delta > 0 and running > peak:
            peak = running
    return peak


def vehicle_scorecard(df: pd.DataFrame) -> pd.DataFrame:
    """Compute standalone per-vehicle P&L, capital, indicative `$0.65` commission, and hygiene scorecard."""
    rows: list[dict[str, Any]] = []
    for vehicle_id, g in df.groupby("vehicle_id", sort=True):
        pnl = _to_float_array(g["total_pnl"])
        cap = _to_float_array(g["capital_required"])
        n_legs = _to_float_array(g["n_legs"])
        ret_cap = (
            _to_float_array(g["ret_on_capital_pct"])
            if "ret_on_capital_pct" in g.columns
            else np.full(len(g), np.nan)
        )
        pure_mask = _to_bool_array(g["all_print"])
        arb_mask = _to_bool_array(g["has_static_arb_violation"])
        dte0_mask = _to_bool_array(g["is_0dte_exit"])
        entry_dt = (
            g["entry_dt"]
            if "entry_dt" in g.columns
            else pd.to_datetime(g["entry_time"], utc=True, errors="coerce")
        )
        exit_dt = (
            g["exit_dt"]
            if "exit_dt" in g.columns
            else pd.to_datetime(g["exit_time"], utc=True, errors="coerce")
        )

        pnl_ok = np.isfinite(pnl)
        finite_pnl = pnl[pnl_ok]
        finite_ret = ret_cap[np.isfinite(ret_cap)]
        cap_ok = pnl_ok & np.isfinite(cap) & (cap > 0.0)
        cap_sum = float(np.sum(cap[cap_ok])) if np.any(cap_ok) else np.nan
        cap_mean = float(np.mean(cap[cap_ok])) if np.any(cap_ok) else np.nan
        cap_wt_ret = (
            float(np.sum(pnl[cap_ok]) / cap_sum * 100.0)
            if np.isfinite(cap_sum) and cap_sum > 0.0
            else np.nan
        )
        peak_cap = _peak_concurrent_capital(entry_dt, exit_dt, cap)
        cap_lt_50_n = int(np.sum(np.isfinite(cap) & (cap < 50.0)))
        cap_missing_n = int(np.sum(~np.isfinite(cap)))

        legs_ok = pnl_ok & np.isfinite(n_legs) & (n_legs > 0.0)
        legs_per_trade = float(np.mean(n_legs[legs_ok])) if np.any(legs_ok) else np.nan
        total_contract_sides = int(np.sum(n_legs[legs_ok] * 2.0)) if np.any(legs_ok) else 0
        est_comm = INDICATIVE_COMM_PER_SIDE * float(total_contract_sides)
        total_pnl = float(np.sum(finite_pnl)) if finite_pnl.size else np.nan
        pnl_after_comm = total_pnl - est_comm if np.isfinite(total_pnl) else np.nan

        pure_pnl = pnl[pure_mask & pnl_ok]

        rows.append(
            {
                "vehicle_id": str(vehicle_id),
                "n": int(finite_pnl.size),
                "win_rate_%": float(np.mean(finite_pnl > 0.0) * 100.0) if finite_pnl.size else np.nan,
                "total_pnl_$": total_pnl,
                "total_capital_$": cap_sum,
                "mean_capital_$": cap_mean,
                "peak_concurrent_capital_$": peak_cap,
                "cap_wt_ret_%": cap_wt_ret,
                "legs_per_trade": legs_per_trade,
                "total_contract_sides": total_contract_sides,
                "est_comm_0.65_$": est_comm,
                "pnl_after_0.65_comm_$": pnl_after_comm,
                "mean_pnl_$": float(np.mean(finite_pnl)) if finite_pnl.size else np.nan,
                "median_pnl_$": float(np.median(finite_pnl)) if finite_pnl.size else np.nan,
                "t_stat_$": _safe_t_stat(finite_pnl),
                "profit_factor": _profit_factor(finite_pnl),
                "pure_print_n": int(pure_pnl.size),
                "pure_print_mean_$": float(np.mean(pure_pnl)) if pure_pnl.size else np.nan,
                "arb_violations": int(np.sum(arb_mask)),
                "dte0_exits": int(np.sum(dte0_mask)),
                "cap_lt_50_n": cap_lt_50_n,
                "cap_missing_n": cap_missing_n,
                "median_ret_cap_%": float(np.median(finite_ret)) if finite_ret.size else np.nan,
            }
        )
    out = pd.DataFrame(rows)
    if not out.empty:
        out = out.sort_values("t_stat_$", ascending=False, na_position="last").reset_index(drop=True)
    return out


def _col_equal_with_na(a: pd.Series, b: pd.Series) -> np.ndarray:
    if pd.api.types.is_numeric_dtype(a) and pd.api.types.is_numeric_dtype(b):
        fa = _to_float_array(a)
        fb = _to_float_array(b)
        return np.isclose(fa, fb, rtol=0.0, atol=1e-9) | (~np.isfinite(fa) & ~np.isfinite(fb))
    sa = a.astype("string")
    sb = b.astype("string")
    return ((sa == sb).fillna(False) | (sa.isna() & sb.isna())).to_numpy(dtype=bool)


def _exact_contract_match_pct(merged: pd.DataFrame) -> float:
    if merged.empty:
        return np.nan
    match_cols = ["front_expiry", "lower_strike", "upper_strike"]
    if "back_expiry_a" in merged.columns and "back_expiry_b" in merged.columns:
        match_cols.append("back_expiry")
    available = [c for c in match_cols if f"{c}_a" in merged.columns and f"{c}_b" in merged.columns]
    if not available:
        return np.nan
    matched = np.ones(len(merged), dtype=bool)
    for col in available:
        matched &= _col_equal_with_na(merged[f"{col}_a"], merged[f"{col}_b"])
    return float(np.mean(matched) * 100.0)


def _sanity_check_subset_stats(
    merged: pd.DataFrame,
    check_name: str,
    vehicle_a: str,
    vehicle_b: str,
    op: str,
    subset_label: str,
) -> dict[str, Any]:
    a = _to_float_array(merged["total_pnl_a"])
    b = _to_float_array(merged["total_pnl_b"])
    spot = _to_float_array(merged["spot_entry_a"])
    valid = np.isfinite(a) & np.isfinite(b)
    merged_valid = merged.loc[valid]
    a, b, spot = a[valid], b[valid], spot[valid]
    if a.size == 0:
        return {
            "check": check_name,
            "vehicle_a": vehicle_a,
            "vehicle_b": vehicle_b,
            "op": op,
            "subset": subset_label,
            "n_matched": 0,
            "exact_contract_match_%": np.nan,
            "mean_a_$": np.nan,
            "mean_b_$": np.nan,
            "combo_mean_$": np.nan,
            "combo_median_$": np.nan,
            "combo_std_$": np.nan,
            "combo_t_stat": np.nan,
            "combo_max_abs_$": np.nan,
            "combo_pct_spot_mean": np.nan,
            "corr_a_b": np.nan,
        }
    combo = (a + b) if op == "sum" else (a - b)
    spot_ok = np.isfinite(spot) & (spot > 0.0)
    combo_pct_spot = (
        float(np.mean(combo[spot_ok] / (spot[spot_ok] * 100.0) * 100.0))
        if np.any(spot_ok)
        else np.nan
    )
    corr = np.nan
    if a.size >= 3 and np.std(a) > 0.0 and np.std(b) > 0.0:
        corr = float(np.corrcoef(a, b)[0, 1])

    return {
        "check": check_name,
        "vehicle_a": vehicle_a,
        "vehicle_b": vehicle_b,
        "op": op,
        "subset": subset_label,
        "n_matched": int(a.size),
        "exact_contract_match_%": _exact_contract_match_pct(merged_valid),
        "mean_a_$": float(np.mean(a)),
        "mean_b_$": float(np.mean(b)),
        "combo_mean_$": float(np.mean(combo)),
        "combo_median_$": float(np.median(combo)),
        "combo_std_$": float(np.std(combo, ddof=1)) if a.size >= 2 else np.nan,
        "combo_t_stat": _safe_t_stat(combo),
        "combo_max_abs_$": float(np.max(np.abs(combo))),
        "combo_pct_spot_mean": combo_pct_spot,
        "corr_a_b": corr,
    }


def engine_sanity_checks(df: pd.DataFrame) -> pd.DataFrame:
    """Run code/engine sanity checks (not trading strategies) matched on `(symbol, earnings_date)`.

    1. `put_call_parity_check`: `butterfly-call-long - iron-butterfly-short` (payoff equivalence
       modulo carry/microstructure on exact matched strikes/expiries).
    2. `straddle_mirror_zero_cost_check`: `straddle-long + straddle-short` (confirms
       `trading_costs == 0` produces exact `$0.000` mirror).
    """
    join_keys = ["symbol", "earnings_date"]
    if "earnings_date" not in df.columns or df["earnings_date"].isna().all():
        join_keys = ["symbol", "entry_date"]

    optional_contract_cols = [
        c for c in ("front_expiry", "back_expiry", "lower_strike", "upper_strike") if c in df.columns
    ]

    def _assert_unique(sub: pd.DataFrame, vehicle_id: str) -> pd.DataFrame:
        dup_mask = sub.duplicated(subset=join_keys, keep=False)
        if dup_mask.any():
            sample = sub.loc[dup_mask, join_keys].head(5).to_dict(orient="records")
            raise ValueError(
                f"Duplicate rows for vehicle {vehicle_id!r} on join keys {join_keys}: {sample}"
            )
        return sub

    rows: list[dict[str, Any]] = []
    available = set(df["vehicle_id"].unique())
    for check_name, va, vb, op in ENGINE_SANITY_CHECKS:
        if va not in available or vb not in available:
            continue
        cols = join_keys + ["entry_time", "total_pnl", "all_print", "spot_entry"] + optional_contract_cols
        da = _assert_unique(df.loc[df["vehicle_id"] == va, cols], va)
        db = _assert_unique(df.loc[df["vehicle_id"] == vb, cols], vb)
        merged = da.merge(
            db,
            on=join_keys,
            suffixes=("_a", "_b"),
            how="inner",
            validate="one_to_one",
        )
        rows.append(_sanity_check_subset_stats(merged, check_name, va, vb, op, "all_matched"))

        pure_mask = _to_bool_array(merged["all_print_a"]) & _to_bool_array(merged["all_print_b"])
        rows.append(
            _sanity_check_subset_stats(
                merged.loc[pure_mask].copy(),
                check_name,
                va,
                vb,
                op,
                "both_pure_print",
            )
        )
    return pd.DataFrame(rows)


def _select_dimensionless_features(
    sub: pd.DataFrame,
    feature_cols: list[str] | None = None,
) -> list[str]:
    candidates = DEFAULT_FEATURE_COLS if feature_cols is None else list(feature_cols)
    leaked = sorted(set(candidates) & FORBIDDEN_PREDICTOR_COLS)
    if leaked:
        raise ValueError(f"Forbidden leaky/dimensional predictor columns requested: {leaked}")
    usable: list[str] = []
    for col in candidates:
        if col not in sub.columns:
            continue
        arr = _to_float_array(sub[col])
        finite = arr[np.isfinite(arr)]
        if finite.size >= 10 and float(np.std(finite)) > 1e-12:
            usable.append(col)
    return usable


def _eval_binary_predictions(
    y_true: np.ndarray,
    prob: np.ndarray,
    pnl: np.ndarray,
) -> dict[str, Any]:
    finite = np.isfinite(prob) & np.isfinite(pnl)
    y_true = y_true[finite]
    prob = prob[finite]
    pnl = pnl[finite]
    if y_true.size < 6 or np.unique(y_true).size < 2:
        return {"skipped": True, "reason": "insufficient rows or single class"}

    auc = float(roc_auc_score(y_true, prob))
    pred = (prob >= 0.5).astype(int)
    bal_acc = float(balanced_accuracy_score(y_true, pred))
    med = float(np.median(prob))
    top_mask = prob >= med
    bot_mask = prob < med
    top_mean = float(np.mean(pnl[top_mask])) if np.any(top_mask) else np.nan
    bot_mean = float(np.mean(pnl[bot_mask])) if np.any(bot_mask) else np.nan

    q4_minus_q1 = np.nan
    if y_true.size >= 20:
        q25, q75 = np.quantile(prob, [0.25, 0.75])
        if q75 > q25:
            q4 = pnl[prob >= q75]
            q1 = pnl[prob <= q25]
            if q4.size > 0 and q1.size > 0:
                q4_minus_q1 = float(np.mean(q4) - np.mean(q1))

    return {
        "skipped": False,
        "n_test": int(y_true.size),
        "pos_rate": float(np.mean(y_true)),
        "roc_auc": auc,
        "balanced_acc": bal_acc,
        "top_half_mean_$": top_mean,
        "bottom_half_mean_$": bot_mean,
        "top_minus_bottom_$": float(top_mean - bot_mean)
        if np.isfinite(top_mean) and np.isfinite(bot_mean)
        else np.nan,
        "q4_minus_q1_$": q4_minus_q1,
    }


def _build_classifiers(random_state: int) -> dict[str, Pipeline]:
    return {
        "logreg": Pipeline(
            [
                ("imputer", SimpleImputer(strategy="median")),
                ("scaler", StandardScaler()),
                ("clf", LogisticRegression(max_iter=1000, random_state=random_state)),
            ]
        ),
        "hgb": Pipeline(
            [
                ("imputer", SimpleImputer(strategy="median")),
                ("scaler", StandardScaler()),
                (
                    "clf",
                    HistGradientBoostingClassifier(
                        max_depth=3,
                        max_iter=80,
                        learning_rate=0.05,
                        min_samples_leaf=10,
                        random_state=random_state,
                    ),
                ),
            ]
        ),
    }


def _run_group_kfold(
    X: np.ndarray,
    y: np.ndarray,
    pnl: np.ndarray,
    groups: np.ndarray,
    valid_mask: np.ndarray,
    random_state: int,
    label: str,
) -> dict[str, Any]:
    Xv = X[valid_mask]
    yv = y[valid_mask]
    pnlv = pnl[valid_mask]
    gv = groups[valid_mask]
    n_groups = len(set(gv))
    n_splits = min(5, n_groups)
    if n_splits >= 3 and yv.size >= 30 and np.unique(yv).size == 2:
        gkf = GroupKFold(n_splits=n_splits)
        res_map: dict[str, Any] = {}
        for name, _ in _build_classifiers(random_state).items():
            oof_prob = np.full(yv.size, np.nan, dtype=float)
            valid_folds = 0
            for tr_idx, te_idx in gkf.split(Xv, yv, groups=gv):
                if np.unique(yv[tr_idx]).size < 2:
                    continue
                pipe = _build_classifiers(random_state)[name]
                pipe.fit(Xv[tr_idx], yv[tr_idx])
                oof_prob[te_idx] = pipe.predict_proba(Xv[te_idx])[:, 1]
                valid_folds += 1
            res = _eval_binary_predictions(yv, oof_prob, pnlv)
            res["n_folds"] = int(valid_folds)
            res_map[name] = res
        return res_map
    return {"_note": f"skipped: insufficient {label}/rows or single class"}


def _run_oos_classification(
    sub: pd.DataFrame,
    feat_cols: list[str],
    target_vals: np.ndarray,
    random_state: int,
) -> dict[str, Any]:
    out: dict[str, Any] = {"temporal": {}, "symbol_group_kfold": {}, "date_group_kfold": {}}
    if len(feat_cols) == 0:
        return {"skipped": True, "reason": "no usable dimensionless features"}

    X = np.column_stack([_to_float_array(sub[c]) for c in feat_cols])
    y = (target_vals > 0.0).astype(int)
    pnl = _to_float_array(sub["total_pnl"])
    entry_dt = (
        pd.to_datetime(sub["entry_dt"], utc=True, errors="coerce")
        if "entry_dt" in sub.columns
        else pd.to_datetime(sub["entry_time"], utc=True, errors="coerce")
    )
    exit_dt = (
        pd.to_datetime(sub["exit_dt"], utc=True, errors="coerce")
        if "exit_dt" in sub.columns
        else pd.to_datetime(sub["exit_time"], utc=True, errors="coerce")
    )
    entry_date_s = (
        sub["entry_date"].astype("string")
        if "entry_date" in sub.columns
        else entry_dt.dt.strftime("%Y-%m-%d").astype("string")
    )
    bad_date_tokens = {"NaT", "None", "nan", "<NA>", ""}
    entry_date_valid = (
        entry_date_s.notna() & ~entry_date_s.isin(bad_date_tokens)
    ).fillna(False).to_numpy(dtype=bool)
    temporal_valid = entry_dt.notna().to_numpy() & exit_dt.notna().to_numpy() & entry_date_valid
    entry_dates = entry_date_s.fillna("").to_numpy(dtype=str)
    symbols = sub["symbol"].astype("string").fillna("").to_numpy(dtype=str)

    valid_dates = entry_dates[temporal_valid]
    date_counts = pd.Series(valid_dates).value_counts().sort_index()
    unique_dates = list(date_counts.index)
    if len(unique_dates) >= 5 and int(np.sum(temporal_valid)) >= 30:
        counts_arr = date_counts.to_numpy(dtype=int)
        cum_before = np.cumsum(counts_arr) - counts_arr
        target_train = 0.65 * float(np.sum(counts_arr))
        candidate_indices = np.arange(1, len(unique_dates))
        split_idx = int(candidate_indices[np.argmin(np.abs(cum_before[candidate_indices] - target_train))])
        cutoff_date = unique_dates[split_idx]
        te_mask = temporal_valid & (entry_dates >= cutoff_date)
        min_test_entry_dt = entry_dt[te_mask].min()
        tr_raw_mask = temporal_valid & (entry_dates < cutoff_date)
        tr_mask = tr_raw_mask & (exit_dt < min_test_entry_dt).fillna(False).to_numpy(dtype=bool)
        n_purged = int(np.sum(tr_raw_mask & ~tr_mask))
        n_train = int(np.sum(tr_mask))
        n_test = int(np.sum(te_mask))
        if (
            n_train >= 15
            and n_test >= 10
            and np.unique(y[tr_mask]).size == 2
            and np.unique(y[te_mask]).size == 2
        ):
            for name, pipe in _build_classifiers(random_state).items():
                pipe.fit(X[tr_mask], y[tr_mask])
                prob = pipe.predict_proba(X[te_mask])[:, 1]
                res = _eval_binary_predictions(y[te_mask], prob, pnl[te_mask])
                res["cutoff_date"] = str(cutoff_date)
                res["n_train"] = n_train
                res["n_purged"] = n_purged
                res["n_test"] = n_test
                out["temporal"][name] = res
        else:
            out["temporal"]["_note"] = (
                f"skipped: after purge (cutoff={cutoff_date}, n_train={n_train}, "
                f"n_purged={n_purged}, n_test={n_test}) insufficient size or class balance"
            )
    else:
        out["temporal"]["_note"] = "skipped: fewer than 5 valid entry dates or 30 trades"

    sym_valid = np.array([len(s) > 0 for s in symbols], dtype=bool)
    out["symbol_group_kfold"] = _run_group_kfold(
        X, y, pnl, symbols, sym_valid, random_state, label="symbols"
    )
    out["date_group_kfold"] = _run_group_kfold(
        X, y, pnl, entry_dates, entry_date_valid, random_state, label="entry_dates"
    )
    return out


def _run_dimensionless_clustering(
    sub: pd.DataFrame,
    feat_cols: list[str],
    target_vals: np.ndarray,
    n_perm: int,
    random_state: int,
) -> dict[str, Any]:
    if len(feat_cols) < 2 or len(sub) < 30:
        return {"skipped": True, "reason": "need >= 2 dimensionless features and >= 30 rows"}

    kept_cols: list[str] = []
    excluded_high_missing: list[dict[str, Any]] = []
    for col in feat_cols:
        arr = _to_float_array(sub[col])
        miss_pct = float(np.mean(~np.isfinite(arr)) * 100.0)
        if miss_pct > 40.0:
            excluded_high_missing.append(
                {
                    "feature": col,
                    "missing_pct": miss_pct,
                    "reason": "missing_pct > 40%",
                }
            )
        else:
            kept_cols.append(col)

    if len(kept_cols) < 2:
        return {
            "skipped": True,
            "reason": "fewer than 2 dimensionless features with <= 40% missingness",
            "excluded_high_missing": excluded_high_missing,
        }

    X_raw = np.column_stack([_to_float_array(sub[c]) for c in kept_cols])
    prep = Pipeline(
        [
            ("imputer", SimpleImputer(strategy="median")),
            ("scaler", StandardScaler()),
        ]
    )
    X = prep.fit_transform(X_raw)
    if not np.all(np.isfinite(X)):
        return {
            "skipped": True,
            "reason": "non-finite standardized feature matrix",
            "excluded_high_missing": excluded_high_missing,
        }
    X = np.clip(X, -4.0, 4.0)

    min_cluster_size = 5
    max_k = min(5, max(2, len(sub) // 15))
    best_k = 2
    best_sil = -1.0
    best_labels: np.ndarray | None = None
    best_min_size = 0
    for k in range(2, max_k + 1):
        km = KMeans(n_clusters=k, n_init=20, random_state=random_state)
        labels = km.fit_predict(X)
        uniq, counts = np.unique(labels, return_counts=True)
        if uniq.size < k or int(np.min(counts)) < min_cluster_size:
            continue
        sil = float(silhouette_score(X, labels))
        if sil > best_sil:
            best_sil = sil
            best_k = k
            best_labels = labels
            best_min_size = int(np.min(counts))

    if best_labels is None:
        return {
            "skipped": True,
            "reason": f"no k-means partition (k=2..{max_k}) satisfied min_cluster_size >= {min_cluster_size}",
            "excluded_high_missing": excluded_high_missing,
        }

    def _eta_sq(labels_arr: np.ndarray, y_arr: np.ndarray) -> float:
        y_mean = float(np.mean(y_arr))
        ss_tot = float(np.sum((y_arr - y_mean) ** 2))
        if ss_tot <= 0.0:
            return 0.0
        ss_btw = 0.0
        for cid in np.unique(labels_arr):
            grp = y_arr[labels_arr == cid]
            if grp.size > 0:
                ss_btw += float(grp.size * (np.mean(grp) - y_mean) ** 2)
        return ss_btw / ss_tot

    obs_eta = _eta_sq(best_labels, target_vals)
    rng = np.random.default_rng(random_state)
    exceed = 0
    for _ in range(n_perm):
        perm_labels = rng.permutation(best_labels)
        if _eta_sq(perm_labels, target_vals) >= obs_eta:
            exceed += 1
    perm_p = float((exceed + 1) / (n_perm + 1))

    pnl = _to_float_array(sub["total_pnl"])
    roc = (
        _to_float_array(sub["ret_on_capital_pct"])
        if "ret_on_capital_pct" in sub.columns
        else np.full(len(sub), np.nan)
    )
    cluster_rows: list[dict[str, Any]] = []
    profile_rows: list[dict[str, Any]] = []
    for cid in sorted(np.unique(best_labels)):
        mask = best_labels == cid
        c_target = target_vals[mask]
        c_target_fin = c_target[np.isfinite(c_target)]
        c_pnl_fin = pnl[mask][np.isfinite(pnl[mask])]
        c_roc_fin = roc[mask][np.isfinite(roc[mask])]
        c_z = np.mean(X[mask], axis=0)
        top_idx = int(np.argmax(np.abs(c_z)))
        cluster_rows.append(
            {
                "cluster": int(cid),
                "n": int(np.sum(mask)),
                "win_rate_%": float(np.mean(c_pnl_fin > 0.0) * 100.0) if c_pnl_fin.size else np.nan,
                "mean_pnl_$": float(np.mean(c_pnl_fin)) if c_pnl_fin.size else np.nan,
                "median_pnl_$": float(np.median(c_pnl_fin)) if c_pnl_fin.size else np.nan,
                "t_stat_$": _safe_t_stat(c_pnl_fin),
                "mean_ret_cap_%": float(np.mean(c_roc_fin)) if c_roc_fin.size else np.nan,
                "median_ret_cap_%": float(np.median(c_roc_fin)) if c_roc_fin.size else np.nan,
                "mean_target": float(np.mean(c_target_fin)) if c_target_fin.size else np.nan,
                "top_feature": kept_cols[top_idx],
                "top_feature_z": float(c_z[top_idx]),
                "max_abs_z": float(np.max(np.abs(c_z))),
            }
        )
        prof: dict[str, Any] = {"cluster": int(cid)}
        for j, col in enumerate(kept_cols):
            prof[col] = float(c_z[j])
        profile_rows.append(prof)

    return {
        "skipped": False,
        "k": int(best_k),
        "min_cluster_size": int(best_min_size),
        "features_used": kept_cols,
        "excluded_high_missing": excluded_high_missing,
        "z_clip_bounds": [-4.0, 4.0],
        "silhouette": float(best_sil),
        "eta_squared": float(obs_eta),
        "perm_p_value": float(perm_p),
        "n_perm": int(n_perm),
        "max_abs_z": float(max(r["max_abs_z"] for r in cluster_rows)),
        "clusters": pd.DataFrame(cluster_rows),
        "feature_profiles_z": pd.DataFrame(profile_rows),
    }


def organic_feature_diagnostics(
    df: pd.DataFrame,
    vehicle_id: str,
    target: str = "total_pnl",
    n_perm: int = 300,
    feature_cols: list[str] | None = None,
    random_state: int = 42,
) -> dict[str, Any]:
    """Run univariate Spearman, quantile buckets, zero-leakage OOS classification,
    and dimensionless k-means regime clustering for one vehicle."""
    if target not in df.columns:
        raise ValueError(f"Target column {target!r} not found in DataFrame")

    sub = df.loc[df["vehicle_id"] == vehicle_id].copy()
    target_arr = _to_float_array(sub[target])
    keep = np.isfinite(target_arr)
    sub = sub.loc[keep].reset_index(drop=True)
    target_arr = target_arr[keep]

    if sub.empty:
        return {"vehicle_id": vehicle_id, "n": 0, "skipped": True, "reason": "no finite target rows"}

    usable_features = _select_dimensionless_features(sub, feature_cols=feature_cols)

    # 1. Univariate Spearman correlations on both total_pnl and ret_on_capital_pct
    pnl_arr = _to_float_array(sub["total_pnl"])
    roc_arr = (
        _to_float_array(sub["ret_on_capital_pct"])
        if "ret_on_capital_pct" in sub.columns
        else np.full(len(sub), np.nan)
    )
    corr_rows: list[dict[str, Any]] = []
    for col in usable_features:
        x = _to_float_array(sub[col])
        m_pnl = np.isfinite(x) & np.isfinite(pnl_arr)
        m_roc = np.isfinite(x) & np.isfinite(roc_arr)
        rho_pnl = p_pnl = np.nan
        if np.sum(m_pnl) >= 5 and np.std(x[m_pnl]) > 0.0 and np.std(pnl_arr[m_pnl]) > 0.0:
            res = stats.spearmanr(x[m_pnl], pnl_arr[m_pnl])
            rho_pnl, p_pnl = float(res.statistic), float(res.pvalue)
        rho_roc = p_roc = np.nan
        if np.sum(m_roc) >= 5 and np.std(x[m_roc]) > 0.0 and np.std(roc_arr[m_roc]) > 0.0:
            res = stats.spearmanr(x[m_roc], roc_arr[m_roc])
            rho_roc, p_roc = float(res.statistic), float(res.pvalue)
        corr_rows.append(
            {
                "feature": col,
                "n_pnl": int(np.sum(m_pnl)),
                "rho_total_pnl": rho_pnl,
                "p_total_pnl": p_pnl,
                "n_roc": int(np.sum(m_roc)),
                "rho_ret_cap_pct": rho_roc,
                "p_ret_cap_pct": p_roc,
            }
        )
    spearman_df = pd.DataFrame(corr_rows)
    if not spearman_df.empty:
        spearman_df = spearman_df.sort_values(
            "rho_ret_cap_pct", key=lambda s: np.abs(s), ascending=False, na_position="last"
        ).reset_index(drop=True)

    # 2. Quantile buckets across core organic surface features
    bucket_rows: list[dict[str, Any]] = []
    for col in CORE_BUCKET_FEATURES:
        if col not in usable_features:
            continue
        x = _to_float_array(sub[col])
        m = np.isfinite(x) & np.isfinite(target_arr)
        if np.sum(m) < 12:
            continue
        try:
            q_labels = pd.qcut(x[m], q=4, duplicates="drop")
        except ValueError:
            continue
        tmp = pd.DataFrame(
            {
                "bucket": q_labels.astype(str),
                "target": target_arr[m],
                "total_pnl": pnl_arr[m],
                "x": x[m],
            }
        )
        for bucket, bg in tmp.groupby("bucket", sort=False):
            bp = _to_float_array(bg["total_pnl"])
            bt = _to_float_array(bg["target"])
            bucket_rows.append(
                {
                    "feature": col,
                    "bucket": str(bucket),
                    "n": int(len(bg)),
                    "feature_median": float(np.median(bg["x"])),
                    "win_rate_%": float(np.mean(bp > 0.0) * 100.0),
                    "mean_pnl_$": float(np.mean(bp)),
                    "mean_target": float(np.mean(bt)),
                    "t_stat_$": _safe_t_stat(bp),
                }
            )
    buckets_df = pd.DataFrame(bucket_rows)

    # 3. Zero-leakage OOS classification
    classification = _run_oos_classification(sub, usable_features, target_arr, random_state)

    # 4. Dimensionless k-means regime clustering
    clustering = _run_dimensionless_clustering(
        sub, usable_features, target_arr, n_perm=n_perm, random_state=random_state
    )

    return {
        "vehicle_id": vehicle_id,
        "target": target,
        "n": int(len(sub)),
        "skipped": False,
        "usable_features": usable_features,
        "spearman": spearman_df,
        "quantile_buckets": buckets_df,
        "classification": classification,
        "clustering": clustering,
    }
