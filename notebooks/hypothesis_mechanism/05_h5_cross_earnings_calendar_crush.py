# %% [markdown]
# # 05 — H5: Cross-Earnings Front-IV Collapse (`-1 → +1d`)
#
# **Plain-English idea:** Front IV drops sharply across earnings — how do long calendars
# (*short front, long back*) perform against earnings jump gamma and back-IV crush?
#
# **Vehicles to test:** `calendar-call` (default), `calendar-put`, `calendar-straddle`.
# Change `VEHICLE` in the Config cell to inspect another.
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
VEHICLE = "calendar-call"      # calendar-call | calendar-put | calendar-straddle
USE_STAGE1_CLEAN = False       # False = all executed rows in raw_df; True = Stage-1 clean (matches cs evaluate)

bundle = hlib.load_hypothesis_bundle(
    hid="H5",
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
# ## 1. Does front-weighted IV drop across earnings? (Mechanism Distribution)
#
# Deduplicated once per `(symbol, earnings_date)`. Shows front-weighted `ΔIV` (vol points) alongside
# exact ATM straddle-implied jump ratio (`|spot move| / straddle_implied`).

# %%
hlib.display_df(hlib.format_mechanism_table(bundle["result"]))

fig = hlib.plot_mechanism_chart(bundle, mech_cols=("iv_change", "realized_to_straddle_implied"))
hlib.show_fig(fig, hlib.figure_path(f"h5_cross_{UNIVERSE}_mechanism"))

# %% [markdown]
# ## 2. Distribution of P&L per trade (Dollars `$` & Unit Return `%` on $C_{\min}$)
#
# Explicit win vs. loss breakdown via `cs_rust.py_return_distribution` and
# `cs_rust.py_date_clustered_inference`. Note how small debit floors magnify `%` tails on calendars.

# %%
hlib.display_df(hlib.format_focus_pnl_table(bundle))

fig = hlib.plot_pnl_distribution_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h5_cross_{UNIVERSE}_{VEHICLE}_pnl"))

# %% [markdown]
# ## 3. Does IV collapse actually drive calendar P&L? (Scatter + Fired vs. Failed)
#
# Left: front-weighted `ΔIV` vs. unit return `%`, colored by `all_print` (real prints vs. surface marks).
# Right: conditional mean return when `ΔIV < 0` (fired) vs. `ΔIV >= 0` (failed), plus mean Greek P&L
# when `has_daily_attr > 0`.

# %%
fig = hlib.plot_mechanism_scatter_and_cond_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h5_cross_{UNIVERSE}_{VEHICLE}_scatter"))

hlib.display_df(hlib.format_focus_conditional_table(bundle))

# %% [markdown]
# ## 4. Compare all H5 calendar vehicles + Spread & Pure-Print sensitivity
#
# Pure numeric comparison across `calendar-call`, `calendar-put`, and `calendar-straddle`
# (`cs_rust.py_cost_stress_report`). Check `be_hs%` and `pp_mean%` for surface-mark bias.

# %%
hlib.display_df(hlib.format_hypothesis_comparison_table(bundle["result"]))

fig = hlib.plot_cost_and_prints_chart(bundle)
hlib.show_fig(fig, hlib.figure_path(f"h5_cross_{UNIVERSE}_compare"))

# %% [markdown]
# ## 5. Inspect real trades (Best 10 winners & Worst 10 losers)
#
# Sanity-check concrete calendar trades (note `min_capital_floor`, `spot_ret_pct`, `iv_change`, `all_print`).

# %%
best_df, worst_df = hlib.extreme_trades_tables(bundle, n=10)
print(f"Top 10 winners — {VEHICLE} ({bundle['scope_label']}):")
hlib.display_df(best_df)
print(f"\nWorst 10 losers — {VEHICLE} ({bundle['scope_label']}):")
hlib.display_df(worst_df)
