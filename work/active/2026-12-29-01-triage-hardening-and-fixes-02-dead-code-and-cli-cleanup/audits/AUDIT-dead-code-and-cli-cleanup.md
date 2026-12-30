# AUDIT: dead code and CLI cleanup

- **Date:** 2026-12-30
- **Initiative:** [`README.md`](../README.md)
- **Source:** [`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md) (`TRG-10`, `TRG-11`, `TRG-12`, `TRG-13`)

All four findings were verified against the live codebase on `origin/main` (`e4596d0`) on 2026-12-30.

---

## 1. `TRG-10`: Unused `simulate_with_hedging` and test-only `execute_priced_trade`

- **Status:** Done in `S01`. Locations below are from before the change.
- **Locations:**
  - [`cs-position/src/hedging/engine.rs:285-339`](../../../../cs-position/src/hedging/engine.rs#L285-L339): `pub async fn simulate_with_hedging<T>` — zero callers across the workspace; re-exported in [`cs-position/src/hedging/mod.rs:10`](../../../../cs-position/src/hedging/mod.rs#L10), [`cs-position/src/lib.rs:18`](../../../../cs-position/src/lib.rs#L18), and [`cs-backtest/src/lib.rs:29`](../../../../cs-backtest/src/lib.rs#L29), and mentioned in module doc comment [`cs-position/src/hedging/engine.rs:24`](../../../../cs-position/src/hedging/engine.rs#L24). All live callers use `simulate_with_hedging_prepriced`.
  - [`cs-backtest/src/engine/runner/mod.rs:255-336`](../../../../cs-backtest/src/engine/runner/mod.rs#L255-L336): `pub async fn execute_priced_trade<T>` — re-exported in [`cs-backtest/src/lib.rs:33`](../../../../cs-backtest/src/lib.rs#L33); zero production callers. Called only by [`cs-backtest/src/engine/runner/lifecycle_tests.rs:280`](../../../../cs-backtest/src/engine/runner/lifecycle_tests.rs#L280) and [`cs-backtest/tests/read_failures_stay_loud.rs:357,431,730,762`](../../../../cs-backtest/tests/read_failures_stay_loud.rs#L357) (where `assert_runner_and_matrix_abort` already exercises the production runner and matrix entry points right above each call).

---

## 2. `TRG-11`: Unused `BacktestResult` accounting helper methods

- **Status:** Done in `S01`. Locations below are from before the change.
- **Location:** [`cs-backtest/src/engine/backtest_use_case/results.rs:298-441`](../../../../cs-backtest/src/engine/backtest_use_case/results.rs#L298-L441).
- **Verified methods (0 callers across the workspace):**
  - `capital_weighted_return(&self) -> f64` (line 298)
  - `total_capital_deployed(&self) -> Decimal` (line 335)
  - `return_on_capital(&self) -> f64` (line 349)
  - `return_basis_coverage(&self) -> (usize, usize)` (line 427)
- **Live owner:** `cs_domain::TradeStatistics` via `BacktestResult::accounting_statistics()` / `accounting_statistics_for_basis()`.

---

## 3. `TRG-12`: Duplicate discarded `compute_atm_ivs` call in `GenerateIvTimeSeriesUseCase`

- **Status:** Done in `S02`. Locations below are from before the change.
- **Location:** [`cs-studies/src/atm_iv_use_case.rs:194-201`](../../../../cs-studies/src/atm_iv_use_case.rs#L194-L201).
- **Verified code:** `let _results = self.atm_computer.compute_atm_ivs(&options, spot_f64, pricing_time, &config.maturity_targets, config.maturity_tolerance, atm_method);` — return value is discarded immediately before `compute_rolling_ivs` / `compute_constant_maturity_ivs` compute the ATM IVs.

---

## 4. `TRG-13`: `cs --help` still describes the CLI as `"Calendar Spread Backtest CLI"`

- **Status:** Done in `S02`. Locations below are from before the change.
- **Location:** [`cs-cli/src/cli.rs:11,14`](../../../../cs-cli/src/cli.rs#L11-L14).
- **Verified code:** Doc comment `/// Calendar Spread Backtest CLI` and clap attribute `#[command(about = "Calendar Spread Backtest CLI")]`. Existing guard in `scripts/check_arch.sh:274` only bans `"Calendar Spread Backtest - Rust Edition"`.
