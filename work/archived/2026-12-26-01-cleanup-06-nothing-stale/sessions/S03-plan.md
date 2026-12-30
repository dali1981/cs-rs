# S03 Plan: Split `cs-domain` god files

- **Session Card:** [`S03-split-domain-god-files.md`](S03-split-domain-god-files.md)
- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R3)
- **State:** Committed
- **Target Branch:** `refactor/nothing-stale`
- **Base Commit:** `c12f506`
- **Numbers Move:** None expected (pure structural module split with zero behavior, formula, or serialization changes; flag any shift as a significant result)
- **Planner:** Gemini Neon (Medium) — 2026-12-29
- **Implementer:** Claude Sonnet 5.6 — 2026-12-29
- **Validator:** Gemini Neon (Medium) — 2026-12-29

---

## Owner Decisions

### Locked Initiative Decisions Applying to S03

| ID | Topic | Decision |
|---|---|---|
| **D2** | `APP-18` god-file split vs. Initiative 07 | **A (Locked 2026-12-29):** Split `cs-domain` (`hedging/mod.rs`, `value_objects.rs`, `entities/structured_trade.rs`) in S03 and `cs-backtest/src/engine/` in S04; defer `cs-backtest/src/investment/` to Initiative 07. |

### Locked Session Decisions (`D-S03-1`) — Approved (Owner, 2026-12-29)

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| **D-S03-1** | Submodule visibility & machine-checked structural guards (`DOM-08`, `clean-design` R11 & R12) | **A:** Keep all newly created submodules private (`mod`) inside their parent `mod.rs` with explicit `pub use` re-exports (preserving existing `pub mod policy;` and `pub mod structured_trade;`, zero glob `pub use *` anywhere in `cs-domain/src/`). Add two guards in `scripts/check_arch.sh`: (1) widen `no glob re-exports` from `cs-domain/src/lib.rs` to all of `cs-domain/src/`, and (2) enforce a `<= 600` line ceiling per `*.rs` file in `cs-domain/src/{hedging,value_objects,entities/structured_trade}` and `<= 750` lines in `cs-domain/src/entities/` (failing if monolithic `value_objects.rs` or `entities/structured_trade.rs` reappear).<br>**B:** Expose the new submodules as `pub mod` and/or skip adding a line-count ceiling guard in `scripts/check_arch.sh`. | **A** | **A (Approved — owner: `"A approved"`)** |

---

## Finding Provenance & Phase 0 Discovery

Audited read-only across `cs-*`, `scripts/`, `tools/`, and `docs/` at `c12f506`.

