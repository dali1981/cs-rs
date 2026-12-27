# Status: trustworthy results

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md)

| Session | Dev | Review | Verification | Status |
|---|---|---|---|---|
| S01 | Done | | `task` + `full` pass (882 passed, 0 failed, 16 ignored; 0 warnings in 14 crates) | Done |
| S02 | | | | Proposed |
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
