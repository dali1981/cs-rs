# S02: unify trade model, settlement, result types, and `CompositePricer`

- **Implements Spec:** [`SPEC-one-execution-path.md`](../../../specs/SPEC-one-execution-path.md) (R2, R3, R6)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-execution-path.md`](../audits/AUDIT-one-execution-path.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Depends On:** [`S01`](S01-delete-campaign-and-dead-execution-paths.md)
- **Status:** Done (uncommitted, awaiting review)
- **Findings:** `STR-05`, `DOM-03`, `PRC-10`, `F4` (`LongIronButterfly` breakevens), S05/S06 legacy cleanup
- **Owner Decisions (2026-12-27):** `D-S02-1 = B` (`StrikeSelector::select_calendar_spread_for_expiries` takes `(vehicle_id, direction, ...)` and returns `StructuredTrade` directly); `D-S02-2 = 2A + remove TradePricer` (deleted `TradePricer`, `ToTradingContext`, `SpreadPricing`, `price_spread*`, `multi_leg_pricer.rs`, and all 6 newtypes; callers take `&CompositePricer` directly); `D-S02-3 = A` (deleted `to_failed_result` and `StructuredTradeResult::failure_reason`, kept `success: bool` for Parquet/notebooks); `D-S02-4` (migrated `analytics.rs` to `StructuredTradeResult`, deleted `HasDailyMarks` and `HasBprTimeline` and specialized `build_portfolio_bpr_timeline`/`BacktestOutputHandler`, deleted coupled legacy-only domain types); `D-S02-5` (added S02 retired-symbol checks to `scripts/check_arch.sh`).

## Phase 0 Pre-Flight Check (Read-Only)

Run a single workspace-wide `rg` inventory for:
- All 10 legacy trade structs (`CalendarSpread`, `LongStraddle`, `ShortStraddle`, `CalendarStraddle`, `IronButterfly`, `LongIronButterfly`, `Strangle`, `Butterfly`, `Condor`, `IronCondor`)
- All 8 legacy `*Result` structs (`CalendarSpreadResult`, `IronButterflyResult`, `StraddleResult`, `CalendarStraddleResult`, `StrangleResult`, `ButterflyResult`, `CondorResult`, `IronCondorResult`)
- `StrikeSelector`, `SymmetricMultiLegSelector`, `select_calendar_spread_for_expiries`
- `multi_leg_pricer`, `StranglePricer`, `ButterflyPricer`, `CondorPricer`, `IronCondorPricer`, `ShortStraddlePricer`, `CalendarSpreadPricer`, `IronButterflyCompositePricer`, `LongIronButterflyCompositePricer`, `CalendarStraddleCompositePricer`, `StructuredTradePricer`
- `HasBprTimeline`, `HasDailyMarks`, `TradePricer`, `ExecutableTrade`, `StructuredTradeResult::{success, failure_reason}`, `to_failed_result`.

## Red-Phase Proofs (Record Before Fixing)

1. Pin `TradePricer` contract (`PRC-10`): demonstrate that a test `TradePricer` impl omitting `fill_policy`, `condition_pricing`, or `price_with_same_day_fallback` currently compiles silently (and `StranglePricer` returns default `FixedWindow` even when wrapping a `Density` `SpreadPricer`).
2. Confirm `StructuredTrade` settlement parity tests in `cs-position/src/settlement/structured_trade_impl.rs` pass before deleting legacy impls.

## Implementation Steps

1. **Tighten `TradePricer` & collapse onto `CompositePricer` (`PRC-10`, `R3`):**
   - Remove default method bodies on `TradePricer` (`cs-pricing/src/spread_pricer.rs`) for `fill_policy`, `condition_pricing`, and `price_with_same_day_fallback` so omissions fail to compile.
   - Delete `cs-pricing/src/multi_leg_pricer.rs` and its exports in `cs-pricing/src/lib.rs`.
   - Delete all 6 newtype wrappers in `cs-pricing/src/composite_pricer.rs` (`ShortStraddlePricer`, `CalendarSpreadPricer`, `IronButterflyCompositePricer`, `LongIronButterflyCompositePricer`, `CalendarStraddleCompositePricer`, `StructuredTradePricer`) and `impl TradePricer for SpreadPricer` (`spread_pricer.rs:968`).
   - Implement `TradePricer` directly on `CompositePricer` (for `StructuredTrade` or generic `CompositeTrade`), updating all callers/tests in `cs-position`, `cs-backtest`, and `cs-pricing`.
2. **Refactor `StrikeSelector` off legacy `CalendarSpread` (`R2`):**
   - Update `cs-strategy/src/selection/{mod,atm,delta}.rs` so `select_calendar_spread_for_expiries` (used by `cs-strategy/src/vehicle.rs:640`) returns a lightweight selected-legs/strikes struct (e.g., `SelectedCalendarLegs` with `symbol`, `strike`, `short_expiration`, `long_expiration`, `option_type`) or `StructuredTrade` directly instead of `CalendarSpread`.
   - Delete the 7 unused legacy `StrikeSelector` methods (`select_calendar_spread`, `select_long_straddle`, `select_short_straddle`, `select_calendar_straddle`, `select_iron_butterfly`, `select_iron_butterfly_with_config`, `select_long_iron_butterfly`) and `cs-strategy/src/selection/multi_leg.rs` (`SymmetricMultiLegSelector`).
   - Keep `AUDIT-one-execution-path.md` note on `IronButterflyConfig.symmetric` delta-wing averaging intact.
3. **Delete all 8 legacy settlement impls (`STR-05`, `F4`, `R2`):**
   - Delete `cs-position/src/settlement/{butterfly,calendar_spread,calendar_straddle,condor,iron_butterfly,iron_condor,straddle,strangle}_impl.rs` (eliminates `F4` and all positional leg indexing).
   - Keep `structured_trade_impl.rs`, `entry_checks.rs`, `traits.rs`, and `types.rs` (updating any `StructuredTrade`-only simplification where warranted without altering settlement math).
4. **Delete all 10 legacy trade structs, 8 legacy `*Result` structs, and legacy trait impls (`DOM-03`, `R2`):**
   - Delete `cs-domain/src/entities/results.rs` (8 legacy `*Result` structs, including `CalendarSpreadResult.pnl_per_contract`).
   - Delete all 10 legacy trade structs from `cs-domain/src/entities.rs` (keeping `EarningsEvent`, `OptionLeg`, and checking `TradeOpportunity` — leave unrelated dead code for Initiative #6 unless coupled to deleted types).
   - Delete legacy impls in `cs-domain/src/entities/{cost_impls,accounting_impls}.rs` and `cs-domain/src/trade/rollable.rs` (leaving only what `StructuredTradeResult` uses; keep `StructuredTradeResult` flat — Model A).
   - Delete legacy no-op impls of `HasBprTimeline` (`cs-position/src/margin/bpr.rs`) and `HasDailyMarks` (`cs-position/src/attribution/daily_marks.rs`), and inspect `cs-cli/src/output/backtest.rs` bounds accordingly.
   - Check `StructuredTradeResult::{success, failure_reason}` and `ExecutableTrade::to_failed_result`: remove if zero callers remain, or explicitly record why they stay (e.g., serialized JSON/Parquet compatibility).
   - Update any tests that previously compared legacy vs. structured structs (e.g., `dom02_short_straddle_capital_and_roc_match_across_structured_and_legacy`, `dom14_tests`) so the canonical `StructuredTradeResult` invariants remain pinned.

## Acceptance & Verification Gate

- `CompositePricer` is the sole production `TradePricer` implementation; omitting any required `TradePricer` method fails to compile.
- Zero legacy trade structs, legacy `*Result` structs, legacy `settlement/*_impl.rs` files, `multi_leg_pricer.rs`, or `CompositePricer` newtypes remain.
- `StructuredTradeResult` remains flat (Model A) with zero unintended schema changes.
- `scripts/check.sh full`, `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`, and `cargo check --locked --workspace --all-features` all exit `0` with zero new warnings, `#[ignore]`, or `#[allow(..)]`.
- `fixtures/demo_golden.txt` byte-identical; `configs/reference.toml` matches [`STATUS.md`](../STATUS.md) baseline exactly.
- Independent read-only **Pro validator** returns **PASS** before owner commit approval.
