# %% [markdown]
# # 03 — H3: Cross-Earnings IV Crush (`-1 → +1d`)
#
# **Question:** Across earnings, do options overprice the jump so that IV crush beats the realized
# move?
#
# **Design:** Plain `pandas` + `matplotlib` for loading, filtering, and plotting; direct
# `cs_rust` calls for return distributions, date-clustered inference (t-stat/PSR/DSR),
# conditional fired-vs-failed splits, and transaction-cost stress.

# %%
from pathlib import Path

import cs_rust
import matplotlib.pyplot as plt
import matplotlib.ticker as mtick
import numpy as np
import pandas as pd

pd.set_option("display.max_columns", 30)
pd.set_option("display.width", 180)
plt.rcParams.update(
    {
        "figure.facecolor": "white",
        "axes.facecolor": "#fbfcfd",
        "axes.grid": True,
        "grid.alpha": 0.35,
        "axes.spines.top": False,
        "axes.spines.right": False,
    }
)

# --- Config ---------------------------------------------------------------
UNIVERSE = "unfiltered"        # "unfiltered" (all FY2025 earnings) or "largecap-10b"
VEHICLE = "straddle-short"     # or "strangle-short", "iron-butterfly-short", "butterfly-call-long"
MIN_CAPITAL = 50.0             # drop tiny <$50 debits whose % returns blow up; set None to keep all
DROP_STATIC_ARB = True         # drop rows with broken option marks violating static arbitrage
REAL_PRINTS_ONLY = False       # True = keep only trades where every leg traded on a real print

# --- Load Parquet ---------------------------------------------------------
NOTEBOOK_DIR = (
    Path(__file__).resolve().parent
    if "__file__" in globals()
    else Path.cwd() / "notebooks" / "hypothesis_mechanism"
)
if not (NOTEBOOK_DIR / "output").exists():
    NOTEBOOK_DIR = Path.cwd()

DATA_PATH = NOTEBOOK_DIR / "output" / UNIVERSE / "cross_earnings_matrix.parquet"
trades_all = pd.read_parquet(DATA_PATH)

# Show transparently what each filter drops before applying it
filter_summary = pd.DataFrame(
    [
        {"check": "min_capital_floor >= $50", "pass_n": int((trades_all["min_capital_floor"] >= 50).sum()), "fail_n": int((~(trades_all["min_capital_floor"] >= 50)).sum())},
        {"check": "no static-arb violation", "pass_n": int((~trades_all["has_static_arb_violation"]).sum()), "fail_n": int(trades_all["has_static_arb_violation"].sum())},
        {"check": "not 0-DTE exit", "pass_n": int((~trades_all["is_0dte_exit"]).sum()), "fail_n": int(trades_all["is_0dte_exit"].sum())},
        {"check": "all legs real prints (all_print)", "pass_n": int(trades_all["all_print"].sum()), "fail_n": int((~trades_all["all_print"]).sum())},
    ]
)
filter_summary["pass_%"] = (100.0 * filter_summary["pass_n"] / len(trades_all)).round(1)

# Apply explicit filters
df = trades_all[trades_all["total_pnl"].notna() & (trades_all["min_capital_floor"] > 0)].copy()
if MIN_CAPITAL is not None:
    df = df[df["min_capital_floor"] >= MIN_CAPITAL]
if DROP_STATIC_ARB:
    df = df[~df["has_static_arb_violation"]]
if REAL_PRINTS_ONLY:
    df = df[df["all_print"]]

# Core derived columns (all visible, no hidden transforms)
df["unit_ret"] = df["total_pnl"] / df["min_capital_floor"]  # fractional return on minimum capital
for col in ("entry", "exit"):
    stamp = pd.to_datetime(df[f"{col}_time"], format="ISO8601", utc=True).dt.tz_convert("America/New_York")
    df[f"{col}_date"] = stamp.dt.strftime("%Y-%m-%d")

# Cross-trial Sharpe variance across all vehicles in this parquet (for Rust DSR multiple-testing check)
trial_sharpes = [
    cs_rust.return_distribution(g["unit_ret"].dropna().tolist()).per_trade_sharpe
    for _, g in df.groupby("vehicle_id")
    if g["unit_ret"].notna().any()
]
TRIAL_COUNT = len(trial_sharpes)
SR_VARIANCE = cs_rust.cross_trial_sr_variance(trial_sharpes)

