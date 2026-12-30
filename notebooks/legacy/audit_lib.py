"""Reusable diagnostic library for strategy backtest audit notebooks.

Keeps notebooks concise and focused on strategy interpretation rather than
data plumbing and plotting boilerplate. Supports CalendarSpreadResult,
StraddleResult, and IronButterflyResult artifacts produced by `cs backtest`.

Methodology draws on:
- Euan Sinclair, *Option Trading* (Ch. 3 arbitrage bounds, Ch. 6/13 calendar &
  term-structure vega risk, Ch. 9 expectancy/Kelly/scalability, Ch. 11 hedged
  P&L distributions & IV-RV spread, Ch. 12 expiration/pin risk).
- Jim Gatheral, *The Volatility Surface* (Ch. 3 static calendar no-arbitrage).
- Nassim Taleb, *Dynamic Hedging* & Allen Baird, *Option Market Making*
  (separate expiry vegas, stale ITM marks, tail-risk dominance).
"""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Any

import matplotlib.dates as mdates
import matplotlib.pyplot as plt
import numpy as np
import pandas as pd
import pyarrow.parquet as pq
from scipy import stats

import os

POLYGON_ROOT = Path(os.environ.get("POLYGON_DATA_DIR", Path.home() / "polygon" / "data" / "flatfiles"))
CONTRACT_MULTIPLIER = 100.0


def configure_style() -> None:
    """Apply clean, readable matplotlib styling across all audit notebooks."""
    plt.rcParams.update(
        {
            "figure.figsize": (11, 4.2),
            "axes.grid": True,
            "grid.alpha": 0.28,
            "axes.spines.top": False,
            "axes.spines.right": False,
            "font.size": 10,
            "axes.titlesize": 11,
            "legend.framealpha": 0.9,
        }
    )


# ---------------------------------------------------------------------------
# Artifact & log loading
# ---------------------------------------------------------------------------


def load_run_artifact(json_path: str | Path, log_path: str | Path | None = None) -> dict[str, Any]:
    """Load a `cs backtest` JSON artifact and optional run log."""
    json_path = Path(json_path)
    with json_path.open() as fh:
        raw = json.load(fh)

    if log_path is None:
        candidate = json_path.with_suffix(".log")
        log_path = candidate if candidate.exists() else None
    else:
        log_path = Path(log_path)

    raw_log = log_path.read_text(errors="replace") if (log_path and log_path.exists()) else ""
    log_text = re.sub(r"\x1b\[[0-9;]*m", "", raw_log)
    strategy_kind = detect_strategy_kind(raw)
    trades_df = build_trades_df(raw, strategy_kind)
    drops_df = pd.DataFrame(raw.get("dropped_events", []))

    return {
        "json_path": json_path,
        "log_path": log_path,
        "log_text": log_text,
        "raw": raw,
        "run_config": raw.get("run_config", {}),
        "total_opportunities": int(raw.get("total_opportunities", 0)),
        "strategy_kind": strategy_kind,
        "trades": trades_df,
        "drops": drops_df,
    }


def detect_strategy_kind(raw: dict[str, Any]) -> str:
    """Infer strategy schema (`calendar`, `straddle`, `iron_butterfly`) from results."""
    results = raw.get("results", [])
    if results:
        sample = results[0]
        if "short_expiry" in sample and "long_expiry" in sample:
            return "calendar"
        if "center_strike" in sample and "upper_strike" in sample:
            return "iron_butterfly"
        if "call_entry_price" in sample and "put_entry_price" in sample:
            return "straddle"
    spread = str(raw.get("run_config", {}).get("spread", "")).lower()
    if "butterfly" in spread:
        return "iron_butterfly"
    if "straddle" in spread:
        return "straddle"
    return "calendar"


def _f(val: Any) -> float:
    if val is None:
        return np.nan
    try:
        return float(val)
    except (TypeError, ValueError):
        return np.nan


def _leg_source_counts(src: dict[str, Any] | None) -> tuple[int, int, int, int]:
    if not isinstance(src, dict):
        return 0, 0, 0, 0
    return (
        int(src.get("print", 0)),
        int(src.get("stale_print", 0)),
        int(src.get("parity", 0)),
        int(src.get("surface", 0)),
    )


