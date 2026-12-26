# %% [markdown]
# # 02 — H2: Pre-Earnings Calm Drift (`7 → 2d`)
#
# **Plain-English idea:** Do stocks move less than implied in the 5 trading days before earnings
# so short vol or ATM pinning collects theta?
#
# **Vehicles to test:** `strangle-short` (default), `straddle-short`, `iron-butterfly-short`,
# `butterfly-call-long`. Change `VEHICLE` in the Config cell to inspect another.
#
# All statistics execute natively in Rust via `cs_rust`. Run in Zed/VS Code with `Shift+Enter`.

# %%
import sys
from pathlib import Path

for p in (Path(__file__).resolve().parent if "__file__" in globals() else Path.cwd() / "notebooks" / "hypothesis_mechanism", Path.cwd()):
    if (p / "hypothesis_mechanism_lib.py").exists():
        sys.path.insert(0, str(p))
        break

import hypothesis_mechanism_lib as hlib

plt = hlib.configure_style()

# --- Config ---------------------------------------------------------------
UNIVERSE = "unfiltered"        # "unfiltered" (ALL FY2025 earnings) or "largecap-10b"
VEHICLE = "strangle-short"     # strangle-short | straddle-short | iron-butterfly-short | butterfly-call-long
USE_STAGE1_CLEAN = False       # False = all executed rows in raw_df; True = Stage-1 clean (matches cs evaluate)

bundle = hlib.load_hypothesis_bundle(
    hid="H2",
    window="pre",
    universe=UNIVERSE,
    vehicle=VEHICLE,
    use_stage1_clean=USE_STAGE1_CLEAN,
)
raw_df = bundle["raw_df"]
events_df = bundle["events_df"]

hlib.print_dataset_summary(bundle)
hlib.display_df(hlib.format_flag_breakdown(raw_df))

# %% [markdown]
# ## 1. Do stocks stay calmer than implied? (Mechanism Distribution)
#
# Deduplicated once per `(symbol, earnings_date)`. Shows `|spot move| / diffusive implied` (below
# `1.0×` = calmer than implied) alongside `ΔIV` (vol points) across the pre-earnings window.

# %%
hlib.display_df(hlib.format_mechanism_table(bundle["result"]))

fig = hlib.plot_mechanism_chart(bundle, mech_cols=("realized_to_implied_move", "iv_change"))
hlib.show_fig(fig, hlib.figure_path(f"h2_pre_{UNIVERSE}_mechanism"))

# %% [markdown]
# ## 2. Distribution of P&L per trade (Dollars `$` & Unit Return `%` on $C_{\min}$)
#
# Explicit win vs. loss breakdown via `cs_rust.py_return_distribution` and
# `cs_rust.py_date_clustered_inference`. Notice `skew`, `payoff_ratio`, and `cvar95_loss%` for short vol.

# %%
hlib.display_df(hlib.format_focus_pnl_table(bundle))

fig = hlib.plot_pnl_distribution_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h2_pre_{UNIVERSE}_{VEHICLE}_pnl"))

# %% [markdown]
# ## 3. Does calm realized drift actually drive P&L? (Scatter + Fired vs. Failed)
#
# Left: `|move| / implied` vs. unit return `%`, colored by `all_print` (real prints vs. surface marks).
# Right: conditional mean return when `< 1.0×` (fired) vs. `>= 1.0×` (failed), plus mean Greek P&L
# when `has_daily_attr > 0`.

# %%
fig = hlib.plot_mechanism_scatter_and_cond_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h2_pre_{UNIVERSE}_{VEHICLE}_scatter"))

hlib.display_df(hlib.format_focus_conditional_table(bundle))

# %% [markdown]
# ## 4. Compare all H2 vehicles + Spread & Pure-Print sensitivity
#
# Pure numeric comparison across every instrument paired with H2 (`cs_rust.py_cost_stress_report`).
# Check exact breakeven half-spread (`be_hs%`) and pure-print mean (`pp_mean%`) for surface-mark bias.

# %%
hlib.display_df(hlib.format_hypothesis_comparison_table(bundle["result"]))

fig = hlib.plot_cost_and_prints_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h2_pre_{UNIVERSE}_compare"))

# %% [markdown]
# ## 5. Inspect real trades (Best 10 winners & Worst 10 losers)
#
# Sanity-check concrete trades driving the tails of `VEHICLE` (especially large pre-earnings shocks).

# %%
best_df, worst_df = hlib.extreme_trades_tables(bundle, n=10)
print(f"Top 10 winners — {VEHICLE} ({bundle['scope_label']}):")
hlib.display_df(best_df)
print(f"\nWorst 10 losers — {VEHICLE} ({bundle['scope_label']}):")
hlib.display_df(worst_df)
