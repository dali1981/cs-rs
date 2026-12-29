# %% [markdown]
# # 05 — Iron Butterfly `max_loss` & Wing Mechanics Study
#
# **Purpose:** Standalone diagnostic notebook to inspect **every** failure mode in short iron butterfly `max_loss` computation on Q3 2025 (`pre-iron-butterfly.json`) *without* jumping to clamps or silent workarounds.
#
# We examine three distinct phenomena separately:
# 1. **Asymmetric Wing Snapping (`upper_wing != lower_wing`)** — how often `--wing-width 10` snaps unevenly onto listed Polygon strikes, and what the old formula (`upper_wing * 100 - credit`) vs. the unclamped wider-wing formula (`max(upper_wing, lower_wing) * 100 - credit`) produces.
# 2. **Unclamped `max_loss <= 0` (`entry_credit >= wider_wing * 100`)** — cases where synthetic entry credit exceeds the theoretical maximum payoff of the spread, traced down to exact leg pricing sources and Polygon minute-bar timestamps.
# 3. **Realized Loss > Theoretical `max_loss` (`exit_cost > wider_wing * 100`)** — cases where closing cost exceeds the wing width, traced leg by leg.

# %%
import json
import os
from pathlib import Path

import matplotlib.pyplot as plt
import numpy as np
import pandas as pd
import pyarrow.parquet as pq
from IPython.display import display

plt.rcParams.update({
    "figure.figsize": (11, 4.2),
    "axes.grid": True,
    "grid.alpha": 0.28,
    "axes.spines.top": False,
    "axes.spines.right": False,
})

RUN_PATH = Path("../../results/post-refactor-baseline-2026-11-28/runs/pre-iron-butterfly.json")
POLYGON_ROOT = Path(os.environ.get("POLYGON_DATA_DIR", Path.home() / "polygon" / "data" / "flatfiles"))

raw = json.loads(RUN_PATH.read_text())
rows = []
for idx, r in enumerate(raw["results"]):
    if not r.get("success"):
        continue
    c = float(r["center_strike"])
    u = float(r["upper_strike"])
    l = float(r["lower_strike"])
    up_w = u - c
    lo_w = c - l
    wider_w = max(up_w, lo_w)
    credit = float(r["entry_credit"])
    exit_cost = float(r["exit_cost"])
    pnl = float(r["pnl"])

    old_max_loss = up_w * 100.0 - credit                  # Old code: upper wing only
    raw_wider_max_loss = wider_w * 100.0 - credit         # Unclamped wider wing
    engine_max_loss = float(r["max_loss"])                # Currently clamped at 0 in JSON

    es = r.get("entry_leg_sources") or {}
    xs = r.get("exit_leg_sources") or {}
    rows.append({
        "idx": idx,
        "symbol": r["symbol"],
        "entry_time": pd.to_datetime(r["entry_time"], utc=True),
        "exit_time": pd.to_datetime(r["exit_time"], utc=True),
        "expiration": r["expiration"],
        "spot_entry": float(r["spot_at_entry"]),
        "spot_exit": float(r["spot_at_exit"]),
        "center": c,
        "upper": u,
        "lower": l,
        "up_wing": up_w,
        "lo_wing": lo_w,
        "wider_wing": wider_w,
        "asymmetric": abs(up_w - lo_w) > 1e-6,
        "entry_credit": credit,
        "exit_cost": exit_cost,
        "pnl": pnl,
        "old_max_loss": old_max_loss,
        "raw_wider_max_loss": raw_wider_max_loss,
        "engine_max_loss": engine_max_loss,
        "credit_gt_wider": credit >= wider_w * 100.0,
        "exit_gt_wider": exit_cost > wider_w * 100.0,
        "loss_gt_raw_max_loss": (-pnl) > raw_wider_max_loss + 1.0,
        "entry_prints": int(es.get("print", 0)),
        "entry_parity": int(es.get("parity", 0)),
        "entry_surface": int(es.get("surface", 0)),
        "exit_prints": int(xs.get("print", 0)),
        "exit_parity": int(xs.get("parity", 0)),
        "exit_surface": int(xs.get("surface", 0)),
        "raw": r,
    })

df = pd.DataFrame(rows)
print(f"Loaded {len(df)} completed short iron butterfly trades.")

# %% [markdown]
# ## 1. Taxonomy of `max_loss` Anomalies (Unclamped Counts)

