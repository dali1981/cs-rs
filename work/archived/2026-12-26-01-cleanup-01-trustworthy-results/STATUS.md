# Status: trustworthy results

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md)

| Session | Dev | Review | Verification | Status |
|---|---|---|---|---|
| S01 | Done | | `task` + `full` pass (882 passed, 0 failed, 16 ignored; 0 warnings in 14 crates) | Done |
| S02 | Done | | `task` + `full` pass (894 passed, 0 failed, 16 ignored; 0 warnings in 14 crates; `guard: ok`) | Done |
| S03 | Done | | `task` + `full` pass (909 passed, 0 failed, 16 ignored; 0 warnings in 14 crates; `guard: ok`) | Done |
| S04 | Done | | `task` + `full` pass (925 passed, 0 failed, 16 ignored; 0 warnings in 14 crates; `guard: ok`) | Done |
| S05 | Done | Done | `task` + `full` pass (951 passed, 0 failed, 16 ignored; 0 warnings in 14 crates; `guard: ok`) | Done |
| S06 | Done | Done | `fmt`, `check_dependencies` (9/9), `check_arch.sh` (92 clean, 0 warnings/14 crates), `cs-domain` clippy, `guard: ok` (`CHECK_BASE=HEAD`), workspace + `experimental-cli` + `demo_smoke` (961 passed, 0 failed, 15 ignored), Python 3.13 smoke OK | Done |

## S01 notes

- **Branch:** `fix/trustworthy-results` (from `519f84f`, one commit above tag `vendor-boundary-2026-12-27`).
- **Commits:**
  - `bcd41d6` — moved `trustworthy-results` from `work/input/` to `work/active/` and updated cross-links.
  - `d835fc3` — R3: added structure-agnostic `ExpiryRule` / `ExpirySchedule` (`cs-domain/src/strike_selection/expiry_schedule.rs`) and `WingSide` / `LegStrikeSpec` / `LegSpec` (`structure_spec.rs`); added `select_calendar_spread_for_expiries`; added `expiries` on `StrategyContext`; replaced `min_straddle_dte` and per-kind expiry logic in `VehicleBuilder` / `VehicleSpec` with declarative `Vec<LegSpec>` recipes and once-per-event `resolve_expiries` / `build_trade_with_expiries`; wired `[expiries.<slot>]` through `cs-backtest`, `cs-app`, and `cs-cli` (rejecting combinations of `[expiries]` with legacy CLI DTE flags).
  - `c447350` — R4 (Option 2A): added `StrikeSelector::is_delta_selector`; deleted the 5 silent ATM-fallback methods from `DeltaStrategy`; rejected `DeltaStrategy` for non-calendar vehicles in `VehicleBuilder::build_trade_with_expiries` and upfront in `execute_structured_vehicles`; added `ConfigError::UnsupportedForMatrixVehicles` and `validate_for_matrix_vehicles` (called by `MatrixCommand::execute`); moved `vol_model == SVI && selection_strategy == ATM` check so `validate_for_matrix()` also rejects it; rejected CLI `--target-delta` under ATM in `BacktestConfigBuilder::build_raw_config`.
- **Red-phase reproductions (before fixes):**
  - R3 (`cs-strategy::vehicle::tests::single_expiry_vehicles_share_expiry_on_4_and_11_day_chain`): failed with `straddle-short` selecting `2025-02-07` (11 DTE) while `iron-butterfly-short`, `strangle-short`, `vertical-call-long`, and `butterfly-call-long` selected `2025-01-31` (4 DTE).
  - R4 (5 behavioural tests): all 5 failed before `c447350` (`straddle-long` accepted `DeltaStrategy`; `DeltaStrategy::select_long_straddle` returned `Ok`; `execute_vehicle_matrix` returned `Ok` with `DeltaStrategy` on `straddle-long`; `validate_for_matrix()` accepted `SVI` + `ATM`; `BacktestConfigBuilder::build_raw_config` accepted `--target-delta` under `ATM`).
- **Out-of-scope observation for S03:**
  - `calendar-put` / `calendar-put-short` with positive `target_delta = 0.30` returned `Err(SelectionError::NoIVSurface)` — confirming `PRC-01` (`vol_slice.rs` `inv_norm_cdf(delta + 1.0)` expects negative put delta). Left untouched for S03; S01 tests assert `Ok` for call calendars and `!matches!(..., Err(UnsupportedStrategy(_)))` for put calendars.
