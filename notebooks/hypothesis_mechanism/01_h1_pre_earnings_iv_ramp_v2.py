# %% [markdown]
# # 01 (v2) — H1: Pre-Earnings IV Ramp (`7 → 2d`)
#
# **Question:** Does implied volatility actually expand in the 5 trading days before earnings—or
# does annualized IV mostly rise mechanically because time to expiration ($T$) shrinks while the
# fixed earnings jump stays inside the option? And does any pre-earnings vol vehicle make money
# after theta and bid-ask spreads?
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
VEHICLE = "straddle-long"      # pure long-vol default; try "strangle-long", "calendar-call", "calendar-put", "calendar-straddle"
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

DATA_PATH = NOTEBOOK_DIR / "output" / UNIVERSE / "pre_earnings_matrix.parquet"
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
entry_dt = pd.to_datetime(df["entry_time"], format="ISO8601", utc=True).dt.tz_convert("America/New_York").dt.normalize().dt.tz_localize(None)
exit_dt = pd.to_datetime(df["exit_time"], format="ISO8601", utc=True).dt.tz_convert("America/New_York").dt.normalize().dt.tz_localize(None)
front_exp = pd.to_datetime(df["front_expiry"], errors="coerce")

df["entry_date"] = entry_dt.dt.strftime("%Y-%m-%d")
df["exit_date"] = exit_dt.dt.strftime("%Y-%m-%d")
df["t_entry_yr"] = (front_exp - entry_dt).dt.days / 365.0
df["t_exit_yr"] = (front_exp - exit_dt).dt.days / 365.0

# Remaining 1-sigma implied fractional move: sigma * sqrt(T).
# Unlike annualized IV alone, sigma * sqrt(T) does NOT rise mechanically just because T shrinks.
valid_t = (df["t_entry_yr"] > 0) & (df["t_exit_yr"] > 0)
df["imp_move_entry"] = np.where(valid_t, df["iv_entry"] * np.sqrt(df["t_entry_yr"].clip(lower=0)), np.nan)
df["imp_move_exit"] = np.where(valid_t, df["iv_exit"] * np.sqrt(df["t_exit_yr"].clip(lower=0)), np.nan)
df["delta_imp_move"] = df["imp_move_exit"] - df["imp_move_entry"]

# Cross-trial Sharpe variance across all vehicles in this parquet (for Rust DSR multiple-testing check)
trial_sharpes = [
    cs_rust.py_return_distribution(g["unit_ret"].dropna().tolist()).per_trade_sharpe
    for _, g in df.groupby("vehicle_id")
    if g["unit_ret"].notna().any()
]
TRIAL_COUNT = len(trial_sharpes)
SR_VARIANCE = cs_rust.py_cross_trial_sr_variance(trial_sharpes)

veh = df[df["vehicle_id"] == VEHICLE].copy()

print(f"Loaded {len(trades_all):,} rows -> {len(df):,} after filters ({df['earnings_date'].min()} to {df['earnings_date'].max()})")
print(f"Active filters: MIN_CAPITAL={MIN_CAPITAL}, DROP_STATIC_ARB={DROP_STATIC_ARB}, REAL_PRINTS_ONLY={REAL_PRINTS_ONLY}")
print(f"Focus vehicle: '{VEHICLE}' (n={len(veh):,}, pure-print={int(veh['all_print'].sum()):,}) | trials={TRIAL_COUNT}\n")
print(filter_summary.to_string(index=False))

# %% [markdown]
# ## 1. Mechanism: Annualized `ΔIV` vs. Remaining Implied Move `Δ(σ√T)`
#
# For a fixed-expiry option spanning earnings, total variance is roughly
# $\sigma^2 T = \sigma_{\text{diff}}^2 T + \sigma_{\text{event}}^2$.
# As $T$ shrinks from `7d → 2d` before earnings, annualized IV ($\sigma$) rises mechanically
# even when total priced risk doesn't change.
#
# Below we use front-expiry ATM `straddle-long` (one row per `(symbol, earnings_date)`) to compare:
# 1. **Raw `ΔIV = iv_exit - iv_entry`** (vol points) — mixes true vol expansion with shrinking $T$.
# 2. **Remaining implied move `Δ(σ√T)`** (% of spot) — strips out the $1/\sqrt{T}$ calendar effect.
#    For long vol to profit from IV alone without a spot move, $\sigma\sqrt{T}$ must actually rise.