# %%
summary = pd.DataFrame([
    {"Category": "Total completed trades", "Count": len(df), "Share %": 100.0},
    {"Category": "Symmetric wings (up_wing == lo_wing)", "Count": int((~df["asymmetric"]).sum()), "Share %": round(100.0 * (~df["asymmetric"]).mean(), 1)},
    {"Category": "Asymmetric wings (up_wing != lo_wing)", "Count": int(df["asymmetric"].sum()), "Share %": round(100.0 * df["asymmetric"].mean(), 1)},
    {"Category": "  ↳ Lower wing wider than upper (lo_wing > up_wing)", "Count": int((df["lo_wing"] > df["up_wing"] + 1e-6).sum()), "Share %": round(100.0 * (df["lo_wing"] > df["up_wing"] + 1e-6).mean(), 1)},
    {"Category": "  ↳ Upper wing wider than lower (up_wing > lo_wing)", "Count": int((df["up_wing"] > df["lo_wing"] + 1e-6).sum()), "Share %": round(100.0 * (df["up_wing"] > df["lo_wing"] + 1e-6).mean(), 1)},
    {"Category": "Old formula (upper-only) produced max_loss <= 0", "Count": int((df["old_max_loss"] <= 0).sum()), "Share %": round(100.0 * (df["old_max_loss"] <= 0).mean(), 1)},
    {"Category": "Unclamped wider-wing produced max_loss <= 0 (credit >= wider_wing)", "Count": int(df["credit_gt_wider"].sum()), "Share %": round(100.0 * df["credit_gt_wider"].mean(), 1)},
    {"Category": "Exit cost exceeded wider_wing * 100 (exit_cost > max payoff)", "Count": int(df["exit_gt_wider"].sum()), "Share %": round(100.0 * df["exit_gt_wider"].mean(), 1)},
    {"Category": "Realized loss exceeded unclamped wider-wing max_loss (+$1 tol)", "Count": int(df["loss_gt_raw_max_loss"].sum()), "Share %": round(100.0 * df["loss_gt_raw_max_loss"].mean(), 1)},
])
display(summary)

# %% [markdown]
# ## 2. Category A — Asymmetric Wing Snapping (`upper_wing != lower_wing`)
#
# Let's inspect the distribution of `(upper_wing, lower_wing)` pairs and the trades where the old upper-wing-only formula differed most sharply from the wider-wing formula.

# %%
pair_counts = (
    df.assign(wing_pair=df.apply(lambda r: f"+{r['up_wing']:g} / -{r['lo_wing']:g}", axis=1))
    .groupby("wing_pair")
    .agg(trades=("symbol", "count"), mean_spot=("spot_entry", "mean"), mean_credit=("entry_credit", "mean"))
    .sort_values("trades", ascending=False)
    .round(1)
    .reset_index()
)
display(pair_counts.head(15))

fig, axes = plt.subplots(1, 2, figsize=(12, 4))
axes[0].scatter(df["up_wing"], df["lo_wing"], c=np.where(df["asymmetric"], "#d62728", "#2ca02c"), alpha=0.65)
lim = max(df["up_wing"].max(), df["lo_wing"].max()) + 2
axes[0].plot([0, lim], [0, lim], "k--", alpha=0.5, label="Symmetric (up == lo)")
axes[0].set_xlabel("Upper Wing Width ($)")
axes[0].set_ylabel("Lower Wing Width ($)")
axes[0].set_title("Snapped Wing Widths (Requested: $10)")
axes[0].legend()

diff = df["raw_wider_max_loss"] - df["old_max_loss"]
changed = df[diff.abs() > 1e-6].sort_values("old_max_loss").head(12)
axes[1].barh(changed["symbol"], changed["old_max_loss"], color="#d62728", alpha=0.75, label="Old max_loss (upper only)")
axes[1].barh(changed["symbol"], changed["raw_wider_max_loss"], color="#1f77b4", alpha=0.55, label="Unclamped wider-wing max_loss")
axes[1].axvline(0, color="black", linewidth=1)
axes[1].set_xlabel("Max Loss ($)")
axes[1].set_title("Trades Where Upper-Only Formula Broke Most")
axes[1].legend(fontsize=8)
plt.tight_layout()
plt.show()

cols = ["symbol", "spot_entry", "center", "upper", "lower", "up_wing", "lo_wing", "entry_credit", "old_max_loss", "raw_wider_max_loss", "pnl"]
display(df[df["lo_wing"] > df["up_wing"] + 1e-6].sort_values("old_max_loss")[cols].head(12).round(2))

# %% [markdown]
# ### Why Did `NOW`, `RBRK`, and `PGR` Snap Asymmetrically?
#
# Let's query the raw Polygon option bars on entry day for `NOW`, `RBRK`, and `PGR` to see which strikes actually existed (or traded) around the center strike!

