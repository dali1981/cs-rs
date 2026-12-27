# Status: read failures stay loud

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md) (R6)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-read-failures.md`](audits/AUDIT-read-failures.md)

| Session | Dev | Review | Verification | Status |
|---|---|---|---|---|
| [S01](sessions/S01-backtest-read-failures.md) | Done | Independent validator (`NEEDS CHANGES` → 6 fixes applied) | `full` (980 passed, 0 failed, 15 ignored across 42 suites; `cs-cli --features demo` passed; 0 warnings/14 crates; `guard: ok`; `demo_golden` unchanged; reference run exact match) | Done (uncommitted, awaiting commit) |

## S01 notes

- **Initiative move:** Moved from `work/input/read-failures-stay-loud/` to `work/active/read-failures-stay-loud/` (plain `mv`, uncommitted) and updated all 7 cross-links (`work/README.md`, `work/archived/trustworthy-results/{README,STATUS}.md`, `work/input/believable-gates/README.md`, `work/input/REVIEW-2026-12-27-trustworthy-results.md`, `work/specs/{SPEC-trustworthy-results,PROGRAM-review-remediation}.md`).
- **Scope decision:** Non-`NotFound` `RepositoryError` stops `cs backtest` and `cs matrix` with non-zero exit naming symbol, timestamp, and cause across `prepare`, surface building, entry/exit pricing, and hedging; `NotFound` continues dropping the event and proceeding.

### Red-phase reproductions (all failed before their fixes)

- `cs-data-finq/src/finq_error.rs`:
  - `not_found_sdk_errors_map_to_repository_not_found`: `expected NotFound, got Polars("ctx: REST API error: Resource not found: missing")`.
  - `non_not_found_sdk_errors_never_map_to_not_found`: `expected parse, got Polars("ctx: Flatfiles error: Invalid date range: from 2025-02-26 is after to 2025-02-25")`.
- `cs-pricing/src/condition_pricer.rs`:
  - `same_day_fallback_storage_error_is_not_masked_as_invalid_iv`: masked as `InvalidIV("Cannot determine IV for call strike 360, expiration 2025-08-15 - no market data, put-call parity failed, and interpolation failed")`.
- `cs-position/src/hedging/delta_providers/historical_average_iv.rs`:
  - `historical_average_iv_storage_error_does_not_silently_skip_day`: silently skipped corrupted day and returned `Ok(0.014615912215307336)`.
- `cs-position/src/hedging/engine.rs`:
  - `rehedge_spot_storage_error_aborts_simulation`: swallowed rehedge spot `Storage` error into `hedge_error`, continued to exit, and returned `Pricing error: Invalid IV`.
- `cs-backtest/src/engine/runner.rs` (5 `storage_error_*` tests):
  - `storage_error_on_entry_chain_aborts_backtest`: returned `Ok` dropping as `NO_MARKET_DATA`.
  - `storage_error_on_entry_pricing_aborts_backtest`: returned `Ok` dropping as `PRICING_FAILED`.
  - `storage_error_on_exit_pricing_aborts_backtest`: returned `Ok` dropping as `PRICING_FAILED`.
  - `storage_error_on_surface_spot_read_aborts_backtest`: returned `Ok` with thinned surface.
  - `storage_error_during_hedging_aborts_backtest`: returned `Ok` dropping as `HEDGE_FAILED` or thinned average.
  - Control `not_found_drops_event_and_continues_backtest`: passed (`Ok`, 1 executed, 1 dropped `NO_MARKET_DATA`).
- `cs-backtest/src/engine/matrix.rs` (5 `storage_error_*` tests):
  - Same 5 failure modes reproduced across multi-vehicle matrix (incl. surface spot test returning `Ok` with `surface_point_count: 27`).
  - Control `not_found_drops_event_and_continues_matrix`: passed in both `parallel=false` and `parallel=true`.
- `cs-cli/tests/read_failures_stay_loud.rs`:
  - `corrupt_entry_chain_stops_cs_backtest_with_context`: exited `0`, printed `Results:` and `Dropped Events: NO_MARKET_DATA (1)`.
  - `corrupt_entry_chain_stops_cs_matrix_with_context`: exited `0`, printed `Matrix Results:` and `Drops: 1`.
  - Control `absent_entry_chain_exits_zero_for_cs_backtest_and_cs_matrix`: passed.

### Fix breakdown by crate

- **`cs-data-finq` (`finq_error.rs`):** Replaced wildcard catch-all with exhaustive matches over `SdkError`, `FlatfileError`, `ClientError`, and `WebSocketError`. Maps `SdkError::Rest(ClientError::NotFound(_))` to `RepositoryError::NotFound`, keeps `FlatfileError::Parquet` as `RepositoryError::Polars`, maps schema/validation/date-range/JSON/parse errors to `Parse`, `InvalidTimeframe` to `Unsupported`, and config/remaining REST/WebSocket failures to `Storage`.
- **`cs-domain` (`repositories.rs`, `hedging/mod.rs`, `testing.rs`):** Added `RepositoryError::is_not_found`, `ReadFailure { symbol, time, #[source] source }`, and `HedgeError { Repository(ReadFailure), Unavailable(String) }`; updated `DeltaProvider::compute_delta` and `GenericHedgeState::update` to return `HedgeError`. Extended `FaultInjectingOptionsRepo` (`fail_bars`, `fail_at_time_within`, `fail_at_or_after`) and added `FaultInjectingEquityRepo` (`fail_spot`, `fail_bars`) with explicit closure type aliases.
- **`cs-pricing` (`iv_surface_builder.rs`, `spread_pricer.rs`, `condition_pricer.rs`, `historical_volatility.rs`, `lib.rs`):** `build_iv_surface_minute_aligned` returns `Result<Option<IVSurface>, ReadFailure>` (skips `NotFound`, returns `Err(ReadFailure)` on all other errors). Added `PricingError::Repository(ReadFailure)` and updated `price_trade_with_same_day_fallback` to distinguish `NotFound` from read failures and propagate surface spot errors. Added/re-exported `HistoricalVolatilityError` (`Repository(ReadFailure)` vs `InsufficientData`).
- **`cs-position` (`settlement/types.rs`, `hedging/engine.rs`, `hedging/delta_providers/*`, `margin/bpr.rs`, `attribution/{daily_marks,valuation}.rs`):** Updated `ExecutionError::Repository` to carry `ReadFailure` with `into_fatal_read_failure`; updated `FailureReason` mapping so non-`NotFound` never reports `NoOptionsData`. Updated all 5 `DeltaProvider` impls (`CurrentMarketIVProvider`, `CurrentHVProvider`, `HistoricalAverageIVProvider`, `EntryVolatilityProvider`, `GammaApproximationProvider`) and `hedging/engine.rs` so `ReadFailure` propagates verbatim instead of collapsing into `hedge_error` or skipping days via `.ok()?`. Tightened enrichment surface-spot handling (see audit list below).
- **`cs-backtest` (`engine/{trade_simulator,batch,runner,matrix,backtest_use_case}.rs`, `campaign/{trade_factory,trade_executor}.rs`, `tests/read_failures_stay_loud.rs`):** Added `PrepareError::Repository(ReadFailure)`, `BatchRunner::try_run`, `StepError { Drop, Fatal }`, `BacktestError::DataRead(ReadFailure)`, and typed `BacktestError::Repository(RepositoryError)`. Updated `execute_trade_lifecycle`, `execute_priced_trade`, `simulate_and_finalize_trade`, and `execute_structured_vehicles`. Consolidated all S01 runner, matrix, and `execute_trade_lifecycle` fault tests into [`cs-backtest/tests/read_failures_stay_loud.rs`](../../../cs-backtest/tests/read_failures_stay_loud.rs) (6 tests sharing `cs_domain::testing` doubles; removed ~1,015 lines of duplicated test helpers from `runner.rs` and `matrix.rs`). Updated legacy campaign call sites to compile cleanly.
- **`cs-cli` (`tests/read_failures_stay_loud.rs`):** Added end-to-end tests running the `cs` binary against corrupt and absent Finq parquet flatfiles for both `cs backtest` and `cs matrix`.

### Optional post-trade enrichments audit (kept non-fatal, degradation-recording)

Per S01 item 4, these optional enrichment sites intentionally record degradations rather than aborting the run (enforced by existing S05 `app13_*` tests):

- [`cs-position/src/margin/bpr.rs`](../../../cs-position/src/margin/bpr.rs): spot/chain fetch errors push to `failed_timestamps` (emits `BprTimelinePartial` / `BprTimelineFailed`). **Tightened in S01:** `build_iv_surface_minute_aligned` `Err(ReadFailure)` now also records a failed timestamp and skips that snapshot instead of pricing off a `None` surface.
- [`cs-position/src/attribution/daily_marks.rs`](../../../cs-position/src/attribution/daily_marks.rs): intermediate spot/chain fetch errors push to `missing_dates` (emits `DailyMarksPartial` / `DailyMarksFailed`). **Tightened in S01:** `build_iv_surface_minute_aligned` `Err(ReadFailure)` now also records a missing date and skips that day instead of pricing off a `None` surface.
- [`cs-position/src/attribution/snapshot_collector.rs`](../../../cs-position/src/attribution/snapshot_collector.rs): `get_spot_price` / valuator failures push to `missing_snapshots` (emits `AttributionPartial` / `AttributionFailed`). Kept as-is.
- [`cs-position/src/attribution/valuation.rs`](../../../cs-position/src/attribution/valuation.rs): `EntryHV`, `CurrentMarketIV`, and `CurrentHV` errors return `Err(String)` captured by `SnapshotCollector` as `missing_snapshots`. **Tightened in S01:** `build_iv_surface_minute_aligned` and `historical_volatility` `Err` values propagate via `.map_err(|e| e.to_string())?` instead of continuing with a `None` surface.

### Verification (all uncommitted, `HEAD` unchanged at `4ef39f3`)

- 14-crate `cargo fmt -- --check`: exit `0`.
- `cargo clippy -q -p cs-domain --offline -- -D warnings`: exit `0`.
- `cargo test -q -p cs-cli --no-default-features --features demo`: exit `0` (verifies `read_failures_stay_loud` is gated on `required-features = ["full"]`).
- `CHECK_BASE=29e6601 bash scripts/check.sh full`: exit `0` (`check_arch.sh` all checks passed, 0 warnings across all 14 crates; `42` suites, `980 passed, 0 failed, 15 ignored`, incl. `cs-backtest/tests/read_failures_stay_loud.rs` `7 passed`, `cs-cli/tests/read_failures_stay_loud.rs` `3 passed`, and `demo_smoke` `2 passed`).
- `cargo test -q -p cs-cli --features experimental-cli --lib --bin cs`: `96 passed, 0 failed`.
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check -q -p cs-python`: exit `0`.
- `CHECK_BASE=29e6601 bash scripts/check.sh guard`: `guard: ok`.
- `git diff fixtures/demo_golden.txt`: `0` bytes (unchanged).
- Reference run parity (`cargo run -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`): exact match with `trustworthy-results` baseline — `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Profit Factor `0.85`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`.

### Notes & follow-ups

- Independent validator review (`NEEDS CHANGES` — 0 High, 3 Medium, 1 Low, 2 Nits; all 6 fixed before commit):
  1. Enforced non-`NotFound` invariant on `ReadFailure::new` (`debug_assert!`), added `ExecutionError::NoOptionsData(String)` + `ExecutionError::from_{spot,options}_error`, replaced all 9 `ExecutionError::Repository(ReadFailure::new(...))` sites in `hedging/engine.rs` and `trade_simulator.rs`, simplified `ExecutionError::into_fatal_read_failure` / `FailureReason::from` / `runner.rs`, and mapped `NotFound` to `HistoricalVolatilityError::InsufficientData { found: 0, .. }` in `historical_volatility.rs` (with unit tests).
  2. Preserved `ErrorKind` and `context` on `FlatfileError::Io` in `cs-data-finq/src/finq_error.rs` (with test assertions).
  3. Gated `cs-cli/tests/read_failures_stay_loud.rs` with `required-features = ["full"]` in `cs-cli/Cargo.toml` and tightened `absent_entry_chain_exits_zero_for_cs_backtest_and_cs_matrix` to assert `NO_MARKET_DATA` and `Opportunities: 2 | Executed: 0 | Dropped: 2`.
  4. Added `ExpectedTime` range checks, exit `NotFound` details check, and `parallel_storage_error_aborts_runner_and_matrix` (`parallel = true`) in `cs-backtest/tests/read_failures_stay_loud.rs`; asserted exact `bad_day` close timestamp in `historical_average_iv.rs`.
  5. Memoized `NotFound` timestamps in `build_iv_surface_minute_aligned` (`HashMap<DateTime<Utc>, Option<f64>>`) with a call-count assertion.
  6. Converted `same_day_fallback_storage_error_is_not_masked_as_invalid_iv` in `condition_pricer.rs` to `#[tokio::test] async fn`.
- Pre-commit cleanup: consolidated the duplicated S01 tests from `cs-backtest/src/engine/runner.rs` (`2441 -> 1843` lines) and `cs-backtest/src/engine/matrix.rs` (`2345 -> 1928` lines) into [`cs-backtest/tests/read_failures_stay_loud.rs`](../../../cs-backtest/tests/read_failures_stay_loud.rs) using `cs_domain::testing` doubles and one shared `assert_runner_and_matrix_abort` helper (also adding typed `BacktestError::DataRead(Storage)` checks to hedging scenarios).
- During red/green setup, `SameDaySameTypePrint` Case 2 stamped `put_only` bars at `entry_time` so closed-bar put-call parity could not satisfy the ATM call leg and fallback fired as intended.
- Out-of-scope legacy `cs campaign` read-failure stringification and pre-existing `system.toml` test isolation note logged in [`campaign-read-failure-followups.md`](../../review/2026-12-27/campaign-read-failure-followups.md).