# %%
events = (
    df[df["vehicle_id"] == "straddle-long"]
    .dropna(subset=["iv_change", "delta_imp_move"])
    .drop_duplicates(subset=["symbol", "earnings_date"])
    .copy()
)

iv_chg = events["iv_change"].to_numpy(dtype=float)
dim_chg = events["delta_imp_move"].to_numpy(dtype=float)

m_iv = cs_rust.py_mechanism_distribution(iv_chg.tolist(), threshold=0.0)
m_dim = cs_rust.py_mechanism_distribution(dim_chg.tolist(), threshold=0.0)

mech_table = pd.DataFrame(
    [
        {
            "metric": "Raw ΔIV (iv_exit - iv_entry, vp)",
            "n_events": m_iv.n,
            "% > 0": round(m_iv.pct_above * 100, 1),
            "mean": round(m_iv.mean * 100, 2),
            "median": round(m_iv.median * 100, 2),
            "p25": round(m_iv.quantiles.p25 * 100, 2),
            "p75": round(m_iv.quantiles.p75 * 100, 2),
        },
        {
            "metric": "Implied move Δ(σ√T) (% of spot)",
            "n_events": m_dim.n,
            "% > 0": round(m_dim.pct_above * 100, 1),
            "mean": round(m_dim.mean * 100, 2),
            "median": round(m_dim.median * 100, 2),
            "p25": round(m_dim.quantiles.p25 * 100, 2),
            "p75": round(m_dim.quantiles.p75 * 100, 2),
        },
    ]
)
print(mech_table.to_string(index=False))

fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(13, 4.4))
for ax, vals, dist, title, xlabel in [
    (ax1, iv_chg * 100, m_iv, "Raw Annualized ΔIV (rises mechanically as T shrinks)", "iv_exit - iv_entry (vol pts)"),
    (ax2, dim_chg * 100, m_dim, "Remaining Implied Move Δ(σ√T) (net of time decay)", "σ_exit√T_exit - σ_entry√T_entry (% of spot)"),
]:
    lo, hi = np.quantile(vals, [0.01, 0.99])
    clipped = vals[(vals >= lo) & (vals <= hi)]
    bins = np.linspace(lo, hi, 38)
    counts, edges = np.histogram(clipped, bins=bins)
    centers = 0.5 * (edges[:-1] + edges[1:])
    ax.bar(centers, counts, width=(edges[1] - edges[0]) * 0.92, color=np.where(centers > 0, "#0f766e", "#b91c1c"), alpha=0.82)
    ax.axvline(0.0, color="#0f172a", ls="--", lw=1.4, label="0")
    ax.axvline(dist.median * 100, color="#0284c7", ls="-.", lw=1.5, label=f"Median: {dist.median * 100:+.2f}")
    ax.axvline(dist.mean * 100, color="#d97706", ls=":", lw=1.7, label=f"Mean: {dist.mean * 100:+.2f}")
    ax.set_title(f"{title}\n(n={dist.n:,}, >0: {dist.pct_above * 100:.1f}%)")
    ax.set_xlabel(f"{xlabel} (p1–p99 view)")
    ax.set_ylabel("Unique Earnings Events")
    ax.legend(loc="upper right", fontsize=8.5)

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