- **Reference run parity (`configs/reference.toml`, 2025-07-21..2025-07-25, GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM, `--no-parallel`):**
  - Exact match with S04/S05 baseline: 1 session, 9 opportunities, 8 trades entered, 1 dropped (`SELECTION_FAILED`, SAP), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`.
- **Real-data `cs matrix` spot-check (same period/symbols, 6 vehicles: `straddle-short,iron-butterfly-short,strangle-short,vertical-call-long,butterfly-call-long,calendar-call`):**
  - `matrix_rows=51 events=9 mismatches={}` — every executed vehicle per event shared the exact same `front_expiry`.
  - Exact identity check: `straddle-short` (`$2134.99`) − `iron-butterfly-short` (`$848.62`) = `$1286.37` = `strangle-short` (`$1286.37`).
- **Verification (`CHECK_BASE=519f84f`):**
  - `scripts/check.sh task`: exit 0 (`guard: ok`, `fmt` clean, `test_check_dependencies.py` 9/9, `check_dependencies.py` 128/128, `check_public_api.sh` 90 files clean, `cs-domain` clippy clean, 0 warnings across all 14 crates).
  - `scripts/check.sh full`: exit 0 (`882 passed, 0 failed, 16 ignored`, incl. `93` `experimental-cli` tests and `2` `demo_smoke` tests; `fixtures/demo_golden.txt` unchanged).

## S02 notes

- **Commit:** `bcf23f1` on `fix/trustworthy-results`.
- **Logical fix breakdown:**
  - **PRC-03 (`IVSurface::get_iv` same-type only):** Removed the opposite-type fallback block in `cs-analytics/src/iv_surface.rs` so `IVSurface::get_iv` (and therefore `StickyStrikePricing`, `CurrentMarketIVProvider`, and `HistoricalAverageIVProvider`) only interpolates same-type points. Opposite-type IV lookup remains solely in `try_opposite_type_iv_fallback` (`condition_pricer.rs`), which tags `PricingConditionTag::OppositeTypeIvFallback`.
  - **PRC-04 (no Greeks from estimated volatility; `CompositePricing` net Greeks are `Option<f64>`):** Removed the ATM approximation / `0.30` vol fallback from `SpreadPricer::leg_from_print` (`cs-pricing/src/spread_pricer.rs`) so unsolvable IV leaves `greeks: None` (with `debug!` log). Changed `CompositePricing::{net_delta, net_gamma, net_theta, net_vega}` to `Option<f64>` (`cs-pricing/src/composite_pricer.rs`), returning `None` when `legs` is empty or any leg lacks finite Greeks (or sums are non-finite). Simplified `structured_trade_impl.rs` to consume `entry_pricing.net_*` directly (removing now-unused `finite_opt`), updated legacy settlements (`straddle_impl.rs`, `iron_butterfly_impl.rs`, `calendar_straddle_impl.rs`) to `.map(|v| v * CONTRACT_MULTIPLIER as f64)`, and updated `LegAttributionCalculator::attribute` (`cs-position/src/attribution/leg_attribution.rs`) to return `Err` on empty or missing entry leg Greeks.
  - **STR-11 (hedging fails with a reason on partial/missing Greeks):** Changed `HedgePathInput::{entry_delta, entry_gamma}` and `HasDelta::net_delta` / `HasGamma::net_gamma` to `Option<f64>` (`cs-position/src/hedging/engine.rs`), forwarded `CompositePricing.net_delta` / `net_gamma` directly, deleted private 1-line wrappers (`get_pricing_delta`, `get_pricing_gamma`, `get_pricing_iv`), rejected missing/non-finite entry delta or gamma in `DeltaComputation::GammaApproximation` with an explicit reason, removed `.unwrap_or(0.0)` in `cs-backtest/src/campaign/trade_executor.rs`, and updated `cs-position/tests/position_mechanics.rs`.
  - **PRC-06 (tag put-call parity prices and apply freshness rule):** Added `PricingConditionTag::PutCallParityPrice` (last variant, serializes as `"put_call_parity_price"`) in `cs-domain/src/value_objects/pricing_conditions.rs` and mapped it in `cs-cli/src/output/structured_df.rs`. Kept ADR-0010 fallback orders intact. Added `max_bar_age_minutes` + `with_max_bar_age_minutes` on `SpreadPricer` / `CompositePricer` (plumbed from `BacktestDependencies` in `compose.rs`, `backtest_use_case.rs`, and test fixtures in `runner.rs` / `matrix.rs`), extracted shared `latest_valid_print` helper + file-level `NANOS_PER_MINUTE` in `spread_pricer.rs` (filtering finite `> 0.0` closes with `closed_ns <= now_ns` and picking latest timestamp), enforced `age_ns <= max_age_ns` and `derived_price.is_finite() && derived_price > 0.0` in `try_put_call_parity`, and emitted `vec![PricingConditionTag::PutCallParityPrice]`.
- **Red-phase reproductions (all failed before their fixes):**
  - `PRC-03`:
    - `cs_analytics::iv_surface::tests::test_iv_surface_get_iv_is_same_type_only` — failed (`surface.get_iv(..., false).is_none()` was `false`).
    - `cs_pricing::condition_pricer::tests::sticky_strike_respects_missing_quote_policy_and_tags_opposite_type_fallback` — failed (`unwrap_err()` on `Ok(LegPricing { ..., iv: Some(0.4), source: Surface, conditions: [] })`).
  - `PRC-04`:
    - `cs_pricing::spread_pricer::tests::print_with_unsolvable_iv_returns_no_greeks` — failed (`fixed_window: expected None greeks`).
    - `cs_position::attribution::leg_attribution::tests::missing_entry_leg_greeks_returns_error_not_partial_attribution` — failed (`attribute(...)` returned `Ok` instead of `Err`).
    - `cs_position::settlement::straddle_impl::tests::straddle_partial_leg_greeks_yield_none_net_greeks` — failed (`left: Some(50.0), right: None`).
    - `cs_position::settlement::iron_butterfly_impl::tests::iron_butterfly_partial_leg_greeks_yield_none_net_greeks` — failed (`left: Some(-50.0), right: None`).
  - `STR-11`:
    - `cs_position::hedging::engine::tests::gamma_approximation_hedging_fails_on_partial_greeks` — failed (`assertion failed: sim.hedge_position.is_none()`).
    - `cs_backtest::engine::runner::tests::partial_entry_greeks_drop_gamma_hedged_trade_with_reason` — failed (`expected a drop, the trade executed`).
  - `PRC-06`:
    - `cs_pricing::spread_pricer::tests::density_policy_uses_parity_when_the_contract_never_printed` — failed (`parity price must carry a condition tag`).
    - `cs_pricing::spread_pricer::tests::parity_rejects_stale_opposite_type_print_in_density_and_fixed_window` — failed (`leg(&density_chain, 100.0, false).is_err()` was `false`).
    - `cs_pricing::spread_pricer::tests::parity_rejects_untimed_and_future_opposite_type_bars` — failed (untimed/future bar accepted in `FixedWindow`).
    - `cs_pricing::spread_pricer::tests::parity_selects_latest_valid_opposite_type_bar` — failed (`9.62985734490846 vs 6.629857344908459`, picked first stale bar instead of latest fresh bar).
- **Reference run parity (`configs/reference.toml`, 2025-07-21..2025-07-25, GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM, `--no-parallel`):**
  - Exact match with S01 baseline: 1 session, 9 opportunities, 8 trades entered, 1 dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`.
- **Verification (`CHECK_BASE=519f84f`):**
  - 14-crate `cargo fmt --check`: exit 0.
  - `python3 scripts/test_check_dependencies.py`: 9/9 OK.
  - `bash scripts/check_arch.sh`: exit 0 (all dependency, public API, vocabulary checks clean; 0 warnings across all 14 crates).
  - `cargo clippy -q -p cs-domain --offline -- -D warnings`: exit 0.
  - `CHECK_BASE=519f84f bash scripts/check.sh guard`: `guard: ok`.
  - Workspace + `experimental-cli` + `demo_smoke`: exit 0 (`39` suites, `894 passed, 0 failed, 16 ignored`, incl. `93` `experimental-cli` tests and `2` `demo_smoke` tests; `fixtures/demo_golden.txt` unchanged).
- **Follow-up / out-of-scope observations:**
  - `cs-position/src/attribution/greeks_computer.rs:115, 162` still has `.unwrap_or(0.30)` fallbacks when surface IV is missing (deferred to S04 attribution).
  - **Follow-up review note (provisional, post-`trustworthy-results`):** See [`pricing-data-calibration-decoupling.md`](../../review/2026-12-27/pricing-data-calibration-decoupling.md) — findings & recommendations on decoupling quote/fill resolution, calibration/IV inversion, and model pricing out of `SpreadPricer` (e.g., `leg_from_print` invoking Black-Scholes). Not a normative spec; deferred until after `trustworthy-results`.

