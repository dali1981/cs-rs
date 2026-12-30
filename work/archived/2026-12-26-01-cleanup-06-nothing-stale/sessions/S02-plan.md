# S02 Plan: `StructuredTrade` invariants, serde validation, and typed money units

- **Session Card:** [`S02-trade-invariants-and-typed-units.md`](S02-trade-invariants-and-typed-units.md)
- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R2)
- **State:** Committed
- **Target Branch:** `refactor/nothing-stale`
- **Base Commit:** `ef3cca3` *(owner subsequently committed `4a16470 docs(skills): remove repo skill copies, use the user-level skills only` — docs-only, zero Rust/S02 file overlap; all S02 changes remain uncommitted on top of `4a16470`)*
- **Numbers Move:** None expected (domain invariant hardening, `PerShare`/`PerContract` newtypes, and checked `Decimal -> f64` conversions preserve all valid numeric computations; flag any shift as a significant result)
- **Planner:** Gemini Neon (High) — 2026-12-29
- **Implementer:** Claude Sonnet 5.6 (initial) + Claude Opus 5.6 (fix pass) — 2026-12-29
- **Validator:** Gemini Neon (High, pass 1) + Gemini Neon (Medium, pass 2) — 2026-12-29
- **Pre-existing planning doc edits (written by Planner during Step 1.2, not Implementer scope creep):**
  - [`work/review/2026-12-27/pricing-data-calibration-decoupling.md`](../../../review/2026-12-27/pricing-data-calibration-decoupling.md) — added 2026-12-29 addendum capturing `PricingMarketData` coherence, surface vs. snapshot spot, and vol surface/model separation (`D-S02-4 = 4C`).

---

## Owner Decisions

### Locked Initiative Decisions Applying to S02

| ID | Topic | Decision |
|---|---|---|
| **D1** | `DOM-06` unit newtype scope | **A (Locked 2026-12-29):** Introduce `PerShare` + `PerContract` first (plus remove dead `OptionLeg::occ_ticker()` and fix non-pricing `.unwrap_or(0.0)` conversion sites). Defer `Shares`, `Ratio`, `Symbol` unless trivial. |

### Locked Session Decisions (`D-S02-1`..`D-S02-4`) — Approved (Owner, 2026-12-29)

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| **D-S02-1** | `StructuredTrade` field visibility alongside serde validation (`DOM-04`, `s04`, `s06`, `clean-design` R5) | **A:** Make `StructuredTrade`'s 7 fields private with read-only getters (`vehicle_id()`, `structure_kind()`, `direction()`, `option_type()`, `legs_slice()`, `wing_width_abs()`, `is_asymmetric_wings()`) AND route `Deserialize` through `#[serde(try_from = "StructuredTradeRaw")]` calling `StructuredTrade::new` (JSON wire format unchanged).<br>**B:** Keep fields `pub` and only add `#[serde(try_from = "StructuredTradeRaw")]`. | **A** | **A (Approved — owner: `"1. A"`)** |
| **D-S02-2** | `PerShare` / `PerContract` boundary wiring scope (`DOM-06`, `D1 = A`) | **A:** Wire `PerShare`/`PerContract` only at `×100` conversion boundaries (`payoff.rs`, `MarginCalculator`, `bpr/mod.rs`, settlement, `unit_risk.rs`, `runner.rs`).<br>**B:** Also migrate `LegPricing::price`, `CompositePricing::net_cost`, `LegContext::price`, `LegExecutionRecord::{entry_price, exit_price}`, `StructuredTrade::wing_width_abs`, and the 15 money fields on `StructuredTradeResult` to `PerShare`/`PerContract` (`#[serde(transparent)]`, preserving all JSON/Parquet wire formats). | **A** | **B (Approved — owner: `"2. B"`)** |
| **D-S02-3** | `SpotPrice::to_f64()` (17 live callers) & `cs-backtest/src/investment/` conversion sites (`s02` handoff) | **A:** Replace `SpotPrice::to_f64()` with `SpotPrice::try_to_f64() -> Option<f64>`, fix all 11 non-investment files, and defer `portfolio_allocator.rs` / `risk_target.rs` (18 sites) to Initiative 07.<br>**B:** Same `SpotPrice::try_to_f64()` and non-investment fixes, AND also replace the 18 `.to_f64().unwrap_or(0.0)` / `unwrap_or(1.0)` sites in `cs-backtest/src/investment/{portfolio_allocator.rs,risk_target.rs}` in-place here in S02 (no layout refactor). | **A** | **B (Approved — owner: `"3. B"`)** |
| **D-S02-4** | `surface_spot = latest_spot?` (`s06` obs. 1) & `PricingMarketData` / vol surface-model decoupling | **4A:** Introduce `PricingMarketData<'a>` in `cs-pricing` without changing `PricingIVProvider::get_iv`.<br>**4B:** Introduce `PricingMarketData<'a>` AND float `StickyMoneyness`/`StickyDelta` to snapshot `spot`.<br>**4C:** Keep `surface_spot = latest_spot?` paired with `surface_time = latest_timestamp?` as verified, internally consistent surface metadata; document it explicitly on `build_iv_surface_minute_aligned` / `build_iv_surface_with_spots`, add a pinning unit test, and defer the coherent `PricingMarketData` + vol surface/model separation + floating-smile query-spot redesign to [`pricing-data-calibration-decoupling.md`](../../../review/2026-12-27/pricing-data-calibration-decoupling.md) (2026-12-29 addendum). | **4C** | **4C (Approved — owner: `"switch to 4C ... plan is validated"`)** |

---

## Finding Provenance & Phase 0 Discovery

Audited read-only across `cs-*`, `scripts/`, and `work/` at `ef3cca3`.

