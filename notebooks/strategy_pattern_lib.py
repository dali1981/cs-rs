"""strategy_pattern_lib.py — shared library for per-stock pattern & feature-clustering studies.

Used by the percent-format driver scripts (06..09_*.py) that run in Zed's Jupyter kernel.

Study design:
  Part A — per-stock pattern persistence (does the pattern repeat per underlying?)
  Part B — feature construction (artifact fields + optional price-history momentum/vol)
  Part C — regression of PnL on features (with leave-one-stock-out OOS check)
  Part D — clustering on features + per-cluster strategy stats + permutation test

Dependencies: pandas, numpy, scipy, matplotlib (same kernel as the audit notebooks).
Optional:    scikit-learn (Part D), pyarrow (parquet price history).
"""

from __future__ import annotations

import json
import os
import re
from pathlib import Path

import numpy as np
import pandas as pd
from scipy import stats as sps

# --------------------------------------------------------------------------------------
# Repo-local .env (non-secret config versioned with the branch; shell env takes precedence)
# --------------------------------------------------------------------------------------


def _load_env_file() -> None:
    """Populate os.environ from the first .env found above this file, without overriding the shell."""
    here = Path(__file__).resolve().parent
    for parent in (here, *here.parents):
        env_file = parent / ".env"
        if env_file.is_file():
            for line in env_file.read_text().splitlines():
                line = line.strip()
                if not line or line.startswith("#") or "=" not in line:
                    continue
                key, _, value = line.partition("=")
                value = value.strip().strip('"').strip("'")
                os.environ.setdefault(
                    key.strip(), os.path.expanduser(os.path.expandvars(value))
                )
            return


_load_env_file()

# --------------------------------------------------------------------------------------
# Style / setup
# --------------------------------------------------------------------------------------


def configure_style():
    import matplotlib as mpl
    import matplotlib.pyplot as plt

    mpl.rcParams["figure.dpi"] = 110
    mpl.rcParams["axes.grid"] = True
    mpl.rcParams["grid.alpha"] = 0.3
    mpl.rcParams["axes.titlesize"] = 11
    mpl.rcParams["axes.labelsize"] = 10
    return plt


# --------------------------------------------------------------------------------------
# Artifact loading
# --------------------------------------------------------------------------------------

# Candidate repo-root locations for the baseline run directory, relative to CWD.
RUN_DIR_CANDIDATES = [
    Path("results/post-refactor-baseline-2026-11-28/runs"),
    Path("../results/post-refactor-baseline-2026-11-28/runs"),
    Path("../../results/post-refactor-baseline-2026-11-28/runs"),
]

TRADE_LIST_KEYS = ("results", "trades", "positions", "closed_trades")
STRATEGY_KIND_KEYS = ("strategy_kind", "strategy", "strategy_name", "kind")


def _run_dir_candidates() -> list[Path]:
    """Explicit CS_RUN_DIR first, then CWD-relative repo-root candidates."""
    cands: list[Path] = []
    if env_dir := os.environ.get("CS_RUN_DIR"):
        cands.append(Path(env_dir).expanduser())
    return [*cands, *RUN_DIR_CANDIDATES]


def find_run_dir() -> Path:
    """Return the first existing run directory, else raise with actionable message."""
    cands = _run_dir_candidates()
    for cand in cands:
        if cand.is_dir():
            return cand.resolve()
    raise FileNotFoundError(
        "Run directory not found. Set CS_RUN_DIR (shell env or repo-root .env), or looked for:\n  "
        + "\n  ".join(str(c) for c in cands)
        + "\nRegenerate artifacts with: bash results/post-refactor-baseline-2026-11-28/run.sh"
    )


def _find_trade_list(obj):
    """Locate the list of trade dicts inside a run artifact."""
    if isinstance(obj, list):
        return obj
    if isinstance(obj, dict):
        for k in TRADE_LIST_KEYS:
            if k in obj and isinstance(obj[k], list):
                return obj[k]
        # one level of nesting (e.g. {"output": {"results": [...]}})
        for v in obj.values():
            if isinstance(v, dict):
                found = _find_trade_list(v)
                if found is not None:
                    return found
    return None