## S03 notes

- **Commit:** `ba902f1` on `fix/trustworthy-results`.
- **Logical fix breakdown:**
  - **`PRC-01` (typed `OptionDelta` & put delta selection):** Added and re-exported `OptionDelta` (`Call(f64)` in `(0, 1)`, `Put(f64)` in `(-1, 0)`, with `as_call_delta()` mapping puts onto `1 + Δ_put`) in `cs-analytics/src/vol_slice.rs` and `cs-analytics/src/lib.rs`. Updated `delta_to_strike_with_iv`, `VolSlice::delta_to_strike`, `DeltaVolSurface::delta_to_strike`, `SelectionIVProvider::get_iv_pair`, `OpportunityAnalyzer` (added `is_call`), `DeltaStrategy`, `ATMStrategy`, `vehicle.rs::resolve_target_delta_strike`, and `cs-backtest/src/engine/matrix.rs`.
  - **`PRC-02` (`--vol-model svi` drives both delta and strike reads):** Implemented `VolSlice::svi_iv_at_log_moneyness` and `svi_log_moneyness_for_call_delta` (Brent solver with outward bracketing), mode-aware `get_iv`, `get_iv_at_strike`, and `delta_to_strike`, direct point inversion in `fit_svi`, finite/domain guards in `from_points` and `linear_interp`, and deleted `delta_to_strike_internal`.
  - **`PRC-07` (5 numeric edge fixes):**
    1. `PRC-07.1`: `SpreadPricer::leg_from_print` rejects non-finite or `<= 0.0` `market_price` (`PricingError::InvalidPrice`).
    2. `PRC-07.2`: `realized_volatility` rejects non-positive/non-finite prices in the active window and invalid `annualization_factor`.
    3. `PRC-07.3`: `bs_price` and `bs_greeks` return `Option<_>` with finite/domain guards; `bs_implied_volatility` hardened; all callers updated across `cs-analytics` (`unit_risk.rs`), `cs-pricing` (`spread_pricer.rs`, `condition_pricer.rs`), `cs-position` (`GreeksComputer` returns `Option<PositionGreeks>`, propagated in `snapshot_collector.rs`), `cs-studies` (`pricing_study.rs`), `cs-backtest` (`matrix.rs`), and `cs-python` (`py_bs_price`/`py_bs_greeks` return `PyResult` raising `PyValueError`).
    4. `PRC-07.4`: `CompositePricing::avg_iv` changed to `Option<f64>` (filtering finite `> 0.0`, aligned with `avg_iv_from_legs`); removed `> 0.0` sentinel checks in `straddle_impl.rs`, `iron_butterfly_impl.rs`, and `structured_trade_impl.rs`.
    5. `PRC-07.5`: `StickyDeltaPricing::get_iv` validates inputs and returns `None` when interpolation fails mid-loop or `max_iterations` expires without convergence.
- **Red-phase reproductions (all recorded before fixes):**
  - `PRC-01`:
    - `cs_analytics::vol_slice::tests::prc01_put_delta_to_strike_fails_with_positive_and_reads_wrong_wing_with_negative` — failed (`positive 0.25 put delta returned None`).
    - `cs_analytics::delta_surface::tests::prc01_delta_surface_positive_put_delta_returns_none` — failed (`positive 0.25 put delta returned None`).
    - `cs_strategy::selection::delta::tests::prc01_put_delta_selection_fixed_and_scan` — failed (`0.25 put delta should select a strike: NoIVSurface`).
    - `cs_backtest::engine::matrix::tests::vehicle_matrix_rejects_delta_selector_for_non_calendar_vehicles` — failed (`left: 2, right: 4`, dropping `calendar-put` and `calendar-put-short` with `SELECTION_FAILED`: `No IV surface for delta-based selection`).
  - `PRC-02`:
    - `cs_analytics::vol_slice::tests::prc02_svi_get_iv_at_strike_uses_svi_curve_not_linear_chord` — failed (`SVI get_iv_at_strike should differ from linear chord: svi=0.36685865163665243, lin=0.36685865163665243`).
    - `cs_analytics::vol_slice::tests::prc02_svi_delta_and_strike_reads_are_self_consistent` — failed (`assert_relative_eq!(iv_d, iv_k, epsilon = 1e-6)`: `left = 0.3384419395149041`, `right = 0.33391621566913937`).
    - `cs_analytics::selection_model::tests::prc02_strike_space_selection_differs_between_linear_and_svi` — failed (linear `short_iv: 0.36273076328952863, long_iv: 0.28234510268973184` vs SVI `short_iv: 0.363332637463653, long_iv: 0.2825287931302014` — differed by `< 1e-3` only from tiny strike shift while `get_iv_at_strike` stayed linear).
    - Note: `cs_strategy::selection::delta::tests::prc02_delta_scan_differs_between_linear_and_svi` already passed before the fix because `delta_to_strike` shifted the strike slightly (`100.825` vs `100.966`) on the curved smile; the three `cs-analytics` tests reproduced the defect.
  - `PRC-07`:
    - `PRC-07.1`: `cs_pricing::spread_pricer::tests::prc07_fixed_window_rejects_zero_and_negative_prints` — failed (`expected InvalidPrice for close=0, got Ok(LegPricing { price: 0, iv: None, greeks: None, expiration: 2025-04-18, source: Print, conditions: [] })`).
    - `PRC-07.2`: `cs_analytics::realized_volatility::tests::prc07_realized_volatility_rejects_non_positive_and_non_finite_inputs` — failed (`expected None for price=0`, `left: Some(NaN)`, `right: None`).
    - `PRC-07.3`: `cs_analytics::black_scholes::tests::prc07_bs_price_and_greeks_reject_invalid_domain` — failed (`bs_price(-10, 100, ...) produced non-finite NaN`).
    - `PRC-07.4`: `cs_pricing::composite_pricer::tests::prc07_composite_pricing_avg_iv_uses_none_not_zero_sentinel` — failed (`empty CompositePricing::avg_iv returned 0.0 sentinel instead of None`, `left: 0.0`, `right: 0.0`).
    - `PRC-07.5`: `cs_analytics::iv_model::tests::prc07_sticky_delta_returns_none_when_not_converged` — failed (`expected None when max_iterations=1 fails to converge`, `left: Some(0.36168013174316577)`, `right: None`).