def build_trades_df(raw: dict[str, Any], strategy_kind: str) -> pd.DataFrame:
    """Normalize strategy-specific trade results into a unified audit DataFrame."""
    rows: list[dict[str, Any]] = []
    expected_legs = 4 if strategy_kind == "iron_butterfly" else 2

    for idx, r in enumerate(raw.get("results", [])):
        if not r.get("success", False):
            continue

        entry_ts = pd.to_datetime(r["entry_time"], utc=True)
        exit_ts = pd.to_datetime(r["exit_time"], utc=True)
        entry_surf_ts = pd.to_datetime(r["entry_surface_time"], utc=True) if r.get("entry_surface_time") else pd.NaT
        exit_surf_ts = pd.to_datetime(r["exit_surface_time"], utc=True) if r.get("exit_surface_time") else pd.NaT

        ep, es_stale, epar, esurf = _leg_source_counts(r.get("entry_leg_sources"))
        xp, xs_stale, xpar, xsurf = _leg_source_counts(r.get("exit_leg_sources"))
        entry_legs = ep + es_stale + epar + esurf
        exit_legs = xp + xs_stale + xpar + xsurf

        all_entry_print = entry_legs == expected_legs and ep == expected_legs
        all_exit_print = exit_legs == expected_legs and xp == expected_legs
        all_print = all_entry_print and all_exit_print
        any_surface = (esurf + xsurf) > 0

        # Strategy-specific economics, expirations, Greeks, and IVs
        if strategy_kind == "calendar":
            entry_capital = _f(r.get("entry_cost"))
            exit_value = _f(r.get("exit_value"))
            short_exp = pd.to_datetime(r["short_expiry"])
            long_exp = pd.to_datetime(r["long_expiry"])
            primary_exp = short_exp
            short_delta = _f(r.get("short_delta"))
            long_delta = _f(r.get("long_delta"))
            short_gamma = _f(r.get("short_gamma"))
            long_gamma = _f(r.get("long_gamma"))
            short_theta = _f(r.get("short_theta"))
            long_theta = _f(r.get("long_theta"))
            short_vega = _f(r.get("short_vega"))
            long_vega = _f(r.get("long_vega"))
            net_delta = long_delta - short_delta if np.isfinite(long_delta) and np.isfinite(short_delta) else np.nan
            net_gamma = long_gamma - short_gamma if np.isfinite(long_gamma) and np.isfinite(short_gamma) else np.nan
            net_theta = long_theta - short_theta if np.isfinite(long_theta) and np.isfinite(short_theta) else np.nan
            net_vega = long_vega - short_vega if np.isfinite(long_vega) and np.isfinite(short_vega) else np.nan
            iv_entry = _f(r.get("iv_short_entry"))
            iv_exit = _f(r.get("iv_short_exit"))
            iv_long_entry = _f(r.get("iv_long_entry"))
            iv_long_exit = _f(r.get("iv_long_exit"))
            iv_ratio_entry = _f(r.get("iv_ratio_entry"))
            strike_val = _f(r.get("strike"))
            max_loss = entry_capital
            recon_pnl = (exit_value - entry_capital)
        elif strategy_kind == "straddle":
            entry_capital = _f(r.get("entry_debit"))
            exit_value = _f(r.get("exit_credit"))
            primary_exp = pd.to_datetime(r["expiration"])
            short_exp = primary_exp
            long_exp = pd.NaT
            short_vega = np.nan
            long_vega = np.nan
            # StraddleResult stores per-contract Greeks (x100); normalize to per-share for cross-strategy consistency
            net_delta = _f(r.get("net_delta")) / CONTRACT_MULTIPLIER
            net_gamma = _f(r.get("net_gamma")) / CONTRACT_MULTIPLIER
            net_theta = _f(r.get("net_theta")) / CONTRACT_MULTIPLIER
            net_vega = _f(r.get("net_vega")) / CONTRACT_MULTIPLIER
            iv_entry = _f(r.get("iv_entry"))
            iv_exit = _f(r.get("iv_exit"))
            iv_long_entry = np.nan
            iv_long_exit = np.nan
            iv_ratio_entry = np.nan
            strike_val = _f(r.get("strike"))
            max_loss = entry_capital
            recon_pnl = (exit_value - entry_capital)
        else:  # iron_butterfly
            direction = str(r.get("direction", "short")).lower()
            entry_credit = _f(r.get("entry_credit"))
            exit_cost = _f(r.get("exit_cost"))
            max_loss = _f(r.get("max_loss"))
            entry_capital = max_loss if np.isfinite(max_loss) and max_loss > 0 else abs(entry_credit)
            exit_value = exit_cost
            primary_exp = pd.to_datetime(r["expiration"])
            short_exp = primary_exp
            long_exp = pd.NaT
            short_vega = np.nan
            long_vega = np.nan
            # IronButterflyResult stores per-contract Greeks (x100); normalize to per-share
            net_delta = _f(r.get("net_delta")) / CONTRACT_MULTIPLIER
            net_gamma = _f(r.get("net_gamma")) / CONTRACT_MULTIPLIER
            net_theta = _f(r.get("net_theta")) / CONTRACT_MULTIPLIER
            net_vega = _f(r.get("net_vega")) / CONTRACT_MULTIPLIER
            iv_entry = _f(r.get("iv_entry"))
            iv_exit = _f(r.get("iv_exit"))
            iv_long_entry = np.nan
            iv_long_exit = np.nan
            iv_ratio_entry = np.nan
            strike_val = _f(r.get("center_strike"))
            recon_pnl = (entry_credit - exit_cost) if direction == "short" else (exit_cost - entry_credit)

        pnl = _f(r.get("pnl"))
        pnl_pct = _f(r.get("pnl_pct"))
        spot_entry = _f(r.get("spot_at_entry"))
        spot_exit = _f(r.get("spot_at_exit"))
        spot_ret_pct = 100.0 * (spot_exit / spot_entry - 1.0) if spot_entry > 0 else np.nan

        # Hedging & realized volatility
        hp = r.get("hedge_position") or {}
        hedges = hp.get("hedges") or []
        rehedge_count = len(hedges)
        hedge_pnl = _f(r.get("hedge_pnl"))
        hedge_cost = _f(hp.get("total_cost")) if hp else np.nan
        total_pnl_with_hedge = _f(r.get("total_pnl_with_hedge"))
        effective_pnl = total_pnl_with_hedge if np.isfinite(total_pnl_with_hedge) else pnl
        rv_meta = hp.get("realized_vol_metrics") or {}
        realized_vol = _f(rv_meta.get("realized_vol"))

        # Daily position attribution (when populated)
        pa = r.get("position_attribution")
        has_pos_attr = isinstance(pa, dict) and bool(pa.get("daily"))
        pa_days = len(pa.get("daily", [])) if has_pos_attr else 0
        pa_gross_delta = _f(pa.get("total_gross_delta_pnl")) if has_pos_attr else np.nan
        pa_hedge_delta = _f(pa.get("total_hedge_delta_pnl")) if has_pos_attr else np.nan
        pa_net_delta = _f(pa.get("total_net_delta_pnl")) if has_pos_attr else np.nan
        pa_gamma = _f(pa.get("total_gamma_pnl")) if has_pos_attr else np.nan
        pa_theta = _f(pa.get("total_theta_pnl")) if has_pos_attr else np.nan
        pa_vega = _f(pa.get("total_vega_pnl")) if has_pos_attr else np.nan
        pa_unexplained = _f(pa.get("total_unexplained")) if has_pos_attr else np.nan

        dte_entry = (primary_exp.normalize() - entry_ts.tz_localize(None).normalize()).days
        dte_exit = (primary_exp.normalize() - exit_ts.tz_localize(None).normalize()).days
        hold_days = (exit_ts - entry_ts).total_seconds() / 86400.0
        exit_lookahead_min = (
            (exit_surf_ts - exit_ts).total_seconds() / 60.0 if pd.notna(exit_surf_ts) else np.nan
        )

        # Gamma drift proxy: |net_gamma| * spot * 0.01 (ADR-0006 delta_drift metric)
        delta_drift_1pct = abs(net_gamma) * spot_entry * 0.01 if np.isfinite(net_gamma) else np.nan
        dollar_gamma_1pct = abs(net_gamma) * (spot_entry**2) * 0.01 if np.isfinite(net_gamma) else np.nan

        # Term-structure weighted vega for calendars (Sinclair Ch. 13: weight ~ 1 / sqrt(DTE/30))
        if strategy_kind == "calendar" and pd.notna(long_exp) and np.isfinite(short_vega) and np.isfinite(long_vega):
            long_dte_entry = max((long_exp.normalize() - entry_ts.tz_localize(None).normalize()).days, 1)
            short_dte_clamped = max(dte_entry, 1)
            w_short = np.sqrt(30.0 / short_dte_clamped)
            w_long = np.sqrt(30.0 / long_dte_entry)
            weighted_vega = long_vega * w_long - short_vega * w_short
        else:
            weighted_vega = np.nan

        rows.append(
            {
                "trade_idx": idx,
                "symbol": r["symbol"],
                "earnings_date": pd.to_datetime(r["earnings_date"]) if r.get("earnings_date") else pd.NaT,
                "earnings_time": r.get("earnings_time"),
                "strike": strike_val,
                "entry_time": entry_ts,
                "exit_time": exit_ts,
                "short_expiry": short_exp,
                "long_expiry": long_exp,
                "dte_entry": dte_entry,
                "dte_exit": dte_exit,
                "is_0dte_exit": dte_exit == 0,
                "hold_days": hold_days,
                "spot_entry": spot_entry,
                "spot_exit": spot_exit,
                "spot_ret_pct": spot_ret_pct,
                "entry_capital": entry_capital,
                "exit_value": exit_value,
                "max_loss": max_loss,
                "pnl": pnl,
                "recon_pnl": recon_pnl,
                "pnl_diff": pnl - recon_pnl,
                "pnl_pct": pnl_pct,
                "ret_on_max_loss_pct": (100.0 * effective_pnl / max_loss) if (np.isfinite(max_loss) and max_loss > 0) else np.nan,
                "is_asymmetric_wings": (
                    abs((_f(r.get("upper_strike")) - _f(r.get("center_strike"))) - (_f(r.get("center_strike")) - _f(r.get("lower_strike")))) > 1e-6
                    if strategy_kind == "iron_butterfly"
                    else False
                ),
                "effective_pnl": effective_pnl,
                "entry_print": ep,
                "entry_stale": es_stale,
                "entry_parity": epar,
                "entry_surface": esurf,
                "exit_print": xp,
                "exit_stale": xs_stale,
                "exit_parity": xpar,
                "exit_surface": xsurf,
                "all_entry_print": all_entry_print,
                "all_exit_print": all_exit_print,
                "all_print": all_print,
                "any_surface": any_surface,
                "exit_lookahead_min": exit_lookahead_min,
                "has_exit_lookahead": pd.notna(exit_lookahead_min) and exit_lookahead_min > 0.0,
                "net_delta": net_delta,
                "net_gamma": net_gamma,
                "net_theta": net_theta,
                "net_vega": net_vega,
                "short_vega": short_vega,
                "long_vega": long_vega,
                "weighted_vega": weighted_vega,
                "delta_drift_1pct": delta_drift_1pct,
                "dollar_gamma_1pct": dollar_gamma_1pct,
                "iv_entry": iv_entry,
                "iv_exit": iv_exit,
                "iv_long_entry": iv_long_entry,
                "iv_long_exit": iv_long_exit,
                "iv_ratio_entry": iv_ratio_entry,
                "realized_vol": realized_vol,
                "iv_minus_rv": iv_entry - realized_vol if np.isfinite(iv_entry) and np.isfinite(realized_vol) else np.nan,
                "rehedge_count": rehedge_count,
                "hedge_pnl": hedge_pnl,
                "hedge_cost": hedge_cost,
                "has_pos_attr": has_pos_attr,
                "pa_days": pa_days,
                "pa_gross_delta": pa_gross_delta,
                "pa_hedge_delta": pa_hedge_delta,
                "pa_net_delta": pa_net_delta,
                "pa_gamma": pa_gamma,
                "pa_theta": pa_theta,
                "pa_vega": pa_vega,
                "pa_unexplained": pa_unexplained,
                "single_delta_pnl": _f(r.get("delta_pnl")),
                "single_gamma_pnl": _f(r.get("gamma_pnl")),
                "single_theta_pnl": _f(r.get("theta_pnl")),
                "single_vega_pnl": _f(r.get("vega_pnl")),
                "single_unexplained_pnl": _f(r.get("unexplained_pnl")),
                "raw": r,
            }
        )

    df = pd.DataFrame(rows)
    if not df.empty:
        df = df.sort_values(["entry_time", "symbol"]).reset_index(drop=True)
    return df