def _strategy_kind(obj) -> str:
    if isinstance(obj, dict):
        for k in STRATEGY_KIND_KEYS:
            if k in obj and isinstance(obj[k], str):
                return obj[k]
        for v in obj.values():
            if isinstance(v, dict):
                kind = _strategy_kind(v)
                if kind:
                    return kind
    return "unknown"


def load_run_artifact(path: str | Path) -> dict:
    """Load a run JSON and normalize to {'trades': [...], 'strategy_kind': str, ...}."""
    path = Path(path)
    if not path.exists():
        # try the known run dirs before failing
        for cand in _run_dir_candidates():
            p = cand / path.name
            if p.exists():
                path = p
                break
    raw = json.loads(path.read_text())
    trades = _find_trade_list(raw)
    if trades is None:
        raise ValueError(
            f"No trade list found in {path} (looked for keys: {TRADE_LIST_KEYS})"
        )
    return {
        "source": str(path),
        "strategy_kind": _strategy_kind(raw),
        "trades": trades,
        "raw": raw,
    }


# --------------------------------------------------------------------------------------
# Trade normalization
# --------------------------------------------------------------------------------------

_NUM = re.compile(r"^-?\d+(\.\d+)?([eE][+-]?\d+)?$")


def _to_num(v):
    """Coerce rust_decimal JSON strings / numbers to float, else NaN."""
    if v is None:
        return np.nan
    if isinstance(v, (int, float)):
        return float(v)
    s = str(v).strip()
    if _NUM.match(s):
        return float(s)
    return np.nan


def _to_dt(v):
    if v is None or (isinstance(v, float) and np.isnan(v)):
        return pd.NaT
    return pd.to_datetime(v, utc=True, errors="coerce", format="mixed")


def trades_df(art: dict) -> pd.DataFrame:
    """Normalize the artifact trade list into a typed DataFrame (successful trades only)."""
    rows = []
    for t in art["trades"]:
        if not isinstance(t, dict):
            continue
        rows.append(t)
    if not rows:
        return pd.DataFrame()

    df = pd.DataFrame(rows)
    df["success"] = df["success"].apply(
        lambda v: v if isinstance(v, bool) else str(v).lower() != "false"
    )
    failed = df[~df["success"]]
    df = df[df["success"]].copy()

    num_cols = [
        "pnl",
        "pnl_per_contract",
        "pnl_pct",
        "entry_cost",
        "exit_value",
        "spot_at_entry",
        "spot_at_exit",
        "iv_short_entry",
        "iv_long_entry",
        "iv_short_exit",
        "iv_long_exit",
        "iv_ratio_entry",
        "short_delta",
        "short_gamma",
        "short_theta",
        "short_vega",
        "long_delta",
        "long_gamma",
        "long_theta",
        "long_vega",
        "delta_pnl",
        "gamma_pnl",
        "theta_pnl",
        "vega_pnl",
        "unexplained_pnl",
        "hedge_pnl",
        "total_pnl_with_hedge",
    ]
    for c in num_cols:
        if c in df.columns:
            df[c] = df[c].apply(_to_num)

    for c in ("entry_time", "exit_time"):
        if c in df.columns:
            df[c] = df[c].apply(_to_dt)
    for c in ("earnings_date", "short_expiry", "long_expiry", "expiration"):
        if c in df.columns:
            df[c] = pd.to_datetime(df[c], errors="coerce")

    # Net entry greeks (long leg minus short leg where both exist)
    for g in ("delta", "gamma", "theta", "vega"):
        s, l = f"short_{g}", f"long_{g}"
        if s in df.columns and l in df.columns:
            df[f"net_{g}"] = df[l].fillna(0) - df[s].fillna(0)

    # Timing features
    if "entry_time" in df.columns:
        if "short_expiry" in df.columns:
            df["dte_entry"] = (
                df["short_expiry"].dt.tz_localize("UTC") - df["entry_time"]
            ).dt.days
        elif "expiration" in df.columns:
            df["dte_entry"] = (
                df["expiration"].dt.tz_localize("UTC") - df["entry_time"]
            ).dt.days
        if "earnings_date" in df.columns:
            df["days_to_earnings"] = (
                df["earnings_date"].dt.tz_localize("UTC") - df["entry_time"]
            ).dt.days
        df["entry_date"] = df["entry_time"].dt.date

    df = df.sort_values("entry_time").reset_index(drop=True)
    df.attrs["n_failed"] = len(failed)
    return df