veh = df[df["vehicle_id"] == VEHICLE].copy()
if veh.empty:
    raise ValueError(f"no '{VEHICLE}' trades left after filters in {DATA_PATH}")

print(f"Loaded {len(trades_all):,} rows -> {len(df):,} after filters ({df['earnings_date'].min()} to {df['earnings_date'].max()})")
print(f"Active filters: MIN_CAPITAL={MIN_CAPITAL}, DROP_STATIC_ARB={DROP_STATIC_ARB}, REAL_PRINTS_ONLY={REAL_PRINTS_ONLY}")
print(f"Focus vehicle: '{VEHICLE}' (n={len(veh):,}, pure-print={int(veh['all_print'].sum()):,}) | trials={TRIAL_COUNT}\n")
print(filter_summary.to_string(index=False))

# %% [markdown]
# ## 1. Mechanism: Realized Jump vs. Two Implied Measures, and `ΔIV`
#
# The diffusive `expected_move` is scaled by holding time, so it understates an earnings jump.
# The ATM straddle price is what the market actually charged; read both.

# %%
# One row per (symbol, earnings_date), taken from the front-expiry ATM straddle (long first, else short).
events = (
    df[df["vehicle_id"].isin(["straddle-long", "straddle-short"])]
    .sort_values("vehicle_id")
    .drop_duplicates(subset=["symbol", "earnings_date"])
    .copy()
)
abs_move = (events["spot_exit"] - events["spot_entry"]).abs()  # $ per share
# expected_move_100x and straddle entry_net_cost are per-contract dollars; / 100 -> per share.
em = events["expected_move_100x"] / 100.0
straddle_px = events["entry_net_cost"].abs() / 100.0
events["realized_to_implied_move"] = abs_move / em.where(em > 0)
events["realized_to_straddle_implied"] = abs_move / straddle_px.where(straddle_px > 0)
events["abs_spot_ret_pct"] = events["spot_ret_pct"].abs()

# (column, label, threshold, display scale, unit, extra tail thresholds)
METRICS = [
    ('realized_to_implied_move', '|spot move| / diffusive implied', 1.0, 1.0, 'ratio', (1.5, 2.0)),
    ('realized_to_straddle_implied', '|spot move| / ATM straddle price', 1.0, 1.0, 'ratio', (1.5, 2.0)),
    ('iv_change', 'ΔIV (iv_exit - iv_entry)', 0.0, 100.0, 'vol pts', ()),
]

mech_rows = []
fig, axes = plt.subplots(1, len(METRICS), figsize=(6.5 * len(METRICS), 4.4), squeeze=False)
for ax, (col, label, threshold, scale, unit, tails) in zip(axes[0], METRICS):
    vals = events[col].dropna()
    m = cs_rust.mechanism_distribution(vals.tolist(), threshold=threshold)
    row = {
        "metric": f"{label} ({unit})",
        "n_events": m.n,
        "missing": int(events[col].isna().sum()),
        f"% > thr": round(m.pct_above * 100, 1),
        "thr": threshold * scale,
        "mean": round(m.mean * scale, 3),
        "median": round(m.median * scale, 3),
        "p25": round(m.quantiles.p25 * scale, 3),
        "p75": round(m.quantiles.p75 * scale, 3),
    }
    for tail in tails:
        row[f"% > {tail}"] = round(cs_rust.mechanism_distribution(vals.tolist(), threshold=tail).pct_above * 100, 1)
    mech_rows.append(row)

    shown = vals.to_numpy(dtype=float) * scale
    lo, hi = np.quantile(shown, [0.01, 0.99])
    counts, edges = np.histogram(shown[(shown >= lo) & (shown <= hi)], bins=np.linspace(lo, hi, 38))
    centers = 0.5 * (edges[:-1] + edges[1:])
    ax.bar(centers, counts, width=(edges[1] - edges[0]) * 0.92, color=np.where(centers > threshold * scale, "#0f766e", "#b91c1c"), alpha=0.82)
    ax.axvline(threshold * scale, color="#0f172a", ls="--", lw=1.4, label=f"Threshold: {threshold * scale:g}")
    ax.axvline(m.median * scale, color="#0284c7", ls="-.", lw=1.5, label=f"Median: {m.median * scale:+.2f}")
    ax.axvline(m.mean * scale, color="#d97706", ls=":", lw=1.7, label=f"Mean: {m.mean * scale:+.2f}")
    ax.set_title(f"{label}\n(n={m.n:,}, > threshold: {m.pct_above * 100:.1f}%)")
    ax.set_xlabel(f"{unit} (p1–p99 view)")
    ax.set_ylabel("Unique Earnings Events")
    ax.legend(loc="upper right", fontsize=8.5)

