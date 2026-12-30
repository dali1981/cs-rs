# Next Step: Distributions-First Research Methodology (Let Data Lead to Thresholds)

- **Context:** [`01_quantconnect-pre-earnings-research-and-backtest-plan.md`](01_quantconnect-pre-earnings-research-and-backtest-plan.md) · [`02_quantconnect-stage1-results.md`](02_quantconnect-stage1-results.md)
- **Status:** Note / Design Spec (not yet implemented)

---

## Core Principle

**Do not start by picking a threshold (`IV/RV <= 1.10`, `combo_spd <= 3%`, etc.) and treating that threshold as the research.**
Hardcoded cutoffs hide the shape of the relationship, invite overfitting (as we saw when `IV/RV <= 1.10` jumped to `+10.98%` in FY2025 and collapsed to `−0.67%` in FY2024), and lose information about tails, skewness, and regime stability.

Instead, **collect every valid trade row first, inspect full and conditional distributions, and only derive candidate rules after a smooth, economically sensible pattern repeats across years.**

---

## 1. Save ALL Trade-Level Rows First (No Upfront Cutoffs)

Run the QuantConnect data pull across multiple years (**FY2022–FY2025**) and save every valid trade row (into QuantConnect ObjectStore CSV/Parquet or a single DataFrame) **without** baking in thresholds like `IV/RV <= 1.10` or dropping wider spreads silently.

Each row should record:
- **Identity & timing:** `symbol`, `earnings_date`, `report_time` (`BMO`/`AMC`), `entry_date`, `exit_date`, `year`, `quarter`, `window` (`W15`/`W10`/`W5`/`W3`), `expiry_kind` (`front`/`monthly`), `dte_entry`, `dte_exit`.
- **Execution & quote quality (measured, not pre-filtered out):** `spot_entry`, `spot_exit`, `strike`, `debit`, `leg_spread_pct_max`, `combo_spread_usd`, `combo_spread_pct`, `has_corp_action`, `is_valid_quote`.
- **Volatility & mechanism features (continuous):** `iv_entry`, `iv_exit`, `rv_20d`, `iv_rv_ratio` (`iv_entry / rv_20d`), `front_iv`, `monthly_iv`, `term_ratio` (`front_iv / monthly_iv`), `delta_iv`, `delta_imp_move` (`Δ(σ√T)`).
- **Greek attribution (`$` per contract):** `vega_pnl`, `theta_pnl`, `gamma_pnl`, `delta_pnl`, `unexplained_pnl`.
- **Outcomes across fill assumptions:** `gross_mid_pnl`, `gross_mid_ret`, and net `$` / `%` at `k ∈ {0.00, 0.25, 0.50, 1.00}` (`+$0.65`/leg-side commission).

---

## 2. Plot Full Unconditional Distributions First

Before conditioning on anything, plot histograms / ECDFs (both `%` return and `$` P&L side-by-side) for:
- Trade return (`%` on debit) and dollar P&L (`$` per 1 contract) — immediately exposes skewness, outliers (e.g., `MSTR −$13,942`), and small-denominator distortions.
- Live spread (`combo_spread_pct` and leg half-spread in cents / `%`).
- Volatility features: `iv_entry`, `iv_rv_ratio`, `term_ratio`, `delta_iv`, and `delta_imp_move` (`Δ(σ√T)`).
- Greek components: `vega_pnl`, `theta_pnl`, `gamma_pnl`, and `unexplained_pnl`.

---

## 3. Plot Conditional Distributions by Bins (Continuous Feature → Outcome)

Instead of printing a single average for an arbitrary bucket, **bin each continuous feature (e.g., deciles or fixed readable bins) and plot the full distribution per bin** — mean, median, IQR (p25–p75), p10/p90 tails, win rate, and sample count `n` (boxplots, violin plots, or binned error-bar curves):

1. **Conditioned on `iv_entry`** (low IV vs. high IV)
2. **Conditioned on `iv_entry / rv_20d`** (cheap vs. rich implied vol relative to recent realized vol)
3. **Conditioned on `front_iv / monthly_iv`** (flat vs. steep/inverted term structure)
4. **Conditioned on `combo_spread_pct`** (tight vs. wide live quotes — see visually where spreads start eroding returns)
5. **Conditioned on holding window & DTE** (`W15`, `W10`, `W5`, `W3`, `front` vs. `monthly`, `dte_entry` bins)

**Crucial check — overlay by year / regime (`2022`, `2023`, `2024`, `2025`):**
Plot one curve/panel per year on the same axes to distinguish:
- **Real structural relationship:** smooth, same direction across 2022 (bear), 2023 (recovery), 2024 (AI rally), and 2025 (tariff shock / H2 calm).
- **1-year fluke / regime artifact:** steep slope in one year that flattens or flips sign in another (like `IV/RV <= 1.10` between 2025 and 2024).

---

## 4. Derive Thresholds *From* the Distributions — Then Validate Blind

Only **after** inspecting the multi-year conditional plots:
1. Pick a **broad, flat plateau** (never the sharpest single-bin peak).
2. State the economic reason why that region should outperform.
3. Freeze the exact rule **once**, then test it out-of-sample (e.g., hold out a year or run forward paper trading) inside a Stage 2 `QCAlgorithm` backtest.