# ---------------------------------------------------------------------------
# Gate 1: Funnel & Engine Integrity
# ---------------------------------------------------------------------------


def gate1_funnel_and_logs(artifact: dict[str, Any]) -> tuple[pd.DataFrame, pd.DataFrame, pd.DataFrame]:
    """Return funnel summary, drop breakdown, and log error/warning summary."""
    total_opp = artifact["total_opportunities"]
    trades = artifact["trades"]
    drops = artifact["drops"]
    log_text = artifact["log_text"]

    n_entered = len(trades)
    n_dropped = len(drops)
    conv_pct = 100.0 * n_entered / total_opp if total_opp > 0 else np.nan

    fatal_expired = len(re.findall(r"FATAL: Attempted to price expired option", log_text))
    error_lines = len(re.findall(r"\bERROR\b", log_text))
    warn_lines = len(re.findall(r"\bWARN\b", log_text))
    iv_interp_fail = len(re.findall(r"IV surface interpolation failed", log_text))

    funnel_df = pd.DataFrame(
        [
            {"Metric": "Total Opportunities", "Value": total_opp},
            {"Metric": "Trades Entered (Success)", "Value": n_entered},
            {"Metric": "Dropped Events", "Value": n_dropped},
            {"Metric": "Conversion Rate (%)", "Value": round(conv_pct, 1)},
            {"Metric": "Log FATAL (Expired Option)", "Value": fatal_expired},
            {"Metric": "Log ERROR Lines", "Value": error_lines},
            {"Metric": "Log WARN Lines", "Value": warn_lines},
            {"Metric": "Log IV Interpolation Failures", "Value": iv_interp_fail},
        ]
    )

    if not drops.empty:
        drop_tbl = (
            drops.groupby(["phase", "reason"], dropna=False)
            .size()
            .reset_index(name="count")
            .sort_values("count", ascending=False)
            .reset_index(drop=True)
        )
        drop_tbl["pct_of_opps"] = (100.0 * drop_tbl["count"] / max(total_opp, 1)).round(1)
    else:
        drop_tbl = pd.DataFrame(columns=["phase", "reason", "count", "pct_of_opps"])

    exit_drops = drops[drops["phase"] == "exit"] if (not drops.empty and "phase" in drops.columns) else pd.DataFrame()
    if not exit_drops.empty:
        exit_detail = (
            exit_drops["details"]
            .fillna("")
            .str.replace(r"strike [0-9.]+, expiration [0-9-]+", "strike <K>, expiration <EXP>", regex=True)
            .str.replace(r"for [A-Z.]+ on [0-9-]+", "for <SYM> on <DATE>", regex=True)
            .str.replace(r"at [0-9-]+ [0-9:]+ UTC", "at <TS>", regex=True)
            .str.replace(r"expiration [0-9-]+ is before pricing time.*", "Option expired before exit", regex=True)
            .value_counts()
            .rename_axis("exit_drop_pattern")
            .reset_index(name="count")
        )
    else:
        exit_detail = pd.DataFrame(columns=["exit_drop_pattern", "count"])

    return funnel_df, drop_tbl, exit_detail


def plot_funnel(artifact: dict[str, Any], drop_tbl: pd.DataFrame) -> None:
    """Plot opportunity conversion funnel and drop reasons."""
    fig, axes = plt.subplots(1, 2, figsize=(12, 4))

    total = artifact["total_opportunities"]
    n_ok = len(artifact["trades"])
    drops = artifact["drops"]
    phase_counts = drops["phase"].value_counts() if (not drops.empty and "phase" in drops.columns) else pd.Series(dtype=int)

    stages = ["Opportunities", "After Data", "After Selection/Filter", "After Entry", "Completed"]
    rem_data = total - int(phase_counts.get("data", 0))
    rem_sel = rem_data - int(phase_counts.get("selection", 0)) - int(phase_counts.get("filter", 0))
    rem_entry = rem_sel - int(phase_counts.get("entry", 0))
    vals = [total, rem_data, rem_sel, rem_entry, n_ok]

    colors = ["#4c72b0", "#55a868", "#64b5cd", "#dd8452", "#2ca02c"]
    bars = axes[0].barh(stages[::-1], vals[::-1], color=colors[::-1], alpha=0.85)
    axes[0].set_title("Execution Funnel")
    axes[0].set_xlabel("Events")
    for b in bars:
        w = b.get_width()
        pct = 100.0 * w / max(total, 1)
        axes[0].text(w + max(total, 1) * 0.015, b.get_y() + b.get_height() / 2, f"{int(w)} ({pct:.1f}%)", va="center", fontsize=9)
    axes[0].set_xlim(0, max(total, 1) * 1.22)

    top_drops = drop_tbl.head(8)
    if not top_drops.empty:
        labels = [f"{r.phase}: {r.reason}" for r in top_drops.itertuples()]
        axes[1].barh(labels[::-1], top_drops["count"].values[::-1], color="#c44e52", alpha=0.85)
        axes[1].set_title("Top Drop Reasons")
        axes[1].set_xlabel("Dropped Events")
    else:
        axes[1].text(0.5, 0.5, "No dropped events", ha="center", va="center")
        axes[1].set_title("Top Drop Reasons")

    plt.tight_layout()
    plt.show()


# ---------------------------------------------------------------------------
# Gate 2: Fill Provenance, Liquidity, No-Arbitrage & Expiration Risk
# ---------------------------------------------------------------------------