# --------------------------------------------------------------------------------------
# Part A — per-stock pattern persistence
# --------------------------------------------------------------------------------------

MIN_TRADES_FOR_TEST = 3


def _tstat(x: np.ndarray) -> float:
    x = x[~np.isnan(x)]
    n = len(x)
    if n < 2:
        return np.nan
    sd = x.std(ddof=1)
    if sd == 0:
        return np.nan
    return x.mean() / (sd / np.sqrt(n))


def _boot_ci(x: np.ndarray, n_boot: int = 2000, seed: int = 7) -> tuple[float, float]:
    x = x[~np.isnan(x)]
    if len(x) == 0:
        return (np.nan, np.nan)
    rng = np.random.default_rng(seed)
    means = rng.choice(x, size=(n_boot, len(x)), replace=True).mean(axis=1)
    return tuple(np.percentile(means, [2.5, 97.5]))


def per_stock_stats(df: pd.DataFrame) -> pd.DataFrame:
    """One row per underlying symbol with persistence diagnostics on pnl_pct."""
    rows = []
    for sym, g in df.groupby("symbol"):
        r = g["pnl_pct"].to_numpy(dtype=float)
        n = len(r)
        half = n // 2
        first_half, second_half = r[:half], r[half:]
        ci_lo, ci_hi = _boot_ci(r)
        mean = np.nanmean(r) if n else np.nan
        sign_cons = max(np.mean(r > 0), np.mean(r < 0)) if n else np.nan
        halves_agree = (
            np.sign(np.mean(first_half)) == np.sign(np.mean(second_half))
            if half >= 1 and n - half >= 1
            else np.nan
        )
        rows.append(
            {
                "symbol": sym,
                "n_trades": n,
                "total_pnl_$": g["pnl"].sum(),
                "mean_ret_%": mean,
                "median_ret_%": np.nanmedian(r),
                "std_ret_%": np.nanstd(r, ddof=1) if n > 1 else np.nan,
                "win_rate_%": 100 * np.mean(r > 0),
                "t_stat": _tstat(r),
                "boot_ci_lo": ci_lo,
                "boot_ci_hi": ci_hi,
                "sign_consistency": sign_cons,
                "halves_agree": halves_agree,
                "first_half_mean_%": np.mean(first_half) if half >= 1 else np.nan,
                "second_half_mean_%": np.mean(second_half) if n - half >= 1 else np.nan,
            }
        )
    out = pd.DataFrame(rows).set_index("symbol")

    def classify(row) -> str:
        if row["n_trades"] < MIN_TRADES_FOR_TEST:
            return "insufficient"
        t = row["t_stat"]
        consistent = row["halves_agree"] is True or (
            row["sign_consistency"] >= 0.7 and row["n_trades"] >= 4
        )
        if pd.isna(t):
            return "insufficient"
        if t >= 1.5 and consistent:
            return "persistent winner"
        if t <= -1.5 and consistent:
            return "persistent loser"
        if t >= 1.5 or t <= -1.5:
            return f"{'winner' if t > 0 else 'loser'} (inconsistent over time)"
        return "noise"

    out["classification"] = out.apply(classify, axis=1)
    return out.sort_values("t_stat", ascending=False)


def concentration(df: pd.DataFrame, k: int = 3) -> pd.DataFrame:
    """How much of total P&L comes from the top-k symbols (by absolute contribution)."""
    total = df["pnl"].sum()
    by_sym = df.groupby("symbol")["pnl"].sum()
    top = by_sym.reindex(by_sym.abs().sort_values(ascending=False).index)
    rows = [{"metric": "total_pnl_$", "value": total}]
    for i in range(min(k, len(top))):
        sym = top.index[i]
        rows.append(
            {
                "metric": f"top{i + 1}_{sym}_share_%",
                "value": 100 * top.iloc[i] / total if total != 0 else np.nan,
            }
        )
    rows.append(
        {
            "metric": f"top{k}_abs_share_%",
            "value": 100 * top.iloc[:k].sum() / total if total != 0 else np.nan,
        }
    )
    return pd.DataFrame(rows).set_index("metric")