### Provenance
- **Finding:** `DOM-08` — [`02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md#L594-L598) (*"`hedging.rs`, `entities.rs` and `value_objects.rs` are god files"*).
- **Already resolved prior to S03:** `entities.rs` was shrunk from 1,763L to 151L, `HedgeState` was deleted from `hedging/mod.rs`, and `value_objects.rs` shrank from 1,477L to 938L across S01–S02 (with 4 submodules already extracted under `cs-domain/src/value_objects/`).

### Live Inventory of Target Files (at `c12f506`)

1. **`cs-domain/src/hedging/mod.rs` — 1,462 lines (1,105 prod + 357 tests)**
   - `:1-3` — `pub mod policy; pub use policy::{HedgePolicyError, RehedgePolicy};` (`policy.rs` is 188L, already focused).
   - `:13-37` — `DEFAULT_HEDGE_MARGIN_RATE` (`0.5`), `realized_vol_over_sessions`.
   - `:39-388` — `HedgeAction`, `HedgeTradeDetail`, `HedgePosition` (position accounting, P&L, average price, capital/margin, trade details).
   - `:390-496` & `:786-845` — `HedgeStrategy`, `HedgeCapitalBasis`, `HedgeConfig` (`default_margin_rate`, `Default`, `is_enabled`, `try_shares_to_hedge`), `DeltaComputation`.
   - `:498-784` — `HedgeError`, `DeltaProvider` trait, `GenericHedgeState<P>` (stateful update/finalize loop).
   - `:847-935` — `RealizedVolatilityMetrics` (`from_spot_history`).
   - `:937-1105` — `SnapshotTimes`, `VolatilitySource`, `AttributionConfig` (`Default`, `validate`).
   - `:1107-1462` — 11 unit tests (`mod tests`).

2. **`cs-domain/src/value_objects.rs` — 938 lines (634 prod + 304 tests)**
   - `:6-13` — 4 private submodules with **glob re-exports** (`pub use enrichment::*;`, `pub use fill::*;`, `pub use pricing_conditions::*;`, `pub use structure_spec::*;`). These 4 lines are the **only** `pub use ...::*` globs in all of `cs-domain/src/`.
   - `:15-34`, `:179-215`, `:299-310`, `:560-597` — `ValidationError`, `CallPut`, `FailureReason`, `TradeDirection`.
   - `:36-78`, `:232-297` — `Strike`, `decimal_to_f64`, `money_unit!` macro, `PerShare`, `PerContract`.
   - `:217-230`, `:599-631` — `SpotPrice`, `OptionBar`, `EquityBar`.
   - `:80-177` — `TimingConfig` (+ `RawTimingConfig`, note `:141,145` hold 2 of the 27 baseline production `.unwrap()` calls), `EarningsTime`.
   - `:312-558` — `AtmIvObservation`, `AtmMethod`, `IvInterpolationMethod`, `AtmIvConfig` (+ `default_min_dte`), `HvConfig`.
   - `:633-938` — 16 unit tests (`mod tests`).
   - Existing 4 submodules in `cs-domain/src/value_objects/` (`enrichment.rs` 59L, `fill.rs` 247L, `pricing_conditions.rs` 220L, `structure_spec.rs` 344L) stay untouched.

3. **`cs-domain/src/entities/structured_trade.rs` — 1,671 lines (600 prod + 1,071 tests)**
   - `:16-80` — `VerticalSpread` + `CompositeTrade` impl.
   - `:82-207` — `StandardButterfly` + `CompositeTrade` impl.
   - `:209-396` — `StructuredTrade` (private fields, `#[serde(try_from = "StructuredTradeRaw")]`), `StructuredTradeRaw`, `TryFrom`, `new`, getters, strike/expiry queries, payoff delegation, `CompositeTrade` impl.
   - `:398-600` — `validate_legs`, `validate_four_strike_legs` (exhaustive per-`StructureKind` validation).
   - `:602-1671` — 8 unit tests (`mod tests`, 1,071L: spread tests, piecewise-linear payoff tests, condor/iron-condor validation & payoff tests, exhaustive malformed-leg matrix, serde validation test).

### Cross-Workspace Caller & Guard Audit
- **Downstream imports:** Verified via `rg` across `cs-*/src/`, `cs-*/tests/`, `cs-*/examples/`. Zero downstream crates import from `cs_domain::hedging::policy::*`, `cs_domain::value_objects::{enrichment,fill,pricing_conditions,structure_spec}::*`, or `cs_domain::entities::structured_trade::*`. All callers import via `cs_domain::*`, `cs_domain::hedging::*`, `cs_domain::value_objects::*`, or `cs_domain::entities::*`.
- **Internal crate layout:** 10 of 12 multi-file modules in `cs-domain/src/` already use `<dir>/mod.rs`. Converting `value_objects.rs` → `value_objects/mod.rs` and `entities/structured_trade.rs` → `entities/structured_trade/mod.rs` aligns with the crate convention and requires **zero edits** to `cs-domain/src/lib.rs`, `cs-domain/src/entities.rs`, or any other crate.
- **Architectural guard compatibility:**
  - `scripts/check_arch.sh` bans `*helpers*.rs` files → no new file will use `helpers` in its name.
  - `scripts/check_arch.sh` `prod_code_check` skips `tests.rs`, `*_tests.rs`, and `#[cfg(test)]` blocks → test files named `validation_tests.rs` and `payoff_tests.rs` will not trip `PROD_MAX=27` `.unwrap()` checks.
  - `tools/api-purity` walks all `*.rs` files in `cs-domain/src/` and checks public items outside `#[cfg(test)]` → all new files will be checked automatically.
  - `cs-domain/src/hedging/mod.rs` has 0 `#[allow(...)]`; `value_objects.rs` has 0 `#[allow(...)]`; `structured_trade.rs` has 0 `#[allow(...)]`.
- **Doc references:** `docs/architecture/canonical-domain-vocabulary.md:67,135,164` references `cs-domain/src/value_objects.rs` (owned by **S06** doc sync — do not touch `docs/` in S03). `docs/adr/0001-bounded-contexts.md:20` is a historical ADR and stays untouched.

---

## Design (`clean-design` R1–R12)

1. **Modules (R3, R10 — one-sentence job per module):**
   - **`cs-domain/src/hedging/`** (replaces 1,462L `mod.rs`):
     - `mod.rs` (~30L): Module root declaring hedging submodules and explicit public re-exports.
     - `policy.rs` (188L, unchanged): Authoritative rehedge trigger capability and evaluation policy.
     - `config.rs` (~250L): Hedging strategy, delta computation mode, capital basis, and hedge configuration (with unit tests).
     - `position.rs` (~450L): Hedge actions, enriched trade details, and cumulative position P&L/capital tracking (with unit tests).
     - `state.rs` (~390L): Delta provider port, hedge errors, and stateful `GenericHedgeState` execution loop (with unit tests).
     - `metrics.rs` (~200L): Session-annualized realized volatility math and `RealizedVolatilityMetrics` (with unit tests).
     - `attribution.rs` (~220L): P&L attribution snapshot timing, volatility source, and config validation (with unit tests).
   - **`cs-domain/src/value_objects/`** (replaces 938L `value_objects.rs`):
     - `mod.rs` (~55L): Module root declaring all 9 value-object submodules and explicit public re-exports (zero glob `pub use *`).
     - `primitives.rs` (~195L): Core option/trade primitives (`ValidationError`, `CallPut`, `TradeDirection`, `FailureReason`) and unit tests.
     - `money.rs` (~215L): Validated `Strike`, checked `decimal_to_f64`, and typed `PerShare`/`PerContract` money units and unit tests.
     - `market_data.rs` (~65L): Canonical repository market-data value objects (`SpotPrice`, `OptionBar`, `EquityBar`) and unit tests.
     - `timing.rs` (~220L): Trade entry/exit wall-clock timing (`TimingConfig`) and earnings announcement timing (`EarningsTime`) and unit tests.
     - `volatility.rs` (~260L): ATM IV and HV study observations and configuration (`AtmIvObservation`, `AtmMethod`, `IvInterpolationMethod`, `AtmIvConfig`, `HvConfig`).
     - `enrichment.rs` (59L), `fill.rs` (247L), `pricing_conditions.rs` (220L), `structure_spec.rs` (344L): unchanged.
   - **`cs-domain/src/entities/structured_trade/`** (replaces 1,671L `structured_trade.rs`):
     - `mod.rs` (~230L): `StructuredTrade` entity, `StructuredTradeRaw` serde boundary, getters, strike/expiry queries, payoff delegation, and explicit re-export of `VerticalSpread` and `StandardButterfly`.
     - `validation.rs` (~215L): Exhaustive per-`StructureKind` leg count, right, expiry, strike ordering, and position validation (`validate_legs`, `validate_four_strike_legs`).
     - `spreads.rs` (~240L): Single-expiry typed spread entities (`VerticalSpread`, `StandardButterfly`) and their unit tests.
     - `validation_tests.rs` (~520L, `#[cfg(test)]`): `StructuredTrade` construction, per-`StructureKind` malformed-leg rejection, 4-strike condor/iron-condor validation, and serde validation tests.
     - `payoff_tests.rs` (~360L, `#[cfg(test)]`): `StructuredTrade` piecewise-linear max-loss and terminal P&L bound tests across all structures.
2. **Boundaries and dependency direction (R3, R4):**
   - Purely internal to `cs-domain/src/`. Zero new crate dependencies, zero upward imports, zero `polars`/`clap`/`tracing`/vendor imports. `cs-domain/src/lib.rs` and all other 14 workspace crates remain untouched.
3. **Interfaces (R5, R7, R8, R11):**
   - Zero signature, type, unit, field, or serde format changes. Every public item exported at `cs_domain::*`, `cs_domain::hedging::*`, `cs_domain::value_objects::*`, and `cs_domain::entities::*` before S03 remains exported at the exact same path with identical types and behavior.
   - New submodules are private `mod` (per `D-S03-1 = A`), adding zero unused public paths (R11).
4. **Error handling (R6):**
   - Unchanged; all `ValidationError`, `HedgeError`, `HedgePolicyError`, and `Option`/`Result` paths move verbatim. Production `.unwrap()` count stays at `27` (the two existing `TimingConfig::{entry_time, exit_time}` lines move from `value_objects.rs` to `value_objects/timing.rs`).
5. **Reuse and removal (R1, R2, R9):**
   - Deletes the monolithic `cs-domain/src/value_objects.rs` and `cs-domain/src/entities/structured_trade.rs` (replaced by their respective directories + `mod.rs`), and removes the 4 `pub use *` glob re-exports in `value_objects`. Zero duplicate code paths left behind.
6. **Tests and checks (R12):**
   - All existing unit tests across the three files move intact with zero assertions weakened or dropped.
   - Two new guards in `scripts/check_arch.sh` (glob re-export ban across all of `cs-domain/src/` + file-size ceiling across the split domain directories) must **fail** on the pre-split tree (red phase) and **pass** after the split (green phase).

---

## Implementation Plan (Logical Steps)

### Step 1 — Red-Phase Architecture Guards (`scripts/check_arch.sh`)
- **File:** `scripts/check_arch.sh`
- **Changes:**
  1. Replace line 343:
     ```bash
     strip_comments_check "no glob re-exports in cs-domain lib.rs" 'pub\s+use\s+.*::\*' cs-domain/src/lib.rs
     ```
     with:
     ```bash
     strip_comments_check "no glob re-exports in cs-domain" 'pub\s+use\s+.*::\*' cs-domain/src/
     ```
  2. Add a `# nothing-stale S03: no domain god files` section using a fail-closed inline Python check (same pattern as `prod_code_check`) that:
     - Verifies `cs-domain/src/value_objects.rs` and `cs-domain/src/entities/structured_trade.rs` do not exist.
     - Enforces every `*.rs` file under `cs-domain/src/hedging/`, `cs-domain/src/value_objects/`, and `cs-domain/src/entities/structured_trade/` is `<= 600` lines.
     - Enforces every `*.rs` file under `cs-domain/src/entities/` is `<= 750` lines.
     - Fails closed if any checked directory does not exist.
- **Red-phase verification:** Run `bash scripts/check_arch.sh` before any Rust edit and record exact failures:
  - `FAIL [no glob re-exports in cs-domain]` hitting `cs-domain/src/value_objects.rs:7,9,11,13`
  - `FAIL [no domain god files]` hitting `cs-domain/src/hedging/mod.rs` (1,462L), `cs-domain/src/value_objects.rs` (938L), and `cs-domain/src/entities/structured_trade.rs` (1,671L).

### Step 2 — Split `cs-domain/src/hedging/mod.rs` (1,462L → 6 focused files + `policy.rs`)
- **Files to create / modify:**
  - `cs-domain/src/hedging/config.rs` (new): move `DEFAULT_HEDGE_MARGIN_RATE`, `HedgeStrategy`, `HedgeCapitalBasis`, `HedgeConfig`, `default_margin_rate`, `DeltaComputation`, plus tests `hedge_strategy_serde_is_snake_case_without_legacy_aliases`, `delta_computation_serde_round_trips_without_placeholders`, `gamma_drift_scales_with_the_share_price_and_dollar_gamma_does_not`.
  - `cs-domain/src/hedging/metrics.rs` (new): move `realized_vol_over_sessions`, `RealizedVolatilityMetrics`, plus tests `hourly_path`, `rv_from_hourly_samples_recovers_input_vol`, `rv_needs_two_spots`.
  - `cs-domain/src/hedging/position.rs` (new): move `HedgeAction`, `HedgeTradeDetail`, `HedgePosition`, plus tests `hedge_capital_differs_between_peak_margin_and_average_price_on_spot_move` and `empty_composite_trade_symbol_is_none` (or keep the latter in `state.rs` tests).
  - `cs-domain/src/hedging/state.rs` (new): move `HedgeError`, `DeltaProvider`, `GenericHedgeState`, plus tests `FlatDelta`, `spot_history_has_no_wall_clock_entry`, `non_finite_hedge_inputs_return_error_or_none`, `gamma_trigger_errors_when_provider_returns_no_gamma`.
  - `cs-domain/src/hedging/attribution.rs` (new): move `SnapshotTimes`, `VolatilitySource`, `AttributionConfig`, plus test `snapshot_times_resolve_explicit_bar_aligned_clock`.
  - `cs-domain/src/hedging/mod.rs` (replace): declare `mod attribution; mod config; mod metrics; pub mod policy; mod position; mod state;` and explicit `pub use` for all 16 items currently exported (`AttributionConfig`, `DEFAULT_HEDGE_MARGIN_RATE`, `DeltaComputation`, `DeltaProvider`, `GenericHedgeState`, `HedgeAction`, `HedgeCapitalBasis`, `HedgeConfig`, `HedgeError`, `HedgePolicyError`, `HedgePosition`, `HedgeStrategy`, `HedgeTradeDetail`, `RealizedVolatilityMetrics`, `RehedgePolicy`, `SnapshotTimes`, `VolatilitySource`, `realized_vol_over_sessions`).
- **Untouched:** `cs-domain/src/hedging/policy.rs` (`use super::{DeltaComputation, HedgeConfig, HedgeStrategy};` continues to resolve via `mod.rs` re-exports).
- **Check:** `cargo test -p cs-domain hedging`.

### Step 3 — Replace `cs-domain/src/value_objects.rs` (938L → `value_objects/mod.rs` + 5 new submodules)
- **Files to create / delete:**
  - Delete `cs-domain/src/value_objects.rs`.
  - `cs-domain/src/value_objects/primitives.rs` (new): move `ValidationError`, `CallPut`, `FailureReason`, `TradeDirection`, plus tests `test_failure_reason_equality`, `test_trade_direction_default`, `test_trade_direction_from_str`, `test_trade_direction_display`, `test_call_put_serde_display_debug`.
  - `cs-domain/src/value_objects/money.rs` (new): move `Strike`, `decimal_to_f64`, `money_unit!`, `PerShare`, `PerContract`, plus tests `test_strike_valid`, `test_strike_invalid_zero`, `test_strike_invalid_negative`, `test_strike_to_f64`, `test_strike_ordering`, `strike_deserialize_rejects_zero_and_negative`, `per_share_and_per_contract_convert_and_serialize_like_decimal`.
  - `cs-domain/src/value_objects/market_data.rs` (new): move `SpotPrice`, `OptionBar`, `EquityBar`, plus tests `test_spot_price_new`, `test_spot_price_try_to_f64`, `spot_price_converts_to_f64_without_a_fallback`.
  - `cs-domain/src/value_objects/timing.rs` (new): move `TimingConfig`, `RawTimingConfig`, `EarningsTime`, plus tests `test_timing_config_default`, `test_timing_config_entry_time`, `test_timing_config_entry_datetime`, `test_earnings_time_from_str`, `timing_config_validate_names_the_bad_field`, `earnings_time_from_str_ignores_whitespace_and_separators`, `timing_config_deserialize_rejects_out_of_range_fields`.
  - `cs-domain/src/value_objects/volatility.rs` (new): move `AtmIvObservation`, `AtmMethod`, `IvInterpolationMethod`, `AtmIvConfig`, `default_min_dte`, `HvConfig`.
  - `cs-domain/src/value_objects/mod.rs` (new): declare all 9 private submodules (`enrichment`, `fill`, `market_data`, `money`, `pricing_conditions`, `primitives`, `structure_spec`, `timing`, `volatility`) with **explicit** `pub use` lists (zero `pub use *` globs):
    - `enrichment::{count_degraded_enrichments, count_degraded_trades, EnrichmentDegradation}`
    - `fill::{DensityFill, FillPolicy, LegSources, PriceSource}`
    - `market_data::{EquityBar, OptionBar, SpotPrice}`
    - `money::{decimal_to_f64, PerContract, PerShare, Strike}`
    - `pricing_conditions::{CalendarArbPolicy, ConditionPricingConfig, DeepItmPolicy, MissingQuotePolicy, PricingConditionTag}`
    - `primitives::{CallPut, FailureReason, TradeDirection, ValidationError}`
    - `structure_spec::{LegSpec, LegStrikeSpec, StructureKind, SurfaceFeatureSnapshot, WingSide, WingWidthSpec}`
    - `timing::{EarningsTime, TimingConfig}`
    - `volatility::{AtmIvConfig, AtmIvObservation, AtmMethod, HvConfig, IvInterpolationMethod}`
- **Untouched:** `enrichment.rs`, `fill.rs`, `pricing_conditions.rs`, `structure_spec.rs`.
- **Check:** `cargo test -p cs-domain value_objects`.

### Step 4 — Replace `cs-domain/src/entities/structured_trade.rs` (1,671L → `structured_trade/` directory)
- **Files to create / delete:**
  - Delete `cs-domain/src/entities/structured_trade.rs`.
  - `cs-domain/src/entities/structured_trade/validation.rs` (new): move `validate_legs` and `validate_four_strike_legs` as `pub(super) fn validate_legs(...)`.
  - `cs-domain/src/entities/structured_trade/spreads.rs` (new): move `VerticalSpread` and `StandardButterfly` (+ their `CompositeTrade` impls), plus tests `standard_butterfly_emits_four_signed_legs_and_validates_order`, `vertical_spread_rejects_duplicate_strike_and_mixed_type`, and the `StandardButterfly` error assertions from `structured_trade_and_butterfly_validation_errors_report_differing_leg`.
  - `cs-domain/src/entities/structured_trade/mod.rs` (new): declare `mod spreads; mod validation; #[cfg(test)] mod payoff_tests; #[cfg(test)] mod validation_tests;`, explicit `pub use spreads::{StandardButterfly, VerticalSpread};`, and keep `StructuredTrade`, `StructuredTradeRaw`, `TryFrom<StructuredTradeRaw>`, `impl StructuredTrade`, and `impl CompositeTrade for StructuredTrade`.
  - `cs-domain/src/entities/structured_trade/validation_tests.rs` (new, `#[cfg(test)]`): move `StructuredTrade` validation tests (`structured_trade_validation_errors_report_differing_leg`, `four_strike_condor_and_iron_condor_validation`, `structured_trade_empty_legs_returns_no_legs_error`, `attempt`, `every_structure_kind_rejects_malformed_legs`, `deserialize_goes_through_the_validating_constructor`).
  - `cs-domain/src/entities/structured_trade/payoff_tests.rs` (new, `#[cfg(test)]`): move `piecewise_linear_max_loss_across_all_structures` and the condor/iron-condor payoff assertions.
- **Untouched:** `cs-domain/src/entities.rs` (`pub mod structured_trade;` resolves to `entities/structured_trade/mod.rs` automatically).
- **Note on test count:** Keep every single assertion intact (splitting one combined test into two focused tests only increases or preserves test count, never drops assertions).
- **Check:** `cargo test -p cs-domain structured_trade` and `cargo clippy -p cs-domain -- -D warnings`.

### Step 5 — Full Verification, Reference Runs & Initiative Docs Update (Uncommitted)
- Run `cargo fmt --all`.
- Run `bash scripts/check_arch.sh` and confirm both new guards pass green.
- Run `CARGO_LOCKED=1 CHECK_BASE=c12f506 bash scripts/check.sh full`.
- Run all 4 reference runs from `CONSTRAINTS.md` and confirm byte-for-byte identity against the pre-edit baseline (zero number movement).
- Update `S03-split-domain-god-files.md`, `STATUS.md`, `AUDIT-nothing-stale.md`, `README.md` to `Implemented (uncommitted, awaiting validation)` and fill `## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Claude Code), 2026-12-29.
- **HEAD == Base Commit (`c12f506`) & all changes uncommitted:** yes.
- **Red-Phase Failure Outputs** (`bash scripts/check_arch.sh` with the new guards, before any Rust edit, exit 1):
  ```text
  FAIL [no glob re-exports in cs-domain]: pattern 'pub\s+use\s+.*::\*' found in cs-domain/src/
      cs-domain/src/value_objects.rs:7: pub use enrichment::*;
      cs-domain/src/value_objects.rs:9: pub use fill::*;
      cs-domain/src/value_objects.rs:11: pub use pricing_conditions::*;
      cs-domain/src/value_objects.rs:13: pub use structure_spec::*;
  FAIL [no domain god files]:
      cs-domain/src/value_objects.rs exists again
      cs-domain/src/entities/structured_trade.rs exists again
      cs-domain/src/hedging/mod.rs: 1462 lines (limit 600)
      cs-domain/src/entities/structured_trade: directory missing
      cs-domain/src/entities/structured_trade.rs: 1671 lines (limit 750)
  ```
  That run also reported `FAIL cs-python: cargo check failed`, because `PYO3_PYTHON` was not set in the shell. With it set, and in the full gate, the check passes.
- **Files Created / Modified / Deleted (grouped by step):**
  - Step 1: `scripts/check_arch.sh`.
  - Step 2: `hedging/mod.rs` (now 17 lines); new `hedging/{config,position,state,metrics,attribution}.rs`.
  - Step 3: deleted `value_objects.rs`; new `value_objects/{mod,primitives,money,market_data,timing,volatility}.rs`.
  - Step 4: deleted `entities/structured_trade.rs`; new `entities/structured_trade/{mod,validation,spreads,validation_tests,payoff_tests}.rs`.
- **Verification & Gate Outputs:**
  - `cargo test -p cs-domain`: 257 unit tests pass, 0 fail; 5 doc-tests ignored as before.
  - `cargo clippy -p cs-domain -- -D warnings`: clean.
  - `bash scripts/check_arch.sh`: all checks pass, including both new guards.
  - `CARGO_LOCKED=1 CHECK_BASE=c12f506 bash scripts/check.sh full`: exit 0; 52 suites, 1000 passed, 0 failed, 14 ignored (baseline allows 15); `guard: ok`.
  - Largest split file: `payoff_tests.rs`, 506 lines (limit 600).
  - Move check (the three old files against the new ones): 187 `assert` macros and 71 `.unwrap()` calls before and after. Test functions went from 41 to 43 because two combined tests were split. The only other line differences are module wrappers, re-export lists, `pub(super)` and the split test names.
- **Reference Runs (Before vs. After):**
  - Demo: identical.
  - Reference config: tables from `Results:` to `Sample Trades` identical; only sample-trade order differs, which `CONSTRAINTS.md` says does not count.
  - Attribution, sticky strike: tables identical; `jq` totals identical; the saved trades are identical as a sorted set.
  - Matrix: identical.
- **Significant-Result Entries:** none.
- **Checks Not Run:** none.
- **Deviations / Out-of-Scope Observations:**
  - The test helpers `ymd`, `leg` and `structured` are defined once in `validation_tests.rs` as `pub(super)`, and `spreads.rs` and `payoff_tests.rs` import them.
  - The butterfly assertions split out of the combined test are now `butterfly_validation_errors_report_differing_leg`.
  - The session card quotes older line counts (1,284 and 1,265) than the plan's inventory (938 and 1,671). Left as is.
  - `docs/architecture/canonical-domain-vocabulary.md` still points at `value_objects.rs`; that belongs to S06.

---

## Validation Report

- **Validator:** Gemini Neon (Medium) — 2026-12-29
- **Verdict:** **PASS** (awaiting owner commit approval)
- **Audit Checklist:**
  - **Base commit & uncommitted state:** Confirmed `HEAD` == `c12f50686af0ad2219d4fd7b1bbcd63deb234f88` (`c12f506`); all changes are uncommitted.
  - **Owner Decisions (`D2 = A`, `D-S03-1 = A`):** Faithfully implemented. Only the three `cs-domain` god files were split; all newly created submodules are private `mod` with explicit `pub use` re-exports (`pub mod policy;` and `pub mod structured_trade;` preserved; zero glob `pub use *` in `cs-domain/src/`); both guards added to `scripts/check_arch.sh` (`:323` and `:344-366`).
  - **Spec Rules (`SPEC-nothing-stale.md` R3):** All three god files split into focused single-purpose modules (`hedging`: 17–424L; `value_objects`: 26–344L; `entities/structured_trade`: 185–506L; `entities`: max 738L). Independent line-multiset comparison against `HEAD` confirms zero logic, formula, type, attribute, or assertion changes—only module wrappers, explicit re-export lists, `pub(super)` test helpers, and two cleanly split tests (41 → 43 tests, all assertions preserved).
  - **Guards & Suppressions:** `rg` across all new/modified domain directories confirms zero `#[allow]`, `#[ignore]`, `todo!()`, `unimplemented!()`, or `pub use *`. Both new guards in `scripts/check_arch.sh` fail closed and pass green (`OK no glob re-exports in cs-domain`, `OK no domain god files`).
  - **Scope:** Strictly confined to `cs-domain/src/{hedging,value_objects,entities/structured_trade}/`, `scripts/check_arch.sh`, and S03 initiative docs. Zero scope creep.
  - **Parity & Significant Results:** Zero number movement across all 4 reference runs. Significant-result entries: none required.
  - **Docs & Links:** `README.md`, `STATUS.md`, `audits/AUDIT-nothing-stale.md`, `sessions/S03-split-domain-god-files.md`, and `sessions/S03-plan.md` are consistent with zero broken relative links (verified across all `*.md` files in the initiative directory).
- **`clean-design` Checklist (R1–R12):**
  - **R1:** Yes — no duplicated definitions; line-multiset diff vs. `HEAD` confirms every type, function, and test helper (`ymd`, `leg`, `structured` in `cs-domain/src/entities/structured_trade/validation_tests.rs:7-23`) has one owner.
  - **R2:** Yes — monolithic `cs-domain/src/value_objects.rs` and `cs-domain/src/entities/structured_trade.rs` deleted; all 4 glob `pub use *` lines replaced with explicit lists in `cs-domain/src/value_objects/mod.rs:13-26`.
  - **R3:** n/a — no entry points (CLIs, bindings, scripts, notebooks) modified.
  - **R4:** Yes — all imports point inward within `cs-domain` (`super::*`, `crate::*`, domain-allowed deps); verified by `check_dependencies.py` (4/4) and `tools/api-purity` (87 files clean).
  - **R5:** Yes — validated constructors and `#[serde(try_from = ...)]` invariants (`Strike`, `TimingConfig`, `StructuredTrade`, `VerticalSpread`, `StandardButterfly`) and typed units (`PerShare`, `PerContract`) moved verbatim (`cs-domain/src/value_objects/money.rs:9-39`, `cs-domain/src/value_objects/timing.rs:8-38`, `cs-domain/src/entities/structured_trade/mod.rs:25-93`).
  - **R6:** Yes — all `ValidationError`, `HedgeError`, and `Option`/`Result` paths moved verbatim; production `.unwrap()` count unchanged (`OK no new unwrap() in production code`).
  - **R7:** n/a — no new options, fields, commands, or documented examples added.
  - **R8:** n/a — no interface contracts changed (`DeltaProvider`, `CompositeTrade` moved verbatim).
  - **R9:** Yes — exhaustive `match` on `StructureKind` preserved in `cs-domain/src/entities/structured_trade/validation.rs:25-100` and `cs-domain/src/entities/structured_trade/mod.rs:150-169` with no catch-all branch.
  - **R10:** Yes — every new/changed module has a single-sentence job matching its `//!` header (`hedging/{mod,config,position,state,metrics,attribution}.rs`, `value_objects/{mod,primitives,money,market_data,timing,volatility}.rs`, `entities/structured_trade/{mod,validation,spreads,validation_tests,payoff_tests}.rs`), max 506 lines.
  - **R11:** Yes — all newly created submodules are private `mod` (`rg` confirms only pre-existing `pub mod policy;` at `cs-domain/src/hedging/mod.rs:6`); re-export surface matches `HEAD` with zero new unused public items or dependencies.
  - **R12:** Yes — both new guards in `scripts/check_arch.sh:323` and `:344-366` failed on the pre-split tree (red phase recorded) and pass after the split; `no domain god files` fails closed on missing directories or reappearing monolithic files.
- **Independent Verification Outputs:**
  - `CARGO_LOCKED=1 CHECK_BASE=c12f506 bash scripts/check.sh full`: exit 0 (44s); `workspace test totals: 43 suites, 882 passed, 0 failed, 14 ignored (ceiling 15)` + `experimental-cli` (113 passed) + `api-purity` (5 passed); `87 files outside infrastructure/ checked: clean`; `OK no glob re-exports in cs-domain`; `OK no domain god files`; `library_examples: ok`; `guard: ok`.
  - **Demo reference run:** `bash scripts/demo_command.sh` `Results:` section matches `fixtures/demo_golden.txt` byte-for-byte (`DEMO_EXACT_MATCH`).
  - **Reference config:** `Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Total P&L $66.55`, `Mean Return -11.00%`, `Daily-Normalized Sharpe -1.37` (identical).
  - **Attribution, sticky strike:** `Daily-Normalized Sharpe -1.43`, `Mean Daily Return -4.2822%`, `jq` totals `{"total_gamma_pnl": -25.5, "total_gross_delta_pnl": 103.8, "total_hedge_delta_pnl": 0, "total_net_delta_pnl": 103.8, "total_theta_pnl": 2597.98, "total_unexplained": -1571.79, "total_vega_pnl": -1043.66}` (identical).
  - **Matrix, all default vehicles:** `Opportunities: 99 | Executed: 91 | Dropped: 8`, all 11 vehicle rows identical.
- **Blocking Issues:** none.
- **Checks Still Not Run:** none.
- **Provisional Review Notes Logged:** none (the `docs/architecture/canonical-domain-vocabulary.md` reference to `value_objects.rs` is already assigned to S06).