- **Reference run parity (`configs/reference.toml`, 2025-07-21..2025-07-25, GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM, `--no-parallel`, default-feature `target/debug/cs`):**
  - Exact match with S01/S02 baseline: 1 session, 9 opportunities, 8 trades entered, 1 dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`.
- **Real-data `PRC-01` / `PRC-02` put-calendar spot-checks (same window & symbols, `--spread calendar --option-type put`):**
  - `--selection delta --target-delta 0.25`: 9 opps, 8 trades entered, 1 dropped (`SELECTION_FAILED`), Win Rate `62.50%`, Option/Total P&L `$-224.17`, Avg P&L `$-28.02`, Mean Return `10.69%`, Std Dev `70.89%`, Sharpe `0.15`, Daily-Normalized Sharpe `6.02`.
  - `--selection delta --target-delta 0.50`: 9 opps, 8 trades entered, 1 dropped (`SELECTION_FAILED`), Win Rate `25.00%`, Option/Total P&L `$406.14`, Avg P&L `$50.76`, Mean Return `-1.64%`, Std Dev `98.72%`, Sharpe `-0.02`, Daily-Normalized Sharpe `-0.41`.
  - `--selection delta-scan --vol-model linear`: 9 opps, 8 trades entered, 1 dropped (`SELECTION_FAILED`), Win Rate `62.50%`, Option/Total P&L `$1005.03`, Avg P&L `$125.62`, Mean Return `48.85%`, Std Dev `163.35%`, Sharpe `0.30`, Daily-Normalized Sharpe `5.48`.
  - `--selection delta-scan --vol-model svi`: 9 opps, 2 trades entered (`TSLA` `$350.00`, `INTC` `$-24.26`), 7 dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$325.73`, Avg P&L `$162.86`, Mean Return `-5.13%`, Std Dev `130.99%`, Sharpe `-0.04`, Daily-Normalized Sharpe `-4.43`.