def plot_per_stock(df: pd.DataFrame, stats: pd.DataFrame, top_n: int = 12):
    """Three panels: per-stock equity curves, magnitude-vs-reliability, P&L concentration."""
    import matplotlib.pyplot as plt

    fig, axes = plt.subplots(1, 3, figsize=(17, 4.6))

    # (1) cumulative pnl_pct per stock (top_n by |t-stat| with enough trades)
    order = stats[stats["n_trades"] >= MIN_TRADES_FOR_TEST].index[:top_n]
    for sym in order:
        g = df[df["symbol"] == sym]
        cum = g["pnl_pct"].fillna(0).cumsum()
        axes[0].plot(g["entry_time"], cum, label=sym, lw=1.2)
    axes[0].set_title(f"Cumulative pnl_pct per stock (top {len(order)} by |t-stat|)")
    axes[0].legend(fontsize=7, ncol=2)
    axes[0].set_ylabel("cumulative return (%)")

    # (2) mean return vs t-stat
    s = stats[stats["n_trades"] >= 2]
    sizes = np.clip(s["n_trades"], 5, 40) * 2
    axes[1].scatter(s["mean_ret_%"], s["t_stat"], s=sizes, alpha=0.6)
    for sym, row in s.iterrows():
        axes[1].annotate(sym, (row["mean_ret_%"], row["t_stat"]), fontsize=6, alpha=0.8)
    axes[1].axhline(1.5, color="g", ls="--", lw=0.8)
    axes[1].axhline(-1.5, color="r", ls="--", lw=0.8)
    axes[1].axvline(0, color="k", lw=0.5)
    axes[1].set_xlabel("mean pnl_pct (%)")
    axes[1].set_ylabel("t-stat (mean = 0)")
    axes[1].set_title("Magnitude vs reliability (size = n trades)")

    # (3) concentration Pareto
    by_sym = df.groupby("symbol")["pnl"].sum().sort_values()
    axes[2].bar(
        by_sym.index,
        by_sym.values,
        color=["tab:red" if v < 0 else "tab:green" for v in by_sym.values],
    )
    axes[2].set_title("Total P&L ($) by symbol")
    axes[2].tick_params(axis="x", rotation=90, labelsize=7)
    fig.tight_layout()
    return fig


# --------------------------------------------------------------------------------------
# Part B — feature construction
# --------------------------------------------------------------------------------------

# Price-history features use trading-day offsets on the symbol's own calendar.
QUARTER_DAYS = 63
SEMESTER_DAYS = 126
YEAR_DAYS = 252


def load_price_history(price_dir: str | Path) -> dict[str, pd.DataFrame]:
    """Load daily bars per symbol from {symbol}.csv or {symbol}.parquet (columns: date/t, close/c)."""
    price_dir = Path(price_dir)
    out: dict[str, pd.DataFrame] = {}
    if not price_dir.is_dir():
        return out
    for f in sorted(price_dir.glob("*")):
        sym = f.stem.upper()
        if f.suffix == ".parquet":
            d = pd.read_parquet(f)
        elif f.suffix in (".csv", ".txt"):
            d = pd.read_csv(f)
        else:
            continue
        d.columns = [c.lower() for c in d.columns]
        date_col = next(
            (c for c in ("date", "t", "timestamp", "time") if c in d.columns), None
        )
        close_col = next(
            (c for c in ("close", "c", "adj_close") if c in d.columns), None
        )
        if date_col is None or close_col is None:
            continue
        d = d[[date_col, close_col]].rename(
            columns={date_col: "date", close_col: "close"}
        )
        d["date"] = pd.to_datetime(d["date"], utc=True, errors="coerce")
        if pd.api.types.is_numeric_dtype(d["date"]):  # polygon ms epoch
            d["date"] = pd.to_datetime(d["date"], unit="ms", utc=True)
        d = d.dropna().sort_values("date").reset_index(drop=True)
        out[sym] = d
    return out