def gate2_provenance_and_integrity(artifact: dict[str, Any]) -> tuple[pd.DataFrame, pd.DataFrame, pd.DataFrame]:
    """Audit leg pricing sources, print-vs-model P&L split, 0-DTE pin risk, and no-arbitrage bounds."""
    df = artifact["trades"]
    kind = artifact["strategy_kind"]
    if df.empty:
        empty = pd.DataFrame()
        return empty, empty, empty

    leg_rows = []
    for side in ("entry", "exit"):
        p = int(df[f"{side}_print"].sum())
        st = int(df[f"{side}_stale"].sum())
        par = int(df[f"{side}_parity"].sum())
        srf = int(df[f"{side}_surface"].sum())
        tot = max(p + st + par + srf, 1)
        leg_rows.append(
            {
                "Side": side.title(),
                "Print": p,
                "Print %": round(100.0 * p / tot, 1),
                "Parity": par,
                "Parity %": round(100.0 * par / tot, 1),
                "Surface (Model)": srf,
                "Surface %": round(100.0 * srf / tot, 1),
                "Stale": st,
                "Total Legs": tot,
            }
        )
    prov_tbl = pd.DataFrame(leg_rows)

    # Pure-print vs model-priced split
    splits = []
    total_pnl = df["effective_pnl"].sum()
    for label, mask in [
        ("All Trades", pd.Series(True, index=df.index)),
        ("Pure Real Prints (all legs entry+exit)", df["all_print"]),
        ("Any Surface-Priced Leg", df["any_surface"]),
        ("Exit Look-Ahead (exit_surface > exit_time)", df["has_exit_lookahead"]),
        ("0-DTE Exit (Expiration Day Pin Risk)", df["is_0dte_exit"]),
    ]:
        sub = df[mask]
        n = len(sub)
        if n == 0:
            splits.append(
                {
                    "Subset": label,
                    "Trades": 0,
                    "Share %": 0.0,
                    "Total P&L ($)": 0.0,
                    "P&L Share %": 0.0,
                    "Mean P&L ($)": np.nan,
                    "Median Ret (%)": np.nan,
                    "Win Rate (%)": np.nan,
                }
            )
            continue
        sub_pnl = sub["effective_pnl"].sum()
        pnl_share = 100.0 * sub_pnl / total_pnl if abs(total_pnl) > 1e-9 else np.nan
        splits.append(
            {
                "Subset": label,
                "Trades": n,
                "Share %": round(100.0 * n / len(df), 1),
                "Total P&L ($)": round(sub_pnl, 2),
                "P&L Share %": round(pnl_share, 1) if np.isfinite(pnl_share) else np.nan,
                "Mean P&L ($)": round(sub["effective_pnl"].mean(), 2),
                "Median Ret (%)": round(sub["pnl_pct"].median(), 2),
                "Win Rate (%)": round(100.0 * (sub["effective_pnl"] > 0).mean(), 1),
            }
        )
    split_tbl = pd.DataFrame(splits)

    # Static no-arbitrage & data sanity checks (Gatheral Ch. 3, Sinclair Ch. 3 & 12)
    checks = []
    if kind == "calendar":
        neg_exit = int((df["exit_value"] < 0).sum())
        neg_entry = int((df["entry_capital"] <= 0).sum())
        checks.append({"Check": "Calendar exit_value < 0 (static arb violation)", "Count": neg_exit, "Status": "PASS" if neg_exit == 0 else "FAIL"})
        checks.append({"Check": "Calendar entry_cost <= 0", "Count": neg_entry, "Status": "PASS" if neg_entry == 0 else "FAIL"})
        exceed_loss = int((df["pnl"] < -df["entry_capital"] - 1e-6).sum())
        checks.append({"Check": "Debit loss exceeds entry_cost (pnl < -cost)", "Count": exceed_loss, "Status": "PASS" if exceed_loss == 0 else "FAIL"})
    elif kind == "straddle":
        neg_exit = int((df["exit_value"] < 0).sum())
        exceed_loss = int((df["pnl"] < -df["entry_capital"] - 1e-6).sum())
        checks.append({"Check": "Straddle exit_credit < 0", "Count": neg_exit, "Status": "PASS" if neg_exit == 0 else "FAIL"})
        checks.append({"Check": "Straddle loss exceeds entry_debit", "Count": exceed_loss, "Status": "PASS" if exceed_loss == 0 else "FAIL"})
    else:  # iron_butterfly
        neg_max = int((df["max_loss"] <= 0).sum())
        asym_wings = int(df["is_asymmetric_wings"].sum())
        exceed_max = int((df["pnl"] < -df["max_loss"] - 1.0).sum())
        checks.append({"Check": "Iron butterfly max_loss <= 0 (wing/credit bug)", "Count": neg_max, "Status": "PASS" if neg_max == 0 else "FAIL"})
        checks.append({"Check": "Iron butterfly loss exceeds max_loss (+$1 tol)", "Count": exceed_max, "Status": "PASS" if exceed_max == 0 else "WARN"})
        checks.append({"Check": "Asymmetric wings from strike snapping (info)", "Count": asym_wings, "Status": "INFO"})

    extreme_iv_exit = int((df["iv_exit"] > 2.0).sum())
    pin_risk_0dte = int(df["is_0dte_exit"].sum())
    lookahead_cnt = int(df["has_exit_lookahead"].sum())
    tiny_debit = int((df["entry_capital"] < 25.0).sum()) if kind != "iron_butterfly" else 0
    checks.extend(
        [
            {"Check": "0-DTE exits (Sinclair Ch. 12 pin/gamma risk)", "Count": pin_risk_0dte, "Status": "PASS" if pin_risk_0dte == 0 else "WARN"},
            {"Check": "Exit surface forward look-ahead (>0 min)", "Count": lookahead_cnt, "Status": "PASS" if lookahead_cnt == 0 else "WARN"},
            {"Check": "Extreme exit IV (>200%)", "Count": extreme_iv_exit, "Status": "PASS" if extreme_iv_exit == 0 else "WARN"},
            {"Check": "Tiny debit (<$25/spread inflating % returns)", "Count": tiny_debit, "Status": "PASS" if tiny_debit == 0 else "WARN"},
        ]
    )
    sanity_tbl = pd.DataFrame(checks)
    return prov_tbl, split_tbl, sanity_tbl


def plot_provenance_and_splits(artifact: dict[str, Any]) -> None:
    """Visualize leg pricing provenance and real-print vs model-priced returns."""
    df = artifact["trades"]
    if df.empty:
        return

    fig, axes = plt.subplots(1, 2, figsize=(12, 4))

    # Stacked bar of leg pricing sources
    sides = ["Entry", "Exit"]
    cats = ["print", "parity", "surface", "stale"]
    cat_labels = ["Real Print", "Parity", "Model Surface", "Stale Print"]
    cat_colors = ["#2ca02c", "#1f77b4", "#ff7f0e", "#d62728"]

    totals = [
        sum(df[f"{s.lower()}_{c}"].sum() for c in cats) for s in sides
    ]
    bottoms = np.zeros(2)
    for cat, lbl, col in zip(cats, cat_labels, cat_colors):
        vals = np.array([100.0 * df[f"{s.lower()}_{cat}"].sum() / max(t, 1) for s, t in zip(sides, totals)])
        axes[0].bar(sides, vals, bottom=bottoms, label=lbl, color=col, alpha=0.88, width=0.5)
        for i, v in enumerate(vals):
            if v >= 5.0:
                axes[0].text(i, bottoms[i] + v / 2, f"{v:.1f}%", ha="center", va="center", color="white", fontweight="bold", fontsize=9)
        bottoms += vals
    axes[0].set_ylim(0, 105)
    axes[0].set_ylabel("Share of Option Legs (%)")
    axes[0].set_title("Leg Pricing Provenance")
    axes[0].legend(loc="upper right", fontsize=8)

    # Boxplot / strip of % returns: pure print vs any surface
    pure = df.loc[df["all_print"], "pnl_pct"].dropna()
    mod = df.loc[df["any_surface"], "pnl_pct"].dropna()
    data, labels = [], []
    if len(pure) > 0:
        data.append(pure.values)
        labels.append(f"Pure Print\n(n={len(pure)})")
    if len(mod) > 0:
        data.append(mod.values)
        labels.append(f"Any Surface\n(n={len(mod)})")
    if data:
        axes[1].boxplot(data, tick_labels=labels, showmeans=True, patch_artist=True,
                        boxprops={"facecolor": "#d0e1f9", "alpha": 0.75},
                        medianprops={"color": "#1f77b4", "linewidth": 2})
        axes[1].axhline(0, color="black", linestyle="--", linewidth=0.9, alpha=0.6)
        axes[1].set_ylabel("Trade Return (%)")
        axes[1].set_title("Return Distribution: Pure Print vs Model-Priced")
    else:
        axes[1].text(0.5, 0.5, "Insufficient trades", ha="center", va="center")

    plt.tight_layout()
    plt.show()


# ---------------------------------------------------------------------------
# Gate 3: Accounting, Hedging, Daily Attribution & Vega / IV-RV (Sinclair Ch. 6, 11, 13)
# ---------------------------------------------------------------------------


