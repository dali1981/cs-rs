# Status: Signal × Payoff Structure Decoupling

- **Implements Spec:** [`SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md`](../../specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md)
- **Initiative Home:** [`README.md`](README.md)
- **Plan:** [`PLAN.md`](PLAN.md)
- **Audit:** [`audits/AUDIT-current-strategy-vehicle-coupling.md`](audits/AUDIT-current-strategy-vehicle-coupling.md) · [`audits/AUDIT-2026-12-23-strategy-recap-and-organic-hypothesis-diagnostics.md`](audits/AUDIT-2026-12-23-strategy-recap-and-organic-hypothesis-diagnostics.md)

## Round Tracker

| Round | Session | Dev (`pro`) | Review (`pro`) | Improvement (`pro`) | Verification | Status |
|---|---|---|---|---|---|---|
| 1 | [S01](sessions/S01-domain-and-strategy-decoupling.md) | Done (263 + 24 tests) | Done (0 critical, 7 major) | Done (all 8 fixes applied) | Passed (`cs-domain` 265, `cs-strategy` 30, clippy 0, fast 56/56 + 86/86) | Done |
| 2 | [S02](sessions/S02-pricing-position-and-matrix-runner.md) | Done (`cs-pricing` 43, `cs-position` 30+1, `cs-backtest` 48+6+1+3) | Done (3 critical, 7 major) | Done (all findings fixed) | Passed (`cs-domain` 269, `cs-pricing` 43, `cs-position` 32+1, `cs-backtest` 50+6+1+3, clippy 0, `check_arch.sh` 56/56 + 86/86 + 0 warn) | Done |
| 3 | [S03](sessions/S03-cli-dataframe-export-and-hypothesis-diagnostics.md) | Done (`cs matrix`, `structured_df.rs`, `hypothesis_lib.py`, `11_organic_hypothesis_explorer.py`) | Done (2 critical, 8 major, 8 minor) | Done (all critical/major + targeted minor cleanups applied) | Passed (`cs-backtest` 51, `cs-position` 32+1, `cs-cli` 84+1+5, `demo_smoke` 2, `check_arch.sh` 56/56 + 86/86 + 0 warn; Q3 2025 runs + explorer exit 0) | Done |

## Round Review Logs

### Closeout (`2026-12-23`, branch `refactor/signal-structure-decoupling`)
- Eliminated all 6 error-hiding fallbacks; validated exact parity across all 7 legacy strategies & NVDA demo (`max-loss` `0/1 → 1/1` in `fixtures/demo_golden.txt`); removed `cs-strategy/src/strategies/` and unified `BacktestUseCase::execute` onto `ComposedStrategy` (`0` legacy refs).
- Upgraded `cs matrix` to 11 standalone elementary structures (`strangle-long/short` added), replaced paired `A − B` strategy subtractions with Engine Sanity Checks, added Capital + Peak Concurrent Capital + `$0.65`/side indicative commission reporting (unknown bid-ask spread caveat explicit), and saved full results to [`AUDIT-2026-12-23-strategy-recap-and-organic-hypothesis-diagnostics.md`](audits/AUDIT-2026-12-23-strategy-recap-and-organic-hypothesis-diagnostics.md).
- `refactor/glm-flash` (`f50bb18`) was audited and NOT merged to `main` (`6ab974d`) due to 8 blockers documented in the audit report.

### Round 3 — `S03` (`cs-cli`, `cs-position`, `cs-backtest`, `notebooks/`)
- **Review findings (2 critical, 8 major, 8 minor):**
  - Hedged `total_pnl` divided by unhedged option-only `capital_required_val` in `structured_df.rs` and `commands/matrix.rs`.
  - Temporal OOS split used date-index fraction without purging overlapping holding windows (`train.exit_dt < test.entry_dt`), and lacked `date_group_kfold` / `NaT` guards (`hypothesis_lib.py`).
  - `MatrixArgs::to_backtest_args()` overwrote TOML `min_exit_dte`; `validate_for_matrix()` still tripped on unused single-spread fields; `--min-straddle-dte` rejected `0`.
  - `CalendarStraddle` was still flagged as static-arb despite deep-ITM European put `r > 0` discounting (`structured_trade_impl.rs`).
  - Missing provenance columns (`entry/exit_parity_legs`, `entry/exit_stale_legs`, `entry/exit_pricing_conditions`, `option_ret_on_capital_pct`), expanded `FORBIDDEN_PREDICTOR_COLS`, silent `.drop_duplicates` in paired decompositions, high-missingness / unclipped / tiny-cluster k-means, and missing honest-framing caveats & diagnostic splits in `11_organic_hypothesis_explorer.py`.