def price_history_features(
    hist: pd.DataFrame, entry_date: pd.Timestamp, spot: float
) -> dict:
    """Momentum / realized-vol / 52w-high features at entry_date using trading-day offsets."""
    dates = hist["date"]
    # position of the last bar strictly before entry
    idx = dates.searchsorted(entry_date, side="left") - 1
    if idx < 0:
        return {}
    close = hist["close"].to_numpy(dtype=float)

    def ret(lag: int) -> float:
        return close[idx] / close[idx - lag] - 1 if idx - lag >= 0 else np.nan

    def rv(lag: int) -> float:
        if idx - lag < 0:
            return np.nan
        logret = np.diff(np.log(close[idx - lag : idx + 1]))
        return (
            float(np.std(logret, ddof=1) * np.sqrt(252)) if len(logret) > 2 else np.nan
        )

    feats = {
        "mom_quarter_%": 100 * ret(QUARTER_DAYS),
        "mom_semester_%": 100 * ret(SEMESTER_DAYS),
        "rv_quarter_%": 100 * rv(QUARTER_DAYS),
        "rv_semester_%": 100 * rv(SEMESTER_DAYS),
    }
    if idx - YEAR_DAYS >= 0:
        feats["dist_52w_high_%"] = 100 * (
            close[idx] / np.max(close[idx - YEAR_DAYS : idx + 1]) - 1
        )
    elif spot and not np.isnan(spot):
        feats["dist_52w_high_%"] = np.nan
    return feats


ARTIFACT_FEATURE_COLS = [
    "dte_entry",
    "days_to_earnings",
    "spot_at_entry",
    "iv_short_entry",
    "iv_long_entry",
    "iv_ratio_entry",
    "net_delta",
    "net_gamma",
    "net_theta",
    "net_vega",
    "entry_cost",
]


def build_features(
    df: pd.DataFrame, price_dir: str | Path | None = None
) -> pd.DataFrame:
    """Feature matrix: one row per trade. Artifact features always; price-history if available."""
    base = df[["symbol", "entry_time", "pnl", "pnl_pct"]].copy()
    feats = base.copy()
    for c in ARTIFACT_FEATURE_COLS:
        feats[c] = df[c] if c in df.columns else np.nan

    hist_map: dict[str, pd.DataFrame] = {}
    if price_dir is not None:
        hist_map = load_price_history(price_dir)
        if not hist_map:
            print(
                f"[features] No price history found in {price_dir} — using artifact features only."
            )
    else:
        print(
            "[features] No PRICE_HISTORY_DIR configured — using artifact features only."
        )

    if hist_map:
        ph_rows = []
        for _, row in df.iterrows():
            h = hist_map.get(str(row["symbol"]).upper())
            if h is None:
                ph_rows.append({})
                continue
            ph_rows.append(
                price_history_features(
                    h, row["entry_time"], row.get("spot_at_entry", np.nan)
                )
            )
        ph = pd.DataFrame(ph_rows, index=df.index)
        for c in ph.columns:
            feats[c] = ph[c]
        got = ph.notna().any().any()
        print(
            f"[features] Price-history features {'loaded' if got else 'empty'} "
            f"({len(hist_map)} symbols)."
        )

    feats.attrs["feature_cols"] = [
        c for c in feats.columns if c not in ("symbol", "entry_time", "pnl", "pnl_pct")
    ]
    # Drop features that are entirely missing (e.g. net_gamma when the artifact
    # has no gamma fields) — they would otherwise zero out the design matrix.
    empty = [c for c in feats.attrs["feature_cols"] if feats[c].isna().all()]
    if empty:
        print(f"[features] Dropping all-NaN features: {empty}")
        feats = feats.drop(columns=empty)
        feats.attrs["feature_cols"] = [
            c for c in feats.attrs["feature_cols"] if c not in empty
        ]
    # Constant features carry no information and produce degenerate robust SEs.
    constant = [
        c for c in feats.attrs["feature_cols"] if feats[c].nunique(dropna=True) <= 1
    ]
    if constant:
        print(f"[features] Dropping constant features: {constant}")
        feats = feats.drop(columns=constant)
        feats.attrs["feature_cols"] = [
            c for c in feats.attrs["feature_cols"] if c not in constant
        ]
    return feats


