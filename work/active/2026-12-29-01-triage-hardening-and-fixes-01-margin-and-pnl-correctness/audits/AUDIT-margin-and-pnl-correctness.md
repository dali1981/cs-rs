# AUDIT: margin and P&L correctness

- **Date:** 2026-12-29
- **Initiative:** [`README.md`](../README.md)
- **Source:** [`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md) (`TRG-01`, `TRG-02`, `TRG-03`)

All three findings were verified against the live codebase on 2026-12-29.

---

## 1. `TRG-01`: `RegTOptionEngine::iron_butterfly_margin` double-scales `qty > 1`

- **Status:** Done, session `S01`.
- **Location:** [`cs-domain/src/accounting/bpr/mod.rs:402-415`](../../../../cs-domain/src/accounting/bpr/mod.rs#L402-L415)
- **Verified code:**
  - Line 402: `let qty = Decimal::from(center_call.qty.unsigned_abs());`
  - Lines 403–405: `let net_premium = legs.iter().fold(Decimal::ZERO, |acc, leg| { acc + (Decimal::from(leg.qty) * leg.mark_premium.value()) });`
  - Lines 407–415: converts `net_premium.abs()` to per-contract, passes to `self.calc.iron_butterfly_margin(net_premium, PerShare::new(wing_width).to_per_contract())`, and multiplies `per_contract.value() * qty`.
- **Comparison with sibling methods:** `standard_butterfly_margin`, `condor_margin`, and `iron_condor_margin` in the same file fold `Decimal::from(leg.qty.signum()) * leg.mark_premium.value()`.
- **Impact:** For `|qty| == 1`, results match; for `|qty| > 1`, `net_premium` is multiplied by `|qty|` before subtracting from per-share `wing_width`, silently understating Reg-T margin (and clamping to `0` once `|qty| * net_credit >= wing_width`).

---

## 2. `TRG-02`: `build_bpr_contexts` silently substitutes entry spot when exit spot fails `Decimal::try_from`

- **Status:** Done, session `S01`.
- **Location:** [`cs-backtest/src/engine/runner/mod.rs:60-79`](../../../../cs-backtest/src/engine/runner/mod.rs#L60-L79)
- **Verified code:**
  - Line 69: `let fallback_spot = contexts[0].spot;`
  - Line 70: `let exit_spot = Decimal::try_from(sim.exit_spot).unwrap_or(fallback_spot);`
- **Caller:** [`cs-backtest/src/engine/runner/mod.rs:154`](../../../../cs-backtest/src/engine/runner/mod.rs#L154) (`simulate_and_finalize_trade`), which passes `&bpr_contexts` into `enrichment::attach_post_trade_enrichments` at line 201.
- **Impact:** If `sim.exit_spot` is non-finite (`NaN`, `±Infinity`) or outside `Decimal` range, BPR evaluation silently fabricates an exit context using the entry spot instead of omitting/degrading BPR explicitly.

---

## 3. `TRG-03`: `BacktestResult::total_pnl()` / `avg_pnl()` sum option-leg P&L only while `win_rate()` uses hedge-included P&L

- **Status:** Done, session `S02`. The line numbers below describe the code before the fix.
- **Location:** [`cs-backtest/src/engine/backtest_use_case/results.rs:102-145`](../../../../cs-backtest/src/engine/backtest_use_case/results.rs#L102-L145)
- **Verified code:**
  - `win_rate()` (lines 102–114): filters `r.net_total_pnl() > Decimal::ZERO` (hedge-included).
  - `total_pnl()` (lines 116–118): sums `r.pnl()` (option-leg only).
  - `avg_pnl()` (lines 121–127): divides `self.total_pnl()` by `self.results.len()` (option-leg only).
  - `total_hedge_pnl()` (lines 135–137): sums `r.hedge_pnl()`.
  - `total_pnl_with_hedge()` (lines 140–145): sums `r.total_pnl_with_hedge().unwrap_or(r.pnl())`.
- **Verified callers across the workspace:**
  - [`cs-cli/src/output/backtest.rs:35-78`](../../../../cs-cli/src/output/backtest.rs#L35-L78): uses `result.win_rate()`, `result.total_pnl()` (labeled `"Option P&L"` when hedging is enabled), `result.total_hedge_pnl()`, and `result.total_pnl_with_hedge()`.
  - [`cs-cli/src/output/backtest.rs:332`](../../../../cs-cli/src/output/backtest.rs#L332): `display_trading_costs` pairs `result.total_gross_pnl()` (option-leg) with `result.total_pnl()` (option-leg).
  - [`cs-backtest/src/reporting.rs:117-121`](../../../../cs-backtest/src/reporting.rs#L117-L121): manually branches `if self.has_hedging() { self.total_pnl_with_hedge() } else { self.total_pnl() }`.
  - [`cs-app/examples/run_backtest.rs:45-47`](../../../../cs-app/examples/run_backtest.rs#L45-L47): prints `result.total_pnl_with_hedge()`, `result.avg_pnl()` (option-only!), and `result.win_rate()` (hedge-included!).
  - [`cs-python/src/backtest.rs:200-201, 331-333`](../../../../cs-python/src/backtest.rs#L331-L333): exposes `result.win_rate()`, `result.total_pnl()`, `result.avg_pnl()`.
  - Tests: [`cs-backtest/src/engine/backtest_use_case/results_tests.rs:63,65,89`](../../../../cs-backtest/src/engine/backtest_use_case/results_tests.rs#L63-L89), [`cs-backtest/tests/run_contract_spec.rs:87-88`](../../../../cs-backtest/tests/run_contract_spec.rs#L87-L88).
