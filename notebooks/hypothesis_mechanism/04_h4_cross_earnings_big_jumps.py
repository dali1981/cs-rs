# %% [markdown]
# # 04 — H4: Cross-Earnings Fat-Tail Jumps (`-1 → +1d`)
#
# **Plain-English idea:** Do earnings surprises beat the priced ATM straddle move often and big
# enough to pay for long volatility?
#
# **Vehicles to test:** `straddle-long` (default), `strangle-long`. Change `VEHICLE` in the Config
# cell to inspect the other.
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
VEHICLE = "straddle-long"      # straddle-long | strangle-long
USE_STAGE1_CLEAN = False       # False = all executed rows in raw_df; True = Stage-1 clean (matches cs evaluate)

bundle = hlib.load_hypothesis_bundle(
    hid="H4",
    window="cross",
    universe=UNIVERSE,
    vehicle=VEHICLE,
    use_stage1_clean=USE_STAGE1_CLEAN,
)
raw_df = bundle["raw_df"]
events_df = bundle["events_df"]

hlib.print_dataset_summary(bundle)
hlib.display_df(hlib.format_flag_breakdown(raw_df))

# %% [markdown]
# ## 1. How often do jumps beat the implied move? (Mechanism Distribution)
#
# Table shows diffusive implied ratio, exact ATM straddle-implied ratio, tail exceedance rates
# (`>1.0×`, `>1.5×`, `>2.0×`), and `|spot return %|`. Chart shows exact straddle ratio and `|spot ret %|`.

# %%
hlib.display_df(hlib.format_mechanism_table(bundle["result"]))

fig = hlib.plot_mechanism_chart(bundle, mech_cols=("realized_to_straddle_implied", "abs_spot_ret_pct"))
hlib.show_fig(fig, hlib.figure_path(f"h4_cross_{UNIVERSE}_mechanism"))

# %% [markdown]
# ## 2. Distribution of P&L per trade (Dollars `$` & Unit Return `%` on $C_{\min}$)
#
# Explicit win vs. loss breakdown via `cs_rust.py_return_distribution` and
# `cs_rust.py_date_clustered_inference`. Long vol relies on right-tail `payoff_ratio` and `skew`.

# %%
hlib.display_df(hlib.format_focus_pnl_table(bundle))

fig = hlib.plot_pnl_distribution_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h4_cross_{UNIVERSE}_{VEHICLE}_pnl"))

# %% [markdown]
# ## 3. Do surprise jumps actually pay for long vol? (Scatter + Fired vs. Failed)
#
# Left: `|move| / implied` vs. unit return `%`, colored by `all_print` (real prints vs. surface marks).
# Right: conditional mean return when `> 1.0×` (fired) vs. `<= 1.0×` (failed), plus mean Greek P&L
# when `has_daily_attr > 0`.

# %%
fig = hlib.plot_mechanism_scatter_and_cond_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h4_cross_{UNIVERSE}_{VEHICLE}_scatter"))

hlib.display_df(hlib.format_focus_conditional_table(bundle))

# %% [markdown]
# ## 4. Compare all H4 vehicles + Spread & Pure-Print sensitivity
#
# Pure numeric comparison across `straddle-long` and `strangle-long` (`cs_rust.py_cost_stress_report`).
# Check exact breakeven half-spread (`be_hs%`) and pure-print mean (`pp_mean%`).

# %%
hlib.display_df(hlib.format_hypothesis_comparison_table(bundle["result"]))

fig = hlib.plot_cost_and_prints_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h4_cross_{UNIVERSE}_compare"))

# %% [markdown]
# ## 5. Inspect real trades (Best 10 winners & Worst 10 losers)
#
# Sanity-check concrete tail winners and IV-crush losers for `VEHICLE`.

# %%
best_df, worst_df = hlib.extreme_trades_tables(bundle, n=10)
print(f"Top 10 winners — {VEHICLE} ({bundle['scope_label']}):")
hlib.display_df(best_df)
print(f"\nWorst 10 losers — {VEHICLE} ({bundle['scope_label']}):")
hlib.display_df(worst_df)