def gate3_accounting_hedging_attribution(artifact: dict[str, Any]) -> tuple[pd.DataFrame, pd.DataFrame, pd.DataFrame]:
    """Audit accounting consistency, hedge activity, daily Greek attribution, and IV vs RV."""
    df = artifact["trades"]
    kind = artifact["strategy_kind"]
    if df.empty:
        empty = pd.DataFrame()
        return empty, empty, empty

    max_pnl_err = float(df["pnl_diff"].abs().max())
    hedging_cfg = artifact["run_config"].get("hedge_config") or {}
    hedge_enabled = bool(hedging_cfg.get("strategy") and hedging_cfg.get("strategy") != "None")
    total_rehedges = int(df["rehedge_count"].sum())
    hedged_trades = int((df["rehedge_count"] > 0).sum())
    total_hedge_pnl = float(df["hedge_pnl"].fillna(0.0).sum())
    total_hedge_cost = float(df["hedge_cost"].fillna(0.0).sum())
    max_delta_drift = float(df["delta_drift_1pct"].max()) if df["delta_drift_1pct"].notna().any() else np.nan
    max_dollar_gamma = float(df["dollar_gamma_1pct"].max()) if df["dollar_gamma_1pct"].notna().any() else np.nan

    acct_rows = [
        {"Metric": "Max |engine_pnl - reconstructed_pnl| ($)", "Value": round(max_pnl_err, 6)},
        {"Metric": "Hedging Configured Enabled", "Value": hedge_enabled},
        {"Metric": "Trades with >=1 Rehedge", "Value": f"{hedged_trades} / {len(df)}"},
        {"Metric": "Total Rehedge Transactions", "Value": total_rehedges},
        {"Metric": "Total Hedge P&L ($)", "Value": round(total_hedge_pnl, 2)},
        {"Metric": "Total Hedge Transaction Costs ($)", "Value": round(total_hedge_cost, 2)},
        {"Metric": "Max |net_gamma| * S * 1% (delta_drift trigger)", "Value": round(max_delta_drift, 5) if np.isfinite(max_delta_drift) else np.nan},
        {"Metric": "Max |net_gamma| * S^2 * 1% (dollar_gamma)", "Value": round(max_dollar_gamma, 2) if np.isfinite(max_dollar_gamma) else np.nan},
        {"Metric": "Trades with Daily Position Attribution", "Value": f"{int(df['has_pos_attr'].sum())} / {len(df)}"},
    ]
    if kind == "calendar":
        acct_rows.extend(
            [
                {"Metric": "Mean Short-Leg Entry Vega ($/vol pt)", "Value": round(float(df["short_vega"].mean() * 100), 2)},
                {"Metric": "Mean Long-Leg Entry Vega ($/vol pt)", "Value": round(float(df["long_vega"].mean() * 100), 2)},
                {"Metric": "Mean Raw Net Entry Vega ($/vol pt)", "Value": round(float(df["net_vega"].mean() * 100), 2)},
                {"Metric": "Mean Weighted Vega (Sinclair Ch.13, $/pt)", "Value": round(float(df["weighted_vega"].mean() * 100), 2)},
            ]
        )
    acct_tbl = pd.DataFrame(acct_rows)

    # Attribution totals: prefer daily position_attribution when populated, else single-step
    attr_rows = []
    if df["has_pos_attr"].any():
        sub = df[df["has_pos_attr"]]
        for label, col in [
            ("Daily Gross Delta P&L", "pa_gross_delta"),
            ("Daily Hedge Delta P&L", "pa_hedge_delta"),
            ("Daily Net Delta P&L", "pa_net_delta"),
            ("Daily Gamma P&L", "pa_gamma"),
            ("Daily Theta P&L", "pa_theta"),
            ("Daily Vega P&L", "pa_vega"),
            ("Daily Unexplained Residual", "pa_unexplained"),
            ("Realized Total P&L (attributed subset)", "effective_pnl"),
        ]:
            attr_rows.append(
                {
                    "Source": "Daily PositionAttribution",
                    "Component": label,
                    "Total ($)": round(float(sub[col].sum()), 2),
                    "Mean ($/trade)": round(float(sub[col].mean()), 2),
                    "Median ($/trade)": round(float(sub[col].median()), 2),
                }
            )
    else:
        for label, col in [
            ("Single-Step Delta P&L", "single_delta_pnl"),
            ("Single-Step Gamma P&L", "single_gamma_pnl"),
            ("Single-Step Theta P&L", "single_theta_pnl"),
            ("Single-Step Vega P&L", "single_vega_pnl"),
            ("Single-Step Unexplained", "single_unexplained_pnl"),
            ("Realized Option P&L", "pnl"),
        ]:
            attr_rows.append(
                {
                    "Source": "Single-Step Entry-Greeks",
                    "Component": label,
                    "Total ($)": round(float(df[col].fillna(0.0).sum()), 2),
                    "Mean ($/trade)": round(float(df[col].mean()), 2),
                    "Median ($/trade)": round(float(df[col].median()), 2),
                }
            )
    attr_tbl = pd.DataFrame(attr_rows)

    # IV vs Realized Vol (Sinclair Ch. 11)
    rv_sub = df[df["realized_vol"].notna() & df["iv_entry"].notna()]
    if not rv_sub.empty:
        iv_rv_tbl = pd.DataFrame(
            [
                {"Metric": "Trades with RV Observations", "Value": len(rv_sub)},
                {"Metric": "Mean Entry IV (%)", "Value": round(100.0 * rv_sub["iv_entry"].mean(), 2)},
                {"Metric": "Mean Realized Vol over Hold (%)", "Value": round(100.0 * rv_sub["realized_vol"].mean(), 2)},
                {"Metric": "Mean (Entry IV - RV) Spread (vol pts)", "Value": round(100.0 * rv_sub["iv_minus_rv"].mean(), 2)},
                {"Metric": "Share where IV > RV (%)", "Value": round(100.0 * (rv_sub["iv_minus_rv"] > 0).mean(), 1)},
                {"Metric": "Corr(IV - RV, Trade P&L $)", "Value": round(float(rv_sub["iv_minus_rv"].corr(rv_sub["effective_pnl"])), 3)},
            ]
        )
    else:
        iv_rv_tbl = pd.DataFrame(
            [
                {"Metric": "Trades with RV Observations", "Value": 0},
                {"Metric": "Mean Entry IV (%)", "Value": round(100.0 * df["iv_entry"].mean(), 2)},
                {"Metric": "Mean Exit IV (%)", "Value": round(100.0 * df["iv_exit"].mean(), 2)},
                {"Metric": "Mean IV Change (exit - entry, vol pts)", "Value": round(100.0 * (df["iv_exit"] - df["iv_entry"]).mean(), 2)},
            ]
        )
    return acct_tbl, attr_tbl, iv_rv_tbl


def plot_attribution_and_vol(artifact: dict[str, Any]) -> None:
    """Plot Greek P&L attribution breakdown and IV-vs-RV / IV-change relationship."""
    df = artifact["trades"]
    if df.empty:
        return

    fig, axes = plt.subplots(1, 2, figsize=(12, 4))

    if df["has_pos_attr"].any():
        sub = df[df["has_pos_attr"]]
        comps = ["Net Delta", "Gamma", "Theta", "Vega", "Unexplained", "Realized"]
        vals = [
            sub["pa_net_delta"].sum(),
            sub["pa_gamma"].sum(),
            sub["pa_theta"].sum(),
            sub["pa_vega"].sum(),
            sub["pa_unexplained"].sum(),
            sub["effective_pnl"].sum(),
        ]
        title = f"Daily PositionAttribution Totals (n={len(sub)})"
    else:
        comps = ["Delta", "Gamma", "Theta", "Vega", "Unexplained", "Realized"]
        vals = [
            df["single_delta_pnl"].fillna(0).sum(),
            df["single_gamma_pnl"].fillna(0).sum(),
            df["single_theta_pnl"].fillna(0).sum(),
            df["single_vega_pnl"].fillna(0).sum(),
            df["single_unexplained_pnl"].fillna(0).sum(),
            df["pnl"].sum(),
        ]
        title = f"Single-Step Greek Attribution Totals (n={len(df)})"

    colors = ["#2ca02c" if v >= 0 else "#d62728" for v in vals[:-1]] + ["#1f77b4"]
    axes[0].bar(comps, vals, color=colors, alpha=0.85)
    axes[0].axhline(0, color="black", linewidth=0.9)
    axes[0].set_ylabel("Aggregate P&L (USD)")
    axes[0].set_title(title)
    axes[0].tick_params(axis="x", rotation=20)

    # Right panel: IV - RV vs P&L (if RV available), else Spot Return vs P&L
    rv_sub = df[df["iv_minus_rv"].notna()]
    if len(rv_sub) >= 5:
        axes[1].scatter(100.0 * rv_sub["iv_minus_rv"], rv_sub["effective_pnl"], alpha=0.65, c="#1f77b4", edgecolors="white", linewidth=0.4)
        axes[1].axvline(0, color="black", linestyle="--", alpha=0.5)
        axes[1].axhline(0, color="black", linestyle="--", alpha=0.5)
        axes[1].set_xlabel("Entry IV minus Realized Vol (vol pts)")
        axes[1].set_ylabel("Trade P&L (USD)")
        axes[1].set_title("Vol Edge vs Realized P&L (Sinclair Ch. 11)")
    else:
        axes[1].scatter(df["spot_ret_pct"], df["effective_pnl"], alpha=0.65, c="#1f77b4", edgecolors="white", linewidth=0.4)
        axes[1].axvline(0, color="black", linestyle="--", alpha=0.5)
        axes[1].axhline(0, color="black", linestyle="--", alpha=0.5)
        axes[1].set_xlabel("Underlying Spot Return over Hold (%)")
        axes[1].set_ylabel("Trade P&L (USD)")
        axes[1].set_title("Payoff Profile vs Spot Move")

    plt.tight_layout()
    plt.show()


# ---------------------------------------------------------------------------
# Gate 4: Distribution Moments, Expectancy, Kelly & Breadth (Sinclair Ch. 9 & 11)
# ---------------------------------------------------------------------------