# --------------------------------------------------------------------------------------
# Part C — regression
# --------------------------------------------------------------------------------------


def _design_matrix(X: pd.DataFrame) -> tuple[np.ndarray, list[str]]:
    cols = list(X.columns)
    M = X.to_numpy(dtype=float)
    keep = ~np.isnan(M).any(axis=1)
    return M[keep], [c for c in cols]


def ols_robust(X: pd.DataFrame, y: pd.Series):
    """OLS with HC1 robust SEs on standardized features. Returns (table, oos_r2, n_used)."""
    y = y.copy()
    keep_y = ~y.isna().to_numpy()
    X, y = X[keep_y], y[keep_y]
    Z, cols = _design_matrix(X)
    yv = y.to_numpy(dtype=float)
    n = len(yv)
    mu, sd = Z.mean(axis=0), Z.std(axis=0)
    sd[sd == 0] = 1.0
    Zs = (Z - mu) / sd
    A = np.hstack([np.ones((n, 1)), Zs])
    names = ["const"] + cols
    k = A.shape[1]
    if n <= k:
        return None, np.nan, n

    beta = np.linalg.lstsq(A, yv, rcond=None)[0]
    resid = yv - A @ beta
    sse = float(resid @ resid)
    sst = float(((yv - yv.mean()) ** 2).sum())
    r2 = 1 - sse / sst if sst > 0 else np.nan
    adj_r2 = 1 - (1 - r2) * (n - 1) / (n - k) if sst > 0 else np.nan

    XtX_inv = np.linalg.pinv(A.T @ A)
    meat = A.T @ (resid[:, None] ** 2 * A)
    V = XtX_inv @ meat @ XtX_inv * (n / (n - k))
    se = np.sqrt(np.diag(V))
    tvals = beta / se
    pvals = 2 * sps.t.sf(np.abs(tvals), df=n - k)

    table = pd.DataFrame(
        {
            "coef": beta,
            "robust_se": se,
            "t": tvals,
            "p": pvals,
        },
        index=names,
    )
    return {"table": table, "r2": r2, "adj_r2": adj_r2, "n": n, "k": k}, np.nan, n


def leave_one_stock_out_r2(X: pd.DataFrame, y: pd.Series, symbols: pd.Series) -> float:
    """OOS R² when each symbol's trades are predicted by a model fit on the others."""
    Z, _ = _design_matrix(X)
    yv = y.to_numpy(dtype=float)
    syms = symbols.to_numpy()
    keep = ~np.isnan(yv) & ~np.isnan(Z).any(axis=1)
    Z, yv, syms = Z[keep], yv[keep], syms[keep]
    if len(Z) == 0:
        return np.nan
    mu, sd = Z.mean(axis=0), Z.std(axis=0)
    sd[sd == 0] = 1.0
    Zs = (Z - mu) / sd
    sst = float(((yv - yv.mean()) ** 2).sum())
    if sst == 0:
        return np.nan
    sse = 0.0
    for s in np.unique(syms):
        tr, te = syms != s, syms == s
        if te.sum() == 0 or tr.sum() < Zs.shape[1] + 2:
            continue
        A_tr = np.hstack([np.ones((tr.sum(), 1)), Zs[tr]])
        A_te = np.hstack([np.ones((te.sum(), 1)), Zs[te]])
        beta = np.linalg.lstsq(A_tr, yv[tr], rcond=None)[0]
        sse += float(((yv[te] - A_te @ beta) ** 2).sum())
    return 1 - sse / sst


def univariate_spearman(X: pd.DataFrame, y: pd.Series) -> pd.DataFrame:
    rows = []
    yv = y.to_numpy(dtype=float)
    for c in X.columns:
        xv = X[c].to_numpy(dtype=float)
        m = ~np.isnan(xv) & ~np.isnan(yv)
        if m.sum() < 5 or np.unique(xv[m]).size < 3:
            rows.append(
                {"feature": c, "n": int(m.sum()), "spearman_rho": np.nan, "p": np.nan}
            )
            continue
        rho, p = sps.spearmanr(xv[m], yv[m])
        rows.append({"feature": c, "n": int(m.sum()), "spearman_rho": rho, "p": p})
    return pd.DataFrame(rows).set_index("feature").sort_values("spearman_rho")


