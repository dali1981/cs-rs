# Mini-Plan: Hypothesis-First Mechanism & Payoff Validation (2 Rounds)

- **Implements Spec:** [`SPEC-hypothesis-mechanism-first-validation.md`](../../specs/SPEC-hypothesis-mechanism-first-validation.md)
- **Status Tracker:** [`STATUS.md`](STATUS.md)

## Why This Comes First
Before adding net-of-spread portfolio sweeps, feature conditioning, or new strategies (`S05` of `pure-signal-risk-allocation`), we want every existing result framed around **one plain-English market idea**:
- **Does the market mechanism happen?** (full distribution of `ΔIV`, `|move|/implied`, signed spot drift)
- **Does the matching instrument capture it?** (wins vs. losses, `mean_win_%`, `mean_loss_%`, `payoff_ratio`, return distribution on $C_{\min}$, breakeven half-spread, and conditional return when the mechanism fires vs. fails)

## Execution Sequence (`Helium` Dev → `Neon High` Review → `Helium` Improvement)

1. **Round 1 ([S01](sessions/S01-win-loss-and-mechanism-metrics.md)) — Win/Loss Breakdown & Mechanism Columns (Rust):**
   - Extend `ReturnDistribution` (`cs-domain/src/investment/pure_signal.rs`) and `compute_return_distribution` (`cs-analytics/src/investment/return_distribution.rs`) with `win_n`, `loss_n`, `flat_n`, `mean_win`, `mean_loss`, `median_win`, `median_loss`, and `payoff_ratio` (`mean_win / |mean_loss|`).
   - Export these new columns in `cs evaluate` Parquet/console summary (`cs-cli/src/output/investment_io.rs`, `cs-cli/src/commands/investment.rs`), plus optional `--drops <PATH>` opportunity-to-executed fill-rate reporting.
   - *(Optional small addition if needed for H5):* export `atm_iv_front_exit` / `atm_iv_back_exit` on `StructuredMatrixRow` so front-vs-back IV crush differential can be measured directly alongside trade-level `iv_change`.
   - Verify all Rust tests, clippy, `check_arch.sh`, and `demo_smoke`.

2. **Round 2 ([S02](sessions/S02-hypothesis-first-explorer-and-report.md)) — Hypothesis-First Explorer & Plain-English Scorecard (Python + Empirical Audit):**
   - Build `notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py` & `notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp.py`–`06_h6_earnings_directional_drift.py` (`# %%`, consuming FY2025 `cs matrix` + `cs evaluate` Parquet outputs with zero duplicated Rust pricing/stats).
   - Organize all output around the 6 plain-English hypotheses (**H1–H6**):
     - Side-by-side **Mechanism Distribution** (event-deduplicated `ΔIV`, `|move|/implied`, signed `spot_ret_pct`) and **Instrument Return Distribution** (wins vs. losses, `mean_win_%`, `mean_loss_%`, `payoff_ratio`, quantiles, `BE hs%`, `pure_print`).
     - **Mechanism → Payoff split:** conditional return & Greek P&L attribution (`vega`, `theta`, `gamma`, `delta`) when the hypothesized mechanism actually happened vs. did not happen.
   - Run on existing FY2025 unfiltered matrices AND a clean FY2025 `--min-market-cap 10B` large-cap matrix so we see whether liquidity / market cap changes the answer.
   - Write a crisp, plain-English verdict table in `audits/AUDIT-hypothesis-mechanism-scorecard.md` classifying each hypothesis as:
     - **Mechanism False** (the market move doesn't reliably happen),
     - **Mechanism True, Payoff Eaten** (the move happens, but theta/gamma/spread destroys the option P&L), or
     - **Mechanism True & Capturable** (real edge survives cost stress & pure-print check).