dist = cs_rust.py_return_distribution(rets.tolist())
inf = cs_rust.py_date_clustered_inference(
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
# ## 3. What Actually Drives P&L? (`ΔIV` vs. `Δ(σ√T)` + Entry→Exit Greek Attribution)
#
# We join the front-expiry ATM event metrics (`iv_change` and `delta_imp_move`) onto `VEHICLE`,
# evaluate Fired (`> 0`) vs. Failed (`<= 0`) with `cs_rust.py_evaluate_hypothesis`, and inspect
# the mean Greek P&L decomposition (`delta`, `gamma`, `theta`, `vega`, `unexplained`).

# %%
joined = veh.merge(
    events[["symbol", "earnings_date", "iv_change", "delta_imp_move"]].rename(
        columns={"iv_change": "event_iv_change", "delta_imp_move": "event_delta_imp_move"}
    ),
    on=["symbol", "earnings_date"],
    how="inner",
)

cond_rows = []
evals = {}
for col, label in [
    ("event_iv_change", "Raw ΔIV > 0"),
    ("event_delta_imp_move", "Implied move Δ(σ√T) > 0"),
]:
    ev = cs_rust.py_evaluate_hypothesis(
        mechanism_values=joined[col].tolist(),
        returns=joined["unit_ret"].tolist(),
        entry_dates=joined["entry_date"].tolist(),
        exit_dates=joined["exit_date"].tolist(),
        threshold=0.0,
        expect_above=True,
        trial_count=TRIAL_COUNT,
        sr_variance_across_trials=SR_VARIANCE,
    )
    evals[col] = ev
    rf = ev.payoff_when_fired.mean * 100 if ev.payoff_when_fired else np.nan
    rx = ev.payoff_when_failed.mean * 100 if ev.payoff_when_failed else np.nan
    wf = ev.payoff_when_fired.win_rate * 100 if ev.payoff_when_fired else np.nan
    wx = ev.payoff_when_failed.win_rate * 100 if ev.payoff_when_failed else np.nan
    cond_rows.append(
        {
            "rule": label,
            "fired_n": ev.fired_n,
            "failed_n": ev.failed_n,
            "fired%": round(ev.fired_rate * 100, 1),
            "ret|fired%": round(rf, 2),
            "win|fired%": round(wf, 1),
            "ret|failed%": round(rx, 2),
            "win|failed%": round(wx, 1),
            "spread(F-X)%": round(rf - rx, 2),
        }
    )

print(f"Conditional payoff for {VEHICLE} (n={len(joined):,}):")
print(pd.DataFrame(cond_rows).to_string(index=False))

# Mean Greek P&L attribution ($ per contract)
greek_cols = ["delta_pnl", "gamma_pnl", "theta_pnl", "vega_pnl", "unexplained_pnl", "option_pnl"]
daily_pct = 100.0 * veh["has_daily_attr"].mean()
attr_mode = "daily MTM" if daily_pct > 50 else "entry->exit Taylor approx (has_daily_attr=0%)"
greek_df = pd.DataFrame(
    [
        {
            "group": "All trades",
            "n": int(veh["vega_pnl"].notna().sum()),
            **{c: round(float(veh[c].mean()), 2) for c in greek_cols},
        },
        {
            "group": "Δ(σ√T) > 0",
            "n": int(joined.loc[joined["event_delta_imp_move"] > 0, "vega_pnl"].notna().sum()),
            **{c: round(float(joined.loc[joined["event_delta_imp_move"] > 0, c].mean()), 2) for c in greek_cols},
        },
        {
            "group": "Δ(σ√T) <= 0",
            "n": int(joined.loc[joined["event_delta_imp_move"] <= 0, "vega_pnl"].notna().sum()),
            **{c: round(float(joined.loc[joined["event_delta_imp_move"] <= 0, c].mean()), 2) for c in greek_cols},
        },
    ]
)
print(f"\nMean Greek P&L ($/contract) — {attr_mode}:")
print(greek_df.to_string(index=False))

fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(13, 4.6), gridspec_kw={"width_ratios": [1.35, 1.0]})

# Left: scatter of Δ(σ√T) vs return, colored by real prints vs surface/parity marks
x = joined["event_delta_imp_move"].to_numpy() * 100
y = joined["unit_ret"].to_numpy() * 100
ap = joined["all_print"].to_numpy(dtype=bool)
x_lo, x_hi = np.quantile(x, [0.01, 0.99])
y_lo, y_hi = np.quantile(y, [0.01, 0.99])
box = (x >= x_lo) & (x <= x_hi) & (y >= y_lo) & (y <= y_hi)

ax1.scatter(x[box & ~ap], y[box & ~ap], s=16, alpha=0.4, color="#64748b", label=f"Surface/parity (n={int((~ap).sum()):,})")
ax1.scatter(x[box & ap], y[box & ap], s=22, alpha=0.75, color="#0f766e", label=f"Real prints (n={int(ap.sum()):,})")
ax1.axvline(0.0, color="#0f172a", ls="--", lw=1.3)
ax1.axhline(0.0, color="#b91c1c", ls=":", lw=1.2)
ax1.set_title(f"{VEHICLE}: Remaining Implied Move Δ(σ√T) vs. Return (p1–p99)")
ax1.set_xlabel("Δ(σ√T) (% of spot)")
ax1.set_ylabel("Unit Return on min_capital_floor (%)")
ax1.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
ax1.legend(loc="upper left", fontsize=8.5)

