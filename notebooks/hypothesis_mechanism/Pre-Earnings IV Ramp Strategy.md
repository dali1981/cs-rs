## User

[@01_h1_pre_earnings_iv_ramp_v2.py](file:///Users/mohamedali/worktrees/cs-rs/lilac-knoll/cs-rs/notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py) I think we are very close to a winning strategy. The 1% half spread that eats everything is a bit unfortunate, and the other spread would be more than 1%. I have no idea how to determine that. I don't know if QuantConnect has such data. I don't think they would have the bid spread. However, this strategy is very close to being profitable. Do you agree? What ways to investigate?

## Assistant

<thinking>
I'm going to open the notebook first so I can see what's actually in it.

</thinking>

**Tool Call: wc -l notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py; ls notebooks/hypothesis_mechanism/; grep -n "spread\|half_spread\|bps\|cost" notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py | head -80**
Status: Completed

Command exited with code 0.

Command output:
510 notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py
01_h1_pre_earnings_iv_ramp.py 05_h5_cross_earnings_calendar_crush.py
01_h1_pre_earnings_iv_ramp_v2.py 06_h6_earnings_directional_drift.py
02_h2_pre_earnings_calm_drift.py **pycache**
03_h3_cross_earnings_iv_crush.py hypothesis_mechanism_lib.py
04_h4_cross_earnings_big_jumps.py output
7:# after theta and bid-ask spreads?
11:# conditional fired-vs-failed splits, and transaction-cost stress.
293: "spread(F-X)%": round(rf - rx, 2),
402: # Transaction-cost stress ladder via Rust
403: cs_sub = sub[sub["trading_costs"].notna() & (sub["trading_costs"] >= 0) & (sub["n_legs"] > 0)]
404: cs_rep = cs_rust.py_cost_stress_report(
406: trading_costs=cs_sub["trading_costs"].astype(float).tolist(),
411: half_spread_pcts=[0.0, 0.01, 0.02],
435: "be_hs%": round(cs_rep.breakeven_half_spread_pct * 100, 2) if cs_rep.breakeven_half_spread_pct is not None else np.nan,
454:ax1.barh(y_pos + 0.5 * h, comp_df["+1%hs%"], height=h, color="#ea580c", label="+1% half-spread")
455:ax1.barh(y_pos + 1.5 * h, comp_df["+2%hs%"], height=h, color="#b91c1c", label="+2% half-spread")

**Tool Call: File notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py**
Status: Completed

Showing lines 30-510 of 510
"axes.spines.top": False,
"axes.spines.right": False,
}
)

# --- Config ---------------------------------------------------------------

UNIVERSE = "unfiltered" # "unfiltered" (all FY2025 earnings) or "largecap-10b"
VEHICLE = "straddle-long" # pure long-vol default; try "strangle-long", "calendar-call", "calendar-put", "calendar-straddle"
MIN_CAPITAL = 50.0 # drop tiny <$50 debits whose % returns blow up; set None to keep all
DROP_STATIC_ARB = True # drop rows with broken option marks violating static arbitrage
REAL_PRINTS_ONLY = False # True = keep only trades where every leg traded on a real print

# --- Load Parquet ---------------------------------------------------------