- **Improvement verification:**
  - Rust: `cargo fmt --check`, `cs-backtest` (`51`), `cs-position` (`32+1`), `cs-cli` (`84+1+5`), `demo_smoke` (`2`), `scripts/check_arch.sh` (`56/56` deps, `86/86` purity, `0` warnings across all 10 crates), release build clean. `scripts/check.sh guard` flagged only pre-existing `work/archived/2026-11-28-01-axes-and-strategy-refactor/index.html` (zero new suppressions/stubs in diff).
  - Real Q3 2025 re-runs (`--wing-pct 0.05 --attribution`, `min_exit_dte=1`): `pre-earnings-7-2` executed `3,661` / `42,435` (`arb=23`, `dte0=0`, `pure_print=14.6%`, `entry_parity=1,979`, `exit_parity=1,322`, `stale=0`); `cross-earnings-1-1` executed `4,802` / `42,444` (`arb=115`, `dte0=0`, `pure_print=15.4%`, `entry_parity=2,576`, `exit_parity=1,680`, `stale=0`).
  - `11_organic_hypothesis_explorer.py` exited `0` (`102,799` bytes written to `explorer_output.txt`): `straddle-short` wins on `all_print` (`+$4,425` pre, `+$17,100` cross) while `straddle-long` flips positive on `any_surface` (`+$21,924` pre, `+$50,983` cross); `butterfly-call-long` / `iron-butterfly-short` retain `all_print`-only `theta_pct_spot` correlations and purged-temporal / date-grouped AUCs (`0.61–0.76`).

### Round 2 — `S02` (`cs-pricing`, `cs-position`, `cs-backtest`)
- **Review findings (3 critical, 7 major, 8 minor):**
  - Broken-wing asymmetric long `StandardButterfly` understated `capital_required_val` (debit instead of `max_loss`).
  - `ApplyCosts for StructuredTradeResult` dropped `- hedge_position.total_cost` when updating `total_pnl_with_hedge`.
  - `RegTOptionEngine` lacked `Vertical`, `StandardButterfly`, `Short Strangle`, and mis-margined `Short Calendar` / `Short CalendarStraddle` (`qty^2` scaling bug also fixed).
  - False-positive `has_static_arb_violation` on asymmetric `StandardButterfly` and deep-ITM European put calendars (`r > 0`), plus missing overpaid-debit static-arb check.
  - `wing_width_pct_spot` unit mismatch (fractional vs `%` points), `FillPolicy::Density` refetching per vehicle, unhedged attribution guard missing `hedge_position.is_none()`, partial missing leg Greeks silently treated as `0.0`, missing `try_capital_required`, and missing `instance_trade_type`.
- **Improvement verification:** All critical/major findings resolved with targeted unit tests; `cs-domain` (`269`), `cs-pricing` (`43`), `cs-position` (`32+1`), `cs-backtest` (`50+6+1+3`), `cargo clippy -p cs-domain -- -D warnings`, and `scripts/check_arch.sh` (`56/56` deps, `86/86` purity, `0` warnings across all 10 crates) all passed.

### Round 1 — `S01` (`cs-domain` & `cs-strategy`)
- **Review findings (0 critical, 7 major, 10 minor):**
  - Sparse-slice flat extrapolation on `atm_iv_front`/`atm_iv_back` and `TargetDelta` wing lookup (`surface_features.rs`, `vehicle.rs`).
  - `spot` vs `surface.spot_price()` inconsistency and missing `surface.spot_price() > 0` guard (`surface_features.rs`, `vehicle.rs`).
  - Misleading error message when `TargetDelta(0.45)` crosses center on high-IV/long-TTE names (`vehicle.rs`).
  - Apples-to-oranges multi-expiry `entry_iv()` (surface 50Δ) vs `exit_iv()` (avg leg IV) in `StructuredTradeResult`.
  - `ApplyCosts for StructuredTradeResult` double-call overwrite and stale `total_pnl_with_hedge` when called post-hedge.
  - Missing edge-case unit tests across asymmetric butterflies, impossible credits, `TargetDelta` coverage/crossing, `max_short_dte`, and invalid IVs.
- **Improvement verification:** All major items + targeted minor cleanups resolved; `cs-domain` (`265 passed, 0 failed`, clippy `-D warnings` clean), `cs-strategy` (`30 passed, 0 failed`), `scripts/check.sh fast` (`56/56` deps, `86/86` domain purity).