# Right: side-by-side Fired vs Failed for both ΔIV and Δ(σ√T)
labels = ["Raw ΔIV > 0", "Δ(σ√T) > 0"]
fired_vals = [evals["event_iv_change"].payoff_when_fired.mean * 100, evals["event_delta_imp_move"].payoff_when_fired.mean * 100]
failed_vals = [evals["event_iv_change"].payoff_when_failed.mean * 100, evals["event_delta_imp_move"].payoff_when_failed.mean * 100]
idx = np.arange(len(labels))
w = 0.34
b1 = ax2.bar(idx - w / 2, fired_vals, width=w, color="#0f766e", alpha=0.85, label="Fired (> 0)")
b2 = ax2.bar(idx + w / 2, failed_vals, width=w, color="#b91c1c", alpha=0.85, label="Failed (<= 0)")
ax2.axhline(0.0, color="#0f172a", lw=1.1)
for bars in (b1, b2):
    for bar in bars:
        v = bar.get_height()
        ax2.text(bar.get_x() + bar.get_width() / 2, v + (1.2 if v >= 0 else -1.5), f"{v:+.1f}%", ha="center", va="bottom" if v >= 0 else "top", fontsize=8.5, fontweight="bold")
ax2.set_xticks(idx)
ax2.set_xticklabels(labels)
ax2.set_ylabel("Mean Unit Return (%)")
ax2.set_title(f"{VEHICLE}: Conditional Mean Return")
ax2.yaxis.set_major_formatter(mtick.PercentFormatter(decimals=0))
ax2.legend(loc="best", fontsize=8.5)

plt.tight_layout()
plt.show()

# %% [markdown]
# ## 4. Compare All Pre-Earnings Vol Vehicles (+ Cost Stress & Pure-Print Check)
#
# Note on vehicle exposure:
# - **`straddle-long` / `strangle-long`**: actually **long** front-expiry IV (+ gamma, - theta).
# - **`calendar-call` / `calendar-put` / `calendar-straddle`**: **short front expiry / long back expiry** —
#   when front IV ramps harder than back IV, a *long* calendar loses on the short front leg.
#   (`calendar-call-short`, which is long front / short back, is not in this parquet yet.)

# %%
VEHICLES = [
    ("straddle-long", "Long front IV + gamma, -theta"),
    ("strangle-long", "Long OTM front IV + gamma, -theta"),
    ("calendar-call", "Short front IV / long back IV (inverted)"),
    ("calendar-put", "Short front IV / long back IV (inverted)"),
    ("calendar-straddle", "Short front IV / long back IV (inverted)"),
]

comp_rows = []
for vid, exposure in VEHICLES:
    sub = df[df["vehicle_id"] == vid]
    if sub.empty:
        continue
    r = sub["unit_ret"].to_numpy(dtype=float)
    d = cs_rust.py_return_distribution(r.tolist())
    inf_v = cs_rust.py_date_clustered_inference(
        r.tolist(),
        sub["entry_date"].tolist(),
        sub["exit_date"].tolist(),
        trial_count=TRIAL_COUNT,
        sr_variance_across_trials=SR_VARIANCE,
    )

    # Transaction-cost stress ladder via Rust
    cs_sub = sub[sub["trading_costs"].notna() & (sub["trading_costs"] >= 0) & (sub["n_legs"] > 0)]
    cs_rep = cs_rust.py_cost_stress_report(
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
    pp_dist = cs_rust.py_return_distribution(pp["unit_ret"].tolist()) if not pp.empty else None
    pp_inf = (
        cs_rust.py_date_clustered_inference(pp["unit_ret"].tolist(), pp["entry_date"].tolist(), pp["exit_date"].tolist(), trial_count=TRIAL_COUNT, sr_variance_across_trials=SR_VARIANCE)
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
cols = [
    "symbol",
    "earnings_date",
    "spot_ret_pct",
    "iv_entry",
    "iv_exit",
    "iv_change",
    "delta_imp_move",
    "min_capital_floor",
    "option_pnl",
    "unit_ret",
    "all_print",
]
inspect = veh[cols].copy()
inspect["unit_ret_%"] = (inspect.pop("unit_ret") * 100).round(2)
inspect["iv_change_vp"] = (inspect.pop("iv_change") * 100).round(2)
inspect["delta_imp_move_%"] = (inspect.pop("delta_imp_move") * 100).round(2)
for c in ("spot_ret_pct", "min_capital_floor", "option_pnl"):
    inspect[c] = inspect[c].round(2)
for c in ("iv_entry", "iv_exit"):
    inspect[c] = inspect[c].round(4)

print(f"Top 10 winners — {VEHICLE}:")
print(inspect.sort_values("unit_ret_%", ascending=False).head(10).to_string(index=False))

print(f"\nWorst 10 losers — {VEHICLE}:")
print(inspect.sort_values("unit_ret_%", ascending=True).head(10).to_string(index=False))