NOTEBOOK_DIR = (
Path(**file**).resolve().parent
if "**file**" in globals()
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

df["unit_ret"] = df["total_pnl"] / df["min_capital_floor"] # fractional return on minimum capital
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

# For long vol to profit from IV alone without a spot move, $\sigma\sqrt{T}$ must actually rise.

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

# when front IV ramps harder than back IV, a _long_ calendar loses on the short front leg.

# (`calendar-call-short`, which is long front / short back, is not in this parquet yet.)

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

## Assistant

<thinking>
I need real results here, so I'll check whether there's already an executed output, or else run the notebook. Since the notebook comes first, I'm looking in the output directory for an executed .ipynb version.

</thinking>

**Tool Call: ls -la notebooks/hypothesis_mechanism/output notebooks/hypothesis_mechanism/output/_; ls notebooks/hypothesis_mechanism/_.ipynb notebooks/\*.ipynb 2>/dev/null; ls .venv/bin/python 2>/dev/null**
Status: Completed

Command exited with code 1.

There were sandbox errors that may or may not be related to the failure. If you think the failure is because of running in the sandbox, you can run the command again with `BypassSandbox` set to true to request explicit user permission.

Command output:
notebooks/hypothesis_mechanism/output:
total 0
drwxr-xr-x@ 6 mohamedali staff 192 Dec 23 17:42 .
drwxr-xr-x@ 12 mohamedali staff 384 Dec 23 18:15 ..
drwxr-xr-x@ 41 mohamedali staff 1312 Dec 23 17:50 figures
drwxr-xr-x@ 18 mohamedali staff 576 Dec 23 17:40 largecap-10b
drwxr-xr-x@ 5 mohamedali staff 160 Dec 23 17:42 tables
drwxr-xr-x@ 16 mohamedali staff 512 Dec 23 17:40 unfiltered

notebooks/hypothesis_mechanism/output/figures:
total 14440
drwxr-xr-x@ 41 mohamedali staff 1312 Dec 23 17:50 .
drwxr-xr-x@ 6 mohamedali staff 192 Dec 23 17:42 ..
-rw-r--r--@ 1 mohamedali staff 184271 Dec 23 17:42 h1_pre_largecap10b.png
-rw-r--r--@ 1 mohamedali staff 178998 Dec 23 17:42 h1_pre_unfiltered.png
-rw-r--r--@ 1 mohamedali staff 127896 Dec 23 17:59 h1_pre_unfiltered_calendar-call_pnl.png
-rw-r--r--@ 1 mohamedali staff 275099 Dec 23 17:59 h1_pre_unfiltered_calendar-call_scatter.png
-rw-r--r--@ 1 mohamedali staff 154702 Dec 23 17:59 h1_pre_unfiltered_compare.png
-rw-r--r--@ 1 mohamedali staff 145707 Dec 23 17:59 h1_pre_unfiltered_mechanism.png
-rw-r--r--@ 1 mohamedali staff 169005 Dec 23 17:42 h2_pre_largecap10b.png
-rw-r--r--@ 1 mohamedali staff 169110 Dec 23 17:42 h2_pre_unfiltered.png
-rw-r--r--@ 1 mohamedali staff 135021 Dec 23 17:51 h2_pre_unfiltered_compare.png
-rw-r--r--@ 1 mohamedali staff 143252 Dec 23 17:51 h2_pre_unfiltered_mechanism.png
-rw-r--r--@ 1 mohamedali staff 125849 Dec 23 17:51 h2_pre_unfiltered_strangle-short_pnl.png
-rw-r--r--@ 1 mohamedali staff 210528 Dec 23 17:51 h2_pre_unfiltered_strangle-short_scatter.png
-rw-r--r--@ 1 mohamedali staff 175917 Dec 23 17:42 h3_cross_largecap10b.png
-rw-r--r--@ 1 mohamedali staff 176223 Dec 23 17:42 h3_cross_unfiltered.png
-rw-r--r--@ 1 mohamedali staff 141828 Dec 23 17:51 h3_cross_unfiltered_compare.png
-rw-r--r--@ 1 mohamedali staff 141107 Dec 23 17:51 h3_cross_unfiltered_mechanism.png
-rw-r--r--@ 1 mohamedali staff 131020 Dec 23 17:51 h3_cross_unfiltered_straddle-short_pnl.png
-rw-r--r--@ 1 mohamedali staff 313117 Dec 23 17:51 h3_cross_unfiltered_straddle-short_scatter.png
-rw-r--r--@ 1 mohamedali staff 157791 Dec 23 17:42 h4_cross_largecap10b.png
-rw-r--r--@ 1 mohamedali staff 157490 Dec 23 17:42 h4_cross_unfiltered.png
-rw-r--r--@ 1 mohamedali staff 99050 Dec 23 17:51 h4_cross_unfiltered_compare.png
-rw-r--r--@ 1 mohamedali staff 138892 Dec 23 17:51 h4_cross_unfiltered_mechanism.png
-rw-r--r--@ 1 mohamedali staff 133845 Dec 23 17:51 h4_cross_unfiltered_straddle-long_pnl.png
-rw-r--r--@ 1 mohamedali staff 317334 Dec 23 17:51 h4_cross_unfiltered_straddle-long_scatter.png
-rw-r--r--@ 1 mohamedali staff 174631 Dec 23 17:42 h5_cross_largecap10b.png
-rw-r--r--@ 1 mohamedali staff 177655 Dec 23 17:42 h5_cross_unfiltered.png
-rw-r--r--@ 1 mohamedali staff 129656 Dec 23 17:51 h5_cross_unfiltered_calendar-call_pnl.png
-rw-r--r--@ 1 mohamedali staff 312394 Dec 23 17:51 h5_cross_unfiltered_calendar-call_scatter.png
-rw-r--r--@ 1 mohamedali staff 115879 Dec 23 17:51 h5_cross_unfiltered_compare.png
-rw-r--r--@ 1 mohamedali staff 142618 Dec 23 17:51 h5_cross_unfiltered_mechanism.png
-rw-r--r--@ 1 mohamedali staff 159402 Dec 23 17:42 h6_cross_largecap10b.png
-rw-r--r--@ 1 mohamedali staff 161164 Dec 23 17:42 h6_cross_unfiltered.png
-rw-r--r--@ 1 mohamedali staff 102183 Dec 23 17:51 h6_cross_unfiltered_compare.png
-rw-r--r--@ 1 mohamedali staff 78159 Dec 23 17:51 h6_cross_unfiltered_mechanism.png
-rw-r--r--@ 1 mohamedali staff 125191 Dec 23 17:51 h6_cross_unfiltered_vertical-call-long_pnl.png
-rw-r--r--@ 1 mohamedali staff 233470 Dec 23 17:51 h6_cross_unfiltered_vertical-call-long_scatter.png
-rw-r--r--@ 1 mohamedali staff 160990 Dec 23 17:42 h6_pre_largecap10b.png
-rw-r--r--@ 1 mohamedali staff 154645 Dec 23 17:42 h6_pre_unfiltered.png
-rw-r--r--@ 1 mohamedali staff 254535 Dec 23 17:42 universe_comparison_unfiltered_vs_10b.png

notebooks/hypothesis_mechanism/output/largecap-10b:
total 54272
drwxr-xr-x@ 18 mohamedali staff 576 Dec 23 17:40 .
drwxr-xr-x@ 6 mohamedali staff 192 Dec 23 17:42 ..
-rw-r--r--@ 1 mohamedali staff 672170 Dec 23 17:40 cross_earnings_daily_marks.parquet
-rw-r--r--@ 1 mohamedali staff 8172556 Dec 23 17:40 cross_earnings_drops.json
-rw-r--r--@ 1 mohamedali staff 2776535 Dec 23 17:40 cross_earnings_matrix.parquet
-rw-r--r--@ 1 mohamedali staff 22687 Dec 23 17:40 cross_eval.parquet
-rw-r--r--@ 1 mohamedali staff 7157 Dec 23 17:40 cross_eval.txt
-rw-r--r--@ 1 mohamedali staff 41716 Dec 23 17:40 cross_eval_calendar_series.parquet
-rw-r--r--@ 1 mohamedali staff 6185 Dec 23 17:40 cross_eval_cost_ladder.parquet
-rw-r--r--@ 1 mohamedali staff 791157 Dec 23 17:40 cross_matrix.log
-rw-r--r--@ 1 mohamedali staff 1053295 Dec 23 17:40 pre_earnings_daily_marks.parquet
-rw-r--r--@ 1 mohamedali staff 9174749 Dec 23 17:40 pre_earnings_drops.json
-rw-r--r--@ 1 mohamedali staff 2098573 Dec 23 17:40 pre_earnings_matrix.parquet
-rw-r--r--@ 1 mohamedali staff 22695 Dec 23 17:40 pre_eval.parquet
-rw-r--r--@ 1 mohamedali staff 7133 Dec 23 17:40 pre_eval.txt
-rw-r--r--@ 1 mohamedali staff 44093 Dec 23 17:40 pre_eval_calendar_series.parquet
-rw-r--r--@ 1 mohamedali staff 6158 Dec 23 17:40 pre_eval_cost_ladder.parquet
-rw-r--r--@ 1 mohamedali staff 2857282 Dec 23 17:40 pre_matrix.log

notebooks/hypothesis_mechanism/output/tables:
total 56
drwxr-xr-x@ 5 mohamedali staff 160 Dec 23 17:42 .
drwxr-xr-x@ 6 mohamedali staff 192 Dec 23 17:42 ..
-rw-r--r--@ 1 mohamedali staff 9807 Dec 23 17:42 summary_facts_largecap_10b.csv
-rw-r--r--@ 1 mohamedali staff 9919 Dec 23 17:42 summary_facts_unfiltered.csv
-rw-r--r--@ 1 mohamedali staff 2577 Dec 23 17:42 universe_comparison_unfiltered_vs_10b.csv

notebooks/hypothesis_mechanism/output/unfiltered:
total 266600
drwxr-xr-x@ 16 mohamedali staff 512 Dec 23 17:40 .
drwxr-xr-x@ 6 mohamedali staff 192 Dec 23 17:42 ..
-rw-r--r--@ 1 mohamedali staff 1045548 Dec 23 17:40 cross_earnings_daily_marks.parquet
-rw-r--r--@ 1 mohamedali staff 62279977 Dec 23 17:40 cross_earnings_drops.json
-rw-r--r--@ 1 mohamedali staff 4199737 Dec 23 17:40 cross_earnings_matrix.parquet
-rw-r--r--@ 1 mohamedali staff 22687 Dec 23 17:40 cross_eval.parquet
-rw-r--r--@ 1 mohamedali staff 7161 Dec 23 17:40 cross_eval.txt
-rw-r--r--@ 1 mohamedali staff 43687 Dec 23 17:40 cross_eval_calendar_series.parquet
-rw-r--r--@ 1 mohamedali staff 6190 Dec 23 17:40 cross_eval_cost_ladder.parquet
-rw-r--r--@ 1 mohamedali staff 1532540 Dec 23 17:40 pre_earnings_daily_marks.parquet
-rw-r--r--@ 1 mohamedali staff 64155080 Dec 23 17:40 pre_earnings_drops.json
-rw-r--r--@ 1 mohamedali staff 3096194 Dec 23 17:40 pre_earnings_matrix.parquet
-rw-r--r--@ 1 mohamedali staff 22648 Dec 23 17:40 pre_eval.parquet
-rw-r--r--@ 1 mohamedali staff 7131 Dec 23 17:40 pre_eval.txt
-rw-r--r--@ 1 mohamedali staff 45159 Dec 23 17:40 pre_eval_calendar_series.parquet
-rw-r--r--@ 1 mohamedali staff 6167 Dec 23 17:40 pre_eval_cost_ladder.parquet
zsh:1: no matches found: notebooks/hypothesis_mechanism/*.ipynb

## Assistant

<thinking>
I'll run the notebook to get the results, so first I need to work out how to execute it. I'll check for a Python environment with cs_rust, trying `uv run python` or a nearby venv. Since it's a percent-format notebook, running the .py script with MPLBACKEND=Agg counts as running the notebook, which is fine.

</thinking>

**Tool Call: ls -d .venv ../.venv 2>/dev/null; which python python3 uv; cat notebooks/hypothesis_mechanism/output/unfiltered/pre_eval.txt | head -120**
Status: Completed

Command exited with code 0.

Command output:
python not found
/opt/homebrew/bin/python3
/Users/mohamedali/.local/bin/uv
Calendar Spread Backtest - Rust Edition

Stage 1 Pure Signal Report:
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| Vehicle | N | Clean | Fill% | Mean% | Median% | Win% | MeanWin% | MeanLoss% | Payoff | SR(tr) | t(cl) | PSR | Mode | BE hs% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| butterfly-call-long | 509 | 381 | 2.8% | -1.14% | -4.40% | 45.4% | 37.90% | -33.61% | 1.13 | -0.02 | -0.36 | 0.41 | daily_mtm | -0.15% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| calendar-call | 1790 | 982 | 9.7% | 5.56% | -6.72% | 43.3% | 58.75% | -35.08% | 1.67 | 0.08 | 2.62 | 0.88 | daily_mtm | 0.16% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| calendar-put | 1554 | 917 | 8.4% | 9.28% | -15.12% | 38.1% | 95.67% | -43.79% | 2.18 | 0.07 | 2.33 | 0.89 | daily_mtm | 0.37% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| calendar-straddle | 1611 | 1184 | 8.7% | 6.03% | -10.44% | 42.8% | 63.85% | -37.27% | 1.71 | 0.08 | 2.64 | 0.88 | daily_mtm | 0.12% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| iron-butterfly-short | 656 | 462 | 3.5% | 0.97% | -0.64% | 49.4% | 32.81% | -30.04% | 1.09 | 0.02 | 0.38 | 0.60 | daily_mtm | -0.12% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| straddle-long | 2689 | 2596 | 14.5% | 0.32% | -4.42% | 41.7% | 24.67% | -17.11% | 1.44 | 0.01 | 0.42 | 0.55 | daily_mtm | -0.30% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| straddle-short | 2689 | 2689 | 14.5% | 0.19% | 1.44% | 58.3% | 6.54% | -8.70% | 0.75 | 0.01 | 0.65 | 0.58 | daily_mtm | -0.36% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| strangle-long | 660 | 631 | 3.6% | -1.80% | -11.34% | 34.9% | 45.04% | -26.94% | 1.67 | -0.03 | -0.74 | 0.36 | daily_mtm | -1.42% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| strangle-short | 660 | 660 | 3.6% | 0.55% | 2.37% | 65.5% | 6.77% | -11.28% | 0.60 | 0.04 | 0.85 | 0.67 | daily_mtm | 0.49% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| vertical-call-long | 1033 | 759 | 5.6% | 0.38% | -7.81% | 44.9% | 52.15% | -41.95% | 1.24 | 0.01 | 0.13 | 0.53 | daily_mtm | -0.16% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| vertical-put-long | 916 | 700 | 4.9% | 2.86% | -6.38% | 44.1% | 55.84% | -39.30% | 1.42 | 0.04 | 0.91 | 0.72 | daily_mtm | 0.14% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+

Cost Sensitivity Ladder:
butterfly-call-long
gross n=381 mean=-1.14% sr=-0.02
comm_0.65 n=381 mean=-4.34% sr=-0.08
comm_0.65_hs_1pct n=381 mean=-32.98% sr=-0.63
comm_0.65_hs_2pct n=381 mean=-61.63% sr=-0.96
comm_0.65_hs_5pct n=381 mean=-147.56% sr=-1.12
calendar-call
gross n=982 mean=5.56% sr=0.08
comm_0.65 n=982 mean=3.33% sr=0.05
comm_0.65_hs_1pct n=982 mean=-17.14% sr=-0.27
comm_0.65_hs_2pct n=982 mean=-37.61% sr=-0.59
comm_0.65_hs_5pct n=982 mean=-99.02% sr=-1.04
calendar-put
gross n=917 mean=9.28% sr=0.07
comm_0.65 n=917 mean=7.10% sr=0.06
comm_0.65_hs_1pct n=917 mean=-12.10% sr=-0.10
comm_0.65_hs_2pct n=917 mean=-31.30% sr=-0.26
comm_0.65_hs_5pct n=917 mean=-88.89% sr=-0.68
calendar-straddle
gross n=1184 mean=6.03% sr=0.08
comm_0.65 n=1184 mean=2.62% sr=0.03
comm_0.65_hs_1pct n=1184 mean=-19.22% sr=-0.26
comm_0.65_hs_2pct n=1184 mean=-41.06% sr=-0.57
comm_0.65_hs_5pct n=1184 mean=-106.58% sr=-1.09
iron-butterfly-short
gross n=462 mean=0.97% sr=0.02
comm_0.65 n=462 mean=-2.37% sr=-0.05
comm_0.65_hs_1pct n=462 mean=-22.18% sr=-0.46
comm_0.65_hs_2pct n=462 mean=-42.00% sr=-0.75
comm_0.65_hs_5pct n=462 mean=-101.44% sr=-1.04
straddle-long
gross n=2596 mean=0.32% sr=0.01
comm_0.65 n=2596 mean=-0.59% sr=-0.02
comm_0.65_hs_1pct n=2596 mean=-2.60% sr=-0.07
comm_0.65_hs_2pct n=2596 mean=-4.60% sr=-0.13
comm_0.65_hs_5pct n=2596 mean=-10.61% sr=-0.32
straddle-short
gross n=2689 mean=0.19% sr=0.01
comm_0.65 n=2689 mean=-0.26% sr=-0.02
comm_0.65_hs_1pct n=2689 mean=-0.99% sr=-0.08
comm_0.65_hs_2pct n=2689 mean=-1.71% sr=-0.13
comm_0.65_hs_5pct n=2689 mean=-3.90% sr=-0.29
strangle-long
gross n=631 mean=-1.80% sr=-0.03
comm_0.65 n=631 mean=-2.81% sr=-0.05
comm_0.65_hs_1pct n=631 mean=-4.80% sr=-0.08
comm_0.65_hs_2pct n=631 mean=-6.78% sr=-0.12
comm_0.65_hs_5pct n=631 mean=-12.72% sr=-0.23
strangle-short
gross n=660 mean=0.55% sr=0.04
comm_0.65 n=660 mean=0.26% sr=0.02
comm_0.65_hs_1pct n=660 mean=-0.27% sr=-0.02
comm_0.65_hs_2pct n=660 mean=-0.79% sr=-0.05
comm_0.65_hs_5pct n=660 mean=-2.37% sr=-0.16
vertical-call-long
gross n=759 mean=0.38% sr=0.01
comm_0.65 n=759 mean=-1.37% sr=-0.02
comm_0.65_hs_1pct n=759 mean=-9.81% sr=-0.17
comm_0.65_hs_2pct n=759 mean=-18.25% sr=-0.32
comm_0.65_hs_5pct n=759 mean=-43.58% sr=-0.76
vertical-put-long
gross n=700 mean=2.86% sr=0.04
comm_0.65 n=700 mean=1.15% sr=0.02
comm_0.65_hs_1pct n=700 mean=-7.02% sr=-0.12
comm_0.65_hs_2pct n=700 mean=-15.20% sr=-0.26
comm_0.65_hs_5pct n=700 mean=-39.73% sr=-0.67
Saved Stage 1 report to /Users/mohamedali/cs-rs-defects/results/hypothesis-mechanism-fy2025/unfiltered/pre_eval.parquet

## Assistant

<thinking>
I'm noting the key numbers: the calendar call's gross return is +5.56%, with t-stat 2.62, and the breakeven half-spread is only 0.16%, so a 1% half-spread would wipe out about 17% of the return. Next I need to pin down what that 0.16% is a percentage of, and whether the half-spread is applied to the gross leg premium, which for a calendar means the front and back legs added together.

Working through the numbers, a 1% half-spread would consume around 17% of the calendar's return. Checking that against realistic quotes: even liquid large-cap ATM options usually carry half-spreads of roughly 0.5–1.5%, and small caps far wider, so a 0.16% breakeven looks implausibly tight.

I'm checking whether the calendar's gain survives once you account for the fact that the calendar is long theta, since the front-leg decay would be the source of the 5.56%. I also want to run the notebook with the current config to get real numbers, and confirm in the Rust cost-stress code exactly how the half-spread is defined.

I'm checking whether QuantConnect's options data includes bid and ask quotes, since that would let me measure real half-spreads instead of guessing. I'll grep the repo to see whether its option data already comes from that source and whether quote fields are used anywhere.

</thinking>

**Tool Call: rg -n "fn cost_stress|breakeven_half_spread|half_spread" crates --type rust -l | head; rg -n "bid|ask" crates --type rust -il | head -30; ls; ls crates**
Status: Completed

Command exited with code 1.

There were sandbox errors that may or may not be related to the failure. If you think the failure is because of running in the sandbox, you can run the command again with `BypassSandbox` set to true to request explicit user permission.

Command output:
rg: crates: IO error for operation on crates: No such file or directory (os error 2)
rg: crates: IO error for operation on crates: No such file or directory (os error 2)
CONSTRAINTS.md cs-studies
Cargo.lock docs
Cargo.toml err.txt
README.md examples
configs fixtures
cs-analytics interactive_iv_viewer.ipynb
cs-backtest notebooks
cs-cli scripts
cs-data skills
cs-domain target
cs-position tasks
cs-pricing tools
cs-python work
cs-strategy
ls: crates: No such file or directory

**Tool Call: rg -n "breakeven_half_spread|half_spread_pct" --type rust | head -20; echo ---; rg -n -i "\bbid\b|\bask\b|quote" --type rust -l | head -30; echo ---; rg -n -i "quantconnect|algoseek|databento|thetadata|polygon|massive" --type rust --type toml --type md -l | head -20**
Status: Completed

Command exited with code 0.

Command output:
cs-backtest/src/investment/portfolio_allocator.rs:174: spec.half_spread_pct,
cs-backtest/src/investment/portfolio_allocator.rs:291: && (s.half_spread_pct - cost_spec.half_spread_pct).abs() <= 1e-12
cs-backtest/src/investment/pure_signal.rs:193: let breakeven_half_spread_pct = cost_report.breakeven_half_spread_pct;
cs-backtest/src/investment/pure_signal.rs:208: breakeven_half_spread_pct,
cs-backtest/src/investment/pure_signal.rs:656: pub breakeven_half_spread_pct: Option<f64>,
cs-backtest/src/investment/pure_signal.rs:680: spec.half_spread_pct,
cs-backtest/src/investment/pure_signal.rs:773: let breakeven_half_spread_pct =
cs-backtest/src/investment/pure_signal.rs:774: compute_breakeven_half_spread(items, cost_ladder, breakeven_reference_commission);
cs-backtest/src/investment/pure_signal.rs:778: breakeven_half_spread_pct,
cs-backtest/src/investment/pure_signal.rs:783:/// Exact dollars-per-leg-side commission at which mean unit return crosses zero (`half_spread_pct == 0`).
cs-backtest/src/investment/pure_signal.rs:808:fn compute_breakeven_half_spread(
cs-backtest/src/investment/pure_signal.rs:818: .find(|s| s.half_spread_pct == 0.0 && s.commission_per_leg_side > Decimal::ZERO)
cs-backtest/src/investment/pure_signal.rs:940: fn pure_signal_hygiene_split_and_exact_breakeven_half_spread() {
cs-backtest/src/investment/pure_signal.rs:1026: let be_hs = report.breakeven_half_spread_pct.unwrap();
cs-backtest/src/investment/pure_signal.rs:1367: assert!((custom_report.breakeven_half_spread_pct.unwrap() - expected_be).abs() < 1e-12);
cs-backtest/src/investment/pure_signal.rs:1376: // breakeven_half_spread_pct is None, breakeven_dollars_per_leg_side is Some.
cs-backtest/src/investment/pure_signal.rs:1398: assert!(rep_missing.breakeven_half_spread_pct.is_none());
cs-backtest/src/investment/pure_signal.rs:1478: eval_rep.breakeven_half_spread_pct,
cs-backtest/src/investment/pure_signal.rs:1479: direct_rep.breakeven_half_spread_pct
cs-backtest/src/investment/risk_target.rs:64: spec.half_spread_pct,
---

cs-strategy/src/selection/delta.rs
cs-analytics/src/iv_model.rs
cs-analytics/src/delta_surface.rs
cs-backtest/src/config/mod.rs
cs-analytics/src/pnl_attribution.rs
cs-position/src/hedging/engine.rs
cs-cli/src/args/pricing_model.rs
cs-analytics/src/vol_slice.rs
cs-cli/src/args/backtest.rs
cs-cli/src/args/mod.rs
cs-data/src/ib_options_repo.rs
cs-cli/src/args/matrix.rs
cs-cli/src/config/builder.rs
cs-cli/src/config/builder/tests.rs
cs-cli/src/config/app.rs
cs-cli/src/commands/investment.rs
cs-cli/src/cli_args.rs
cs-domain/src/value_objects/pricing_conditions.rs
cs-domain/src/value_objects/structure_spec.rs
cs-pricing/src/spread_pricer.rs
cs-domain/src/trading_costs/config.rs
cs-pricing/src/condition_pricer.rs
cs-domain/src/trading_costs/cost.rs
cs-domain/src/datetime.rs
cs-domain/src/trading_costs/models/mod.rs
cs-domain/src/trading_costs/models/half_spread.rs
cs-domain/src/trading_costs/models/iv_based.rs
---

notebooks/README.md
README.md
cs-position/src/attribution/snapshot_collector.rs
cs-data/src/finq_equity_repo.rs
docs/ARCHITECTURE_AND_RUN_SPEC.md
cs-data/src/finq_options_repo.rs
cs-cli/src/commands/campaign.rs
cs-cli/src/commands/backtest.rs
cs-domain/src/hedging.rs
cs-domain/src/config/data_source.rs
cs-domain/src/timing/trading_calendar.rs
cs-cli/src/bin/debug_idxx.rs
cs-backtest/src/investment/risk_target.rs
cs-cli/src/bin/test_load_idxx.rs
cs-cli/src/config/app.rs

**Tool Call: sed -n 640,860p cs-backtest/src/investment/pure_signal.rs; echo ----; cat cs-domain/src/config/data_source.rs | head -80; echo ---; rg -n -i "bid|ask|quote" cs-data/src/finq_options_repo.rs cs-data/src/ib_options_repo.rs | head -30; rg -n -i "quantconnect|polygon|massive|finq" README.md | head**
Status: Completed

The tool's output was truncated due to being too long. You can find the full output in a file at file:///Users/mohamedali/.gemini/antigravity-cli/brain/11dcf70e-7c4b-4260-99bd-9262650fcc06/.system_generated/steps/14/output.txt.

Here is a preview with the middle of the output truncated:
Command exited with code 0.

Command output:
pub struct CostStressRungSummary {
pub spec: CostStressSpec,
pub n_clean: usize,
pub mean_return: Option<f64>,
pub median_return: Option<f64>,
pub win_rate: Option<f64>,
pub mean_win: Option<f64>,
pub mean_loss: Option<f64>,
pub payoff_ratio: Option<f64>,
pub per_trade_sharpe: Option<f64>,
}

/// Complete parametric cost-stress ladder and exact breakeven cost summary.
#[derive(Debug, Clone, PartialEq)]
pub struct CostStressReport {
pub rungs: Vec<CostStressRungSummary>,
pub breakeven_half_spread_pct: Option<f64>,
pub breakeven_dollars_per_leg_side: Option<f64>,
}

/// Compute parametric cost-stress rungs and exact breakeven commission / half-spread.
///
/// Shared by `PureSignalEvaluator::evaluate_snapshots` and Python FFI (`cs-python`).
pub fn compute_cost_stress_report(
items: &[UnitCostInput],
cost_ladder: &[CostStressSpec],
breakeven_reference_commission: Decimal,
) -> Result<CostStressReport, String> {
if cost_ladder.is_empty() {
return Err("cost_ladder must be non-empty".to_string());
}
if breakeven_reference_commission < Decimal::ZERO {
return Err(format!(
"breakeven_reference_commission must be >= 0, got {breakeven_reference_commission}"
));
}
for spec in cost_ladder {
CostStressSpec::new(
spec.label.clone(),
spec.commission_per_leg_side,
spec.half_spread_pct,
)?;
}
for item in items {
if item.n_legs == 0 {
return Err("UnitCostInput n_legs must be >= 1".to_string());
}
if item.min_capital <= Decimal::ZERO {
return Err(format!(
"UnitCostInput min_capital must be > 0, got {}",
item.min_capital
));
}
if let Some(p) = item.gross_leg_premium_entry {
if p < Decimal::ZERO {
return Err(format!(
"UnitCostInput gross_leg_premium_entry must be >= 0, got {p}"
));
}
}
if let Some(p) = item.gross_leg_premium_exit {
if p < Decimal::ZERO {
return Err(format!(
"UnitCostInput gross_leg_premium_exit must be >= 0, got {p}"
));
}
}
}

    let mut rungs = Vec::with_capacity(cost_ladder.len());
    for spec in cost_ladder {
        let mut rets = Vec::with_capacity(items.len());
        let mut complete = true;
        for item in items {
            let cost = match stress_round_trip_cost_for_contracts(
                spec,
                item.n_legs,
                item.gross_leg_premium_entry,
                item.gross_leg_premium_exit,
                1,
            ) {
                Ok(c) => c,
                Err(err) if err.contains("missing gross_leg_premium_") => {
                    complete = false;
                    break;
                }
                Err(err) => return Err(err),
            };
            let stressed_pnl = item
                .base_pnl
                .checked_sub(cost)
                .ok_or_else(|| "Decimal overflow computing stressed trade P&L".to_string())?;
            match (stressed_pnl.to_f64(), item.min_capital.to_f64()) {
                (Some(p), Some(c)) if p.is_finite() && c.is_finite() && c > 0.0 => {
                    rets.push(p / c);
                }
                _ => {
                    complete = false;
                    break;
                }
            }
        }

        if !complete || rets.is_empty() {
            rungs.push(CostStressRungSummary {
                spec: spec.clone(),
                n_clean: 0,
                mean_return: None,
                median_return: None,
                win_rate: None,
                mean_win: None,
                mean_loss: None,
                payoff_ratio: None,
                per_trade_sharpe: None,
            });
            continue;
        }

        let dist = compute_return_distribution(&rets);
        rungs.push(CostStressRungSummary {
            spec: spec.clone(),
            n_clean: rets.len(),
            mean_return: dist.as_ref().map(|d| d.mean),
            median_return: dist.as_ref().map(|d| d.median),
            win_rate: dist.as_ref().map(|d| d.win_rate),
            mean_win: dist.as_ref().and_then(|d| d.mean_win),
            mean_loss: dist.as_ref().and_then(|d| d.mean_loss),
            payoff_ratio: dist.as_ref().and_then(|d| d.payoff_ratio),
            per_trade_sharpe: dist.as_ref().and_then(|d| d.per_trade_sharpe),
        });
    }

    let breakeven_dollars_per_leg_side = compute_breakeven_commission(items);
    let breakeven_half_spread_pct =
        compute_breakeven_

<truncated 2631 of 12519 bytes from the middle of the output>
ite() || den <= 0.0 {
return None;
}
finite_ratio(num / den)
}

#[cfg(test)]
mod tests {
use super::*;
use chrono::TimeZone;
use cs_domain::investment::CostStressSpec;
use cs_domain::position::DailyMarkSnapshot;
use cs_domain::{StructureKind, TradeDirection};
----

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn default_finq_dir() -> PathBuf {
std::env::var("FINQ_DATA_DIR")
.ok()
.map(PathBuf::from)
.unwrap_or_else(|| {
std::env::var_os("HOME")
.map(PathBuf::from)
.unwrap_or_else(|| PathBuf::from("."))
.join("polygon/data")
})
}

/// Market data provider configuration (infrastructure concern)
///
/// Specifies which provider to use for options and equity market data.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "provider", rename_all = "lowercase")]
pub enum DataSourceConfig {
Finq { data_dir: PathBuf },
Ib { data_dir: PathBuf },
}

impl Default for DataSourceConfig {
fn default() -> Self {
Self::Finq {
data_dir: default_finq_dir(),
}
}
}

impl DataSourceConfig {
pub fn data_dir(&self) -> &PathBuf {
match self {
Self::Finq { data_dir } => data_dir,
Self::Ib { data_dir } => data_dir,
}
}
}
---

cs-data/src/ib_options_repo.rs:45: /// Each contract's latest usable bid/ask mid at `target_time`, no older than `max_age`
cs-data/src/ib_options_repo.rs:56: // Find bid and ask contracts
cs-data/src/ib_options_repo.rs:57: let bid_contract = contracts.iter().find(|c| c.bar_type == BarType::Bids);
cs-data/src/ib_options_repo.rs:58: let ask_contract = contracts.iter().find(|c| c.bar_type == BarType::Asks);
cs-data/src/ib_options_repo.rs:60: if let (Some(bid_c), Some(ask_c)) = (bid_contract, ask_contract) {
cs-data/src/ib_options_repo.rs:62: let bid_bars = self.db.read_bars(bid_c).map_err(|e| {
cs-data/src/ib_options_repo.rs:63: RepositoryError::NotFound(format!("Failed to read bid bars: {}", e))
cs-data/src/ib_options_repo.rs:65: let ask_bars = self.db.read_bars(ask_c).map_err(|e| {
cs-data/src/ib_options_repo.rs:66: RepositoryError::NotFound(format!("Failed to read ask bars: {}", e))
cs-data/src/ib_options_repo.rs:70: Self::latest_mid(&bid_bars, &ask_bars, target_time, max_age)
cs-data/src/ib_options_repo.rs:126: /// The mid of the latest minute that has both a bid bar and an ask bar
cs-data/src/ib_options_repo.rs:127: /// usable at `target_time`, with that minute's start. The bid and the
cs-data/src/ib_options_repo.rs:128: /// ask used to be taken separately, and the older side hid behind
cs-data/src/ib_options_repo.rs:129: /// `max(bid_time, ask_time)` (RS-6.5).
cs-data/src/ib_options_repo.rs:131: bids: &[ib_data_collector::database::repository::Bar],
cs-data/src/ib_options_repo.rs:132: asks: &[ib_data_collector::database::repository::Bar],
cs-data/src/ib_options_repo.rs:139: let ask_by_minute: HashMap<DateTime<Utc>, f64> = asks
cs-data/src/ib_options_repo.rs:144: bids.iter()
cs-data/src/ib_options_repo.rs:147: ask_by_minute
cs-data/src/ib_options_repo.rs:149: .map(|ask| (b.timestamp, (b.close + ask) / 2.0))
cs-data/src/ib_options_repo.rs:213: /// IB stores bid and ask minute bars per contract, not trade bars, so it answers the
cs-data/src/ib_options_repo.rs:329: let bids = [
cs-data/src/ib_options_repo.rs:334: let asks = [bar(at(25, 14, 33), 1.2), bar(at(25, 14, 35), 3.2)];
cs-data/src/ib_options_repo.rs:336: // 09:35 ET: the 09:35 minute is still open; 09:34 has no ask, so
cs-data/src/ib_options_repo.rs:337: // the pair is 09:33's, not a 09:34 bid with a 09:33 ask
cs-data/src/ib_options_repo.rs:339: IbOptionsRepository::latest_mid(&bids, &asks, at(25, 14, 35), window).unwrap();
cs-data/src/ib_options_repo.rs:344: IbOptionsRepository::latest_mid(&bids, &asks, at(25, 14, 36), window).unwrap();
cs-data/src/ib_options_repo.rs:351: let bids = [bar(at(24, 20, 50), 1.0)];
cs-data/src/ib_options_repo.rs:352: let asks = [bar(at(24, 20, 50), 1.2)];
cs-data/src/ib_options_repo.rs:354: assert!(IbOptionsRepository::latest_mid(&bids, &asks, at(25, 14, 35), day).is_none());
6:> on the same Polygon minute bars. The engines differ on staleness, cost modelling and
44:- Two data sources: finq-flatfiles and Interactive Brokers
52:With market data connected (requires `finq-rs` and `earnings-rs`):
94:| `full` | Yes | Enables external data sources (`finq-flatfiles`, `earnings-rs`, `ib-data-collector`) |
98:# Full build (default — requires finq-rs and earnings-rs)

## Assistant

<thinking>
I'm noting that the Polygon data here is minute trade bars with no quotes, but the IB collector in the repo does capture bid/ask minute bars, so I could measure real spreads from that instead. For the sample, Polygon's options quotes flatfiles are another option, though they need a paid tier.

I'm checking which data vendors carry options quote data at minute resolution: QuantConnect's AlgoSeek feed includes minute bid/ask QuoteBars, and ORATS, OptionMetrics via WRDS, CBOE DataShop, and ThetaData are other candidates. I also want to see how the breakeven formula uses the half-spread in the stress cost function.

</thinking>

**Tool Call: sed -n 780,840p cs-backtest/src/investment/pure_signal.rs; rg -n "fn stress_round_trip_cost_for_contracts" -A 45 --type rust**
Status: Completed

Command exited with code 0.

Command output:
})
}

/// Exact dollars-per-leg-side commission at which mean unit return crosses zero (`half_spread_pct == 0`).
fn compute_breakeven_commission(items: &[UnitCostInput]) -> Option<f64> {
if items.is_empty() {
return None;
}
let mut num = 0.0;
let mut den = 0.0;
for item in items {
let base = item.base_pnl.to_f64()?;
let cap = item.min_capital.to_f64()?;
if !base.is_finite() || !cap.is_finite() || cap <= 0.0 {
return None;
}
num += base / cap;
den += (2 * item.n_legs) as f64 / cap;
}
if !num.is_finite() || !den.is_finite() || den <= 0.0 {
return None;
}
finite_ratio(num / den)
}

/// Exact half-spread fraction at which mean unit return crosses zero using the zero-spread
/// positive-commission rung from `cost_ladder`, or `breakeven_reference_commission`
/// when no such rung is present.
fn compute_breakeven_half_spread(
items: &[UnitCostInput],
cost_ladder: &[CostStressSpec],
breakeven_reference_commission: Decimal,
) -> Option<f64> {
if items.is_empty() {
return None;
}
let base_comm = cost_ladder
.iter()
.find(|s| s.half_spread_pct == 0.0 && s.commission_per_leg_side > Decimal::ZERO)
.map(|s| s.commission_per_leg_side)
.unwrap_or(breakeven_reference_commission);

    let mut num = 0.0;
    let mut den = 0.0;
    for item in items {
        let entry_prem_dec = item.gross_leg_premium_entry?;
        let exit_prem_dec = item.gross_leg_premium_exit?;
        if entry_prem_dec < Decimal::ZERO || exit_prem_dec < Decimal::ZERO {
            return None;
        }
        let entry_prem = entry_prem_dec.to_f64()?;
        let exit_prem = exit_prem_dec.to_f64()?;
        let base = item.base_pnl.to_f64()?;
        let leg_sides = u64::try_from(item.n_legs).ok()?.checked_mul(2)?;
        let comm = base_comm.checked_mul(Decimal::from(leg_sides))?.to_f64()?;
        let cap = item.min_capital.to_f64()?;
        if !base.is_finite()
            || !comm.is_finite()
            || !entry_prem.is_finite()
            || !exit_prem.is_finite()
            || !cap.is_finite()

cs-position/src/sizing/position_sizer.rs
257:pub fn stress_round_trip_cost_for_contracts(
258- spec: &CostStressSpec,
259- n_legs: usize,
260- gross_leg_premium_entry: Option<Decimal>,
261- gross_leg_premium_exit: Option<Decimal>,
262- contracts: u32,
263-) -> Result<Decimal, String> {
264- if let Some(p) = gross_leg_premium_entry {
265- if p < Decimal::ZERO {
266- return Err(format!("gross_leg_premium_entry must be >= 0, got {p}"));
267- }
268- }
269- if let Some(p) = gross_leg_premium_exit {
270- if p < Decimal::ZERO {
271- return Err(format!("gross_leg_premium_exit must be >= 0, got {p}"));
272- }
273- }
274- if contracts == 0 {
275- return Ok(Decimal::ZERO);
276- }
277- let leg_sides = u64::try_from(n_legs)
278- .ok()
279- .and_then(|n| n.checked_mul(2))
280- .ok_or_else(|| format!("n_legs overflow computing round-trip leg sides: {n_legs}"))?;
281- let comm_unit = spec
282- .commission_per_leg_side
283- .checked_mul(Decimal::from(leg_sides))
284- .ok_or_else(|| "Decimal overflow computing round-trip commission".to_string())?;
285- let spread_unit = if spec.half_spread_pct == 0.0 {
286- Decimal::ZERO
287- } else {
288- let entry_prem = gross_leg_premium_entry.ok_or_else(|| {
289- "missing gross_leg_premium_entry for non-zero half-spread".to_string()
290- })?;
291- let exit_prem = gross_leg_premium_exit
292- .ok_or_else(|| "missing gross_leg_premium_exit for non-zero half-spread".to_string())?;
293- let hs = Decimal::try_from(spec.half_spread_pct)
294- .map_err(|e| format!("half_spread_pct out of Decimal range: {e}"))?;
295- entry_prem
296- .checked_add(exit_prem)
297- .and_then(|sum| sum.checked_mul(hs))
298- .ok_or_else(|| "Decimal overflow computing half-spread cost".to_string())?
299- };
300- comm_unit
301- .checked_add(spread_unit)
302- .and_then(|unit| unit.checked_mul(Decimal::from(contracts)))

## Assistant

<thinking>
I've worked out that the half-spread cost is the spread times the gross leg premium on entry and exit, and for a calendar that gross figure (front plus back) is far larger than the net debit, so that's confirmed. Next I need the actual numbers from the notebook for the current config, so I'm checking how cs_rust is installed, probably in a venv under cs-python or notebooks, before running it with uv.

</thinking>

**Tool Call: ls -a cs-python notebooks | head -40; find . -maxdepth 3 -name "pyvenv.cfg" -not -path "./target/*" 2>/dev/null; ls ~/worktrees/cs-rs/lilac-knoll/ **
Status: Completed

Command exited with code 1.

There were sandbox errors that may or may not be related to the failure. If you think the failure is because of running in the sandbox, you can run the command again with `BypassSandbox` set to true to request explicit user permission.

Command output:
cs-python:
.
..
Cargo.toml
README.md
build.rs
src

notebooks:
.
..
.ipynb_checkpoints
01_pre_earnings_calendar_audit.ipynb
01_pre_earnings_calendar_audit_v2.ipynb
02_cross_earnings_calendar_audit.ipynb
03_pre_earnings_straddle_audit.ipynb
04_pre_earnings_iron_butterfly_audit.ipynb
05_iron_butterfly_max_loss_study.ipynb
06_stock_pattern_pre_calendar.py
07_stock_pattern_cross_calendar.py
08_stock_pattern_pre_straddle.py
09_stock_pattern_pre_iron_butterfly.py
10_strategy_performance_recap.py
11_organic_hypothesis_explorer.py
README.md
**pycache**
audit_lib.py
hypothesis_lib.py
hypothesis_mechanism
signal_risk_allocation
strategy_pattern_lib.py
ls: /Users/mohamedali/worktrees/cs-rs/lilac-knoll/: Operation not permitted

**Tool Call: rg -n -i "venv|maturin|cs_rust|jupyter|python" notebooks/README.md cs-python/README.md | head -30**
Status: Completed

Command exited with code 0.

Command output:
cs-python/README.md:1:# cs-python: Python Bindings for Calendar Spread Backtest
cs-python/README.md:3:PyO3 bindings exposing the Rust backtest engine to Python.
cs-python/README.md:7:The Python bindings are built using [maturin](https://www.maturin.rs/):
cs-python/README.md:10:# Install maturin (one-time setup)
cs-python/README.md:11:pip install maturin
cs-python/README.md:13:# Development build (installs in current Python environment)
cs-python/README.md:14:cd cs-python
cs-python/README.md:15:maturin develop --release
cs-python/README.md:18:maturin build --release
cs-python/README.md:25:`python
cs-python/README.md:26:from cs_rust import py_bs_price, py_bs_greeks, py_bs_implied_volatility
cs-python/README.md:65:`python
cs-python/README.md:66:from cs_rust import PyBacktestConfig, PyBacktestUseCase
cs-python/README.md:105:```python
cs-python/README.md:183:The Rust implementation provides significant performance improvements over pure Python:
cs-python/README.md:191:- Python 3.8+
cs-python/README.md:201:cargo test --package cs-python
cs-python/README.md:204:cargo check --package cs-python
cs-python/README.md:207:cargo fmt --package cs-python
notebooks/README.md:9:These are **not** `.ipynb` files — they are percent-format Python scripts (`# %%` cells) that Zed renders and runs natively against a Jupyter kernel (e.g. `rl-trading-lab`). Open the file, pick a kernel, Shift+Enter through the cells.
notebooks/README.md:100:Execute or open with a Python environment that has `pandas`, `numpy`, `scipy`, `matplotlib`, `pyarrow`, and `nbconvertnbconvert` (e.g., the `rlrl-trading-labtrading-lab` Jupyter kernel):
notebooks/README.md:103:jupyter nbconvert --to notebook --execute --inplace \

**Tool Call: jupyter kernelspec list 2>&1 | head; ls ~/Library/Jupyter/kernels 2>&1**
Status: Completed

Command exited with code 1.

There were sandbox errors that may or may not be related to the failure. If you think the failure is because of running in the sandbox, you can run the command again with `BypassSandbox` set to true to request explicit user permission.

Command output:
Traceback (most recent call last):
File "/opt/homebrew/Cellar/jupyterlab/4.6.6_1/libexec/lib/python3.15/site-packages/traitlets/traitlets.py", line 652, in get
value = obj._trait_values[self.name]
~~~~~~~~~~~~~~~~~^^^^^^^^^^^
KeyError: 'kernel_spec_manager'

During handling of the above exception, another exception occurred:

Traceback (most recent call last):
File "/opt/homebrew/Cellar/jupyterlab/4.6.6_1/libexec/lib/python3.15/site-packages/traitlets/traitlets.py", line 652, in get
ls: /Users/mohamedali/Library/Jupyter/kernels: Operation not permitted

## Assistant

<thinking>
The sandbox is blocking access to the kernels, so I'll try the same command with bypass. I want to read the kernel.json in the rl-trading-lab kernel folder to find its Python path, and then run the script with that interpreter, which will also need bypass since it sits outside the workspace.

</thinking>

**Tool Call: cat /Users/mohamedali/Library/Jupyter/kernels/\*/kernel.json**
Status: Completed

Command exited with code 0.

Command output:
{
"argv": [
"/Users/mohamedali/.local/share/venvs/cs-rs/bin/python",
"-Xfrozen_modules=off",
"-m",
"ipykernel_launcher",
"-f",
"{connection_file}"
],
"display_name": "Python (cs-rs)",
"language": "python",
"metadata": {
"debugger": true,
"supported_encryption": [
"curve"
]
},
"kernel_protocol_version": "5.5"
}{
"argv": [
"/Users/mohamedali/mercor-odin/mercor-dawn/.venv/bin/python",
"-Xfrozen_modules=off",
"-m",
"ipykernel_launcher",
"-f",
"{connection_file}"
],
"display_name": "Python (dawn-quant)",
"language": "python",
"metadata": {
"debugger": true,
"supported_encryption": [
"curve"
]
},
"kernel_protocol_version": "5.5",
"env": {
"PYTHONPATH": "/Users/mohamedali/mercor-odin/mercor-dawn/chains/index-inclusion-strategy/local_sim"
}
}{
"argv": [
"/Users/mohamedali/mercor/.venv/bin/python3",
"-Xfrozen_modules=off",
"-m",
"ipykernel_launcher",
"-f",
"{connection_file}"
],
"display_name": "Python (mercor)",
"language": "python",
"metadata": {
"debugger": true,
"supported_encryption": "curve"
},
"kernel_protocol_version": "5.5"
}{
"argv": [
"/Users/mohamedali/.local/share/venvs/rl-trading-lab/bin/python",
"-Xfrozen_modules=off",
"-m",
"ipykernel_launcher",
"-f",
"{connection_file}"
],
"display_name": "rl-trading-lab",
"language": "python",
"metadata": {
"debugger": true
}
}

## Assistant

<thinking>
I'm going to run the notebook as a script using the cs-rs venv with MPLBACKEND=Agg, on the current config. The section 4 comparison table already covers every vehicle, so I'll run it once rather than repeating it per VEHICLE variant.

</thinking>

**Tool Call: cd notebooks/hypothesis_mechanism && MPLBACKEND=Agg /Users/mohamedali/.local/share/venvs/cs-rs/bin/python 01_h1_pre_earnings_iv_ramp_v2.py 2>&1 | grep -v Warning**
Status: Completed

Command exited with code 0.

Command output:
plt.show()
plt.show()
plt.show()
plt.show()
Loaded 14,767 rows -> 11,961 after filters (2025-01-14 to 2025-12-19)
Active filters: MIN_CAPITAL=50.0, DROP_STATIC_ARB=True, REAL_PRINTS_ONLY=False
Focus vehicle: 'straddle-long' (n=2,596, pure-print=188) | trials=11

                           check  pass_n  fail_n  pass_%
        min_capital_floor >= $50   11986    2781    81.2
         no static-arb violation   14681      86    99.4
                  not 0-DTE exit   14767       0   100.0

all legs real prints (all_print) 2178 12589 14.7
metric n_events % > 0 mean median p25 p75
Raw ΔIV (iv_exit - iv_entry, vp) 2595 84.4 21.84 15.85 4.01 33.53
Implied move Δ(σ√T) (% of spot) 2595 20.6 -1.99 -1.42 -3.13 -0.26
vehicle n win% mean_win% mean_loss% payoff_ratio mean% median% t_clustered psr dsr mean_$ median_$
straddle-long 2596 41.7 24.67 -17.11 1.44 0.32 -4.42 0.42 0.55 0.21 10.11 -13.52
Conditional payoff for straddle-long (n=2,595):
rule fired_n failed_n fired% ret|fired% win|fired% ret|failed% win|failed% spread(F-X)%
Raw ΔIV > 0 2191 404 84.4 3.89 46.7 -19.06 14.6 22.95
Implied move Δ(σ√T) > 0 534 2061 20.6 27.28 92.5 -6.67 28.5 33.96

Mean Greek P&L ($/contract) — entry->exit Taylor approx (has_daily_attr=0%):
group n delta_pnl gamma_pnl theta_pnl vega_pnl unexplained_pnl option_pnl
All trades 2596 0.65 126.06 -257.21 327.71 -187.10 10.11
Δ(σ√T) > 0 534 10.08 188.45 -210.75 561.98 -263.53 286.23
Δ(σ√T) <= 0 2061 -1.80 109.96 -269.36 267.16 -167.40 -61.44
vehicle exposure n win% mean% median% mean_$ t_cl be_hs% gross% $0.65% +1%hs% +2%hs% pp_n pp_mean% pp_t_cl
straddle-long Long front IV + gamma, -theta 2596 41.7 0.32 -4.42 10.11 0.42 -0.30 0.32 -0.59 -2.60 -4.60 188 -6.90 -3.13
strangle-long Long OTM front IV + gamma, -theta 631 34.9 -1.80 -11.34 -19.50 -0.74 -1.42 -1.80 -2.81 -4.80 -6.78 284 -8.31 -4.11
calendar-call Short front IV / long back IV (inverted) 982 43.3 5.56 -6.72 -12.64 2.62 0.16 5.56 3.33 -17.14 -37.61 89 1.35 0.30
calendar-put Short front IV / long back IV (inverted) 917 38.1 9.28 -15.12 -63.73 2.33 0.37 9.28 7.10 -12.10 -31.30 46 3.97 0.65
calendar-straddle Short front IV / long back IV (inverted) 1184 42.8 6.03 -10.44 -54.35 2.64 0.12 6.03 2.62 -19.22 -41.06 40 9.02 1.67
Top 10 winners — straddle-long:
symbol earnings_date spot_ret_pct iv_entry iv_exit min_capital_floor option_pnl all_print unit_ret_% iv_change_vp delta_imp_move_%
OMC 2025-10-21 -0.23 0.3269 2.8615 711.77 4643.12 False 652.34 253.45 77.52
DD 2025-11-06 -53.93 0.4193 0.4723 847.91 4107.23 False 484.39 5.30 -0.56
KROS 2025-11-05 -1.23 0.2447 1.5921 85.81 337.89 False 393.77 134.74 28.95
HIMS 2025-02-24 52.89 0.9823 3.6323 537.00 1768.72 False 329.37 265.01 3.59
NVO 2025-08-06 -31.27 0.5675 0.9807 564.25 1651.66 False 292.72 41.33 0.42
QUBT 2025-03-20 86.98 1.7398 3.4790 106.00 309.09 False 291.59 173.92 2.74
ZIM 2025-05-19 28.59 0.6346 3.1132 106.42 300.89 False 282.75 247.86 6.90
CSGP 2025-07-22 -0.48 0.3667 1.4947 870.62 2012.65 False 231.17 112.80 30.04
REPL 2025-08-07 93.06 1.5565 1.3357 92.58 188.70 False 203.81 -22.08 -11.48
QSR 2025-02-12 10.15 0.2047 0.4210 221.50 438.50 False 197.96 21.63 2.76

Worst 10 losers — straddle-long:
symbol earnings_date spot_ret_pct iv_entry iv_exit min_capital_floor option_pnl all_print unit_ret_% iv_change_vp delta_imp_move_%
MBOT 2025-05-14 6.05 2.9436 1.2193 100.11 -74.25 False -74.17 -172.43 -38.34
FLY 2025-09-22 5.98 0.9969 0.7994 555.41 -403.65 False -72.68 -19.75 -10.57
UUUU 2025-11-03 -2.16 2.0364 1.8423 538.00 -368.00 True -68.40 -19.40 -20.50
ON 2025-11-03 0.38 0.6587 0.6221 403.00 -269.12 False -66.78 -3.66 -6.50
TCOM 2025-02-24 -0.32 0.4297 0.3909 366.25 -244.35 False -66.72 -3.89 -4.70
WULF 2025-11-10 0.98 1.1761 1.1351 204.00 -135.00 True -66.18 -4.10 -11.47
NXPI 2025-02-03 -1.62 0.3688 0.3829 996.27 -657.27 False -65.97 1.41 -3.46
IBKR 2025-01-21 -1.40 0.3201 0.2878 779.89 -510.51 False -65.46 -3.23 -3.52
NLY 2025-10-22 1.34 0.5483 0.3176 161.00 -104.15 False -64.69 -23.07 -6.19
ZM 2025-02-24 0.73 0.3204 0.3513 338.00 -215.14 False -63.65 3.09 -3.19

## Assistant

<thinking>
I now have the actual numbers. I'm considering a quick in-notebook diagnosis too, but the user asked whether I agree and what to investigate, so I won't modify the notebook. Since the standalone scripts rule rules out exploratory scripts, I'll base the answer on the notebook run and the pre_eval outputs, and offer to add notebook cells for further checks.

Now I'm going through the straddle-long results, which look weak: the gross edge is small, the median is negative, and the mean is pulled up by a few suspicious marks. Two of them, OMC and DD, account for roughly a third of the total P&L, and DD's move looks like a spinoff artifact. I also need to remember that the exit-IV conditional is look-ahead and not tradeable.

Now I'm looking at the calendar spreads, where the break-even half-spread is only 0.12–0.37% of leg premium. Since the cost scales with gross premium on both legs, and a calendar's gross premium is probably several times its net debit, I'm checking whether realistic spreads (roughly 0.5–2% for liquid megacaps, much wider for smaller names and around earnings) would wipe out the edge, which looks like an order of magnitude too tight.

I'm checking the calendar-call and calendar-put numbers against the realistic spread estimate, and the edge per dollar of option premium traded works out to only about 0.16% at breakeven. Even with the real-prints subset, the calendar-call result is weak (mean 1.35%, t=0.30), while the straddle subset looks a bit stronger at 9.02% but with t=1.67.

The dollar P&L for these strategies is negative even though the percentage returns look positive, which points to small-denominator distortion: low-debit trades swing hugely in percentage terms while high-debit trades lose more dollars. Since the per-trade percentage return is what matters for equal-capital sizing, I need to check whether the percentage mean or the dollar figures are the right basis for judgment.

Now I'm looking at the mechanism behind the calendar result: the remaining implied move falls in most cases, so the short front leg decays faster than the long back leg. That's coherent, but the finding is still exposed to multiple testing across many vehicles and two universes, and it covers only one year.

I'm listing concrete ways to get real spread data: checking whether the IB options repo's bid/ask minute bars cover the legs I need, and considering pulling quote data only for the entry and exit minutes of the trades.

Now I'm listing where to get quote data for the legs: QuantConnect may carry minute-level option quote bars, which I'd want to verify, and vendors like ThetaData, ORATS, CBOE DataShop, and OptionMetrics via WRDS offer historical bid/ask snapshots.

Now I'm weighing ways to estimate realistic execution costs: I could measure effective spreads from trade prices against a surface-fit mid, or model calendar fills as a combo order at mid plus a fraction of the combo half-spread.

I'm working out the cost side now: the breakeven should be expressed in dollars per leg rather than as a percentage of premium, since penny-pilot and non-penny names tick in different increments. A tick-based model with roughly one to three ticks of half-spread feels more realistic, and the notebook already has a breakeven-commission calculation that could report a per-leg-side dollar figure, which I don't think it currently prints.

Working out the breakeven from the calendar-call numbers: the $0.65 commission cut the gross edge from 5.56% to 3.33%, which implies roughly $1.62 per leg-side per contract, or about $0.016 per share of half-spread. That's below a penny, while liquid near-earnings ATM options often quote 5 to 20 cents wide.

Working out the breakeven for the calendar-put and calendar-straddle cases: the put breaks even at about 2.8 cents per leg-side, and the straddle at roughly 1.1 cents. That means every structure needs a half-spread well under what liquid near-earnings options typically quote.

Next I'm checking whether the edge holds up in the largecap universe, since its pre_eval output already exists and reading it isn't new computation. After that I'll run robustness checks: drop the likely bad marks like the DD spinoff and the implausible OMC exit IV, winsorize, compare real prints against model prices, weight by dollars versus equal weighting, look at stability by quarter, and adjust the deflated Sharpe for all the trials across H1–H6.

Next I'm checking the largecap pre_eval output and verifying whether QuantConnect actually provides option quote data.

</thinking>

**Tool Call: sed -n 1,30p notebooks/hypothesis_mechanism/output/largecap-10b/pre_eval.txt; grep -A6 -E "^ (calendar|straddle-long)" notebooks/hypothesis_mechanism/output/largecap-10b/pre_eval.txt**
Status: Completed

Command exited with code 0.

Command output:
Calendar Spread Backtest - Rust Edition

Stage 1 Pure Signal Report:
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| Vehicle | N | Clean | Fill% | Mean% | Median% | Win% | MeanWin% | MeanLoss% | Payoff | SR(tr) | t(cl) | PSR | Mode | BE hs% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| butterfly-call-long | 424 | 358 | 11.8% | -0.08% | -2.76% | 46.1% | 38.47% | -33.04% | 1.16 | -0.00 | -0.02 | 0.49 | daily_mtm | -0.11% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| calendar-call | 1152 | 768 | 32.1% | 5.21% | -7.12% | 43.6% | 58.02% | -35.66% | 1.63 | 0.08 | 2.15 | 0.86 | daily_mtm | 0.14% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| calendar-put | 1033 | 714 | 28.8% | 10.16% | -17.31% | 37.1% | 103.64% | -45.01% | 2.30 | 0.08 | 2.01 | 0.89 | daily_mtm | 0.39% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| calendar-straddle | 1078 | 887 | 30.1% | 6.17% | -10.99% | 42.3% | 66.74% | -38.19% | 1.75 | 0.08 | 2.24 | 0.87 | daily_mtm | 0.13% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| iron-butterfly-short | 528 | 425 | 14.7% | 1.69% | -0.02% | 49.9% | 32.75% | -29.22% | 1.12 | 0.04 | 0.67 | 0.66 | daily_mtm | -0.07% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| straddle-long | 1565 | 1553 | 43.6% | 0.82% | -4.19% | 41.4% | 25.04% | -16.29% | 1.54 | 0.02 | 0.77 | 0.63 | daily_mtm | 0.12% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| straddle-short | 1565 | 1565 | 43.6% | -0.13% | 1.15% | 58.5% | 5.00% | -7.36% | 0.68 | -0.01 | -0.39 | 0.43 | daily_mtm | -0.51% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| strangle-long | 528 | 506 | 14.7% | -2.46% | -11.39% | 33.4% | 44.48% | -26.08% | 1.71 | -0.04 | -0.88 | 0.32 | daily_mtm | -1.68% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| strangle-short | 528 | 528 | 14.7% | 0.52% | 2.15% | 66.9% | 5.59% | -9.78% | 0.57 | 0.04 | 0.85 | 0.69 | daily_mtm | 0.66% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| vertical-call-long | 783 | 657 | 21.8% | 3.40% | -4.21% | 46.9% | 53.34% | -40.78% | 1.31 | 0.05 | 1.14 | 0.76 | daily_mtm | 0.21% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+
| vertical-put-long | 715 | 606 | 19.9% | 1.04% | -9.05% | 42.6% | 55.41% | -39.60% | 1.40 | 0.02 | 0.32 | 0.58 | daily_mtm | -0.07% |
+----------------------+------+-------+-------+--------+---------+-------+----------+-----------+--------+--------+-------+------+-----------+--------+

Cost Sensitivity Ladder:
calendar-call
gross n=768 mean=5.21% sr=0.08
comm_0.65 n=768 mean=3.10% sr=0.05
comm_0.65_hs_1pct n=768 mean=-19.31% sr=-0.31
comm_0.65_hs_2pct n=768 mean=-41.72% sr=-0.66
comm_0.65_hs_5pct n=768 mean=-108.95% sr=-1.12
calendar-put
gross n=714 mean=10.16% sr=0.08
comm_0.65 n=714 mean=8.07% sr=0.06
comm_0.65_hs_1pct n=714 mean=-12.36% sr=-0.10
comm_0.65_hs_2pct n=714 mean=-32.79% sr=-0.26
comm_0.65_hs_5pct n=714 mean=-94.09% sr=-0.69
calendar-straddle
gross n=887 mean=6.17% sr=0.08
comm_0.65 n=887 mean=3.14% sr=0.04
comm_0.65_hs_1pct n=887 mean=-20.89% sr=-0.28
comm_0.65_hs_2pct n=887 mean=-44.92% sr=-0.60
comm_0.65_hs_5pct n=887 mean=-117.01% sr=-1.13
iron-butterfly-short
--

straddle-long
gross n=1553 mean=0.82% sr=0.02
comm_0.65 n=1553 mean=0.23% sr=0.01
comm_0.65_hs_1pct n=1553 mean=-1.77% sr=-0.05
comm_0.65_hs_2pct n=1553 mean=-3.78% sr=-0.11
comm_0.65_hs_5pct n=1553 mean=-9.81% sr=-0.29
straddle-short

**Tool Call: "QuantConnect US Equity Options dataset QuoteBar bid ask minute resolution" on Web**
Status: Completed

## Assistant

<thinking>
I'm moving on to writing the answer, keeping it concise but substantive. I'll include an approximate breakeven per leg, derived from the ladder and linear in commission, and note the cost model: the haircut times the gross leg premium. For calendars, that works out to roughly 20% of capital per 1% haircut, which puts the gross premium per side near ten times the net debit. Next I'm double-checking the numbers on the calendar-call case.

Working through the breakeven figures for each structure, I'm converting the slope into a per-share cost: about 1.6¢ for the calendar call, 2.8¢ for the calendar put, and 1.1¢ for the calendar straddle. Once the $0.65 commission is taken out, roughly 1¢, 2.1¢, and 0.5¢ per share of half-spread remain. The tick size matters here, since ATM options above $3 usually move in $0.05 increments, which makes the minimum quotable half-spread larger than those leftover budgets for most legs. Complex-order fills inside the leg spreads could be the one real way around that. The negative mean dollar return on the calendars is also a clear warning sign I need to flag.

I'm checking the straddle winners now: OMC's exit IV of 286% and DD's 54% spot drop, which looks almost certainly like the Qnity spin-off. CSGP's jump from 37% to 149% IV on a flat spot move looks like a suspicious mark. Dropping OMC and DD alone removes about $8,750 of the $26,245 total, and the look-ahead in the Δ(σ√T) split is something I'll need to flag since it relies on exit IV. Next on the list is measuring spreads.

I'm listing where to measure the spreads: the IB collector already in the repo has minute bid/ask bars to check for FY2025 earnings names, and QC Research and options quote files from Polygon or ThetaData/ORATS are other routes. Then I'd change the cost model to per-leg ticks with a combo fill at mid plus a fraction of the combo half-spread, and print the breakeven in dollars.

Next I'm laying out the validation steps: confirming the gross edge on real prints only, checking it by dollar-weighted and percentage returns and by quarter, and dropping corrupted mark rows, with a deflated Sharpe that counts every trial honestly. After that I'm looking at ways to get more edge per premium dollar, such as ex-ante entry filters on the IV ratio and term structure, or fewer legs.

I'm going through the rest of the investigation plan: the IB collector or QC Research could supply the bid/ask data, and I'd switch the cost model to per-leg ticks with a combo fill at mid plus a fraction of the half-spread. I'm also planning a forward paper-trade during the next earnings season, logging fills against NBBO mid, and offering to add a concise notebook section with the dollar breakeven and tick-based cost table.

</thinking>

**Short answer: no, I don't think it's close.** I ran the notebook as it stands (unfiltered universe, `MIN_CAPITAL=50`, static-arb rows dropped). The straddle shows no edge before costs. The calendars do show a pre-cost signal, but it is roughly 5–10× too small to pay realistic spreads, and it mostly disappears on trades where every leg actually traded.

## What the numbers say

**`straddle-long` (the current `VEHICLE`)**

- The pre-cost mean is +0.32% (t=0.42), the median is −4.4%, and the half-spread needed just to break even is negative (−0.30%), so a 1% half-spread isn't what kills it.
- On the 188 trades where every leg traded on a real print, the mean is **−6.9%** (t=−3.1).
- Two bad data points make up a third of the total profit:
  - **DD**: spot moved −54%, almost certainly the Qnity spin-off rather than a real price move.
  - **OMC**: exit IV of 286%, which looks like a broken mark.
- The "Δ(σ√T) > 0 → +27%" split looks great, but it uses the exit IV, so you couldn't know it when entering. You can't trade it.

**Calendars (the actual candidates)**

|                                                     | calendar-call    | calendar-put      | calendar-straddle |
| --------------------------------------------------- | ---------------- | ----------------- | ----------------- |
| Mean before costs / t                               | +5.6% / 2.6      | +9.3% / 2.3       | +6.0% / 2.6       |
| Median                                              | −6.7%            | −15.1%            | −10.4%            |
| **Mean $ P&L**                                      | **−$13**         | **−$64**          | **−$54**          |
| Breakeven half-spread                               | 0.16%            | 0.37%             | 0.12%             |
| Trades with every leg on a real print: n / mean / t | 89 / +1.4% / 0.3 | 46 / +4.0% / 0.65 | 40 / +9.0% / 1.7  |

Why this isn't close:

1. **The cost model charges half-spread on the full premium of every leg.** A calendar trades about 10× its net debit in premium on each side. That's why a 1% half-spread costs about 20% of capital.
2. **Breakeven in cents is below the minimum price step.** These are rough figures from the cost ladder (which is linear in commission). The total cost you can afford per leg per side is about **1.6¢ per share** for calendar-call, 2.8¢ for calendar-put and 1.1¢ for calendar-straddle, and that includes the $0.65 commission. Single options priced above $3 quote in 5¢ steps, so even a one-step-wide quote is a 2.5¢ half-spread. Near earnings, quotes are usually wider than that.
3. **The % mean is positive but the $ mean is negative.** The gains come from cheap calendars, and those have the widest spreads relative to their cost.
4. **The signal mostly lives in model-marked rows.** Only 8–10% of calendar trades have every leg on a real print. On that subset the t-stats fall to 0.3–1.7.
5. **Large caps don't rescue it.** The large-cap universe gives the same picture: +5.2% / t=2.15 before costs, breakeven 0.14%.

The one positive: the mechanism holds together. The remaining implied move falls 80% of the time, and the calendar collects that decay. So there's something real, it's just too small to pay for trading it.

## Where to get real spread data

- **QuantConnect does have it.** I checked their docs: the US Equity Options dataset (OPRA data via AlgoSeek, minute bars back to 2012) includes quote bars with bid/ask open/high/low/close. In a QC Research notebook you could pull bid/ask for your exact legs at entry and exit, which is about 1k trades × 2 legs × 2 times.
- **This repo already reads bid/ask.** [ib_options_repo.rs](file:///Users/mohamedali/worktrees/cs-rs/lilac-knoll/cs-rs/cs-data/src/ib_options_repo.rs) reads bid/ask minute bars from your IB collector. It's worth checking how many of the FY2025 earnings legs it covers.
- **Other vendors:** Polygon/Massive options quote flat files (your current vendor, on a higher plan), ThetaData (NBBO), ORATS (end-of-day bid/ask), or OptionMetrics via WRDS.

## Other ways to investigate

1. **Model costs in cents, not % of premium.**
   - Use spreads in cents per leg (1–3 price steps), and model calendars as a single combo order filled at mid ± k × the combo half-spread, with k = 0, 0.25, 0.5. A combo order can fill inside the legs' quoted spreads, and that's the one real lever you have.
   - The Rust report already computes `breakeven_dollars_per_leg_side`; the notebook just doesn't print it.
2. **Make sure the pre-cost edge is real before working on costs.**
   - Drop corporate-action rows and broken marks.
   - Compare $-weighted with %-weighted returns.
   - Check whether it holds quarter by quarter.
   - Recompute the deflated Sharpe with an honest trial count: H1–H6 × 2 universes × 11 vehicles, not just 11.
3. **Get more edge per premium dollar.**
   - Filter entries on things known at entry: front/back IV ratio, term-structure slope, implied move vs. past earnings moves.
   - Favour fewer legs: calendar-put has the best breakeven.
4. **Paper-trade the next earnings season** with combo limit orders at mid through IB, and log each fill against the NBBO mid. That gives you the real spread you pay.

If you want, I can add a section to the notebook with the breakeven in cents per leg, a cost table in price steps, and the robustness checks from point 2.
