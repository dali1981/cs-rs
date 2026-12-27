# Status: trustworthy results

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md)

| Session | Dev | Review | Verification | Status |
|---|---|---|---|---|
| S01 | Done | | `task` + `full` pass (882 passed, 0 failed, 16 ignored; 0 warnings in 14 crates) | Done |
| S02 | Done (uncommitted) | | `task` + `full` pass (894 passed, 0 failed, 16 ignored; 0 warnings in 14 crates; `guard: ok`) | Done (uncommitted, awaiting review) |
| S03 | | | | Proposed |
| S04 | | | | Proposed |
| S05 | | | | Proposed |
| S06 | | | | Proposed |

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

- **State:** Implemented uncommitted on `fix/trustworthy-results` (zero new commits; awaiting owner review).
- **Logical fix breakdown (uncommitted):**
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