### 1. `StructuredTrade` Invariants & Serde (`DOM-04` remainder, `s04`, `s06`)
- **Provenance:** [`02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md) (`DOM-04`), [`s04-structured-trade-leg-validation-and-malformed-put-straddle.md`](../../../review/2026-12-28/s04-structured-trade-leg-validation-and-malformed-put-straddle.md), [`s06-surface-spot-serde-and-sample-order.md`](../../../review/2026-12-28/s06-surface-spot-serde-and-sample-order.md).
- **Live state:**
  - `cs-domain/src/entities/structured_trade.rs:211-260`: `StructuredTrade` derives `Deserialize` directly over 7 `pub` fields (`vehicle_id`, `structure_kind`, `direction`, `option_type`, `legs`, `wing_width_abs`, `is_asymmetric_wings`). `StructuredTrade::new` validates non-empty legs (`ValidationError::NoLegs`), matching symbols, and 4-strike ordering/rights/positions only when `structure_kind.is_four_strike()` (`Condor`/`IronCondor`, `:365-451`).
  - All other 7 `StructureKind` variants (`Straddle`, `Strangle`, `Vertical`, `Butterfly`, `IronButterfly`, `Calendar`, `CalendarStraddle`) have **no** leg-count, right, expiry, strike-order, or direction-position checks in `StructuredTrade::new`.
  - **External struct-literal constructions:** **0** across the entire workspace (`rg "StructuredTrade\s*\{" cs-*`).
  - **External field reads (4 files):**
    - `cs-position/src/settlement/structured_trade_impl.rs` (`:27-55`, `:81-136`, `:193-212`, `:345-450`, `:1587-1638`)
    - `cs-backtest/src/engine/matrix.rs` (`:55`, `:377`)
    - `cs-strategy/src/vehicle.rs` (tests `:2437-2490`)
    - `cs-domain/src/entities/structured_trade.rs` (internal + tests)
  - **Existing test impact:** `cs-position/src/settlement/structured_trade_impl.rs:1221-1255` (`malformed_short_straddle_has_no_capital_figure`) constructs `[Call, Call]` and `[Call, Put, Call]` short straddles via `StructuredTrade::new(...).unwrap()`. Once `StructuredTrade::new` rejects malformed straddles, update this test to assert `StructuredTrade::new` returns `Err(...)` for `[Call, Call]`, `[Put, Put]`, and `[Call, Put, Call]` (state this intentional test update in the commit message per `session-execution-dev` Command 4).

### 2. `DOM-06` — `PerShare` / `PerContract` Across Pricing, Settlement, and Results (`D1 = A`, `D-S02-2 = B`)
- **Provenance:** [`02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md) (`DOM-06`), [`s02-deferred-conversions-and-newtypes.md`](../../../review/2026-12-28/s02-deferred-conversions-and-newtypes.md).
- **Exact typed boundary map (`#[serde(transparent)]` preserves all JSON/Parquet wire formats):**
  - **`PerShare` fields & signatures:**
    - `cs-pricing/src/spread_pricer.rs:108` — `LegPricing::price: PerShare`
    - `cs-pricing/src/composite_pricer.rs:21` — `CompositePricing::net_cost: PerShare`
    - `cs-domain/src/trading_costs/context.rs:40` — `LegContext::price: PerShare`
    - `cs-domain/src/entities/structured_result.rs:27-28` — `LegExecutionRecord::{entry_price, exit_price}: PerShare`
    - `cs-domain/src/entities/structured_trade.rs:218` & `structured_result.rs:73` — `wing_width_abs: Option<PerShare>`
    - `cs-domain/src/accounting/bpr/mod.rs:24` — `OptionLegInput::mark_premium: PerShare`
    - `cs-domain/src/payoff.rs` (`:21-141`) & `StructuredTrade` payoff/static-arb methods (`:310-355`) — `PerShare`
    - `cs-domain/src/accounting/margin.rs` — `min_option_margin_per_share(&self) -> PerShare`, `naked_short_equity_margin`, `naked_short_index_margin`, `short_straddle_margin`, `short_strangle_margin` take/return `PerShare`
  - **`PerContract` fields & signatures:**
    - `cs-domain/src/accounting/margin.rs` — `MarginCalculator::min_option_margin: PerContract`, `debit_spread_margin`, `credit_spread_margin`, `iron_butterfly_margin`, `iron_condor_margin` take/return `PerContract`
    - `cs-domain/src/entities/structured_result.rs` — `StructuredTradeResult::{entry_net_cost, exit_net_cost, gross_pnl, trading_costs, pnl}: PerContract` and `{capital_required_val, theoretical_max_loss, hedge_pnl, total_pnl_with_hedge, delta_pnl, gamma_pnl, theta_pnl, vega_pnl, unexplained_pnl}: Option<PerContract>` (note: `pnl_pct` and `ret_on_max_loss_pct` are percentages, not money — they stay `Decimal`)
    - `cs-position/src/settlement/structured_trade_impl.rs` — `capital_required_per_contract` takes/returns `PerContract`; `has_static_arb_violation` takes `PerShare` entry cost and `PerContract` exit/pnl/max_loss; `to_result` converts via `.to_per_contract()` (zero raw `* Decimal::from(CONTRACT_MULTIPLIER)`).
    - `cs-position/src/sizing/unit_risk.rs:353` — `result.entry_net_cost.to_per_share()` (zero raw `/ Decimal::from(CONTRACT_MULTIPLIER)`).
    - `cs-backtest/src/engine/runner.rs:101` — `pricing.net_cost.abs().to_per_contract()`.
  - **Portfolio / aggregate / multi-contract types kept as `Decimal` (out of `PerShare`/`PerContract` scope):**
    - `TradeResult` trait, `HasAccounting` trait, `TradeAccounting`, `CapitalRequirement`, `BprSnapshot`, `BprSummary`, `TradePnlRecord`, `TradingCost`, `HedgePosition`, `DailyMarkSnapshot`, `PositionAttribution`, `PortfolioAllocator`, `RiskTarget` (convert cleanly via `.value()` at `StructuredTradeResult`'s trait/reporting boundaries, avoiding mislabeling multi-contract portfolio dollar totals as single-contract `PerContract`).
  - **Verified file footprint (~28 files across 7 crates):** `cs-domain`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-cli`, `cs-python`, `cs-data`.

### 3. Dead Helpers & Non-Pricing `.unwrap_or(0.0)` Conversion Sites (`s02` handoff, `D-S02-3 = B`)
- **Dead helper confirmed:** `OptionLeg::occ_ticker()` (`cs-domain/src/entities.rs:103-128`) has **0 production callers** (only 2 unit tests at `:165-186`). Delete method + 2 tests.
- **Honest discovery — `SpotPrice::to_f64()` is NOT dead:** `cs-domain/src/value_objects.rs:236-238` (`self.value.try_into().unwrap_or(0.0)`) has **17 live production callers** across 5 crates (`cs-pricing/src/iv_surface_builder.rs:133`, `cs-strategy/src/vehicle.rs:584,695,1118`, `cs-strategy/src/surface_features.rs:60`, `cs-position/src/hedging/engine.rs:302,421,523,555`, `cs-position/src/hedging/delta_providers/historical_average_iv.rs:95`, `cs-backtest/src/engine/runner.rs:195,249`, `cs-studies/src/minute_aligned_iv_use_case.rs:241`, `cs-studies/src/atm_iv_use_case.rs:191,208,219,229,241`, plus unit test `value_objects.rs:736`). Replace with `SpotPrice::try_to_f64(&self) -> Option<f64>`.
- **Already resolved since `s02` handoff:** `EarningsOutcome` (deleted in S01) and `cs-cli/src/output/{backtest,atm_iv}.rs` (0 `unwrap_or(0` hits remain).
- **Live conversion sites to fix in S02 (all 13 files per `D-S02-3 = B`):**
  1. `cs-domain/src/value_objects.rs:237` (`SpotPrice::to_f64` → `try_to_f64`)
  2. `cs-domain/src/pnl/record.rs:87, 129` (`normalized_return`, `hedge_cost_ratio`)
  3. `cs-domain/src/pnl/statistics.rs:163` (`capital_weighted_return`)
  4. `cs-domain/src/position/position_attribution.rs:210` (`avg_daily_delta_pnl`)
  5. `cs-position/src/margin/bpr.rs:191` (`spot.to_f64().unwrap_or(0.0)` → record in `failed_timestamps` and `continue`)
  6. `cs-position/src/hedging/analytics.rs:27` (`hedge_efficiency`)
  7. `cs-position/src/sizing/position_sizer.rs:127-129` (`avail_bpr_f64`)
  8. `cs-backtest/src/engine/runner.rs:101-104` (`entry_price_per_contract`)
  9. `cs-backtest/src/engine/backtest_use_case.rs:155, 247, 289, 337, 364, 500`
  10. `cs-backtest/src/reporting.rs:108, 123`
  11. `cs-studies/src/minute_aligned_iv_use_case.rs:280, 316, 604` (`obs.spot.to_string().parse::<f64>().unwrap_or(0.0)`)
  12. `cs-cli/src/commands/investment.rs:309, 453, 454, 489` (format `Decimal` directly)
  13. `cs-backtest/src/investment/portfolio_allocator.rs` (`:1269, 1272, 1275, 1283, 1554, 1555, 1561, 1569, 1597, 1604, 1735`) & `cs-backtest/src/investment/risk_target.rs` (`:299, 301, 435, 436, 442, 450, 1018, 1019`) — in-place checked conversion replacement (no layout refactor).

### 4. `surface_spot = latest_spot?` Verification (`s06` obs. 1, `D-S02-4 = 4C`)
- **Provenance:** [`s06-surface-spot-serde-and-sample-order.md`](../../../review/2026-12-28/s06-surface-spot-serde-and-sample-order.md).
- **Verified live state:** `cs-pricing/src/iv_surface_builder.rs:120-275`. `build_iv_surface_minute_aligned` and `build_iv_surface_with_spots` solve each `IVPoint` at its bar's own timestamp spot and pair `surface_time = latest_timestamp?` with `surface_spot = latest_spot?` (relied on by `DeltaVolSurface`, `cs-strategy/src/vehicle.rs:1156`, and `cs-strategy/src/surface_features.rs:31-32`). Per `D-S02-4 = 4C`, document this invariant explicitly, add a pinning unit test, and leave broader `PricingMarketData` / vol surface-model decoupling to [`pricing-data-calibration-decoupling.md`](../../../review/2026-12-27/pricing-data-calibration-decoupling.md).

---

## Design (`clean-design` R1–R12)

1. **Modules (R3, R10):**
   - `cs-domain/src/value_objects.rs` (to be split in S03): adds `PerShare`, `PerContract`, `decimal_to_f64`; replaces `SpotPrice::to_f64` with `SpotPrice::try_to_f64`.
   - `cs-domain/src/entities.rs`: deletes dead `OptionLeg::occ_ticker`.
   - `cs-domain/src/entities/structured_trade.rs`: exhaustive per-`StructureKind` validation, `#[serde(try_from = "StructuredTradeRaw")]`, private fields + getters.
   - `cs-domain/src/{payoff.rs, accounting/margin.rs, accounting/bpr/mod.rs, entities/structured_result.rs, trading_costs/context.rs}`: typed `PerShare` / `PerContract` fields and signatures.
   - `cs-pricing/src/{spread_pricer.rs, composite_pricer.rs, condition_pricer.rs, iv_surface_builder.rs}`: adopts `PerShare` on `LegPricing` / `CompositePricing`, uses `SpotPrice::try_to_f64()`, and documents/pins `latest_spot` surface metadata.
   - Outer crates (`cs-strategy`, `cs-position`, `cs-backtest`, `cs-studies`, `cs-cli`, `cs-python`, `cs-data`): mechanical caller updates for `StructuredTrade` getters, `PerShare`/`PerContract`, and checked `Decimal -> f64` conversions. Zero calculations moved to CLI/bindings (R3).
2. **Boundaries and dependency direction (R3, R4):**
   - `PerShare`, `PerContract`, `decimal_to_f64` live in `cs-domain`; outer crates import inward. `cs-analytics` stays untouched with zero `cs-domain` dependency. Zero new crate dependencies; `scripts/check_dependencies.py` stays 100% clean.
3. **Interfaces (R5, R7, R8, R11):**
   - `PerShare(Decimal)` & `PerContract(Decimal)` (`#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)] #[serde(transparent)]`):
     - `new(Decimal) -> Self`, `value(self) -> Decimal`, `ZERO`, `abs(self) -> Self`, `is_zero(self) -> bool`, `checked_to_f64(self) -> Option<f64>`, `Add`/`Sub`/`Neg`/`AddAssign`/`SubAssign`/`Display` (same-unit only — `PerShare + PerContract` fails to compile; add only traits/methods with production callers per R11).
     - `PerShare::to_per_contract(self) -> PerContract` (`Self::new(self.0 * Decimal::from(CONTRACT_MULTIPLIER))`).
     - `PerContract::to_per_share(self) -> PerShare` (`Self::new(self.0 / Decimal::from(CONTRACT_MULTIPLIER))`).
   - `pub fn decimal_to_f64(value: Decimal) -> Option<f64>` (`value.to_f64().filter(|v| v.is_finite())`), reused by `SpotPrice::try_to_f64`, `PerShare::checked_to_f64`, `PerContract::checked_to_f64`, `cs-backtest/src/engine/trade_view.rs`, and all checked conversion sites.
   - `StructuredTrade` getters: `vehicle_id(&self) -> &str`, `structure_kind(&self) -> StructureKind`, `direction(&self) -> TradeDirection`, `option_type(&self) -> CallPut`, `legs_slice(&self) -> &[(OptionLeg, LegPosition)]`, `wing_width_abs(&self) -> Option<PerShare>`, `is_asymmetric_wings(&self) -> bool`.
4. **Error handling (R6):**
   - `StructuredTrade::new` and `Deserialize` return `ValidationError` on any invalid leg count, option right, expiry count/ordering, strike ordering, or direction-position mismatch.
   - `decimal_to_f64` and `SpotPrice::try_to_f64` return `Option<f64>` — never substituting `0.0`.
   - Callers handle `None` explicitly (`bpr.rs:191` records in `failed_timestamps` and `continue`s; `iv_surface_builder.rs:133` stores `None` in `spots` so `BarSkipReason::NoSpot` counts it; `position_sizer.rs:127-129` skips cleanly; `backtest_use_case.rs` / `reporting.rs` / `pnl/` / `investment/` propagate or `filter_map` explicitly; `cs-cli/src/commands/investment.rs` formats `Decimal` directly).
5. **Reuse and removal (R1, R2, R9):**
   - Reuses `cs_domain::CONTRACT_MULTIPLIER` inside `PerShare`/`PerContract` conversions (single owner of `100`).
   - Reuses `cs_domain::decimal_to_f64` in `cs-backtest/src/engine/trade_view.rs` and all checked conversion sites.
   - Deletes `OptionLeg::occ_ticker()` (dead), `SpotPrice::to_f64()` (replaced by `try_to_f64`), and raw `×100` / `/ 100` decimal arithmetic at option-pricing/settlement/margin boundaries.
   - `StructuredTrade::new` validates all 9 `StructureKind` variants via an **exhaustive `match structure_kind`** with zero wildcard `_ =>` arm (R9).
6. **Tests and checks (R12):**
   - Red-phase tests fail before fixes and pass after:
     - Malformed two-put short straddle (and malformed shapes for all 9 `StructureKind` variants) rejected by both `StructuredTrade::new` and `serde_json::from_str::<StructuredTrade>`.
     - Zero-leg JSON rejected by `serde_json::from_str::<StructuredTrade>`.
     - `PerShare` ↔ `PerContract` conversions, transparent serde round-trip, and `decimal_to_f64` / `SpotPrice::try_to_f64`.
     - Minute-aligned `surface.as_of_time()` / `surface.spot_price()` consistency test in `cs-pricing/src/iv_surface_builder.rs`.
   - Full gate `CARGO_LOCKED=1 CHECK_BASE=ef3cca3 bash scripts/check.sh full` + all 4 reference runs from `CONSTRAINTS.md`.

---

## Implementation Plan (Logical Steps)

### Step 1: Exhaustive Per-`StructureKind` Validation, Field Privacy & Serde Routing for `StructuredTrade` (`DOM-04`, `s04`, `s06`, `D-S02-1 = A`)
- **Red phase:**
  - Add unit tests in `cs-domain/src/entities/structured_trade.rs` asserting `Err(ValidationError::...)` for:
    - Malformed two-put short straddle (`[Put, Put]`) in BOTH `StructuredTrade::new` AND `serde_json::from_str::<StructuredTrade>`.
    - Zero-leg JSON payload in `serde_json::from_str::<StructuredTrade>`.
    - Malformed shapes across the remaining `StructureKind` variants: `Straddle` (3 legs, mismatched strikes, mismatched expiries, wrong positions), `Strangle` (same strike, inverted Put >= Call, two calls), `Vertical` (same strike, mixed rights, same positions, wrong direction-strike order), `Butterfly` (wrong leg count, non-3 strikes, wrong 1-2-1 counts, wrong positions), `IronButterfly` (wrong rights, wrong strike order, wrong positions), `Calendar` (single expiry, wrong rights, wrong front/back positions), `CalendarStraddle` (single expiry, missing call/put on front or back, wrong positions).
  - Run `cargo test -p cs-domain structured_trade` and record exact red failures.
- **Implementation:**
  - In `cs-domain/src/entities/structured_trade.rs`:
    - Replace `if structure_kind.is_four_strike()` in `StructuredTrade::new` with an exhaustive `match structure_kind` validating all 9 variants:
      - **`Straddle`**: 2 legs, 1 expiry, 1 strike, `{Call, Put}`, both `direction_pos`.
      - **`Strangle`**: 2 legs, 1 expiry, 2 strikes with `K_put < K_call`, `{Put @ K_put, Call @ K_call}`, both `direction_pos`.
      - **`Vertical`**: 2 legs, 1 expiry, 2 distinct strikes, both `option_type`, 1 `Long` + 1 `Short`, direction-consistent strike order (`Long` Call: `K_long < K_short`; `Short` Call: `K_short < K_long`; `Long` Put: `K_short < K_long`; `Short` Put: `K_long < K_short`).
      - **`Butterfly`**: 4 leg entries, 1 expiry, 3 distinct strikes `K1 < K2 < K3` with counts `(1, 2, 1)`, all `option_type`, positions `Long` → `[Long, Short, Short, Long]`, `Short` → `[Short, Long, Long, Short]`.
      - **`IronButterfly`**: 4 legs, 1 expiry, 3 distinct strikes `K1 < K2 < K3` with `[Put @ K1, Put @ K2, Call @ K2, Call @ K3]`, positions `Short` → `[Long Put @ K1, Short Put @ K2, Short Call @ K2, Long Call @ K3]`, `Long` → flipped.
      - **`Condor` / `IronCondor`**: existing `validate_four_strike_legs`.
      - **`Calendar`**: 2 legs, 2 distinct expiries `front < back`, both `option_type`, front leg has `opp_pos` and back leg has `direction_pos`.
      - **`CalendarStraddle`**: 4 legs, 2 distinct expiries `front < back`, 2 legs at `front` (1 Call + 1 Put, same strike, both `opp_pos`) and 2 legs at `back` (1 Call + 1 Put, same strike, both `direction_pos`).
    - Route `Deserialize` through `#[serde(try_from = "StructuredTradeRaw")]` where `StructuredTradeRaw` mirrors the 7 wire fields and `TryFrom<StructuredTradeRaw> for StructuredTrade` delegates to `StructuredTrade::new(...)`.
    - Make all 7 fields private on `StructuredTrade` and add read-only getters (`vehicle_id`, `structure_kind`, `direction`, `option_type`, `legs_slice`, `wing_width_abs`, `is_asymmetric_wings`).
  - Update field-read callers in `cs-position/src/settlement/structured_trade_impl.rs`, `cs-backtest/src/engine/matrix.rs`, and `cs-strategy/src/vehicle.rs`.
  - Update `cs-position/src/settlement/structured_trade_impl.rs:1221-1255` (`malformed_short_straddle_has_no_capital_figure`) to assert that `StructuredTrade::new` returns `Err(...)` for `[Call, Call]`, `[Put, Put]`, and `[Call, Put, Call]` (and note this intentional test update in `## Implementation Report` and commit message).
  - Verify `cargo test -p cs-domain -p cs-strategy -p cs-position -p cs-backtest`.

### Step 2: Introduce `PerShare` and `PerContract` Newtypes Across Pricing, Margin, Settlement, and `StructuredTradeResult` (`DOM-06`, `D1 = A`, `D-S02-2 = B`)
- **Red phase:**
  - Add unit tests in `cs-domain/src/value_objects.rs` for `PerShare::to_per_contract`, `PerContract::to_per_share`, `abs()`, `Add`/`Sub`/`Neg`, and transparent serde JSON round-trip (serializes identically to raw `Decimal`).
  - Run `cargo test -p cs-domain value_objects` and record red failure.
- **Implementation:**
  - Define `PerShare(Decimal)` and `PerContract(Decimal)` (`#[serde(transparent)]`) in `cs-domain/src/value_objects.rs` and re-export from `cs-domain/src/lib.rs`. Include only methods with production callers (`clean-design` R11).
  - Update `cs-domain`:
    - `payoff.rs` & `entities/structured_trade.rs`: payoff/max-loss/static-arb methods take/return `PerShare`; `StructuredTrade::wing_width_abs` becomes `Option<PerShare>`.
    - `accounting/margin.rs` (`MarginCalculator`): `min_option_margin: PerContract`, `min_option_margin_per_share(&self) -> PerShare`, per-share naked/straddle/strangle methods take/return `PerShare`, per-contract spread/butterfly/condor methods take/return `PerContract`.
    - `accounting/bpr/mod.rs`: `OptionLegInput::mark_premium: PerShare`, replace raw `* Decimal::from(CONTRACT_MULTIPLIER)` in `RegTOptionEngine` with `PerShare::new(...).to_per_contract().value() * qty`.
    - `trading_costs/context.rs`: `LegContext::price: PerShare` (update `LegContext::{long, short}` and cost models in `cs-domain/src/trading_costs/models/`).
    - `entities/structured_result.rs`: `LegExecutionRecord::{entry_price, exit_price}: PerShare`; `StructuredTradeResult::wing_width_abs: Option<PerShare>`; `StructuredTradeResult::{entry_net_cost, exit_net_cost, gross_pnl, trading_costs, pnl}: PerContract` and `{capital_required_val, theoretical_max_loss, hedge_pnl, total_pnl_with_hedge, delta_pnl, gamma_pnl, theta_pnl, vega_pnl, unexplained_pnl}: Option<PerContract>`.
    - Update `entities/{accounting_impls.rs, cost_impls.rs, test_fixtures.rs}` and `pnl/convert.rs`.
  - Update `cs-pricing`:
    - `spread_pricer.rs`: `LegPricing::price: PerShare`.
    - `composite_pricer.rs`: `CompositePricing::net_cost: PerShare`; `to_trading_context` passes `leg_pricing.price` directly to `LegContext::{long, short}`.
    - `condition_pricer.rs` & `examples/price_and_greeks.rs`: adapt to `PerShare`.
  - Update `cs-position`, `cs-strategy`, `cs-backtest`, `cs-cli`, `cs-python`, `cs-data`:
    - `cs-position/src/settlement/structured_trade_impl.rs`: `entry_net_cost = entry_pricing.net_cost.to_per_contract()`, `exit_net_cost = exit_pricing.net_cost.to_per_contract()`, `theoretical_max_loss = self.theoretical_max_loss_per_share(entry_pricing.net_cost).map(PerShare::to_per_contract)`, `capital_required_per_contract` typed with `PerContract`, zero raw `* Decimal::from(CONTRACT_MULTIPLIER)`.
    - `cs-position/src/sizing/unit_risk.rs:353`: `result.entry_net_cost.to_per_share()`.
    - `cs-position/src/margin/bpr.rs`, `cs-position/src/attribution/daily_marks.rs`, `cs-position/src/settlement/types.rs`.
    - `cs-strategy/src/vehicle.rs`: `wing_width_abs` as `Option<PerShare>`.
    - `cs-backtest/src/{artifacts.rs, reporting.rs, engine/{backtest_use_case.rs, enrichment.rs, matrix.rs, runner.rs, trade_view.rs}, investment/{portfolio_allocator.rs, pure_signal.rs, risk_target.rs}}`.
    - `cs-cli/src/config/{app.rs, validation.rs}`, `cs-data/src/artifacts/matrix.rs`, `cs-python/src/domain.rs`.
  - Verify `cargo test --workspace` and confirm `fixtures/demo_golden.txt` and reference runs stay unchanged.

### Step 3: Delete Dead `OptionLeg::occ_ticker()`, Replace `SpotPrice::to_f64()`, and Fix All `.unwrap_or(0.0)` Conversion Sites (`s02`, `DOM-06`, `D-S02-3 = B`)
- **Red phase:**
  - Add unit tests in `cs-domain/src/value_objects.rs` for `decimal_to_f64` and `SpotPrice::try_to_f64`.
  - Run `cargo test -p cs-domain value_objects` and record red failure.
- **Implementation:**
  - Delete `OptionLeg::occ_ticker()` (`cs-domain/src/entities.rs:103-128`) and its 2 unit tests (`:165-186`).
  - Add `pub fn decimal_to_f64(value: Decimal) -> Option<f64>` in `cs-domain/src/value_objects.rs` (re-exported from `cs-domain/src/lib.rs`), returning `value.to_f64().filter(|v| v.is_finite())`. Reuse it in `cs-backtest/src/engine/trade_view.rs:8`.
  - Replace `SpotPrice::to_f64(&self) -> f64` (`cs-domain/src/value_objects.rs:236-238`) with `SpotPrice::try_to_f64(&self) -> Option<f64>` delegating to `decimal_to_f64(self.value)` and update all 17 production callers across `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-studies` (plus test at `value_objects.rs:736`).
  - Replace silent `.unwrap_or(0.0)` / `.unwrap_or(1.0)` conversion sites across all 13 files (`D-S02-3 = B`):
    - `cs-domain/src/pnl/record.rs:87, 129`, `cs-domain/src/pnl/statistics.rs:163`, `cs-domain/src/position/position_attribution.rs:210`.
    - `cs-position/src/margin/bpr.rs:191` (push to `failed_timestamps` and `continue` on `None`), `cs-position/src/hedging/analytics.rs:27`, `cs-position/src/sizing/position_sizer.rs:127-129` (skip cleanly on `None`).
    - `cs-backtest/src/engine/runner.rs:101-104`, `cs-backtest/src/engine/backtest_use_case.rs:155, 247, 289, 337, 364, 500`, `cs-backtest/src/reporting.rs:108, 123`.
    - `cs-studies/src/minute_aligned_iv_use_case.rs:280, 316, 604` (replace `.to_string().parse::<f64>().unwrap_or(0.0)` with `decimal_to_f64(obs.spot)`).
    - `cs-cli/src/commands/investment.rs:309, 453, 454, 489` (format `Decimal` directly via `round_dp(0)` / `round_dp(2)`).
    - `cs-backtest/src/investment/portfolio_allocator.rs` (`:1269, 1272, 1275, 1283, 1554, 1555, 1561, 1569, 1597, 1604, 1735`) and `cs-backtest/src/investment/risk_target.rs` (`:299, 301, 435, 436, 442, 450, 1018, 1019`) — replace `.to_f64().unwrap_or(...)` in-place with `decimal_to_f64(...)` explicit handling (preserving valid behavior and layout).

### Step 4: Document & Pin `surface_spot` Metadata on `iv_surface_builder.rs` (`s06` obs. 1, `D-S02-4 = 4C`)
- **Implementation:**
  - Document explicitly on `build_iv_surface_minute_aligned` and `build_iv_surface_with_spots` in `cs-pricing/src/iv_surface_builder.rs` that `surface.as_of_time()` and `surface.spot_price()` intentionally record the latest option print timestamp and its matched equity spot (consistent with per-bar `IVPoint::underlying_price` and `DeltaVolSurface` smile indexing).
  - Add a unit test in `cs-pricing/src/iv_surface_builder.rs` pinning that when bars have distinct timestamps and distinct spots, `surface.as_of_time()` and `surface.spot_price()` equal the latest bar's timestamp and matched spot.

---

## Strict Scope Boundaries & Non-Goals

- **No `Shares`, `Ratio`, or `Symbol` newtypes** (deferred per `D1 = A`).
- **No `PricingMarketData` wrapper or `cs-analytics` vol-surface/vol-model/floating-smile refactor** (deferred per `D-S02-4 = 4C`; captured in [`pricing-data-calibration-decoupling.md`](../../../review/2026-12-27/pricing-data-calibration-decoupling.md) 2026-12-29 addendum).
- **No splitting of `cs-domain` god files** (`hedging/mod.rs`, `value_objects.rs`, `structured_trade.rs` — S03).
- **No `cs-backtest/src/engine/` file splits, `parallel` changes, or hedging port decoupling** (S04).
- **No `cs-backtest/src/investment/` layout refactor** (deferred to Initiative 07 per `D2 = A`; only in-place `.unwrap_or(0.0)` conversion cleanup per `D-S02-3 = B`).
- **No `--no-parallel` `Sample Trades` deterministic ordering change** (`s06` obs. 3 belongs with S04's `APP-15` deterministic ordering work).
- **No doc-sync or notebook changes** (S05 / S06).

---

## Verification & Parity Checklist

1. **Targeted red/green tests:**
   - `cargo test -p cs-domain structured_trade`
   - `cargo test -p cs-domain value_objects`
   - `cargo test -p cs-pricing iv_surface_builder`
   - `cargo test -p cs-position structured_trade_impl`
2. **Full repository gate (from `CONSTRAINTS.md`):**
   - `CARGO_LOCKED=1 CHECK_BASE=ef3cca3 bash scripts/check.sh full`
   - Must pass formatting, clippy (`cs-domain`), dependency check, public API check, arch check, warning budget (0 warnings across all 15 crates), guard check, workspace tests, `experimental-cli` tests, `cs-python`, library examples, and `demo_smoke`.
3. **Reference runs (from `CONSTRAINTS.md` — run before first edit and after each step that could move numbers; zero movement expected on every counted metric):**
   - **Demo:** `bash scripts/demo_command.sh` — `Results:` section identical to `fixtures/demo_golden.txt` (`Total P&L $-99.00`, `Mean Return (simple) -6.45%`).
   - **Reference config:** `cs backtest $REF` — tables from `Results:` down to `Sample Trades` identical.
   - **Attribution, sticky strike:** `cs backtest $REF --pricing-model sticky-strike --attribution --output $OUT` + `jq` totals — identical.
   - **Matrix, all default vehicles:** `cs matrix $REF` — everything from `Matrix Results:` to the end identical.
   - **Expected number movement:** **None.** Any shift > 0 is an unexpected significant result and must halt implementation for investigation and a `work/significant-results/` entry.

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6, 2026-12-29.
- **Base Commit Confirmation:** `HEAD` is `ef3cca3` and every change is uncommitted. Nothing was staged or committed.

### Red-phase failure outputs

- **Step 1** (`cargo test -p cs-domain --lib structured_trade`): 6 passed, 2 failed.
  - `every_structure_kind_rejects_malformed_legs`: `accepted malformed shapes: ["straddle two puts", "straddle two calls", "straddle 3 legs", "straddle two strikes", "straddle two expiries", "straddle wrong position", "strangle same strike", "strangle inverted", "strangle two calls", "vertical same strike", "vertical mixed rights", "vertical same positions", "vertical wrong order", "butterfly 3 legs", "butterfly 4 strikes", "butterfly 2-1-1", "butterfly flipped", "iron butterfly rights", "iron butterfly strikes", "iron butterfly flipped", "calendar one expiry", "calendar wrong right", "calendar flipped", "calendar straddle one expiry", "calendar straddle no back put", "calendar straddle flipped"]`
  - `deserialize_goes_through_the_validating_constructor`: `assertion failed: serde_json::from_value::<StructuredTrade>(json.clone()).is_err()`
- **Steps 2 and 3** (`cargo test -p cs-domain --lib value_objects`): the test target did not compile: `error[E0433]: cannot find type PerShare` (2), `error[E0433]: cannot find type PerContract` (2), `error[E0425]: cannot find function decimal_to_f64`, `error[E0599]: no method named try_to_f64 found for struct SpotPrice`.
- **Step 4:** `surface_time_and_spot_come_from_the_latest_bar` pins behaviour that already held, so it has no red phase.

### Files modified

- **Step 1, validation, private fields, serde:** `cs-backtest/src/engine/matrix.rs`, `cs-domain/src/entities/structured_trade.rs`, `cs-position/src/settlement/structured_trade_impl.rs`, `cs-strategy/src/selection/atm.rs`, `cs-strategy/src/selection/delta.rs`, `cs-strategy/src/vehicle.rs`
- **Step 2, `PerShare` and `PerContract`:** `cs-app/src/artifacts.rs`, `cs-backtest/src/artifacts.rs`, `cs-backtest/src/engine/backtest_use_case.rs`, `cs-backtest/src/engine/enrichment.rs`, `cs-backtest/src/engine/runner.rs`, `cs-backtest/src/engine/trade_view.rs`, `cs-backtest/src/reporting.rs`, `cs-backtest/tests/deterministic_core_calculations_spec.rs`, `cs-cli/src/output/backtest.rs`, `cs-domain/src/accounting/bpr/mod.rs`, `cs-domain/src/accounting/margin.rs`, `cs-domain/src/entities/accounting_impls.rs`, `cs-domain/src/entities/cost_impls.rs`, `cs-domain/src/entities/structured_result.rs`, `cs-domain/src/entities/test_fixtures.rs`, `cs-domain/src/lib.rs`, `cs-domain/src/payoff.rs`, `cs-domain/src/pnl/convert.rs`, `cs-domain/src/trading_costs/calculator.rs`, `cs-domain/src/trading_costs/context.rs`, `cs-domain/src/trading_costs/models/commission.rs`, `cs-domain/src/trading_costs/models/composite.rs`, `cs-domain/src/trading_costs/models/fixed_per_leg.rs`, `cs-domain/src/trading_costs/models/half_spread.rs`, `cs-domain/src/trading_costs/models/iv_based.rs`, `cs-domain/src/trading_costs/models/no_cost.rs`, `cs-domain/src/trading_costs/models/percentage.rs`, `cs-domain/src/value_objects.rs`, `cs-position/src/attribution/daily_marks.rs`, `cs-position/src/attribution/leg_attribution.rs`, `cs-position/src/hedging/analytics.rs`, `cs-position/src/sizing/unit_risk.rs`, `cs-position/tests/position_mechanics.rs`, `cs-pricing/src/composite_pricer.rs`, `cs-pricing/src/condition_pricer.rs`, `cs-pricing/src/spread_pricer.rs`, `cs-pricing/src/spread_pricer/tests.rs`
- **Step 3, dead helpers and checked conversions:** `cs-backtest/src/investment/error.rs`, `cs-backtest/src/investment/portfolio_allocator.rs`, `cs-backtest/src/investment/risk_target.rs`, `cs-cli/src/commands/investment.rs`, `cs-domain/src/entities.rs`, `cs-domain/src/pnl/record.rs`, `cs-domain/src/pnl/statistics.rs`, `cs-domain/src/position/position_attribution.rs`, `cs-position/src/attribution/snapshot_collector.rs`, `cs-position/src/hedging/delta_providers/historical_average_iv.rs`, `cs-position/src/hedging/engine.rs`, `cs-position/src/margin/bpr.rs`, `cs-position/src/sizing/position_sizer.rs`, `cs-strategy/src/surface_features.rs`, `cs-studies/src/atm_iv_use_case.rs`, `cs-studies/src/minute_aligned_iv_use_case.rs`
- **Step 4, surface spot metadata:** `cs-pricing/src/iv_surface_builder.rs`

Some files carry changes from more than one step; each is listed once.

**Intentional test changes (to state in the commit message):**

- `malformed_short_straddle_has_no_capital_figure` became `malformed_short_straddle_cannot_be_built`: the shapes it built are now rejected by `StructuredTrade::new`, so it asserts that (and adds the two-put case).
- `test_option_leg_occ_ticker` and `test_option_leg_occ_ticker_put` were deleted with `OptionLeg::occ_ticker()`, which had no production caller.
- `test_spot_price_to_f64` became `test_spot_price_try_to_f64`.
- Other changed assertions only wrap a literal or a value in `PerShare`/`PerContract`, or use a getter. Expected values are unchanged.

### Verification and gate outputs

- `CARGO_LOCKED=1 CHECK_BASE=ef3cca3 bash scripts/check.sh full`: exit 0. `workspace test totals: 43 suites, 880 passed, 0 failed, 14 ignored (ceiling 15)`; `library_examples: ok`; `guard: ok`; dependency, public API and architecture checks passed.
- `cargo check --workspace --all-targets --features cs-cli/experimental-cli`: no errors, no warnings.

### Reference runs (before and after)

The "before" outputs come from a clean `git archive` export of `ef3cca3`, built in its own target directory, on the same machine and data.

| Run | Before and after |
|---|---|
| Demo | identical (`Total P&L $-99.00`, `Mean Return -6.45%`) |
| Reference config | identical |
| Attribution, sticky strike | identical, and the saved JSON is byte-identical after sorting trades |
| Matrix, all default vehicles | identical (99 opportunities, 91 executed, 8 dropped) |

### Significant results written

None.

### Checks not run

- `cs investment` output was not exercised by any test or reference run. Its equity and P&L strings now format the `Decimal` directly (`round_dp` rounds a midpoint to even), where they formatted an `f64` before.
- The per-step reference reruns that the plan asks for were not done: the four runs were compared once, after all steps.

### Deviations and out-of-scope observations

1. **Unreachable conversion failures in `f64`-only signatures.** `normalized_return`, `hedge_cost_ratio`, `avg_daily_delta_pnl`, the capital-weighted return, profit factor and cost percentage return `f64`. A finite `Decimal` always converts, so these give `NaN` rather than changing their signatures. Where a `Result`, `Option` or skip path existed, it is used (`InvestmentError::NumericOverflow` in the investment code).
2. **Margin spread functions.** The plan types `debit_spread_margin`, `credit_spread_margin`, `iron_butterfly_margin` and `iron_condor_margin` as per contract. The `bpr` engine called them with per-share values and multiplied afterwards, so it now converts before the call. The arithmetic is the same.
3. **Also typed:** `long_option_margin` and `long_straddle_margin` take `PerShare`, so both arms of the same calculation have one unit.
4. **`daily_marks`** still multiplies by `DailyMarksInput::contract_multiplier`, not the constant.
5. **`passes_trade_rules`** takes `Option<f64>` and drops the trade with `TRADE_RULE_FAILED` if the entry price is missing.
6. **Wider footprint than planned:** 60 Rust files, including test fixtures in `cs-app`, `cs-cli` and `cs-studies`, and a `money_f64` helper in `cs-backtest/src/investment/error.rs`.
7. **Out of scope, still live (for review notes):**
   - `portfolio_allocator.rs` turns a failed `f64` to `Decimal` conversion into `Decimal::ZERO` (`Decimal::try_from(..).unwrap_or(Decimal::ZERO)`, four places).
   - `engine/runner.rs` `build_bpr_contexts` uses the entry spot when the exit spot does not convert.
   - `cs-backtest/src/engine/runner.rs` and `cs-position` keep `f64` spot and P&L paths that are not typed by unit.

### Fix pass after `NEEDS FIXES` (Claude Opus 5.6, 2026-12-29)

- **Base:** `HEAD` is `4a16470` (the owner's docs-only commit on top of `ef3cca3`). Every change is uncommitted; nothing was staged.
- **Blocking issue 1 (unused public API):** removed the `Default` derive and `is_zero` from `money_unit!` in `cs-domain/src/value_objects.rs`. The workspace still compiles, which confirms that neither had a caller. The optional `serde_json::from_str::<PerShare>` assertion was added to `per_share_and_per_contract_convert_and_serialize_like_decimal`. It pins behaviour that already held, so it has no red phase.
- **Blocking issue 2 (audit status):** updated the `s02`, `s04` and `s06` rows in Section 2 of `audits/AUDIT-nothing-stale.md` to the statuses the Validator gave. The evidence column still describes the state at audit time, as in Section 1.
- **Gate:** every step of `scripts/check.sh full` passed with `CARGO_LOCKED=1 CHECK_BASE=ef3cca3`: `43 suites, 880 passed, 0 failed, 14 ignored (ceiling 15)`, `All architecture checks passed`, `library_examples: ok`, `guard: ok`. The script's own functions were run in two parallel lanes to save time, not through the single `full` command. The suites that share the `cs` binary stayed in sequence.
- **Reference runs:** the "before" is the S02 tree just before this fix pass, which the Validator had matched to `ef3cca3`. Demo, reference config, attribution (tables, `jq` totals and sorted JSON) and matrix are all identical after it.
- **Significant results:** none.
- **Checks not run in this pass:** none. The `cs investment` item above was cleared by the Validator. The per-step reference reruns of the first pass remain not done.

---

## Validation Report

- **Validator:** Gemini Neon (Medium) — 2026-12-29 (re-validation after `NEEDS FIXES` fix pass)
- **Verdict:** **PASS** (awaiting owner commit approval)

### Audit Checklist

- **Working tree & base commit:** All S02 changes remain uncommitted (65 tracked modified files + untracked `S02-plan.md` and two provisional review notes under `work/review/2026-12-29/`). `HEAD` is `4a16470` (owner's docs-only commit on top of `ef3cca3`, zero Rust/S02 file overlap); nothing staged or committed.
- **Owner Decisions:**
  - `D1 = A`: Pass — `PerShare` & `PerContract` introduced, `OptionLeg::occ_ticker()` deleted, `SpotPrice::to_f64()` replaced by `try_to_f64()`, and non-pricing `.unwrap_or(0.0)` conversion sites replaced; `Shares`/`Ratio`/`Symbol` remain deferred.
  - `D-S02-1 = A`: Pass — all 7 `StructuredTrade` fields are private with read-only getters (all 7 used in production), `Deserialize` routes through `#[serde(try_from = "StructuredTradeRaw")]` → `StructuredTrade::new`, and `validate_legs` exhaustively validates all 9 `StructureKind` variants.
  - `D-S02-2 = B`: Pass — `PerShare` and `PerContract` (`#[serde(transparent)]`) wired across `LegPricing`, `CompositePricing`, `LegContext`, `LegExecutionRecord`, `StructuredTrade::wing_width_abs`, `StructuredTradeResult` (all 15 money fields), `OptionLegInput`, `MarginCalculator`, `payoff.rs`, `bpr/mod.rs`, `structured_trade_impl.rs`, `unit_risk.rs`, and `runner.rs` with zero raw `* Decimal::from(CONTRACT_MULTIPLIER)` / `/ Decimal::from(CONTRACT_MULTIPLIER)` left at those boundaries.
  - `D-S02-3 = B`: Pass — `SpotPrice::try_to_f64()` replaces all 17 live callers and all 13 listed files (including the 18 in-place conversion sites in `portfolio_allocator.rs` and `risk_target.rs`) eliminate `.to_f64().unwrap_or(0.0)` / `.try_into().unwrap_or(0.0)` / `.parse::<f64>().unwrap_or(0.0)`.
  - `D-S02-4 = 4C`: Pass — `build_iv_surface_minute_aligned` and `build_iv_surface_with_spots` document latest-bar `(as_of_time, spot_price)` pairing, pinned by `surface_time_and_spot_come_from_the_latest_bar`; `pricing-data-calibration-decoupling.md` carries the pre-existing Planner addendum.
- **Spec Rules (`SPEC-nothing-stale.md` R2):** Pass — runtime invariants, serde routing, unit typing, dead-helper removal, `surface_spot` verification, and `clean-design` R1–R12 all hold.
- **Prior Blocking Issues Verified Fixed:**
  1. `clean-design` R11 (`cs-domain/src/value_objects.rs:248-329`): `Default` derive and `pub fn is_zero` removed from `money_unit!`; `serde_json::from_str::<PerShare>` deserialization round-trip assertion added to `per_share_and_per_contract_convert_and_serialize_like_decimal` (`cs-domain/src/value_objects.rs:920-923`).
  2. Audit status consistency ([`audits/AUDIT-nothing-stale.md`](../audits/AUDIT-nothing-stale.md) Section 2): `s02`, `s04`, and `s06` rows updated to match Section 1 (`s02` and `s04`: `Implemented (uncommitted, awaiting validation)`; `s06`: `Partly implemented (obs. 1–2 in S02, awaiting validation; obs. 3 sample order deferred to S04)`).
- **Guards & Tests:** Pass — red-phase tests recorded; `scripts/check.sh full` exits 0 (`43 suites, 880 passed, 0 failed, 14 ignored <= 15`, 0 warnings across all 15 crates, `library_examples: ok`, `guard: ok`); zero new suppressions/skips/stubs; intentional test updates documented cleanly (`malformed_short_straddle_cannot_be_built`, deleted `occ_ticker` tests, renamed `test_spot_price_try_to_f64`).
- **Scope:** Pass — zero scope creep; wider file list (60 Rust files) consists strictly of mechanical caller/fixture updates for `StructuredTrade` getters and `PerShare`/`PerContract` plus `cs-backtest/src/investment/error.rs::money_f64`.
- **Parity & Significant Results:** Pass — independently re-ran all 4 reference runs after the fix pass; every counted metric matches the `ef3cca3` baseline identically. Zero significant results needed.
- **Docs & Links:** Pass — `README.md`, `STATUS.md`, `S02-trade-invariants-and-typed-units.md`, `S02-plan.md`, `AUDIT-nothing-stale.md`, `pricing-data-calibration-decoupling.md`, and both 2026-12-29 review notes are consistent with zero broken relative links (`broken_links: 0`).

### `clean-design` Checklist (R1–R12)

| Rule | Verdict | `file:line` Evidence |
|---|---|---|
| **R1** | **yes** | Single `CONTRACT_MULTIPLIER` owner (`cs-domain/src/lib.rs:6`) reused in `PerShare::to_per_contract`/`PerContract::to_per_share` (`cs-domain/src/value_objects.rs:317-327`, searched via `rg -n 'CONTRACT_MULTIPLIER' cs-*`). Single `decimal_to_f64` owner (`cs-domain/src/value_objects.rs:242-244`) reused across `SpotPrice`, `PerShare`/`PerContract`, `trade_view.rs:8`, `investment/error.rs:45`, `pnl/`, `position/`, `cs-position`, `cs-backtest`, `cs-studies`. Single `validate_legs` owner (`cs-domain/src/entities/structured_trade.rs:423-507`) shared by `new()` and `Deserialize` (searched via `rg -n 'fn validate_.*legs' cs-*`). |
| **R2** | **yes** | Deleted `OptionLeg::occ_ticker` (`cs-domain/src/entities.rs`), replaced `SpotPrice::to_f64` with `try_to_f64` across all 17 callers (`cs-domain/src/value_objects.rs:236`), replaced public-field `StructuredTrade` `Deserialize` with `TryFrom<StructuredTradeRaw>` (`cs-domain/src/entities/structured_trade.rs:216-251`), removed duplicate `trade_view::decimal_to_f64` body (`cs-backtest/src/engine/trade_view.rs:8`), and removed raw `×100`/`/100` arithmetic in `bpr/mod.rs`, `margin.rs`, `structured_trade_impl.rs`, `unit_risk.rs:354`, `runner.rs:111`. |
| **R3** | **yes** | Only CLI production change is formatting `Decimal` directly in `cs-cli/src/commands/investment.rs:309,453-454,489`; zero calculations, policy defaults, or file formats added to `cs-cli` or `cs-python`. |
| **R4** | **yes** | New types/helpers live in `cs-domain` (`value_objects.rs`, `entities/structured_trade.rs`) and outer crates import inward. Zero `Cargo.toml` edits; `python3 scripts/check_dependencies.py` passes (4/4) and `bash scripts/check_public_api.sh` passes (73 files clean). |
| **R5** | **yes** | `StructuredTrade` fields are private (`cs-domain/src/entities/structured_trade.rs:217-225`) and both `new()` and `Deserialize` enforce `validate_legs`. Per-share vs. per-contract units are enforced in the type system via `PerShare` and `PerContract` (`cs-domain/src/value_objects.rs:248-327`) across pricing, margin, settlement, and results. |
| **R6** | **yes** | `StructuredTrade` returns `ValidationError`; `decimal_to_f64`/`SpotPrice::try_to_f64` return `Option<f64>`. Callers handle `None` explicitly (`bpr.rs:191-194`, `daily_marks.rs:195-202`, `iv_surface_builder.rs:137`, `position_sizer.rs:126-128`, `runner.rs:83-92,196-203,257-264`, `portfolio_allocator.rs` & `risk_target.rs` → `InvestmentError::NumericOverflow`, `f64`-only summary metrics → `f64::NAN`). |
| **R7** | **yes** | All 9 `StructureKind` invariants, `PerShare` ↔ `PerContract` conversions, and `cs risk-sweep` / `cs allocate` CLI formatting work and are verified. |
| **R8** | **yes** | Trait implementations updated consistently (`HasAccounting` in `accounting_impls.rs:13-65`, `ApplyCosts` in `cost_impls.rs:26-57`, `TradeResult` in `structured_result.rs:249-316`, `ExecutableTrade` in `structured_trade_impl.rs:308-553`, `OptionMarginEngine` in `bpr/mod.rs:253-750`) and pass the full workspace suite. |
| **R9** | **yes** | `validate_legs` (`cs-domain/src/entities/structured_trade.rs:440-487`) matches all 9 `StructureKind` variants exhaustively with no wildcard `_ =>` arm; adding a new variant fails compilation. |
| **R10** | **yes** | Each modified module keeps one focused job: `structured_trade.rs` owns validated multi-leg trade representation (split deferred to S03); `value_objects.rs` owns domain value objects and checked conversions (split deferred to S03); `payoff.rs` owns piecewise-linear expiration payoff bounds; `margin.rs` & `bpr/mod.rs` own Reg-T/PM margin rules; `structured_trade_impl.rs` owns trade settlement; `iv_surface_builder.rs` owns IV surface construction; `investment/error.rs` owns typed investment errors and checked money conversion; outer crates perform mechanical caller updates. |
| **R11** | **yes** | Unused `Default` derive and `is_zero` were removed from `money_unit!` (`cs-domain/src/value_objects.rs:248-303`). Every remaining new public item (`PerShare`, `PerContract`, `ZERO`, `new`, `value`, `abs`, `checked_to_f64`, `Add`, `Sub`, `Neg`, `Display`, `to_per_contract`, `to_per_share`, `decimal_to_f64`, `SpotPrice::try_to_f64`, all 7 `StructuredTrade` getters, and `pub(crate) fn money_f64`) has verified production callers. |
| **R12** | **yes** | New tests in `structured_trade.rs:1449-1670` and `value_objects.rs:906-938` failed before implementation and pass after; `iv_surface_builder.rs:341-360` pins existing latest-bar behavior; full gate (`scripts/check.sh full`) fails closed and passes cleanly. |

### Independent Verification & Reference Run Outputs (Post-Fix Pass)

1. **Full gate:** `CARGO_LOCKED=1 CHECK_BASE=4a16470 bash scripts/check.sh full` — **exit 0** (33s):
   - `fmt`, `test_check_dependencies.py` (17 tests), `tools/api-purity` (5 tests), `check_dependencies.py` (4 passed), `check_public_api.sh` (73 files clean), `check_arch.sh` (all sections OK, 0 warnings across all 15 crates, 0 `.ipynb` files).
   - `workspace test totals: 43 suites, 880 passed, 0 failed, 14 ignored (ceiling 15)`.
   - `experimental-cli` tests passed, `demo_smoke` passed, `library_examples: ok`, `cs-domain` clippy clean, `guard: ok`.
2. **Reference runs (independently re-run after fix pass; all counted metrics match `ef3cca3` baseline identically):**
   - **Demo** (`bash scripts/demo_command.sh`): `Total P&L $-99.00`, `Mean Return (simple) -6.45%`, `1/1` entered — identical to `fixtures/demo_golden.txt`.
   - **Reference config:** `Total P&L $66.55`, `Mean Return (simple) -11.00%`, `8/9` entered — identical.
   - **Attribution, sticky strike:** `Total P&L $60.82`, `jq` attribution totals (`gamma -25.5`, `gross_delta 103.8`, `hedge_delta 0`, `net_delta 103.8`, `theta 2597.98`, `unexplained -1571.79`, `vega -1043.66`) — identical.
   - **Matrix, all default vehicles:** `Opportunities: 99 | Executed: 91 | Dropped: 8` across all 11 vehicles — identical.

### Blocking Issues

None.

### Checks Still Not Run

- Per-step intermediate reference runs (the Implementer compared the four reference runs once after all steps rather than after each step; all four final outputs were independently verified identical to `ef3cca3`, so zero net movement occurred).

### Provisional Review Notes Logged

- [`work/review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md`](../../../review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md) — `Decimal::try_from(...).unwrap_or(Decimal::ZERO)` in `portfolio_allocator.rs` (4 sites) and `risk_target.rs:672`.
- [`work/review/2026-12-29/bpr-exit-spot-falls-back-to-entry-spot.md`](../../../review/2026-12-29/bpr-exit-spot-falls-back-to-entry-spot.md) — `build_bpr_contexts` in `cs-backtest/src/engine/runner.rs:124` falling back to entry spot on exit-spot conversion failure.