print(pd.DataFrame(mech_rows).to_string(index=False))
plt.tight_layout()
plt.show()

# %% [markdown]
# ## 2. Per-Trade P&L Distribution (`option_pnl` in `$` vs. `unit_ret` in `%` on `min_capital_floor`)
#
# Showing both dollars and `%` side-by-side catches small-denominator distortions immediately
# (e.g., when tiny-debit winners inflate `%` return while larger-capital trades lose `$`).

# %%
rets = veh["unit_ret"].to_numpy(dtype=float)
pnl_usd = veh["option_pnl"].to_numpy(dtype=float)

dist = cs_rust.return_distribution(rets.tolist())
inf = cs_rust.date_clustered_inference(
    rets.tolist(),
    veh["entry_date"].tolist(),
    veh["exit_date"].tolist(),
    trial_count=TRIAL_COUNT,
    sr_variance_across_trials=SR_VARIANCE,
)

pnl_summary = pd.DataFrame(
    [
        {
            "vehicle": VEHICLE,
            "n": dist.n,
            "win%": round(dist.win_rate * 100, 1),
            "mean_win%": round(dist.mean_win * 100, 2) if dist.mean_win is not None else np.nan,
            "mean_loss%": round(dist.mean_loss * 100, 2) if dist.mean_loss is not None else np.nan,
            "payoff_ratio": round(dist.payoff_ratio, 2) if dist.payoff_ratio is not None else np.nan,
            "mean%": round(dist.mean * 100, 2),
            "median%": round(dist.median * 100, 2),
            "t_clustered": round(inf.date_clustered_t_stat, 2) if inf.date_clustered_t_stat is not None else np.nan,
            "psr": round(inf.psr_vs_zero, 2) if inf.psr_vs_zero is not None else np.nan,
            "dsr": round(inf.dsr, 2) if inf.dsr is not None else np.nan,
            "mean_$": round(float(np.mean(pnl_usd)), 2),
            "median_$": round(float(np.median(pnl_usd)), 2),
        }
    ]
)
print(pnl_summary.to_string(index=False))

fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(13, 4.4))
for ax, vals, is_usd, title in [
    (ax1, pnl_usd, True, f"{VEHICLE} — Dollar P&L per 1-Contract Trade (n={len(pnl_usd):,})"),
    (ax2, rets * 100, False, f"{VEHICLE} — Unit Return on min_capital_floor (W={dist.win_rate * 100:.1f}%)"),
]:
    lo, hi = np.quantile(vals, [0.01, 0.99])
    clipped = vals[(vals >= lo) & (vals <= hi)]
    bins = np.linspace(lo, hi, 40)
    counts, edges = np.histogram(clipped, bins=bins)
    centers = 0.5 * (edges[:-1] + edges[1:])
    ax.bar(centers, counts, width=(edges[1] - edges[0]) * 0.92, color=np.where(centers >= 0, "#0f766e", "#b91c1c"), alpha=0.82)
    ax.axvline(0.0, color="#0f172a", lw=1.2)
    m_val, med_val = float(np.mean(vals)), float(np.median(vals))
    fmt = (lambda v: f"${v:+,.0f}") if is_usd else (lambda v: f"{v:+.1f}%")
    ax.axvline(m_val, color="#d97706", lw=1.6, label=f"Mean: {fmt(m_val)}")
    ax.axvline(med_val, color="#0284c7", ls="-.", lw=1.5, label=f"Median: {fmt(med_val)}")
    ax.set_title(title)
    ax.set_xlabel(("option_pnl ($)" if is_usd else "total_pnl / min_capital_floor (%)") + " [p1–p99 view]")
    ax.set_ylabel("Trades")
    ax.xaxis.set_major_formatter(mtick.StrMethodFormatter("${x:,.0f}") if is_usd else mtick.PercentFormatter(decimals=0))
    ax.legend(loc="upper right", fontsize=8.5)

plt.tight_layout()
plt.show()

