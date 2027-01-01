# S05 — Follow-Up: Win/Loss Metrics, Net-of-Spread Stage 2/3 CLI, `$10B+` Large-Cap & Feature Conditioning

- **Implements Spec:** [`SPEC-pure-signal-risk-targeting-and-capital-allocation.md`](../../../specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md) (§3, §4, §5, §6)
- **Audit Evidence:** [`../audits/AUDIT-pure-signal-risk-allocation.md`](../audits/AUDIT-pure-signal-risk-allocation.md) (§5)
- **Status Tracker:** [`../STATUS.md`](../STATUS.md)
- **Status:** Superseded on 2027-01-01 by [2027-01-01-01-short-volatility-result-check](../../../input/2027-01-01-01-short-volatility-result-check/README.md)

## Why This Follow-Up Exists
Rounds S01–S04 completed and verified the 3-stage pipeline and ran Q3 2025 + full-year 2025 empirical audits on the unfiltered earnings universe. Four concrete gaps remain untested before drawing deployment or signal-selection conclusions (and item 1 directly feeds the upcoming [`hypothesis-mechanism-first-validation`](../../2026-12-23-01-signals-03-hypothesis-mechanism-first-validation/README.md) mini-plan).

## Scope
1. **Explicit Win/Loss Breakdown & Opportunity Conversion in Stage 1 (`cs-domain`, `cs-analytics`, `cs-backtest`, `cs-cli`):**
   - Add explicit fields to `ReturnDistribution`: `win_n`, `loss_n`, `flat_n`, `mean_win`, `mean_loss`, `median_win`, `median_loss`, `payoff_ratio` (`mean_win / |mean_loss|`), all on the same unit-return % basis (`min_capital`, `notional`, `expected_move`, `max_loss`, and `pure_print`).
   - Surface opportunity-to-executed and executed-to-clean conversion rates when drop-sidecar / opportunity counts are supplied to `cs evaluate`.
2. **Net-of-Spread Stage 2 & Stage 3 CLI Flags (`cs-cli`):**
   - Expose `--half-spread-pct <PCT>` and `--commission-per-leg-side <USD>` on `cs risk-sweep` and `cs allocate` (wiring directly into already-implemented `RiskTargetConfig::cost_stress` and `PortfolioAllocatorConfig::cost_stress_spec`), plus `--pure-print-only` filtering so Stage 2/3 curves can be evaluated net of spread and on traded prints directly.
3. **Apples-to-Apples `$10B+` Large-Cap FY2025 Empirical Run:**
   - Re-run FY2025 `cs matrix --min-market-cap 10B --daily-marks-output` (matching the prior Q3 decoupling audit universe) and compare Stage 1–3 metrics, `pure_print` share, and breakeven half-spreads against the unfiltered FY2025 run.
   - **Export `market_cap` (and symbol metadata) as raw columns on `StructuredMatrixRow`** so all studies run on ALL earnings events with zero CLI pre-filters and slice by market cap inside DataFrames.
4. **Feature-Conditioned OOS Validation on FY2025:**
   - Test whether conditioning on the organic surface features flagged in the prior Q3 audit (e.g., `theta_pct_spot`, `butterfly_25d_front`, `iv_term_ratio`) improves FY2025 OOS breakeven half-spread above `1%–2%` and DSR, or whether Q3 feature lifts decay out-of-sample.

## Verification
- `cargo test --workspace --no-fail-fast`
- `cargo clippy -p cs-domain --offline -- -D warnings`
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check_arch.sh`
- `MPLBACKEND=Agg ~/.local/share/venvs/cs-rs/bin/ipython notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py`
