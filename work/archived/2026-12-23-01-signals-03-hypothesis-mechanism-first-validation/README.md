# Initiative: Hypothesis-First Mechanism & Payoff Validation

**Where it came from:** Feature work started on 2026-12-23: [testing each market idea before its trade](../../specs/SPEC-hypothesis-mechanism-first-validation.md). It builds on the initiatives on [separating signals from structures](../2026-12-23-01-signals-01-signal-structure-decoupling/README.md) and [signal evaluation and allocation](../2026-12-23-01-signals-02-pure-signal-risk-allocation/README.md).

- **State:** `archived` (2027-01-01); both sessions done. Executed via Rust `cs_rust` PyO3 FFI + `# %%` Python explorer.
- **Implements Spec:** [`SPEC-hypothesis-mechanism-first-validation.md`](../../specs/SPEC-hypothesis-mechanism-first-validation.md)
- **Prerequisite Initiatives:**
  - [`work/archived/2026-12-23-01-signals-01-signal-structure-decoupling/`](../2026-12-23-01-signals-01-signal-structure-decoupling/README.md) (`Done`)
  - [`work/archived/2026-12-23-01-signals-02-pure-signal-risk-allocation/`](../2026-12-23-01-signals-02-pure-signal-risk-allocation/README.md) (`S01`–`S04 Done`, `S05 Planned`)
- **Actionable Mini-Plan:** [`PLAN.md`](PLAN.md)
- **Status Tracker:** [`STATUS.md`](STATUS.md)

## Goal

Put a **simple, plain-English economic idea** in front of every backtest result — before any further allocation or feature complexity:
1. State the hypothesis (e.g., *"Implied volatility rises ahead of earnings"*, *"Cross-earnings IV crush exceeds realized spot move"*).
2. Measure the **distribution of the underlying market mechanism itself** (deduplicated per event: e.g., distribution of `ΔIV`, `|spot move| / implied move`, signed `spot_ret_pct`).
3. Measure the **return distribution of the matching instrument(s)** with explicit wins vs. losses (`win_rate`, `mean_win_%`, `mean_loss_%`, `payoff_ratio`, quantiles, breakeven spread, pure-print check) **and** conditional return when the mechanism actually occurs vs. fails (plus Greek attribution `vega` vs. `theta` vs. `gamma`).

## Executable Sessions

| Session | Round | Scope | Status |
|---|---|---|---|
| [S01](sessions/S01-win-loss-and-mechanism-metrics.md) | 1 | Add explicit win/loss breakdown + `MechanismDistribution` / `HypothesisEvaluation` kernels in Rust (`cs-domain`, `cs-analytics`, `cs-cli`) and expose native PyO3 FFI bindings in `cs-python` (`cs_rust`) + `scripts/install_cs_rust.sh` | Done |
| [S02](sessions/S02-hypothesis-first-explorer-and-report.md) | 2 | Hypothesis-first interactive scripts (`notebooks/hypothesis_mechanism/01_h1_*.py`–`06_h6_*.py` + `notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py`) & plain-English empirical scorecard (`audits/AUDIT-hypothesis-mechanism-scorecard.md`) on FY2025 (unfiltered + `$10B+` large-cap) | Done |

## Empirical Audits

- [AUDIT-hypothesis-mechanism-scorecard.md](audits/AUDIT-hypothesis-mechanism-scorecard.md) — FY2025 Unfiltered vs. `$10B+` Large-Cap empirical scorecard for **H1–H6** (via `cs_rust` PyO3 FFI).