# %% [markdown]
# ## 3. What Actually Drives P&L? (Fired vs. Failed + Entry→Exit Greek Attribution)
#
# Join the event metrics onto `VEHICLE`, split trades into *fired* (mechanism happened, strict
# inequality) vs. *failed*, evaluate with `cs_rust.evaluate_hypothesis`, and inspect the mean
# Greek P&L decomposition. The first rule is the primary one (scatter + Greek split).

# %%
# (column, label, threshold, expect_above)
RULES = [
    ('realized_to_implied_move', 'move < diffusive', 1.0, False),
    ('realized_to_straddle_implied', 'move < straddle', 1.0, False),
    ('iv_change', 'ΔIV < 0', 0.0, False),
]

joined = veh.merge(
    events[["symbol", "earnings_date"] + [r[0] for r in RULES]].rename(columns={r[0]: f"event_{r[0]}" for r in RULES}),
    on=["symbol", "earnings_date"],
    how="inner",
)
print(f"{len(veh) - len(joined):,} of {len(veh):,} {VEHICLE} trades have no clean ATM straddle event row")

cond_rows, fired_means, failed_means = [], [], []
for col, label, threshold, expect_above in RULES:
    known = joined.dropna(subset=[f"event_{col}"])
    ev = cs_rust.evaluate_hypothesis(
        mechanism_values=known[f"event_{col}"].tolist(),
        returns=known["unit_ret"].tolist(),
        entry_dates=known["entry_date"].tolist(),
        exit_dates=known["exit_date"].tolist(),
        threshold=threshold,
        expect_above=expect_above,
        trial_count=TRIAL_COUNT,
        sr_variance_across_trials=SR_VARIANCE,
    )
    fired, failed = ev.payoff_when_fired, ev.payoff_when_failed
    rf = fired.mean * 100 if fired else np.nan
    rx = failed.mean * 100 if failed else np.nan
    fired_means.append(rf)
    failed_means.append(rx)
    cond_rows.append(
        {
            "rule": label,
            "fired_n": ev.fired_n,
            "failed_n": ev.failed_n,
            "fired%": round(ev.fired_rate * 100, 1),
            "ret|fired%": round(rf, 2),
            "win|fired%": round(fired.win_rate * 100, 1) if fired else np.nan,
            "ret|failed%": round(rx, 2),
            "win|failed%": round(failed.win_rate * 100, 1) if failed else np.nan,
            "spread(F-X)%": round(rf - rx, 2),
        }
    )

print(f"Conditional payoff for {VEHICLE} (n={len(joined):,}):")
print(pd.DataFrame(cond_rows).to_string(index=False))

# Mean Greek P&L attribution ($ per contract), split on the primary rule
col, label, threshold, expect_above = RULES[0]
x = joined[f"event_{col}"]
is_fired = x > threshold if expect_above else x < threshold
greek_cols = ["delta_pnl", "gamma_pnl", "theta_pnl", "vega_pnl", "unexplained_pnl", "option_pnl"]
daily_pct = 100.0 * veh["has_daily_attr"].mean()
attr_mode = "daily MTM" if daily_pct > 50 else f"entry->exit Taylor approx (has_daily_attr={daily_pct:.0f}%)"
greek_df = pd.DataFrame(
    [
        {"group": name, "n": int(sub["vega_pnl"].notna().sum()), **{c: round(float(sub[c].mean()), 2) for c in greek_cols}}
        for name, sub in [("All trades", veh), (f"Fired: {label}", joined[is_fired]), ("Failed", joined[x.notna() & ~is_fired])]
    ]
)
print(f"\nMean Greek P&L ($/contract) — {attr_mode}:")
print(greek_df.to_string(index=False))

fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(13, 4.6), gridspec_kw={"width_ratios": [1.35, 1.0]})

