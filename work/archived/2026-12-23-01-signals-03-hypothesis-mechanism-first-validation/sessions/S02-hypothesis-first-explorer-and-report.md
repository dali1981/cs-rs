# S02 — Hypothesis-First Explorer & Plain-English Scorecard (`notebooks/`, `audits/`)

- **Implements Spec:** [`SPEC-hypothesis-mechanism-first-validation.md`](../../../specs/SPEC-hypothesis-mechanism-first-validation.md) (§1–§3)
- **Status Tracker:** [`../STATUS.md`](../STATUS.md)
- **Status:** Done (Dev & Verification Complete)

## Scope
1. `notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py` & six interactive scripts `notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp.py`–`06_h6_earnings_directional_drift.py` (`# %%`, Zed / VS Code `Python (cs-rs)` kernel):
   - Consumes FY2025 `cs matrix` Parquet + `cs evaluate` Parquet outputs (zero duplicated Rust pricing/stats).
   - Produces one clear **Hypothesis Card** for each of **H1–H6**:
     - **Plain-English Idea** (what market behavior is being tested + which instrument expresses it).
     - **Mechanism Distribution** (event-deduplicated `(symbol, earnings_date)` histogram + summary stats of `iv_change`, `realized_to_implied_move`, signed `spot_ret_pct`: `% positive`, `mean`, `median`, `mean_up`, `mean_down`, `p5/p25/p75/p95`).
     - **Payoff Return Distribution** (wins vs. losses, `win_rate_%`, `mean_win_%`, `mean_loss_%`, `payoff_ratio`, return histogram/quantiles on $C_{\min}$, `breakeven_half_spread_%`, `pure_print_mean_%`).
     - **Conditional Mechanism → Payoff Table & Greek Attribution:** strategy return when the mechanism actually fired vs. failed, paired with mean `vega_pnl`, `theta_pnl`, `gamma_pnl`, `delta_pnl` to diagnose whether an edge fails because the idea is false or because theta/spread eats it.
2. Re-run `cs evaluate` on existing FY2025 unfiltered matrices AND run FY2025 `--min-market-cap 10B` large-cap matrices (`~/cs-rs-defects/results/hypothesis-mechanism-fy2025/`) to compare unfiltered vs. large-cap liquid behavior side-by-side.
3. Write `work/archived/2026-12-23-01-signals-03-hypothesis-mechanism-first-validation/audits/AUDIT-hypothesis-mechanism-scorecard.md` summarizing all 6 hypotheses with clear verdicts: **Mechanism False** / **Mechanism True, Payoff Eaten** / **Mechanism True & Capturable**.

## Verification
- `for s in notebooks/hypothesis_mechanism/0[1-6]_h*.py; do MPLBACKEND=Agg ~/.local/share/venvs/cs-rs/bin/ipython "$s" || exit 1; done` (exit 0)
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check_arch.sh`
- `git ls-files target results` empty