def regression_study(feats: pd.DataFrame, target: str = "pnl_pct"):
    """Full Part C: robust OLS, univariate rank correlations, OOS check."""
    feature_cols = feats.attrs["feature_cols"]
    X = feats[feature_cols]
    y = feats[target]
    fit, _, n_used = ols_robust(X, y)
    oos = leave_one_stock_out_r2(X, y, feats["symbol"])
    uni = univariate_spearman(X, y)
    if fit is None:
        print(
            f"[regression] Not enough complete rows (n={n_used}) for {X.shape[1]} features."
        )
        return None
    print(
        f"[regression] n={fit['n']} complete rows, {fit['k'] - 1} features | "
        f"in-sample R2={fit['r2']:.3f} (adj {fit['adj_r2']:.3f}) | "
        f"leave-one-stock-out OOS R2={oos:.3f}"
    )
    print(
        "             OOS R2 <= 0 means no out-of-sample predictability — "
        "trust it over the in-sample number."
    )
    return {"fit": fit, "oos_r2": oos, "univariate": uni}


def plot_regression(
    feats: pd.DataFrame, study: dict, target: str = "pnl_pct", top_k: int = 6
):
    import matplotlib.pyplot as plt

    uni = study["univariate"].dropna()
    if uni.empty:
        return None
    top = pd.concat([uni.head(top_k // 2), uni.tail(-top_k // 2).tail(top_k // 2)])
    fig, axes = plt.subplots(1, len(top), figsize=(3.2 * len(top), 3.4), squeeze=False)
    yv = feats[target].to_numpy(dtype=float)
    for ax, feat in zip(axes[0], top.index):
        xv = feats[feat].to_numpy(dtype=float)
        m = ~np.isnan(xv) & ~np.isnan(yv)
        ax.scatter(xv[m], yv[m], s=12, alpha=0.5)
        ax.set_xlabel(feat)
        ax.set_ylabel(target)
        rho = top.loc[feat, "spearman_rho"]
        ax.set_title(f"rho={rho:.2f} (p={top.loc[feat, 'p']:.3g})", fontsize=9)
    fig.suptitle(f"Univariate feature vs {target} (most |rho|)", y=1.02)
    fig.tight_layout()
    return fig


# --------------------------------------------------------------------------------------
# Part D — clustering
# --------------------------------------------------------------------------------------


def _cluster_matrix(feats: pd.DataFrame) -> tuple[np.ndarray, pd.Index, list[str]]:
    feature_cols = feats.attrs["feature_cols"]
    Z, _ = _design_matrix(feats[feature_cols])
    mask = ~np.isnan(Z).any(axis=1)
    Z = Z[mask]
    idx = feats.index[mask]
    mu, sd = Z.mean(axis=0), Z.std(axis=0)
    sd[sd == 0] = 1.0
    return (Z - mu) / sd, idx, feature_cols


def choose_k(Xs: np.ndarray, k_range: range = range(2, 9), seed: int = 42) -> dict:
    from sklearn.cluster import KMeans
    from sklearn.metrics import silhouette_score

    scores = {}
    for k in k_range:
        km = KMeans(n_clusters=k, n_init=10, random_state=seed).fit(Xs)
        scores[k] = {
            "inertia": float(km.inertia_),
            "silhouette": float(silhouette_score(Xs, km.labels_)),
        }
    best = max(scores, key=lambda k: scores[k]["silhouette"])
    return {"scores": scores, "best_k": best}


def cluster_study(
    feats: pd.DataFrame,
    target: str = "pnl_pct",
    k: int | None = None,
    n_perm: int = 500,
    seed: int = 42,
):
    """Cluster on features, per-cluster strategy stats, permutation test for PnL separation."""
    Xs, idx, feature_cols = _cluster_matrix(feats)
    y = feats.loc[idx, target].to_numpy(dtype=float)
    if len(Xs) < 20:
        print(
            f"[clustering] Only {len(Xs)} complete rows — too few to cluster meaningfully."
        )
        return None

    sel = choose_k(Xs, seed=seed)
    best_k = k if k is not None else sel["best_k"]

    from sklearn.cluster import KMeans

    km = KMeans(n_clusters=best_k, n_init=10, random_state=seed).fit(Xs)
    labels = km.labels_

    # Per-cluster strategy statistics
    rows = []
    for c in range(best_k):
        m = labels == c
        yc = y[m]
        rows.append(
            {
                "cluster": c,
                "n": int(m.sum()),
                "share_%": 100 * m.sum() / len(y),
                "mean_pnl_$": np.nanmean(feats.loc[idx[m], "pnl"]),
                "mean_ret_%": np.nanmean(yc),
                "median_ret_%": np.nanmedian(yc),
                "std_ret_%": np.nanstd(yc, ddof=1),
                "win_rate_%": 100 * np.mean(yc > 0),
                "t_stat": _tstat(yc),
                "total_pnl_$": np.nansum(feats.loc[idx[m], "pnl"]),
            }
        )
    cluster_tbl = pd.DataFrame(rows).set_index("cluster")

    # Permutation test: is between-cluster dispersion of the target larger than chance?
    def between_ss(yv, labs):
        ss = 0.0
        grand = yv.mean()
        for c in np.unique(labs):
            m = labs == c
            ss += m.sum() * (yv[m].mean() - grand) ** 2
        return ss

    obs = between_ss(y, labels)
    rng = np.random.default_rng(seed)
    perm = np.array([between_ss(y, rng.permutation(labels)) for _ in range(n_perm)])
    pval = float((np.sum(perm >= obs) + 1) / (n_perm + 1))

    print(
        f"[clustering] k={best_k} (silhouette-selected: {sel['best_k']}) | "
        f"between-cluster SS={obs:.1f} | permutation p={pval:.3f} ({n_perm} perms)"
    )
    print(
        "             p <= 0.05 => the feature space separates PnL more than random partitions."
    )

    return {
        "labels": pd.Series(labels, index=idx, name="cluster"),
        "k": best_k,
        "k_selection": sel,
        "cluster_tbl": cluster_tbl,
        "perm_pval": pval,
        "perm_null": perm,
        "Xs": Xs,
        "idx": idx,
        "feature_cols": feature_cols,
    }


def plot_clusters(feats: pd.DataFrame, study: dict, target: str = "pnl_pct"):
    import matplotlib.pyplot as plt
    from sklearn.decomposition import PCA

    Xs, idx = study["Xs"], study["idx"]
    labels = study["labels"].to_numpy()
    y = feats.loc[idx, target].to_numpy(dtype=float)

    fig, axes = plt.subplots(1, 2, figsize=(13, 4.6))

    pca = PCA(n_components=2).fit(Xs)
    P = pca.transform(Xs)
    axes[0].scatter(P[:, 0], P[:, 1], c=labels, cmap="tab10", s=18, alpha=0.7)
    axes[0].set_title(
        f"Clusters in PCA space (k={study['k']}, "
        f"evr={pca.explained_variance_ratio_.sum():.0%})"
    )
    axes[0].set_xlabel("PC1")
    axes[0].set_ylabel("PC2")

    data = [y[labels == c] for c in range(study["k"])]
    axes[1].boxplot(data)
    axes[1].set_xticklabels([f"c{c}\n(n={len(d)})" for c, d in enumerate(data)])
    axes[1].set_title(f"{target} by cluster (perm p={study['perm_pval']:.3f})")
    axes[1].set_ylabel(target)
    fig.tight_layout()
    return fig


def cluster_feature_profile(study: dict) -> pd.DataFrame:
    """Mean standardized feature value per cluster — what characterizes each regime."""
    Xs, feature_cols = study["Xs"], study["feature_cols"]
    labels = study["labels"].to_numpy()
    prof = pd.DataFrame(
        [Xs[labels == c].mean(axis=0) for c in range(study["k"])],
        columns=feature_cols,
    )
    return prof.T.rename(columns=lambda c: f"cluster_{c}").round(2)