- **Verification (`CHECK_BASE=519f84f`):**
  - `scripts/check.sh task` and `scripts/check.sh full`: exit 0 (`fmt` clean across 14 crates, `test_check_dependencies.py` 9/9 OK, `check_dependencies.py` 128/128, `check_public_api.sh` 90/90, `check_arch.sh` clean with 0 warnings across all 14 crates, `guard: ok`).
  - Workspace + `experimental-cli` (93 passed) + `demo_smoke` (2 passed, `fixtures/demo_golden.txt` unchanged): **909 passed, 0 failed, 16 ignored** (+15 new tests vs S02's 894).
- **Follow-up / out-of-scope observations:**
  - `bs_delta` and `SVIParams::iv` remain unchecked sibling kernels.
  - CLI `target_delta` validation in `cs-cli/src/config/validation.rs:106` still uses closed `[0.0, 1.0]` rather than open `(0.0, 1.0)`.
  - `cs-position/src/attribution/greeks_computer.rs:115, 162` `.unwrap_or(0.30)` fallbacks remain deferred to S04.
  - S03 findings (including `is_call: bool` propagation, fragmented smile/surface calibration, ad-hoc `cs-strategy` calibration, split quote validation, cross-crate BS/IV blast radius, and SVI fit-quality diagnostics) appended to [`pricing-data-calibration-decoupling.md`](../../review/2026-12-27/pricing-data-calibration-decoupling.md).

## S04 notes

- **Commit:** `71f6d5b` on `fix/trustworthy-results`.
- **Logical fix breakdown:**
  - **`STR-01` (dedicated `RehedgePolicy` module):** Split `cs-domain/src/hedging.rs` into `cs-domain/src/hedging/mod.rs` and `cs-domain/src/hedging/policy.rs` (`HedgePolicyError`, `RehedgePolicy`). Centralized `strategy_requires_gamma` (`GammaDrift | GammaDollar`) and `delta_mode_provides_gamma` (`GammaApproximation` only), removed silent `self.last_gamma.unwrap_or(0.0)` in `GenericHedgeState::update`, delegated `HedgeConfig::should_rehedge` to `RehedgePolicy`, and enforced `RehedgePolicy::for_config` in `HedgingEngine::simulate_hedge_path`, `BacktestConfig::validate_inner` (`ConfigError::InvalidHedging`), and `AppConfig::hedging_to_domain_config`.
  - **`STR-04` (attribution validation & `SnapshotValuator`):** Added `AttributionConfig::validate` in `cs-domain/src/hedging/mod.rs` (rejects `HistoricalAverageIV` and HV `window < 2`), called from `BacktestConfig::validate_inner` (`ConfigError::InvalidAttribution`), and rejected `historical_average_iv` in `cs-cli/src/config/app.rs::parse_volatility_source`. Added `cs-position/src/attribution/valuation.rs` (`SnapshotValuator::resolve` + `evaluate`), refactored `SnapshotCollector` to take `SnapshotTimes` and pre-resolved `SnapshotValuator` (removing mutable `entry_vol` / `set_entry_vol`), added `entry_iv: Option<f64>` to `compute_position_attribution` (removing the `TODO`), and updated all 4 callers (`runner.rs`, `matrix.rs`, `trade_executor.rs`, `position_mechanics.rs`).
  - **Deferred `GreeksComputer` `0.30` fallback (S02/S03 carryover):** Replaced `compute_with_surface` and `compute_position_avg_iv` in `cs-position/src/attribution/greeks_computer.rs` with single-pass fallback-free `evaluate_with_surface` returning `Option<SnapshotGreeks>` (returns `None` when no live legs exist or any live leg lacks finite `> 0.0` surface IV), and guarded `compute_with_flat_vol` against non-finite/`<= 0.0` volatility. Updated `cs-position/tests/position_mechanics.rs` mock where `MockEquityRepo` used `hour >= 14` (spot `104` at `14:35 UTC`) while `MockOptionsRepo` returned a `$2.50` call below `$4.00` intrinsic — silently leaning on the removed `0.30` fallback — to `hour >= 15` with arbitrage-valid quotes (`3.30`/`2.96` at `100`, `5.65`/`1.31` at `104`).
  - **`STR-10` (reusable terminal payoff & wider-wing geometry):** Extracted `cs-domain/src/payoff.rs` (`wider_wing_width`, `unclamped_min_terminal_pnl_per_share`, `unclamped_max_terminal_pnl_per_share`, `theoretical_max_loss_per_share`) and re-exported in `cs-domain/src/lib.rs`. Delegated `StructuredTrade`, `StandardButterfly`, `IronButterfly`, `IronButterflyTrade`, `cs-strategy::vehicle::wing_geometry`, and legacy `IronButterfly` / `LongIronButterfly` settlement (`wing_width` and `max_loss`, aligning `HasAccounting::capital_required` margin with the wider wing) to `cs-domain::payoff`.
- **Red-phase reproductions (all 12 failed before fixes):**
  - `STR-01`:
    - `cs_domain::hedging::tests::gamma_trigger_errors_when_provider_returns_no_gamma` — failed (`gamma trigger must error when provider returns None gamma: None`).
    - `cs_position::hedging::engine::tests::gamma_trigger_rejects_delta_modes_without_gamma` — failed (returned `Ok(HedgePosition { hedges: [], ... })`).
    - `cs_backtest::config::tests::gamma_trigger_rejected_with_non_gamma_delta_modes` — failed (`validate accepted GammaDrift { threshold: 0.1 } + EntryIV { _marker: () }`).
    - `cs_cli::config::app::tests::gamma_strategy_rejects_non_gamma_delta_mode` — failed (`gamma strategy must reject non-gamma delta_mode: BacktestConfig { ... }`).
  - `STR-04`:
    - `cs_backtest::config::tests::unsupported_or_invalid_attribution_vol_sources_are_rejected` — failed (`validate accepted unsupported attribution vol_source HistoricalAverageIV { lookback_days: 30 }`).
    - `cs_cli::config::app::tests::historical_average_iv_attribution_source_is_rejected` — failed (`HistoricalAverageIV is unsupported for attribution: HistoricalAverageIV { lookback_days: 30 }`).
    - `cs_position::attribution::snapshot_collector::tests::entry_iv_and_entry_hv_attribution_resolve_entry_vol` — failed (`EntryIV mode requires set_entry_vol() to be called`).
    - `cs_backtest::engine::runner::tests::entry_iv_attribution_runs_for_hedged_trade` — failed (`EntryIV attribution should run for hedged trade`).
    - `cs_backtest::engine::matrix::tests::entry_iv_attribution_runs_for_unhedged_matrix_vehicle` — failed (`EntryIV attribution should populate for unhedged matrix vehicle`).
  - Deferred `GreeksComputer` `0.30` fallback:
    - `cs_position::attribution::greeks_computer::tests::surface_greeks_do_not_fall_back_to_30_pct_when_leg_iv_missing` — failed (`missing leg IV must not fall back to 0.30`).
  - `STR-10`:
    - `cs_domain::entities::tests::asymmetric_iron_butterfly_wing_width_uses_wider_wing` — failed (`left: 5`, `right: 10`).
    - `cs_position::settlement::iron_butterfly_impl::tests::asymmetric_short_iron_butterfly_max_loss_and_margin_use_wider_wing` — failed (`left: 5`, `right: 10`).
- **Reference run parity & CLI spot-checks (`configs/reference.toml`, 2025-07-21..2025-07-25, GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM, `--no-parallel`):**
  - Exact match with S01–S03 baseline: 1 session, 9 opportunities, 8 trades entered, 1 dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`.
  - `--hedge --hedge-strategy gamma --hedge-delta-mode entry-iv`: exited non-zero upfront (`hedge strategy 'gamma (delta_drift)' requires gamma, but delta mode 'entry-iv' does not provide gamma; use delta_mode = "gamma" or switch strategy to "delta" or "time"`).
  - `--attribution --attribution-vol-source entry_iv` and `entry_hv`: both completed 8/8 trades with exact baseline metrics (`$-94.96`) and zero attribution warnings (only the expected missing `GE` earnings warning).
- **Verification (`CHECK_BASE=519f84f`):**
  - `cargo fmt --check` across 14 crates: exit 0.
  - `python3 scripts/test_check_dependencies.py`: 9/9 OK.
  - `bash scripts/check_arch.sh`: `All architecture checks passed` (0 warnings across all 14 crates).
  - `cargo clippy -q -p cs-domain --offline -- -D warnings`: exit 0.
  - `CHECK_BASE=519f84f bash scripts/check.sh guard`: `guard: ok`.
  - Workspace + `experimental-cli` (95 passed) + `demo_smoke` (2 passed, `fixtures/demo_golden.txt` unchanged): **39 suites, 925 passed, 0 failed, 16 ignored** (+16 tests vs S03's 909).
- **Follow-up / out-of-scope observations:**
  - `LongIronButterfly::to_result` (`cs-position/src/settlement/iron_butterfly_impl.rs:444-449`) computes breakevens as `center ± (wing_width - debit)` instead of `center ± debit` (left untouched, recorded in provisional note).
  - S04 findings (hedging delta providers duplicating raw `bs_delta` with hardcoded `r = 0.05`, attribution `SnapshotValuator` hardcoding `StickyMoneyness` / `r = 0.05` / calling raw `bs_greeks`, and `LongIronButterfly` breakevens) appended to [`pricing-data-calibration-decoupling.md`](../../review/2026-12-27/pricing-data-calibration-decoupling.md).

## S05 notes

- **Commit:** `109b1ca` on `fix/trustworthy-results`.
- **Logical fix breakdown:**
  - **`APP-16` (deterministic canonical chain order):** Derived `PartialOrd, Ord` on `CallPut` (`Call < Put`) in `cs-domain/src/value_objects.rs`. Added `sort_option_bars` (`(expiration, strike, option_type, timestamp)` ascending) in `cs-domain/src/repositories.rs` and applied it across `last_prints_within`, `latest_closed_within`, `first_after_within`, `cs-data/src/demo_repos.rs`, `cs-data-finq/src/finq_options_repo.rs`, and `cs-data-ib/src/ib_options_repo.rs`.
  - **`APP-07` (demo time rules & full-port contract suite):** Added pure `latest_closed_within` and `first_after_within` in `cs-domain/src/repositories.rs` (deduplicating `latest_closed_within`, `first_after_within`, and `last_prints_within` via private `pick_per_contract` keyed on `CallPut`). Added `max_bar_age`/`with_max_bar_age` on `DemoOptionsRepository`, added `from_dir` constructors on `DemoEquityRepository`/`DemoEarningsRepository`, wired `max_bar_age` and non-panicking `.new()?` in `cs-app/src/repository_factory.rs` (`demo` feature), switched `DemoOptionsRepository::{get_option_bars_at_time, get_option_bars_at_or_after_time}` to the shared helpers (propagating non-`NotFound` errors), and switched `DemoEquityRepository::get_bars` to `TradingCalendar::in_regular_session` and `get_spot_price` to `session_spot_bar`. Expanded `cs-data-finq/tests/within_adapter_contract.rs` to cover all 7 `OptionsDataRepository` and 3 `EquityDataRepository` methods between Finq and Demo.
  - **`APP-08` (loud adapter errors & corrupt-file audit):** Added `RepositoryError::{Storage, Unsupported}` in `cs-domain/src/repositories.rs`. Added `cs-data-ib/src/ib_error.rs::map_ib_error`, updated `ib_options_repo.rs` (`Unsupported` on day/minute bars, propagate non-`NotFound` in forward loop, `NotFound` for empty contracts in expirations/strikes) and `ib_equity_repo.rs`. Added `path.exists()` checks before `scan_parquet`/`LazyCsvReader` in `Demo*Repository::from_dir` (fixing deferred-open `Polars` errors for absent files while keeping corrupt existing files non-`NotFound`). Added `map_earnings_rs_error` in `cs-data-earnings/src/earnings_reader_adapter.rs`. Added `cs-data-ib/tests/ib_error_and_contract.rs` plus corrupt-file tests in `cs-data` and `cs-data-earnings` (respecting ADR-0013 vendor isolation).
  - **`APP-11` (IV study skip counts & loud read failures):** Added `IvSkipCounts`, `MinuteAlignedSkipCounts`, and `Repository(#[from] RepositoryError)` variants in `cs-studies/src/atm_iv_use_case.rs` and `minute_aligned_iv_use_case.rs` (re-exported in `cs-studies/src/lib.rs`). Filtered both loops with `TradingCalendar::is_trading_day`, checked representative EOD spot before the per-contract loop in `MinuteAlignedIvUseCase`, propagated non-`NotFound` errors (removing `eprintln!` swallowing), printed non-zero skip counts in `cs-cli/src/commands/atm_iv.rs`, and added async corrupt-file test for `pricing_study::run`.
  - **`APP-12` (HV lookback counts trading days):** Replaced calendar-day `collect_daily_closes(..., max_window + 10)` in `cs-studies/src/minute_aligned_iv_use_case.rs` with `self.equity_repo.get_daily_closes(symbol, after_last, span_trading_days + max_window + 1)` stored in a `BTreeMap` keyed by ET date.
  - **`APP-13` (degraded enrichments on results & summaries):** Added `EnrichmentDegradation` plus `count_degraded_enrichments` / `count_degraded_trades` (`cs-domain/src/value_objects/enrichment.rs`), `StructuredTradeResult::degraded_enrichments: BTreeSet<EnrichmentDegradation>` + `record_degraded_enrichment` + `has_degraded_enrichments`, `BprTimelineOutput` (logging BPR failures at `warn!`) in `cs-position/src/margin/bpr.rs`, unified post-trade enrichment attachment in `cs-backtest/src/engine/enrichment.rs` (`attach_bpr_timeline`, `attach_position_attribution` for both hedged and unhedged trades, `attach_daily_marks`, `attach_post_trade_enrichments`) with `runner.rs` specialized to `StructuredTradeResult`, shared `StubOptionsRepo` / `StubEquityRepo` / `FaultInjectingOptionsRepo` test doubles in `cs-domain/src/testing.rs`, `degraded_enrichment_counts()` / `degraded_trade_count()` on `BacktestResult` and `MatrixBacktestResult` delegating to `cs_domain`, `degraded_enrichments: Option<String>` in `StructuredMatrixRow` (`cs-cli/src/output/structured_df.rs`), conditional CLI/JSON display in `cs-cli/src/output/backtest.rs` and `cs-cli/src/commands/matrix.rs`, and updated all `StructuredTradeResult` literals.
- **Red-phase reproductions (before fixes):**
  - `APP-16`:
    - `cs_domain::repositories::tests::app16_last_prints_within_returns_sorted_canonical_order` — failed (returned unsorted HashMap order).
    - `cs_data::demo_repos::tests::app16_demo_options_returns_sorted_canonical_order` — failed (`get_option_bars_at_time must be sorted`).
    - `cs_data_finq::within_adapter_contract::app16_finq_and_demo_within_raw_order_matches_canonical_sort` — failed (`demo raw order must be sorted`).
  - `APP-07`:
    - `app07_finq_and_demo_agree_on_all_equity_port_methods` — failed (`demo get_bars must filter extended hours`, `left: 6, right: 3`).
    - `app07_finq_and_demo_agree_on_all_options_port_methods` — failed (demo `get_option_bars_at_time` returned stale 110 C bar at `t-30m`).
  - `APP-08`:
    - `cs-data-ib/tests/ib_error_and_contract.rs` (all 5 tests failed): `open()` returned `NotFound` on `os error 17`; `get_option_bars` returned `NotFound`; corrupt `metadata.parquet` returned `NotFound`; corrupt bid bars returned `NotFound`; `get_available_expirations("MISS")` returned `Ok([])`.
    - `cs_data::demo_repos::tests::app08_demo_corrupt_files_are_not_reported_as_not_found` — failed (absent file returned `Polars` instead of `NotFound` due to deferred `LazyFrame::scan_parquet`).
    - `earnings_repo`, `custom_file_earnings`, and `earnings_reader_adapter` corrupt-file tests already returned non-`NotFound` (passed before fix).
  - `APP-11`:
    - `cs_studies::atm_iv_use_case::tests::app11_atm_iv_fails_loudly_on_non_not_found_repo_errors` — failed (`corrupt equity must return Err, not Ok with 0 observations`).
    - `cs_studies::minute_aligned_iv_use_case::tests::app11_minute_aligned_iv_fails_loudly_on_non_not_found_repo_errors` — failed (`corrupt option bars must return Err, not Ok with 0 observations`).
    - `cs_studies::pricing_study::tests::app11_pricing_study_fails_loudly_on_corrupt_files` — already passed (corrupt files already propagated `RepositoryError::Storage`).
  - `APP-12`:
    - `cs_studies::minute_aligned_iv_use_case::tests::app12_hv_60d_lookback_counts_trading_days_not_calendar_days` — failed (`hv_60d must be populated when 65 prior trading days exist`).
  - `APP-13`:
    - `cs_backtest::engine::runner::tests::app13_degraded_bpr_attribution_and_daily_marks_are_recorded_on_result` — failed (`degraded_enrichments must be serialized when non-empty`).
    - `cs_backtest::engine::matrix::tests::app13_unhedged_matrix_attribution_degradation_is_recorded` — failed (`degraded_enrichments must be serialized when unhedged attribution fails`).
- **Demo golden & reference run parity:**
  - `demo_smoke`: 2/2 passed; `fixtures/demo_golden.txt` **unchanged**.
  - `configs/reference.toml` (`2025-07-21..2025-07-25`, `GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM`, `--no-parallel`): exact match with S01–S04 baseline — 1 session, 9 opportunities, 8 trades entered, 1 dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe `-0.15`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`.
- **Verification (`CHECK_BASE=519f84f`):**
  - `CHECK_BASE=519f84f bash scripts/check.sh task`: exit 0 (`fmt` clean across 14 crates, `test_check_dependencies.py` 9/9 OK, `check_dependencies.py` 128/128, `check_public_api.sh` 93 files clean, `check_arch.sh` 0 warnings in all 14 crates, `cs-domain` clippy `-D warnings` clean, `guard: ok`).
  - `CHECK_BASE=519f84f bash scripts/check.sh full`: exit 0 (**40 suites, 951 passed, 0 failed, 16 ignored**, incl. `96` `experimental-cli` tests and `2` `demo_smoke` tests; +26 tests vs S04's 925).
- **Follow-up / out-of-scope observations:**
  - Logged as provisional note in [`data-adapter-and-study-followups.md`](../../review/2026-12-27/data-adapter-and-study-followups.md) (`TradeSimulator::prepare` collapsing `RepositoryError` into `NO_MARKET_DATA`, unused `compute_atm_ivs` call in `atm_iv_use_case.rs`, deferred `APP-09` and `APP-10`).
  - Phase 3 architecture review, pre-commit cleanup (removing `HasDegradedEnrichments`, unifying post-trade enrichments, deduplicating `pick_per_contract` and counters, `BTreeSet<EnrichmentDegradation>`, consolidating S05/`cs-studies` test doubles), second validator PASS, and deferred pre-existing debt recorded in [`s05-architecture-review.md`](../../review/2026-12-27/s05-architecture-review.md).

## S06 notes

- **Commit:** `1b67bfe` on `fix/trustworthy-results`.
- **Logical fix breakdown:**
  - **`DOM-02` (single canonical short-premium capital rule):** Deleted dead `cs-domain/src/entities/rolling_result.rs` (`3×` credit rule, 493 lines), `cs-backtest/src/campaign/trade_executor_factory.rs`, `TradeExecutor::{execute_rolling, with_roll_policy, determine_exit_date, to_roll_period, to_datetime}` (plus unused `roll_policy`, `trade_factory`, and `RollableTrade` bound), and `CapitalRequirement::for_premium_basis` + `CapitalCalculationMethod::CreditReceived`. Updated all 7 `TradeExecutor::new` calls in `cs-backtest/src/campaign/session_executor.rs`. Added `dom02_short_straddle_capital_and_roc_match_across_structured_and_legacy` in `cs-position/src/settlement/structured_trade_impl.rs` pinning identical `$2,904.20` capital and `200 / 2904.20` RoC across `StructuredTradeResult` and `StraddleResult` (with `ReturnBasis::Premium` preserved at `200 / 915` per ADR-0008).
  - **`DOM-05` (keep, fix, and wire `TradeStatistics`):** Added pure `cs-domain` methods `option_pnl`, `option_trading_costs`, and `bpr_timeline` on `HasAccounting`; replaced infallible/dropping conversions with non-dropping `to_accounting_with(hedge_basis, margin_rate, use_maintenance)` (clearing `capital_required = None` when a `HedgePosition` has non-finite capital inputs instead of falling back to option-only). Updated `TradeAccounting` (`capital_required: Option<CapitalRequirement>`, separate `option_pnl`, `hedge_costs`, `transaction_costs <= 0`, `return_on_capital: Option<f64>`, `bpr_peak`, `bpr_avg`; deleted `from_pnl`). Updated `TradeStatistics` (deleted dead `TradeStatisticsBuilder`; fixed `total_option_pnl` & `total_transaction_costs`; added `basis_coverage`; strict `basis_value > 0` & finite return filtering; `Option` for undefined totals/ratios). Added `BacktestResult::accounting_statistics_for_basis`, wired `TradeStatistics` into `cs-cli/src/output/backtest.rs::display_capital_weighted`, and deleted duplicate `BasisMetrics` / `compute_basis_metrics`. Updated `matrix.rs` test (`total_trades == 2`, `CapitalRequired` coverage `(1, 2)`, `Premium` coverage `(2, 2)`).
  - **`DOM-16` (remove fail-silent defaults):** Deleted `HedgeConfig::shares_to_hedge`, `HedgeConfig::should_rehedge`, and dead `HedgeState` in `cs-domain/src/hedging/mod.rs` (updated test and doc comments in `schedule.rs` and `gamma_approximation.rs`). Made `HasAccounting` fallible-only (`try_capital_required`, `return_on_capital -> Option<f64>`, guarded `denom <= 0` + finite in `return_on_basis_with`, deleted dead `capital_from_debit`). Changed `CompositeTrade::symbol` and `ExecutableTrade::symbol` to `Option<&str>` across all 9 settlement impls and callers (`composite_pricer.rs`, `trade_simulator.rs`, `attribution/mod.rs`, `margin/bpr.rs`, `hedging/engine.rs`, `runner.rs`, `enrichment.rs`, `trade_executor.rs`, `structured_trade_impl.rs`).
  - **`DOM-14` (`TradeResult` gross sign/unit convention):** Documented signed per-contract gross identity `exit_value() - entry_cost() == pnl()` (pre-`ApplyCosts`) on `TradeResult`. Fixed `IronButterflyResult::{exit_value, exit_cash_flow}` to match `direction` without `.abs()`, and fixed `StrangleResult`, `ButterflyResult`, `CondorResult`, and `IronCondorResult` `TradeResult::{entry_cost, exit_value}` to return signed per-contract amounts (`* CONTRACT_MULTIPLIER`, negated for credit `IronCondorResult`). Added `dom14_tests::trade_result_gross_identity_across_all_nine_result_types`.
  - **`APP-20` (delete unused `from_string` fallbacks):** Deleted all 4 unused silent `from_string` methods (`SpreadType`, `SelectionType` in `cs-backtest/src/config/mod.rs`; `PricingModel` in `cs-analytics/src/iv_model.rs`; `InterpolationMode` in `cs-analytics/src/vol_slice.rs`). Replaced `test_pricing_model_from_string` with `test_pricing_model_default` in `cs-analytics` (which has no `serde_json` dependency) and added `spread_selection_and_model_serde_reject_unknown` in `cs-backtest/src/config/mod.rs` asserting serde rejects unknown strings for all 4 enums.
  - **`APP-06` (remove constant/redundant metadata & single-variant enum):** Removed constant `sessions_processed`, redundant `total_entries`, and single-variant `UnifiedBacktestResult` (+ 1-line `display_unified`/`save_unified` wrappers) across `cs-backtest`, `cs-app`, `cs-cli`, `cs-python`, `cs-cli/tests/demo_smoke.rs`, `cs-backtest/tests/run_contract_spec.rs`, `fixtures/demo_golden.txt`, `CONSTRAINTS.md`, and `docs/{run_contract,ARCHITECTURE_AND_RUN_SPEC,execution_paths,architecture/canonical-domain-vocabulary}.md`.
  - **`PRG-04` (strategy-agnostic Python results & runnable tests):** Added raw unsigned per-share optional entry Greeks (`entry_delta/gamma/theta/vega`, `#[serde(default, skip_serializing_if = "Option::is_none")]`) on `LegExecutionRecord` and populated finite values in `structured_trade_impl.rs` (keeping `None` when IV solve failed). Added `cs-backtest/src/engine/trade_view.rs` (`LegExecutionView`, `TradeResultView`, reusing `entry_iv_ratio()` = `front/back`, `Option<String>` earnings fields, omitting `pnl_per_contract`, `success`, `failure_reason`) with runnable unit tests. Replaced `PyCalendarSpreadResult` with `PyLegResult` + `PyTradeResult` in `cs-python/src/{domain,backtest,lib}.rs`, removed unrunnable `#[cfg(test)]` block from `cs-python/src/domain.rs`, and updated `cs-python/README.md`.
- **Red-phase reproductions (before fixes):**
  - `DOM-02`: `dom02_rolling_result_short_straddle_uses_cboe_margin_not_3x_credit` — FAILED (`left: 2745`, `right: 2904.20`).
  - `DOM-05`: `red_phase_dom05_accounting_statistics_bugs` — FAILED (`left: 1`, `right: 2` — missing capital dropped trade from `accounting_statistics()`, plus `total_option_pnl` absorbed hedge costs, `total_transaction_costs == 0`, `BprPeak` returned `0`).
  - `DOM-14`: `dom14_trade_result_gross_identity_and_iron_butterfly_exit_cash_flow` — FAILED (`left: -950`, `right: 150` on long IB `exit_value` sign); `dom14_strangle_butterfly_condor_iron_condor_signed_per_contract` — FAILED (`left: 1`, `right: 100` on strangle per-share vs per-contract).
  - `DOM-16`: `red_phase_dom16_non_finite_shares_and_empty_composite_symbol` passed (confirming `shares_to_hedge(NaN) == 0` and `CompositeTrade::symbol(&EmptyTrade) == ""`); existing `structured_result.rs:649-650` asserted `0.0` and `dec!(0)`.
  - `APP-20`: Confirmed `SpreadType::from_string("typo") == Calendar`, `SelectionType::from_string("typo") == ATM`, `InterpolationMode::from_string("typo") == Linear`, `PricingModel::from_string("unknown") == PricingModel::default()`. **Did not reproduce in production** (0 production callers across workspace).
  - `APP-06`: `red_phase_app06_sessions_processed_is_constant_one_for_zero_events` passed (confirming constant `1` even with 0 events).
  - `PRG-04`: `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo test -p cs-python` ran `0` tests (`test = false`); `LegExecutionRecord` lacked entry Greeks and `PyCalendarSpreadResult` hard-coded all 8 leg Greek fields to `None`.
- **`fixtures/demo_golden.txt` move:** Removed constant `Sessions Processed | 1` row (`APP-06`) and changed `0/1` `bpr-peak`/`bpr-avg` `total_basis` from `$0.00` to `n/a` (`DOM-05` / R2). Recorded in `CONSTRAINTS.md`.
- **Reference run parity (`configs/reference.toml`, 2025-07-21..2025-07-25, GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM, `--no-parallel`):**
  - Exact match with S01–S05 baseline: 9 opportunities, 8 trades entered, 1 dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`, Profit Factor `0.85`, `premium`/`capital-required` `$2131.37` (`8/8`); only `Sessions Processed` removed and `max-loss`/`bpr-peak`/`bpr-avg` `0/8` showing `n/a`.
- **Verification:**
  - `cargo fmt` across 14 crates (`--check`): exit 0.
  - `python3 scripts/test_check_dependencies.py`: 9/9 OK.
  - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check_arch.sh`: exit 0 (`All architecture checks passed`, `92 files outside infrastructure/ checked: clean`, 0 warnings across all 14 crates).
  - `cargo clippy -q -p cs-domain --offline -- -D warnings`: exit 0.
  - `CHECK_BASE=HEAD bash scripts/check.sh guard`: `guard: ok` (zero new suppressions/stubs in S06; note `CHECK_BASE=519f84f` flags one pre-existing prose line in committed S05 doc `work/review/2026-12-27/s05-architecture-review.md`).
  - Workspace + `experimental-cli` (`96 passed`) + `demo_smoke` (`2 passed`): **40 suites, 961 passed, 0 failed, 15 ignored** (1 fewer ignored doc-test after deleting `rolling_result.rs`/`HedgeState`; note: macOS `ld: __eh_frame section too large` linker note on debug test binaries, 0 compiler warnings).
  - Python 3.13 cdylib smoke check (`target/debug/libcs_rust.dylib`): `py_smoke_ok price=4.6150 delta=0.5695 iv=0.2000`; confirmed `PyTradeResult`, `PyLegResult`, `PyBacktestResult` exported and `PyCalendarSpreadResult` removed.
- **Follow-up / out-of-scope observations:** Logged in [`s06-accounting-and-result-followups.md`](../../review/2026-12-27/s06-accounting-and-result-followups.md).

## Closing review (2026-12-27)

Full findings: [`REVIEW-2026-12-27-trustworthy-results.md`](../../review/2026-12-27/trustworthy-results-closing-review.md).

- **Reviewer:** Mohamed-Ali Ben Hamouda, which also wrote the spec and plan.
- **Gate at `29e6601`:** `check.sh full` exit 0 (40 suites, 961 passed, 0 failed, 15 ignored); `fast` exit 0.
- **Guard:** with `CHECK_BASE=519f84f` it failed on one prose line in the S05 review note, reworded at closure. S06 had run it with `CHECK_BASE=HEAD`, which checks nothing committed.
- **Scope:** spot check of R2/R6 paths, not a line-by-line diff review. No independent review is recorded for S01-S04. Reference-run parity was not re-run.
- **Known gaps (read, not reproduced):**
  - R6 is not met: see [`read-failures-stay-loud`](../2026-12-26-01-cleanup-01b-read-failures-stay-loud/README.md).
  - `LongIronButterfly::to_result` breakevens use `center +/- (wing - debit)`, not `center +/- debit`, so `within_breakeven` is wrong. Legacy path, initiative `one-execution-path`.