# Left: scatter of the primary mechanism vs return, colored by real prints vs surface/parity marks
known = joined.dropna(subset=[f"event_{col}"])
x = known[f"event_{col}"].to_numpy(dtype=float)
y = known["unit_ret"].to_numpy() * 100
ap = known["all_print"].to_numpy(dtype=bool)
x_lo, x_hi = np.quantile(x, [0.01, 0.99])
y_lo, y_hi = np.quantile(y, [0.01, 0.99])
box = (x >= x_lo) & (x <= x_hi) & (y >= y_lo) & (y <= y_hi)
ax1.scatter(x[box & ~ap], y[box & ~ap], s=16, alpha=0.4, color="#64748b", label=f"Surface/parity (n={int((~ap).sum()):,})")
ax1.scatter(x[box & ap], y[box & ap], s=22, alpha=0.75, color="#0f766e", label=f"Real prints (n={int(ap.sum()):,})")
ax1.axvline(threshold, color="#0f172a", ls="--", lw=1.3)
ax1.axhline(0.0, color="#b91c1c", ls=":", lw=1.2)
ax1.set_title(f"{VEHICLE}: {col} vs. Return (p1–p99)")
ax1.set_xlabel(col)
ax1.set_ylabel("Unit Return on min_capital_floor (%)")
ax1.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
ax1.legend(loc="upper left", fontsize=8.5)

# Right: mean return, fired vs failed, for every rule
idx = np.arange(len(RULES))
w = 0.34
b1 = ax2.bar(idx - w / 2, fired_means, width=w, color="#0f766e", alpha=0.85, label="Fired")
b2 = ax2.bar(idx + w / 2, failed_means, width=w, color="#b91c1c", alpha=0.85, label="Failed")
ax2.axhline(0.0, color="#0f172a", lw=1.1)
for bars in (b1, b2):
    ax2.bar_label(bars, fmt="%+.1f%%", fontsize=8.5, fontweight="bold")
ax2.set_xticks(idx)
ax2.set_xticklabels([r[1] for r in RULES], fontsize=8.5)
ax2.set_ylabel("Mean Unit Return (%)")
ax2.set_title(f"{VEHICLE}: Conditional Mean Return")
ax2.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
ax2.legend(loc="best", fontsize=8.5)

plt.tight_layout()
plt.show()

# %% [markdown]
# ## 4. Compare All Vehicles for This Hypothesis (+ Cost Stress & Pure-Print Check)

# %%
VEHICLES = [
    ("straddle-short", "Short ATM vol (undefined risk)"),
    ("strangle-short", "Short OTM vol (undefined risk)"),
    ("iron-butterfly-short", "Defined-risk short vol"),
    ("butterfly-call-long", "Defined-risk call butterfly"),
]

comp_rows = []
for vid, exposure in VEHICLES:
    sub = df[df["vehicle_id"] == vid]
    if sub.empty:
        continue
    r = sub["unit_ret"].to_numpy(dtype=float)
    d = cs_rust.return_distribution(r.tolist())
    inf_v = cs_rust.date_clustered_inference(
        r.tolist(),
        sub["entry_date"].tolist(),
        sub["exit_date"].tolist(),
        trial_count=TRIAL_COUNT,
        sr_variance_across_trials=SR_VARIANCE,
    )

    # Transaction-cost stress ladder via Rust
    cs_sub = sub[sub["trading_costs"].notna() & (sub["trading_costs"] >= 0) & (sub["n_legs"] > 0)]
    cs_rep = cs_rust.cost_stress_report(
        net_pnls=cs_sub["total_pnl"].astype(float).tolist(),
        trading_costs=cs_sub["trading_costs"].astype(float).tolist(),
        min_capitals=cs_sub["min_capital_floor"].astype(float).tolist(),
        n_legs=cs_sub["n_legs"].astype(int).tolist(),
        gross_entry_premiums=[float(v) if pd.notna(v) else None for v in cs_sub["gross_leg_premium_entry"]],
        gross_exit_premiums=[float(v) if pd.notna(v) else None for v in cs_sub["gross_leg_premium_exit"]],
        half_spread_pcts=[0.0, 0.01, 0.02],
        commission_per_leg_side=0.65,
    )
    rungs = {rg.label: rg.mean_return for rg in cs_rep.rungs}

    # Real-prints-only subset
    pp = sub[sub["all_print"]]
    pp_dist = cs_rust.return_distribution(pp["unit_ret"].tolist()) if not pp.empty else None
    pp_inf = (
        cs_rust.date_clustered_inference(pp["unit_ret"].tolist(), pp["entry_date"].tolist(), pp["exit_date"].tolist(), trial_count=TRIAL_COUNT, sr_variance_across_trials=SR_VARIANCE)
        if not pp.empty
        else None
    )

    comp_rows.append(
        {
            "vehicle": vid,
            "exposure": exposure,
            "n": d.n,
            "win%": round(d.win_rate * 100, 1),
            "mean%": round(d.mean * 100, 2),
            "median%": round(d.median * 100, 2),
            "mean_$": round(float(sub["option_pnl"].mean()), 2),
            "t_cl": round(inf_v.date_clustered_t_stat, 2) if inf_v.date_clustered_t_stat is not None else np.nan,
            "be_hs%": round(cs_rep.breakeven_half_spread_pct * 100, 2) if cs_rep.breakeven_half_spread_pct is not None else np.nan,
            "gross%": round(rungs.get("gross", np.nan) * 100, 2),
            "$0.65%": round(rungs.get("comm_0.65", np.nan) * 100, 2),
            "+1%hs%": round(rungs.get("comm_0.65_hs_1pct", np.nan) * 100, 2),
            "+2%hs%": round(rungs.get("comm_0.65_hs_2pct", np.nan) * 100, 2),
            "pp_n": pp_dist.n if pp_dist else 0,
            "pp_mean%": round(pp_dist.mean * 100, 2) if pp_dist else np.nan,
            "pp_t_cl": round(pp_inf.date_clustered_t_stat, 2) if (pp_inf and pp_inf.date_clustered_t_stat is not None) else np.nan,
        }
    )