# %%
def inspect_available_strikes(row):
    sym = row["symbol"]
    ts = row["entry_time"]
    d = ts.tz_localize(None).strftime("%Y-%m-%d")
    y = d[:4]
    exp_tag = pd.to_datetime(row["expiration"]).strftime("%y%m%d")
    p = POLYGON_ROOT / "options" / "minute_aggs" / y / d / f"{sym}.parquet"
    if not p.exists():
        print(f"{sym}: parquet not found at {p}")
        return
    opt = pq.read_table(p).to_pandas()
    if "timestamp" in opt.columns:
        opt["ts"] = pd.to_datetime(opt["timestamp"], utc=True)
    elif "window_start" in opt.columns:
        opt["ts"] = pd.to_datetime(opt["window_start"], unit="ns", utc=True)
    tcol = "ticker" if "ticker" in opt.columns else "symbol"
    prefix = f"O:{sym}{exp_tag}"
    sub = opt[opt[tcol].str.startswith(prefix)].copy()
    sub["cp"] = sub[tcol].str[len(prefix)]
    sub["strike"] = sub[tcol].str[len(prefix)+1:].astype(int) / 1000.0
    c = row["center"]
    sub_near = sub[sub["strike"].between(c - 40, c + 40)]
    at_entry = sub_near[sub_near["ts"] <= ts]
    calls_entry = sorted(at_entry[at_entry["cp"] == "C"]["strike"].unique().tolist())
    puts_entry = sorted(at_entry[at_entry["cp"] == "P"]["strike"].unique().tolist())
    puts_all = sorted(sub_near[sub_near["cp"] == "P"]["strike"].unique().tolist())
    print(f"{sym} ({d} <= {ts.strftime('%H:%M UTC')}, exp={row['expiration']}, center={c:g}, picked up={row['upper']:g} / lo={row['lower']:g}):")
    print(f"  Calls traded by entry_time: {calls_entry}")
    print(f"  Puts  traded by entry_time: {puts_entry}")
    print(f"  Puts  traded ALL DAY:       {puts_all}")

for sym in ["NOW", "RBRK", "PGR"]:
    sub = df[df["symbol"] == sym]
    if not sub.empty:
        inspect_available_strikes(sub.iloc[0])

# %% [markdown]
# ## 3. Category B — Unclamped `max_loss <= 0` (`entry_credit >= wider_wing * 100`)
#
# Even with the mathematically correct wider-wing formula, **5 trades** still have `entry_credit >= wider_wing * 100` (meaning an unclamped `max_loss` is **negative**!). Let's inspect all 5 trades leg-by-leg AND check the exact Polygon minute-bar timestamps for each of the 4 legs at entry.

# %%
def trace_four_legs(row, side="entry"):
    r = row["raw"]
    sym = r["symbol"]
    ts = row["entry_time"] if side == "entry" else row["exit_time"]
    d = ts.tz_localize(None).strftime("%Y-%m-%d")
    y = d[:4]
    exp_tag = pd.to_datetime(r["expiration"]).strftime("%y%m%d")
    p_opt = POLYGON_ROOT / "options" / "minute_aggs" / y / d / f"{sym}.parquet"
    p_eq = POLYGON_ROOT / "stocks" / "minute_aggs" / y / d / f"{sym}.parquet"
    opt = pq.read_table(p_opt).to_pandas() if p_opt.exists() else pd.DataFrame()
    eq = pq.read_table(p_eq).to_pandas() if p_eq.exists() else pd.DataFrame()
    for frame in (opt, eq):
        if not frame.empty:
            if "timestamp" in frame.columns:
                frame["ts"] = pd.to_datetime(frame["timestamp"], utc=True)
            elif "window_start" in frame.columns:
                frame["ts"] = pd.to_datetime(frame["window_start"], unit="ns", utc=True)

    tcol = "ticker" if "ticker" in opt.columns else "symbol"
    legs = [
        ("Short Call", "C", float(r["center_strike"]), float(r[f"short_call_{side}"])),
        ("Short Put",  "P", float(r["center_strike"]), float(r[f"short_put_{side}"])),
        ("Long Call",  "C", float(r["upper_strike"]),  float(r[f"long_call_{side}"])),
        ("Long Put",   "P", float(r["lower_strike"]),  float(r[f"long_put_{side}"])),
    ]
    out = []
    win_lo = ts - pd.Timedelta(minutes=30)
    win_hi = ts
    for lbl, cp, k, eng_px in legs:
        occ = f"O:{sym}{exp_tag}{cp}{int(round(k*1000)):08d}"
        bar_ts, bar_px, bar_vol, spot_at_bar = pd.NaT, np.nan, 0, np.nan
        if not opt.empty:
            sub = opt[(opt[tcol] == occ) & (opt["ts"] >= win_lo) & (opt["ts"] <= win_hi)].sort_values("ts")
            if not sub.empty:
                last = sub.iloc[-1]
                bar_ts = last["ts"]
                bar_px = float(last["close"])
                bar_vol = int(last.get("volume", 0))
                if not eq.empty:
                    eq_near = eq[eq["ts"] <= bar_ts]
                    if not eq_near.empty:
                        spot_at_bar = float(eq_near.iloc[-1]["close"])
        out.append({
            "Leg": lbl,
            "Strike": k,
            "Engine Px ($)": round(eng_px, 3),
            "Last Print in [t-30m, t] ($)": round(bar_px, 3) if np.isfinite(bar_px) else np.nan,
            "Print Timestamp (UTC)": bar_ts.strftime("%H:%M:%S") if pd.notna(bar_ts) else "NO PRINT (Parity/Surface)",
            "Spot at Print ($)": round(spot_at_bar, 2) if np.isfinite(spot_at_bar) else np.nan,
            "Bar Vol": bar_vol,
        })
    return pd.DataFrame(out)

