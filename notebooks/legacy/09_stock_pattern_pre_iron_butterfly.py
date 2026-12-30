# %% [markdown]
# # 09 — Per-Stock Pattern & Feature Clustering: Pre-Earnings Short Iron Butterfly (7 -> 2 d)
#
# Companion study to `04_pre_earnings_iron_butterfly_audit.py`. Two questions:
#
# **Part A — Does the pattern repeat per stock?** Group trades by underlying and test
# whether each stock's P&L is *persistently* signed over time (t-stat, first-half vs
# second-half agreement, bootstrap CI) — not just large. Also: how concentrated is total
# P&L across symbols?
#
# **Part B — Features from stock history.** Momentum over the last quarter (~63 trading
# days) and semester (~126 days), realized vol over those windows, distance from the
# 52-week high — plus artifact features (entry IVs, IV ratio, DTE, net greeks).
#
# **Part C — Regression.** Is `pnl_pct` predictable from those features? Robust OLS +
# leave-one-stock-out OOS R² (in-sample R² is optimistic on correlated per-stock trades).
#
# **Part D — Clustering.** Regression R² ≈ 0 does **not** mean there is no structure.
# Cluster trades on the features (k by silhouette), compute strategy statistics per
# cluster, and permutation-test whether clusters separate P&L more than random partitions.
#
# Run in Zed: select a kernel, then Shift+Enter through the cells.

# %%
import sys
from pathlib import Path

for p in (Path.cwd(), Path.cwd() / "notebooks" / "legacy"):
    if (p / "strategy_pattern_lib.py").exists():
        sys.path.insert(0, str(p))
        break

import strategy_pattern_lib as spl

plt = spl.configure_style()

# --- Config ---------------------------------------------------------------
RUN_FILE = "pre-iron-butterfly.json"
# Daily bars per symbol: {PRICE_HISTORY_DIR}/{SYMBOL}.csv|parquet with date + close columns.
# Leave as None to use artifact features only (entry IVs, DTE, greeks, ...).
PRICE_HISTORY_DIR = None

RUN_DIR = spl.find_run_dir()
art = spl.load_run_artifact(RUN_DIR / RUN_FILE)
df = spl.trades_df(art)

print(f"Strategy kind : {art['strategy_kind']}")
print(f"Artifact      : {art['source']}")
print(f"Trades        : {len(df)} (plus {df.attrs['n_failed']} failed entries dropped)")
print(f"Symbols       : {df['symbol'].nunique()}")
print(f"Period        : {df['entry_time'].min()} -> {df['entry_time'].max()}")

# %% [markdown]
# ## Part A — Does the pattern repeat per stock?
#
# `classification` rules: `t_stat >= 1.5` **and** sign agreement between the first and
# second half of the stock's trades (or >= 70% same-sign with n >= 4) → *persistent*.
# Big mean with low |t| or inconsistent halves → the "pattern" is noise or one outlier.

# %%
stock_stats = spl.per_stock_stats(df)
print(f"Classification counts:\n{stock_stats['classification'].value_counts()}\n")
stock_stats.round(2)

# %%
spl.concentration(df, k=3)

# %%
spl.plot_per_stock(df, stock_stats)
plt.show()

# %% [markdown]
# ## Part B — Features
#
# Set `PRICE_HISTORY_DIR` in the config cell to add momentum / realized-vol /
# 52w-high features from daily bars. Without it, artifact features are used.

# %%
feats = spl.build_features(df, price_dir=PRICE_HISTORY_DIR)
feature_cols = feats.attrs["feature_cols"]
print(f"Features ({len(feature_cols)}): {feature_cols}")
feats[feature_cols].describe().T.round(3)

# %% [markdown]
# ## Part C — Regression: is PnL predictable from the features?
#
# Robust (HC1) OLS of `pnl_pct` on standardized features. The number to trust is the
# **leave-one-stock-out OOS R²**: each symbol is predicted by a model fit on the others,
# so a stock-specific pattern cannot leak into its own prediction.

# %%
study_reg = spl.regression_study(feats)
if study_reg:
    display(study_reg["fit"]["table"].round(4))
    display(study_reg["univariate"].round(4))
    spl.plot_regression(feats, study_reg)
    plt.show()

# %% [markdown]
# ## Part D — Cluster on features, then compute strategy stats per cluster
#
# k is chosen by silhouette (override with `k=...`). The permutation test compares the
# between-cluster dispersion of `pnl_pct` against random partitions of the same sizes —
# the guard against "discovering" clusters that are pure noise.

# %%
study_cl = spl.cluster_study(feats, n_perm=500)
if study_cl:
    display(study_cl["cluster_tbl"].round(2))
    print("\nWhat characterizes each cluster (mean standardized feature values):")
    display(spl.cluster_feature_profile(study_cl))
    spl.plot_clusters(feats, study_cl)
    plt.show()

# %% [markdown]
# ## Verdict
#
# Read the four parts together:
# - **A**: which symbols carry the strategy, and whether their edge is persistent or a
#   few outliers.
# - **B/C**: whether stock-history features make P&L predictable out-of-sample.
# - D: whether the feature space contains *regimes* — clusters with distinct P&L
#   profiles — even when the linear regression found nothing. If the permutation p-value
#   is small and some clusters have |t-stat| > 2, the strategy can be conditioned on the
#   cluster (trade only favorable regimes) even if no single feature predicts P&L.
#
# Iron-butterfly note: this is a short-credit structure with bounded max loss, so also
# check the per-cluster `mean_pnl_$` against the wing width used in the run — clusters
# with high win rate but negative mean are the classic short-vol trap the audit gates
# (04) already flag.
#
# Compare this notebook against 06/07/08 for the other strategies.