comp_df = pd.DataFrame(comp_rows)
print(comp_df.to_string(index=False))

fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(13.5, 4.6))
y_pos = np.arange(len(comp_df))
h = 0.2
ax1.barh(y_pos - 1.5 * h, comp_df["gross%"], height=h, color="#0f766e", label="Gross")
ax1.barh(y_pos - 0.5 * h, comp_df["$0.65%"], height=h, color="#0284c7", label="$0.65 comm")
ax1.barh(y_pos + 0.5 * h, comp_df["+1%hs%"], height=h, color="#ea580c", label="+1% half-spread")
ax1.barh(y_pos + 1.5 * h, comp_df["+2%hs%"], height=h, color="#b91c1c", label="+2% half-spread")
ax1.axvline(0.0, color="#0f172a", lw=1.1)
ax1.set_yticks(y_pos)
ax1.set_yticklabels([f"{r.vehicle}\n(BE {r['be_hs%']:+.2f}%)" for _, r in comp_df.iterrows()], fontsize=8.5)
ax1.invert_yaxis()
ax1.xaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
ax1.set_xlabel("Mean Return on min_capital_floor (%)")
ax1.set_title("Cost-Stress Ladder & Breakeven Half-Spread")
ax1.legend(loc="lower left", fontsize=8.0)

h2 = 0.34
ax2.barh(y_pos - h2 / 2, comp_df["mean%"], height=h2, color="#64748b", label="All trades")
ax2.barh(y_pos + h2 / 2, comp_df["pp_mean%"], height=h2, color="#7c3aed", label="Real prints only (all_print)")
ax2.axvline(0.0, color="#0f172a", lw=1.1)
ax2.set_yticks(y_pos)
ax2.set_yticklabels([f"{r.vehicle}\n(PP {r.pp_n}/{r.n})" for _, r in comp_df.iterrows()], fontsize=8.5)
ax2.invert_yaxis()
ax2.xaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
ax2.set_xlabel("Mean Return on min_capital_floor (%)")
ax2.set_title("All Trades vs. Real Prints Only")
ax2.legend(loc="lower right", fontsize=8.0)

plt.tight_layout()
plt.show()

# %% [markdown]
# ## 5. Inspect Concrete Trades (Top 10 Winners & Worst 10 Losers)

# %%
inspect = veh[["symbol", "earnings_date", "spot_ret_pct", "iv_entry", "iv_exit", "iv_change", "min_capital_floor", "option_pnl", "unit_ret", "all_print"]].copy()
inspect["unit_ret_%"] = (inspect.pop("unit_ret") * 100).round(2)
inspect["iv_change_vp"] = (inspect.pop("iv_change") * 100).round(2)
for c in ("spot_ret_pct", "min_capital_floor", "option_pnl"):
    inspect[c] = inspect[c].round(2)
for c in ("iv_entry", "iv_exit"):
    inspect[c] = inspect[c].round(4)

print(f"Top 10 winners — {VEHICLE}:")
print(inspect.sort_values("unit_ret_%", ascending=False).head(10).to_string(index=False))

print(f"\nWorst 10 losers — {VEHICLE}:")
print(inspect.sort_values("unit_ret_%", ascending=True).head(10).to_string(index=False))