bad_credit = df[df["credit_gt_wider"]].sort_values("raw_wider_max_loss")
display(bad_credit[["symbol", "spot_entry", "center", "up_wing", "lo_wing", "entry_credit", "raw_wider_max_loss", "entry_prints", "entry_parity", "entry_surface", "pnl"]].round(2))

for _, row in bad_credit.iterrows():
    print(f"\n--- ENTRY LEG TRACE: {row['symbol']} | target_ts={row['entry_time'].strftime('%Y-%m-%d %H:%M UTC')} | spot={row['spot_entry']:.2f} | credit=${row['entry_credit']:.2f} vs wing=${row['wider_wing']*100:.0f} (unclamped max_loss=${row['raw_wider_max_loss']:.2f}) ---")
    display(trace_four_legs(row, side="entry"))

# %% [markdown]
# ## 4. Category C — Realized Loss Exceeding Theoretical `max_loss` (`exit_cost > wider_wing * 100`)
#
# Now let's inspect the trades where the closing debit (`exit_cost`) exceeded the maximum possible payoff (`wider_wing * 100`), causing realized loss to exceed theoretical `max_loss`.

# %%
bad_exit = df[df["loss_gt_raw_max_loss"]].sort_values("pnl")
display(bad_exit[["symbol", "spot_exit", "center", "up_wing", "lo_wing", "entry_credit", "exit_cost", "raw_wider_max_loss", "pnl", "exit_prints", "exit_parity", "exit_surface"]].round(2))

for _, row in bad_exit.iterrows():
    print(f"\n--- EXIT LEG TRACE: {row['symbol']} | target_ts={row['exit_time'].strftime('%Y-%m-%d %H:%M UTC')} | spot={row['spot_exit']:.2f} | exit_cost=${row['exit_cost']:.2f} vs wing=${row['wider_wing']*100:.0f} | pnl=${row['pnl']:.2f} vs max_loss=${row['raw_wider_max_loss']:.2f} ---")
    display(trace_four_legs(row, side="exit"))

# %% [markdown]
# ## 5. Summary of Findings for Review
#
# This notebook isolates **three separate causes** behind the `max_loss` anomalies so we can address each one cleanly in its own dedicated task rather than hiding them with clamps:
# 1. **Entry-Time Strike-Grid Sparsity vs. Full-Day Chain (`125 / 203` trades asymmetric):** Notice in Section 2 that `930` Put (`NOW`), `80` Put (`RBRK`), and `250` Put (`PGR`) *did* exist and trade later in the day, but by `09:35 ET` (`entry_time`) only sparse strikes had printed so far — causing the selector to snap `lo_wing` far away (`910` on `NOW`, `65` on `RBRK`, `245` on `PGR`). Measuring `max_loss` from only `upper_wing` then produced negative `max_loss` on `NOW` and `RBRK`.
# 2. **Asynchronous 4-Leg Minute-Bar Prints (`COIN`, `COST`, `MSTR`):** Even when all 4 legs are real Polygon `Print`s, the 4 legs trade at **different minutes** inside the 30-minute window while a high-priced stock moves several dollars — producing `entry_credit > wing_width` or `exit_cost > wing_width`.
# 3. **Mixed Print + Surface/Parity Marks (`ASML`, `FUTU`, `SNOW`, `NFLX`, `INTU`):** Combining real prints on 1–2 legs with surface/parity estimates on the remaining legs does not enforce package-level butterfly bounds (`0 <= value <= wider_wing`).
