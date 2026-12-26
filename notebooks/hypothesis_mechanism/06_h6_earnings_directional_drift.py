# %% [markdown]
# # 06 — H6: Earnings Directional Drift (`pre 7→2d` & `cross -1→+1d`)
#
# **Plain-English idea:** Do stocks systematically drift up or down around earnings?
#
# **Config options:** Flip `WINDOW = "cross"` or `"pre"`, and test `VEHICLE = "vertical-call-long"`
# (default, tests drift `> 0`) or `"vertical-put-long"` (tests drift `< 0`).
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
UNIVERSE = "unfiltered"         # "unfiltered" (ALL FY2025 earnings) or "largecap-10b"
WINDOW = "cross"                # "cross" (-1->+1d) or "pre" (7->2d)
VEHICLE = "vertical-call-long"  # vertical-call-long | vertical-put-long
USE_STAGE1_CLEAN = False        # False = all executed rows in raw_df; True = Stage-1 clean (matches cs evaluate)

bundle = hlib.load_hypothesis_bundle(
    hid="H6",
    window=WINDOW,
    universe=UNIVERSE,
    vehicle=VEHICLE,
    use_stage1_clean=USE_STAGE1_CLEAN,
)
raw_df = bundle["raw_df"]
events_df = bundle["events_df"]

hlib.print_dataset_summary(bundle)
hlib.display_df(hlib.format_flag_breakdown(raw_df))

# %% [markdown]
# ## 1. Is there systematic directional drift? (Mechanism Distribution)
#
# Deduplicated once per `(symbol, earnings_date)`. Signed `spot_ret_pct` (`%`) shows whether the
# underlying drifts positive (`> 0%`) or negative (`< 0%`) in the selected `WINDOW`.

# %%
hlib.display_df(hlib.format_mechanism_table(bundle["result"]))

fig = hlib.plot_mechanism_chart(bundle, show_secondary=False)
hlib.show_fig(fig, hlib.figure_path(f"h6_{WINDOW}_{UNIVERSE}_mechanism"))

# %% [markdown]
# ## 2. Distribution of P&L per trade (Dollars `$` & Unit Return `%` on $C_{\min}$)
#
# Explicit win vs. loss breakdown via `cs_rust.py_return_distribution` and
# `cs_rust.py_date_clustered_inference`. Vertical spreads have bounded dollar risk and reward.

# %%
hlib.display_df(hlib.format_focus_pnl_table(bundle))

fig = hlib.plot_pnl_distribution_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h6_{WINDOW}_{UNIVERSE}_{VEHICLE}_pnl"))

# %% [markdown]
# ## 3. Does spot drift drive vertical-spread P&L? (Scatter + Fired vs. Failed)
#
# Left: signed `spot_ret_pct` vs. unit return `%`, colored by `all_print` (real prints vs. surface marks).
# Right: conditional mean return when direction matches `VEHICLE` (fired) vs. opposite (failed).

# %%
fig = hlib.plot_mechanism_scatter_and_cond_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h6_{WINDOW}_{UNIVERSE}_{VEHICLE}_scatter"))

hlib.display_df(hlib.format_focus_conditional_table(bundle))

# %% [markdown]
# ## 4. Compare call vs. put verticals + Spread & Pure-Print sensitivity
#
# Pure numeric comparison across `vertical-call-long` and `vertical-put-long`
# (`cs_rust.py_cost_stress_report`). Check `be_hs%` and `pp_mean%` for surface-mark bias.

# %%
hlib.display_df(hlib.format_hypothesis_comparison_table(bundle["result"]))

fig = hlib.plot_cost_and_prints_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h6_{WINDOW}_{UNIVERSE}_compare"))

# %% [markdown]
# ## 5. Inspect real trades (Best 10 winners & Worst 10 losers)
#
# Sanity-check concrete directional trades driving the tails of `VEHICLE`.

# %%
best_df, worst_df = hlib.extreme_trades_tables(bundle, n=10)
print(f"Top 10 winners — {VEHICLE} ({bundle['scope_label']}):")
hlib.display_df(best_df)
print(f"\nWorst 10 losers — {VEHICLE} ({bundle['scope_label']}):")
hlib.display_df(worst_df)