def _series_moments(s: pd.Series, name: str, rng: np.random.Generator) -> dict[str, Any]:
    x = s.dropna().to_numpy(dtype=float)
    n = len(x)
    if n == 0:
        return {"Series": name, "N": 0}
    mean = float(np.mean(x))
    median = float(np.median(x))
    var = float(np.var(x, ddof=1)) if n > 1 else np.nan
    std = float(np.std(x, ddof=1)) if n > 1 else np.nan
    skew = float(stats.skew(x, bias=False)) if n > 2 else np.nan
    ex_kurt = float(stats.kurtosis(x, fisher=True, bias=False)) if n > 3 else np.nan
    raw_kurt = ex_kurt + 3.0 if np.isfinite(ex_kurt) else np.nan
    shapiro_p = float(stats.shapiro(x)[1]) if 3 <= n <= 5000 else np.nan

    # Bootstrap 95% CI for the mean (5,000 resamples)
    if n >= 2:
        idx = rng.integers(0, n, size=(5000, n))
        boot_means = x[idx].mean(axis=1)
        ci_lo, ci_hi = np.percentile(boot_means, [2.5, 97.5])
        t_stat = mean / (std / np.sqrt(n)) if std > 0 else np.nan
    else:
        ci_lo, ci_hi, t_stat = np.nan, np.nan, np.nan

    return {
        "Series": name,
        "N": n,
        "Mean": round(mean, 2),
        "Median": round(median, 2),
        "Variance": round(var, 2) if np.isfinite(var) else np.nan,
        "Std Dev": round(std, 2) if np.isfinite(std) else np.nan,
        "Skewness": round(skew, 3) if np.isfinite(skew) else np.nan,
        "Excess Kurtosis (Fisher)": round(ex_kurt, 3) if np.isfinite(ex_kurt) else np.nan,
        "Raw Kurtosis (Pearson)": round(raw_kurt, 3) if np.isfinite(raw_kurt) else np.nan,
        "95% Boot CI Low": round(float(ci_lo), 2) if np.isfinite(ci_lo) else np.nan,
        "95% Boot CI High": round(float(ci_hi), 2) if np.isfinite(ci_hi) else np.nan,
        "t-stat (mean=0)": round(float(t_stat), 2) if np.isfinite(t_stat) else np.nan,
        "Shapiro p-val": round(shapiro_p, 4) if np.isfinite(shapiro_p) else np.nan,
    }


def gate4_distribution_and_sizing(artifact: dict[str, Any], seed: int = 42) -> tuple[pd.DataFrame, pd.DataFrame]:
    """Compute full return/P&L moments, bootstrap CIs, Kelly sizing, drawdown, and clustering."""
    df = artifact["trades"]
    if df.empty:
        return pd.DataFrame(), pd.DataFrame()

    rng = np.random.default_rng(seed)
    mom_rows = [
        _series_moments(
            df["pnl_pct"],
            "Return on Credit (%)" if artifact["strategy_kind"] == "iron_butterfly" else "Trade Return (%)",
            rng,
        ),
    ]
    if artifact["strategy_kind"] == "iron_butterfly":
        mom_rows.append(_series_moments(df["ret_on_max_loss_pct"], "Return on Max Loss (%)", rng))
    mom_rows.append(_series_moments(df["effective_pnl"], "Trade P&L ($)", rng))
    moments_tbl = pd.DataFrame(mom_rows)

    # Sinclair Ch. 9: expectancy, profit factor, empirical Kelly & Half-Kelly, concentration, overlap
    r_dec = (df["pnl_pct"] / 100.0).dropna().to_numpy(dtype=float)
    pnls = df["effective_pnl"].to_numpy(dtype=float)
    wins = pnls[pnls > 0]
    losses = pnls[pnls < 0]
    win_rate = float(len(wins) / len(pnls))
    avg_win = float(wins.mean()) if len(wins) else 0.0
    avg_loss = float(losses.mean()) if len(losses) else 0.0
    profit_factor = float(wins.sum() / abs(losses.sum())) if len(losses) and losses.sum() != 0 else np.inf

    # Empirical Gaussian Kelly f* = mu / sigma^2 (capped at [0, 1] for reporting)
    r_mean = float(np.mean(r_dec)) if len(r_dec) else 0.0
    r_var = float(np.var(r_dec, ddof=1)) if len(r_dec) > 1 else np.nan
    full_kelly = (r_mean / r_var) if (np.isfinite(r_var) and r_var > 0) else np.nan
    half_kelly = 0.5 * full_kelly if np.isfinite(full_kelly) else np.nan

    # Trade-sequence equity curve & max drawdown ($)
    by_exit = df.sort_values("exit_time")
    cum_pnl = by_exit["effective_pnl"].cumsum()
    peak = cum_pnl.cummax()
    dd = cum_pnl - peak
    max_dd_usd = float(dd.min())

    # Tail concentration (top-3 / top-5 winners share of total P&L)
    sorted_pnl = np.sort(pnls)[::-1]
    tot_pnl = float(pnls.sum())
    top3_sum = float(sorted_pnl[:3].sum())
    top5_sum = float(sorted_pnl[:5].sum())
    ex_top3 = tot_pnl - top3_sum

    # Concurrent overlapping open positions (Sinclair Ch. 9 breadth/clustering)
    events = []
    for row in df.itertuples():
        events.append((row.entry_time, 1))
        events.append((row.exit_time, -1))
    events.sort(key=lambda x: (x[0], x[1]))
    cur, max_concurrent = 0, 0
    for _, delta in events:
        cur += delta
        max_concurrent = max(max_concurrent, cur)

    sizing_tbl = pd.DataFrame(
        [
            {"Metric": "Total Realized P&L ($)", "Value": round(tot_pnl, 2)},
            {"Metric": "Win Rate (%)", "Value": round(100.0 * win_rate, 1)},
            {"Metric": "Avg Winner / Avg Loser ($)", "Value": f"${avg_win:,.2f} / ${avg_loss:,.2f}"},
            {"Metric": "Profit Factor", "Value": round(profit_factor, 2) if np.isfinite(profit_factor) else "inf"},
            {"Metric": "Max Sequential Drawdown ($)", "Value": round(max_dd_usd, 2)},
            {"Metric": "Empirical Full Kelly f* (mu / var)", "Value": round(full_kelly, 3) if np.isfinite(full_kelly) else np.nan},
            {"Metric": "Sinclair Half-Kelly (0.5 * f*)", "Value": round(half_kelly, 3) if np.isfinite(half_kelly) else np.nan},
            {"Metric": "Top-3 Winners P&L ($) / Ex-Top-3 P&L ($)", "Value": f"${top3_sum:,.2f} / ${ex_top3:,.2f}"},
            {"Metric": "Top-5 Winners P&L ($)", "Value": round(top5_sum, 2)},
            {"Metric": "Peak Concurrent Open Positions (Clustering)", "Value": max_concurrent},
            {"Metric": "Distinct Entry Dates", "Value": int(df["entry_time"].dt.date.nunique())},
        ]
    )
    return moments_tbl, sizing_tbl


