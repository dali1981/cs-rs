# S04 — Interactive Explorer & Multi-Quarter Empirical Validation (`notebooks/`, `audits/`)

- **Implements Spec:** [`SPEC-pure-signal-risk-targeting-and-capital-allocation.md`](../../../specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md) (§2, §6, §7)
- **Status Tracker:** [`../STATUS.md`](../STATUS.md)
- **Status:** Done

## Scope
1. `notebooks/signal_risk_allocation/portfolio_lib.py` & `notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py` (`# %%`, Zed / VS Code `Python (cs-rs)` kernel):
   - Consumes Rust `cs evaluate`, `cs risk-sweep`, and `cs allocate` Parquet outputs (zero duplicated pricing or sizing math).
   - Visualizes:
     - Stage 1: pure unit-return distributions (violin/tail quantiles, skew/kurtosis, cluster-adjusted t-stat vs PSR/DSR, breakeven half-spread frontier, `all_clean` vs `pure_print_only`).
     - Stage 2: Target-Risk Dependency curves (`realized_vol vs target_vol`, `CAGR/Sharpe/Calmar/MaxDD vs target_vol`, `min_lot skip rate vs equity`, `min_viable_equity` by vehicle).
     - Stage 3: Sleeve correlation vs downside tail-correlation heatmaps, allocator weight comparison (`EW`, `IVP`, `ERC`, `ShrinkageMV`, `CVaR`), and walk-forward OOS portfolio equity & BPR utilization.
2. Re-run Q3 2025 `cs matrix` with `--daily-marks-output` (pre-earnings & cross-earnings) and run `cs evaluate` / `cs risk-sweep` / `cs allocate` (with explicit `is_in_sample_only = true` disclosure for single-quarter Stage 3).
3. Run multi-quarter `cs matrix` over available multi-quarter history (`2024–2025` or full available clean span) to validate Stage 2 risk-targeting stability and Stage 3 walk-forward OOS capital allocation honestly.
4. Write point-in-time empirical audit report under `audits/AUDIT-pure-signal-risk-allocation.md`.

## Verification
- `ipython notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py` (exit 0)
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check.sh full`
- `scripts/check.sh guard`