def plot_distribution_and_equity(artifact: dict[str, Any]) -> None:
    """Plot return histogram with normal overlay and sequential equity + drawdown curve."""
    df = artifact["trades"]
    if df.empty:
        return

    fig, axes = plt.subplots(1, 2, figsize=(12, 4))

    rets = df["pnl_pct"].dropna().to_numpy(dtype=float)
    axes[0].hist(rets, bins=min(28, max(10, len(rets) // 4)), density=True, alpha=0.72, color="#4c72b0", edgecolor="white")
    if len(rets) > 2 and np.std(rets, ddof=1) > 0:
        xs = np.linspace(rets.min(), rets.max(), 200)
        axes[0].plot(xs, stats.norm.pdf(xs, rets.mean(), rets.std(ddof=1)), color="#d62728", linewidth=1.8, label="Normal fit")
    axes[0].axvline(rets.mean(), color="#2ca02c", linestyle="--", linewidth=1.5, label=f"Mean {rets.mean():.1f}%")
    axes[0].axvline(np.median(rets), color="#ff7f0e", linestyle=":", linewidth=1.8, label=f"Median {np.median(rets):.1f}%")
    axes[0].set_xlabel("Trade Return (%)")
    axes[0].set_ylabel("Density")
    axes[0].set_title("Return Distribution vs Normal (Tail & Skew Check)")
    axes[0].legend(fontsize=8)

    by_exit = df.sort_values("exit_time")
    cum = by_exit["effective_pnl"].cumsum()
    dd = cum - cum.cummax()
    axes[1].plot(by_exit["exit_time"], cum, color="#1f77b4", linewidth=2.0, label="Cumulative P&L ($)")
    axes[1].fill_between(by_exit["exit_time"], cum, cum.cummax(), color="#d62728", alpha=0.22, label=f"Drawdown (max ${dd.min():,.0f})")
    axes[1].axhline(0, color="black", linewidth=0.8, alpha=0.5)
    axes[1].xaxis.set_major_formatter(mdates.DateFormatter("%b %d"))
    axes[1].set_ylabel("Cumulative P&L (USD)")
    axes[1].set_title("Realized Equity Curve & Drawdown")
    axes[1].legend(fontsize=8)

    plt.tight_layout()
    plt.show()


# ---------------------------------------------------------------------------
# Gate 5: Bottom-Up Polygon Minute-Bar Trade Reconstruction
# ---------------------------------------------------------------------------


def select_trace_candidates(artifact: dict[str, Any]) -> list[tuple[str, pd.Series]]:
    """Pick representative trades: cleanest real-print winner, worst loser, and top anomaly/headline."""
    df = artifact["trades"]
    if df.empty:
        return []

    chosen: list[tuple[str, pd.Series]] = []
    used: set[int] = set()

    # 1. Best pure-print winner (fallback to overall best winner)
    pure_wins = df[df["all_print"] & (df["effective_pnl"] > 0)].sort_values("effective_pnl", ascending=False)
    all_wins = df[df["effective_pnl"] > 0].sort_values("effective_pnl", ascending=False)
    if not pure_wins.empty:
        row = pure_wins.iloc[0]
        chosen.append(("Top Pure-Print Winner", row))
        used.add(int(row["trade_idx"]))
    elif not all_wins.empty:
        row = all_wins.iloc[0]
        chosen.append(("Top Winner", row))
        used.add(int(row["trade_idx"]))

    # 2. Worst loser (preferring distinct trade)
    losers = df[~df["trade_idx"].isin(used)].sort_values("effective_pnl", ascending=True)
    if not losers.empty:
        row = losers.iloc[0]
        chosen.append(("Worst Loser", row))
        used.add(int(row["trade_idx"]))

    # 3. Largest headline winner if different from pure-print winner (highlights model-priced winners like MELI)
    rem_wins = df[~df["trade_idx"].isin(used)].sort_values("effective_pnl", ascending=False)
    if not rem_wins.empty and (not pure_wins.empty) and (rem_wins.iloc[0]["effective_pnl"] > chosen[0][1]["effective_pnl"] * 1.15):
        row = rem_wins.iloc[0]
        chosen.append(("Largest Headline Winner (Model-Priced Check)", row))
        used.add(int(row["trade_idx"]))

    return chosen


def _load_polygon_symbol_days(
    kind_dir: str, symbol: str, start_date: pd.Timestamp, end_date: pd.Timestamp
) -> pd.DataFrame:
    frames = []
    cur = start_date.normalize()
    end = end_date.normalize()
    while cur <= end:
        path = POLYGON_ROOT / kind_dir / "minute_aggs" / str(cur.year) / cur.strftime("%Y-%m-%d") / f"{symbol}.parquet"
        if path.exists():
            frames.append(pq.read_table(path).to_pandas())
        cur += pd.Timedelta(days=1)
    if not frames:
        return pd.DataFrame()
    out = pd.concat(frames, ignore_index=True)
    if "timestamp" in out.columns:
        out["ts"] = pd.to_datetime(out["timestamp"], utc=True)
    elif "window_start" in out.columns:
        out["ts"] = pd.to_datetime(out["window_start"], unit="ns", utc=True)
    return out.sort_values("ts").reset_index(drop=True)


def _format_occ_leg(symbol: str, exp: pd.Timestamp, opt_type: str, strike: float) -> str:
    cp = "C" if str(opt_type).lower().startswith("c") else "P"
    return f"O:{symbol}{exp.strftime('%y%m%d')}{cp}{int(round(strike * 1000)):08d}"


def _extract_leg_specs(trade_row: pd.Series, strategy_kind: str) -> list[dict[str, Any]]:
    r = trade_row["raw"]
    sym = r["symbol"]
    if strategy_kind == "calendar":
        opt_type = str(r.get("option_type", "Call"))
        short_k = float(r["strike"])
        long_k = float(r.get("long_strike") or r["strike"])
        return [
            {
                "label": f"Short {r['short_expiry']} {opt_type[0]} {short_k:g}",
                "ticker": _format_occ_leg(sym, pd.to_datetime(r["short_expiry"]), opt_type, short_k),
                "sign": -1.0,
                "entry_px": float(r["short_entry_price"]),
                "exit_px": float(r["short_exit_price"]),
            },
            {
                "label": f"Long {r['long_expiry']} {opt_type[0]} {long_k:g}",
                "ticker": _format_occ_leg(sym, pd.to_datetime(r["long_expiry"]), opt_type, long_k),
                "sign": 1.0,
                "entry_px": float(r["long_entry_price"]),
                "exit_px": float(r["long_exit_price"]),
            },
        ]
    if strategy_kind == "straddle":
        k = float(r["strike"])
        exp = pd.to_datetime(r["expiration"])
        return [
            {
                "label": f"Long {r['expiration']} C {k:g}",
                "ticker": _format_occ_leg(sym, exp, "Call", k),
                "sign": 1.0,
                "entry_px": float(r["call_entry_price"]),
                "exit_px": float(r["call_exit_price"]),
            },
            {
                "label": f"Long {r['expiration']} P {k:g}",
                "ticker": _format_occ_leg(sym, exp, "Put", k),
                "sign": 1.0,
                "entry_px": float(r["put_entry_price"]),
                "exit_px": float(r["put_exit_price"]),
            },
        ]
    # iron_butterfly
    exp = pd.to_datetime(r["expiration"])
    c_k = float(r["center_strike"])
    u_k = float(r["upper_strike"])
    l_k = float(r["lower_strike"])
    direction = str(r.get("direction", "short")).lower()
    sgn = 1.0 if direction == "short" else -1.0
    return [
        {"label": f"Center C {c_k:g}", "ticker": _format_occ_leg(sym, exp, "Call", c_k), "sign": -sgn, "entry_px": float(r["short_call_entry"]), "exit_px": float(r["short_call_exit"])},
        {"label": f"Center P {c_k:g}", "ticker": _format_occ_leg(sym, exp, "Put", c_k), "sign": -sgn, "entry_px": float(r["short_put_entry"]), "exit_px": float(r["short_put_exit"])},
        {"label": f"Upper C {u_k:g}", "ticker": _format_occ_leg(sym, exp, "Call", u_k), "sign": sgn, "entry_px": float(r["long_call_entry"]), "exit_px": float(r["long_call_exit"])},
        {"label": f"Lower P {l_k:g}", "ticker": _format_occ_leg(sym, exp, "Put", l_k), "sign": sgn, "entry_px": float(r["long_put_entry"]), "exit_px": float(r["long_put_exit"])},
    ]


def inspect_and_plot_trade(trade_row: pd.Series, strategy_kind: str, label: str) -> pd.DataFrame:
    """Reconstruct one trade from raw Polygon minute bars and display summary + trajectory plot."""
    sym = trade_row["symbol"]
    entry_ts = trade_row["entry_time"]
    exit_ts = trade_row["exit_time"]
    legs = _extract_leg_specs(trade_row, strategy_kind)

    eq_df = _load_polygon_symbol_days("stocks", sym, entry_ts.tz_localize(None), exit_ts.tz_localize(None))
    opt_df = _load_polygon_symbol_days("options", sym, entry_ts.tz_localize(None), exit_ts.tz_localize(None))

    ticker_col = "ticker" if "ticker" in opt_df.columns else ("symbol" if "symbol" in opt_df.columns else None)
    leg_audit_rows = []
    leg_series: dict[str, pd.Series] = {}

    for spec in legs:
        if not opt_df.empty and ticker_col is not None:
            sub = opt_df[opt_df[ticker_col] == spec["ticker"]]
            in_hold = sub[(sub["ts"] >= entry_ts) & (sub["ts"] <= exit_ts)]
            n_bars = len(in_hold)
            first_px = float(in_hold["close"].iloc[0]) if n_bars > 0 else np.nan
            last_px = float(in_hold["close"].iloc[-1]) if n_bars > 0 else np.nan
            if n_bars > 0:
                leg_series[spec["label"]] = in_hold.set_index("ts")["close"]
        else:
            n_bars, first_px, last_px = 0, np.nan, np.nan

        leg_audit_rows.append(
            {
                "Leg": spec["label"],
                "Contract": spec["ticker"],
                "Polygon Bars in Hold": n_bars,
                "Engine Entry ($)": round(spec["entry_px"], 3),
                "First Bar ($)": round(first_px, 3) if np.isfinite(first_px) else np.nan,
                "Engine Exit ($)": round(spec["exit_px"], 3),
                "Last Bar ($)": round(last_px, 3) if np.isfinite(last_px) else np.nan,
            }
        )

    # Plot underlying spot & market-to-market option legs / synthetic spread
    fig, axes = plt.subplots(1, 2, figsize=(12, 3.8))

    if not eq_df.empty:
        eq_hold = eq_df[(eq_df["ts"] >= entry_ts) & (eq_df["ts"] <= exit_ts)]
        if not eq_hold.empty:
            axes[0].plot(eq_hold["ts"], eq_hold["close"], color="#1f77b4", linewidth=1.4, label="Polygon Spot")
    axes[0].axhline(trade_row["strike"], color="#d62728", linestyle="--", linewidth=1.2, label=f"Strike {trade_row['strike']:g}")
    axes[0].scatter([entry_ts, exit_ts], [trade_row["spot_entry"], trade_row["spot_exit"]], color=["#2ca02c", "#ff7f0e"], zorder=5, s=45, label="Engine Entry/Exit")
    axes[0].xaxis.set_major_formatter(mdates.DateFormatter("%b %d"))
    axes[0].set_ylabel("Spot Price (USD)")
    axes[0].set_title(
        f"{label}: {sym} | P&L ${trade_row['effective_pnl']:,.2f} ({trade_row['pnl_pct']:+.1f}%) | Spot {trade_row['spot_ret_pct']:+.1f}%"
    )
    axes[0].legend(fontsize=8)

    # Right panel: spread MTM if all legs have Polygon bars, else individual leg bars
    if len(leg_series) == len(legs) and len(legs) > 0:
        combined = pd.concat(leg_series, axis=1).sort_index().ffill().dropna()
        if not combined.empty:
            mtm = sum(combined[spec["label"]] * spec["sign"] for spec in legs) * CONTRACT_MULTIPLIER
            entry_val = sum(spec["entry_px"] * spec["sign"] for spec in legs) * CONTRACT_MULTIPLIER
            exit_val = sum(spec["exit_px"] * spec["sign"] for spec in legs) * CONTRACT_MULTIPLIER
            axes[1].plot(mtm.index, mtm - entry_val, color="#2ca02c", linewidth=1.4, label="Reconstructed Spread MTM P&L ($)")
            axes[1].scatter([exit_ts], [exit_val - entry_val], color="#d62728", zorder=5, s=50, label=f"Engine Exit P&L (${trade_row['pnl']:,.0f})")
            axes[1].axhline(0, color="black", linewidth=0.8, alpha=0.5)
            axes[1].set_ylabel("Mark-to-Market P&L (USD)")
            axes[1].set_title("Polygon Minute-Bar Spread MTM vs Engine Exit")
        else:
            axes[1].text(0.5, 0.5, "No overlapping option bars across all legs", ha="center", va="center")
            axes[1].set_title("Option Leg Prints (Sparse Overlap)")
    elif leg_series:
        for lbl, s in leg_series.items():
            axes[1].plot(s.index, s.values, marker=".", markersize=3, linewidth=1.0, label=lbl)
        axes[1].set_ylabel("Option Print Price (USD)")
        axes[1].set_title("Available Polygon Leg Prints (Missing Leg(s) = Model-Priced)")
    else:
        axes[1].text(0.5, 0.5, "0 Polygon prints on selected legs\n(100% model/parity priced)", ha="center", va="center")
        axes[1].set_title("Option Leg Prints (Zero Prints in Hold)")

    axes[1].xaxis.set_major_formatter(mdates.DateFormatter("%b %d"))
    if axes[1].get_legend_handles_labels()[0]:
        axes[1].legend(fontsize=8)

    plt.tight_layout()
    plt.show()

    return pd.DataFrame(leg_audit_rows)


# ---------------------------------------------------------------------------
# Before-vs-After Fix Comparison & Trade Daily Attribution
# ---------------------------------------------------------------------------


def compare_before_after(before_art: dict[str, Any], after_art: dict[str, Any]) -> pd.DataFrame:
    """Compare pre-fix and post-fix artifacts across engine integrity, liquidity, and P&L metrics."""
    bf, _, _ = gate1_funnel_and_logs(before_art)
    af, _, _ = gate1_funnel_and_logs(after_art)
    bf_map = dict(zip(bf["Metric"], bf["Value"]))
    af_map = dict(zip(af["Metric"], af["Value"]))

    bt, at = before_art["trades"], after_art["trades"]
    bd, ad = before_art["drops"], after_art["drops"]
    b_exit_drops = int((bd["phase"] == "exit").sum()) if (not bd.empty and "phase" in bd.columns) else 0
    a_exit_drops = int((ad["phase"] == "exit").sum()) if (not ad.empty and "phase" in ad.columns) else 0

    rows = [
        {"Metric": "Opportunities", "Pre-Fix": bf_map["Total Opportunities"], "Post-Fix": af_map["Total Opportunities"]},
        {"Metric": "Completed Trades", "Pre-Fix": len(bt), "Post-Fix": len(at)},
        {"Metric": "Conversion Rate (%)", "Pre-Fix": bf_map["Conversion Rate (%)"], "Post-Fix": af_map["Conversion Rate (%)"]},
        {"Metric": "Exit-Phase Drops", "Pre-Fix": b_exit_drops, "Post-Fix": a_exit_drops},
        {"Metric": "Log FATAL (Expired Option)", "Pre-Fix": bf_map["Log FATAL (Expired Option)"], "Post-Fix": af_map["Log FATAL (Expired Option)"]},
        {"Metric": "Log ERROR Lines", "Pre-Fix": bf_map["Log ERROR Lines"], "Post-Fix": af_map["Log ERROR Lines"]},
        {"Metric": "Log IV Interpolation Failures", "Pre-Fix": bf_map["Log IV Interpolation Failures"], "Post-Fix": af_map["Log IV Interpolation Failures"]},
        {"Metric": "Static Calendar Arb Violations (exit < 0)", "Pre-Fix": int((bt["exit_value"] < 0).sum()), "Post-Fix": int((at["exit_value"] < 0).sum())},
        {"Metric": "Trades with Daily Position Attribution", "Pre-Fix": int(bt["has_pos_attr"].sum()), "Post-Fix": int(at["has_pos_attr"].sum())},
        {"Metric": "Pure-Print Trades (all legs)", "Pre-Fix": int(bt["all_print"].sum()), "Post-Fix": int(at["all_print"].sum())},
        {"Metric": "Total Realized P&L ($)", "Pre-Fix": round(float(bt["effective_pnl"].sum()), 2), "Post-Fix": round(float(at["effective_pnl"].sum()), 2)},
        {"Metric": "Pure-Print Total P&L ($)", "Pre-Fix": round(float(bt.loc[bt["all_print"], "effective_pnl"].sum()), 2), "Post-Fix": round(float(at.loc[at["all_print"], "effective_pnl"].sum()), 2)},
        {"Metric": "Win Rate (%)", "Pre-Fix": round(100.0 * float((bt["effective_pnl"] > 0).mean()), 1), "Post-Fix": round(100.0 * float((at["effective_pnl"] > 0).mean()), 1)},
    ]
    return pd.DataFrame(rows)


def trade_daily_attribution_df(trade_row: pd.Series) -> pd.DataFrame:
    """Return the per-day PositionAttribution breakdown for a single trade, if populated."""
    pa = (trade_row["raw"] or {}).get("position_attribution")
    if not isinstance(pa, dict) or not pa.get("daily"):
        return pd.DataFrame()
    rows = []
    for d in pa["daily"]:
        rows.append(
            {
                "Date": d.get("date"),
                "Spot Open": round(_f(d.get("spot_open")), 2),
                "Spot Close": round(_f(d.get("spot_close")), 2),
                "Delta P&L ($)": round(_f(d.get("net_delta_pnl")), 2),
                "Gamma P&L ($)": round(_f(d.get("gamma_pnl")), 2),
                "Theta P&L ($)": round(_f(d.get("theta_pnl")), 2),
                "Vega P&L ($)": round(_f(d.get("vega_pnl")), 2),
                "Unexplained ($)": round(_f(d.get("unexplained")), 2),
                "Actual Daily P&L ($)": round(_f(d.get("actual_pnl")), 2),
            }
        )
    return pd.DataFrame(rows)
