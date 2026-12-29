# S04 Execution Plan: single structure definition and margin rules

- **Session Card:** [`S04-single-structure-definition-and-margin-rules.md`](S04-single-structure-definition-and-margin-rules.md)
- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (R4, R8)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **State:** Committed
- **Target Branch:** `refactor/one-definition` · **Base Commit:** `fa2573b` (`CHECK_BASE=0917d9c`)
- **Numbers Move:** No (strict parity with post-S03 anchor in [`STATUS.md`](../STATUS.md) and frozen `fixtures/demo_golden.txt`)
- **Planner:** Gemini Neon (Agent Session 1) · **Implementer:** Claude Sonnet 5.6 (Agent Session 2) · **Validator:** Gemini Neon (Agent Session 3)

---

## Owner Decisions

> Recorded from the owner's reply of 2026-12-28: "Go with the recommendations. Agreed."

| ID | Question | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D-S04-1` | Retiring `TradeType` (`DOM-09`): Phase 0 confirmed zero serialization/Display callers, zero `TradeType::Custom` callers, and zero production `TradeType::Single` callers (only 8 unit-test modules pass `TradeType::Single` to `TradingContext::new`, and no cost model reads the field). How should `TradingContext` carry structure identity? | **A:** Replace `TradingContext::trade_type: TradeType` with `pub structure_kind: StructureKind` (updating `TradingContext::new`, `CompositePricing::to_trading_context`, `ExecutionConfig::apply_trading_costs`, and replacing `ExecutableTrade::{trade_type, instance_trade_type}` with a single `fn structure_kind(&self) -> StructureKind`). Keep `StructureKind` at its 9 variants (no `Single` variant) and pass `StructureKind::Straddle` in the 8 unit-test single-leg `TradingContext` fixtures.<br>**B:** Use `pub structure_kind: Option<StructureKind>` on `TradingContext` so 1-leg unit tests pass `None` while production callers pass `Some(trade.structure_kind)` (adds an `Option` wrapper solely for test fixtures). | **A** (matches R4: "`StructureKind` is the only structure identity", eliminates the `ExecutableTrade::trade_type()` placeholder lie from `STR-12`, and avoids an unnecessary `Option`) | **A** (owner, 2026-12-28) |
| `D-S04-2` | Where should the single shared entry static-arbitrage owner live (`STR-09`, R4)? | **A:** Add `pub fn has_entry_static_arb_violation(structure_kind: StructureKind, direction: TradeDirection, option_type: CallPut, legs: &[(&OptionLeg, LegPosition)], entry_net_cost_per_share: Decimal) -> bool` in `cs-domain/src/payoff.rs` (re-exported from `cs-domain`), matching `StructureKind` exhaustively without `_`, plus a convenience method `StructuredTrade::has_entry_static_arb_violation(&self, entry_net_cost_per_share: Decimal) -> bool`. Both `cs-position/src/settlement/structured_trade_impl.rs` and `cs-position/src/sizing/unit_risk.rs` call this single owner (`unit_risk.rs` no longer reconstructs a throwaway `StructuredTrade`).<br>**B:** Keep the shared helper `pub(crate)` in `cs-position/src/settlement/structured_trade_impl.rs` and call it from `unit_risk.rs` (splits payoff/arbitrage rules across two crates instead of co-locating them with `unclamped_min_terminal_pnl_per_share` in `cs-domain/src/payoff.rs`). | **A** (co-locates all terminal-payoff & entry-arb rules in `cs-domain/src/payoff.rs`, enforces exhaustive `StructureKind` matching at the domain boundary, and removes redundant `StructuredTrade` reconstruction in `unit_risk.rs`) | **A** (owner, 2026-12-28) |

---

## Finding Provenance & Phase 0 Discovery

### Provenance

| Finding | Source Review Report | Crates / Layers in S04 |
|---|---|---|
| `STR-06` (duplicate vehicle ID list/parser; `_ => None` capital fallbacks; non-exhaustive bounded-risk check) | [`work/review/2026-12-26/01-cleanup/04-strategy-and-position.md`](../../../review/2026-12-26/01-cleanup/04-strategy-and-position.md) | `cs-strategy` (`vehicle.rs`), `cs-domain` (`value_objects/structure_spec.rs`, `entities/accounting_impls.rs`), `cs-position` (`settlement/structured_trade_impl.rs`) |
| `STR-09` (duplicated short-strangle margin formula; duplicated entry static-arb logic; authoritative capital docs; `HedgeState` already deleted in S01) | [`work/review/2026-12-26/01-cleanup/04-strategy-and-position.md`](../../../review/2026-12-26/01-cleanup/04-strategy-and-position.md) | `cs-domain` (`accounting/margin.rs`, `accounting/bpr/mod.rs`, `payoff.rs`, `entities/structured_trade.rs`, `lib.rs`), `cs-position` (`settlement/structured_trade_impl.rs`, `sizing/unit_risk.rs`) |
| `DOM-09` (retire `TradeType`; dead multi-leg/strategy types already deleted in S01) | [`work/review/2026-12-26/01-cleanup/02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md) | `cs-domain` (`trading_costs/context.rs`, `trading_costs/mod.rs`, `lib.rs`, `entities/structured_trade.rs`, `trading_costs/` tests), `cs-pricing` (`composite_pricer.rs`), `cs-position` (`settlement/traits.rs`, `settlement/structured_trade_impl.rs`, `settlement/types.rs`, `sizing/position_sizer.rs`, tests), `cs-backtest` (`engine/runner.rs`, `engine/matrix.rs`, tests) |
| `DOM-04` (S04 slice only: explicit malformed-leg handling in settlement capital; `Strike`/`TimingConfig` serde & no-legs error stay in S06) | [`work/review/2026-12-26/01-cleanup/02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md) | `cs-position` (`settlement/structured_trade_impl.rs`) |

### Exact Production Site & Caller Inventory

#### 1. Canonical Vehicle Table (`STR-06`)

- **`cs-strategy/src/vehicle.rs`:**
  - `pub const CANONICAL_VEHICLE_IDS: &[&str]` (`:28–55`): 26 string IDs listed manually (re-exported by `cs-strategy/src/lib.rs:24`).
  - `fn lookup_canonical_vehicle(token: &str)` (`:212–387`): repeats all 26 IDs in a manual `match normalized.as_str()` mapping each ID to `(id, StructureKind, TradeDirection, CallPut)` and formats the unknown-vehicle error using `CANONICAL_VEHICLE_IDS.join(", ")` (`:383`).
  - Callers of `CANONICAL_VEHICLE_IDS`: `cs-strategy/src/lib.rs:24`, `vehicle.rs:383, 1095` (`ComposedStrategy::name`), and 6 test loops (`vehicle.rs:1326, 1448, 1462, 2032, 2084, 2153`).

#### 2. `TradeType` Audit (`DOM-09`)

- **Serialization & Display audit (settling S04 card risk #1):**
  - `TradingContext` (`cs-domain/src/trading_costs/context.rs:14`) does **not** derive `Serialize` or `Deserialize`.
  - Neither `TradeType`'s serde names (`"calendar_spread"`, `"vertical_spread"`) nor its `Display` strings (`"Calendar Spread"`, `"Vertical Spread"`) have **any** caller anywhere in the workspace (verified across all `cs-*/` crates including `cs-cli` and `cs-python`). Zero saved outputs or fixtures reference `TradeType`.
- **`Single` & `Custom` audit:**
  - `TradeType::Custom` (`#[default]`): **0** callers anywhere in the workspace.
  - `TradeType::Single`: **0** production callers; appears only in 8 unit-test modules (`cs-position/src/sizing/position_sizer.rs:524` and 7 files under `cs-domain/src/trading_costs/models/*.rs`).
  - Zero cost models in `cs-domain/src/trading_costs/models/` read `ctx.trade_type`.
- **Production sites (9 files):**
  - `cs-domain/src/trading_costs/context.rs:32, 52–68, 76, 84, 144–158` (`TradingContext::trade_type`, `enum TradeType`, `Display for TradeType`).
  - `cs-domain/src/trading_costs/mod.rs:28` and `cs-domain/src/lib.rs:59` (re-exports).
  - `cs-domain/src/entities/structured_trade.rs:11, 315–326` (`StructuredTrade::trade_type(&self) -> TradeType`).
  - `cs-position/src/settlement/traits.rs:5, 22–27` (`ExecutableTrade::trade_type()` and `instance_trade_type(&self)`). Note: `StructuredTrade` is the **sole** `ExecutableTrade` impl in the workspace (`structured_trade_impl.rs:303`); its static `fn trade_type()` returned `TradeType::IronButterfly` as a placeholder (`STR-12`).
  - `cs-position/src/settlement/structured_trade_impl.rs:8, 313–318`.
  - `cs-position/src/settlement/types.rs:7, 233, 238–239` (`ExecutionConfig::apply_trading_costs`).
  - `cs-pricing/src/composite_pricer.rs:7, 211, 223` (`CompositePricing::to_trading_context`).
  - `cs-backtest/src/engine/runner.rs:233, 312, 420, 433` (`simulate_and_finalize_trade`, `execute_priced_trade`).
  - `cs-backtest/src/engine/matrix.rs:377, 390`.
- **Test-only callers (13 files):**
  - `cs-domain/src/entities/structured_trade.rs:575, 664, 1003, 1075`
  - `cs-domain/src/trading_costs/context.rs:177, 194, 212`
  - `cs-domain/src/trading_costs/calculator.rs:90, 137`
  - `cs-domain/src/trading_costs/models/{commission,composite,fixed_per_leg,half_spread,iv_based,no_cost,percentage}.rs`
  - `cs-position/src/settlement/structured_trade_impl.rs:804, 888, 989, 1455, 1629`
  - `cs-position/src/sizing/position_sizer.rs:481, 495, 524`
  - `cs-position/tests/position_mechanics.rs:8, 209`
  - `cs-backtest/src/engine/runner.rs:1304, 1450, 1516, 1680, 1714`
  - `cs-backtest/src/investment/risk_target.rs:1660, 1682, 1705, 1732`
  - `cs-backtest/tests/deterministic_core_calculations_spec.rs:5, 40`

#### 3. Short-Strangle Margin, Capital Fallthroughs & Bounded-Risk Exhaustiveness (`STR-09`, `STR-06`, `DOM-04`)

- **4 inline copies of the short-strangle formula `(call_margin + put_premium).max(put_margin + call_premium)`:**
  1. `cs-position/src/settlement/structured_trade_impl.rs:143–145` (`StructureKind::Strangle`)
  2. `cs-position/src/settlement/structured_trade_impl.rs:165–167` (`StructureKind::Calendar | StructureKind::CalendarStraddle` with 2 short legs: call + put)
  3. `cs-domain/src/accounting/bpr/mod.rs:438–444` (`RegTOptionEngine::short_strangle_margin`)
  4. `cs-domain/src/accounting/bpr/mod.rs:734–740` (`RegTOptionEngine::calendar_straddle_margin` when back legs are short call + short put)
  - Plus `cs-domain/src/accounting/margin.rs:176–189` (`MarginCalculator::short_straddle_margin`) is the special case `call_strike == put_strike`.
- **Silent `_ => None` fallthroughs in `capital_required_per_contract` (`cs-position/src/settlement/structured_trade_impl.rs:114–185`):**
  - Note: the outer `match trade.structure_kind` is already exhaustive across all 9 variants (`:114–185`), but the inner premium/leg tuple matches inside `Straddle` (`:129`) and `Strangle` (`:147`) still use `_ => None`.
- **Non-exhaustive bounded-risk check (`cs-domain/src/entities/accounting_impls.rs:16–24`):**
  - Uses `matches!(self.structure_kind, Straddle | Strangle | Calendar | CalendarStraddle)` — hides an implicit wildcard `_ => false` if a new `StructureKind` variant is added.

#### 4. Entry Static-Arbitrage Duplication (`STR-09`, R4)

- **Two independent implementations of the exact same entry static-arb logic:**
  1. `cs-position/src/settlement/structured_trade_impl.rs:189–236` (`has_static_arb_violation`): checks `Calendar && Call` sign (entry + exit) for multi-expiry; checks `riskless_entry || dominated_entry || exceeded_max_loss || inverted_exit` for single-expiry.
  2. `cs-position/src/sizing/unit_risk.rs:337–382` (`entry_static_arb_from_result`): duplicates `Calendar && Call` entry sign check and reconstructs a `StructuredTrade` solely to compute `riskless_entry || dominated_entry`.

---

## Implementation Plan (Logical Steps)

> Execute all steps uncommitted on `refactor/one-definition`. Do **not** commit between steps.

### Step 1 — Architecture Guards (`scripts/check_arch.sh`) [Red Phase First]

Add four production-only / vocabulary guards in `scripts/check_arch.sh` and run `bash scripts/check_arch.sh` to verify **all four FAIL** before any code edits:
1. **No `TradeType`:**
   - `strip_comments_check "no TradeType in cs-domain" '\bTradeType\b' cs-domain/src/`
   - `prod_code_check "no TradeType across workspace" '\bTradeType\b'`
2. **One canonical vehicle table (no duplicate 26-ID list):**
   - `PROD_MAX=1 prod_code_check "one canonical vehicle table" '"straddle-long"' cs-strategy/src/vehicle.rs`
3. **One short-strangle margin formula:**
   - `prod_code_check "no inline short-strangle margin formula" '\((c_margin|call_naked)\s*\+\s*\*?(pp|put_prem)' cs-position/src/settlement/structured_trade_impl.rs cs-domain/src/accounting/bpr/mod.rs`
4. **One entry static-arb owner:**
   - `prod_code_check "one entry static-arb owner" 'unclamped_(min|max)_terminal_pnl_per_share' cs-position/src/sizing/unit_risk.rs`

### Step 2 — Single Canonical Vehicle Table (`STR-06`)

In `cs-strategy/src/vehicle.rs`:
1. Define a single private table constant:
   ```rust
   const CANONICAL_VEHICLES: &[(&str, StructureKind, TradeDirection, CallPut)] = &[
       // exact 26 entries in existing order
   ];
   ```
2. Derive `pub const CANONICAL_VEHICLE_IDS: &[&str]` at compile time from `CANONICAL_VEHICLES` (preserving its exact public type, 26 IDs, and order):
   ```rust
   pub const CANONICAL_VEHICLE_IDS: &[&str] = &{
       let mut ids = [""; CANONICAL_VEHICLES.len()];
       let mut i = 0;
       while i < CANONICAL_VEHICLES.len() {
           ids[i] = CANONICAL_VEHICLES[i].0;
           i += 1;
       }
       ids
   };
   ```
3. Replace the 26-arm `match` in `lookup_canonical_vehicle` with a single table lookup:
   ```rust
   fn lookup_canonical_vehicle(
       token: &str,
   ) -> Result<(&'static str, StructureKind, TradeDirection, CallPut), String> {
       let normalized = token.trim().to_lowercase().replace('_', "-");
       CANONICAL_VEHICLES
           .iter()
           .copied()
           .find(|(id, ..)| *id == normalized)
           .ok_or_else(|| {
               format!(
                   "unknown vehicle '{token}'; expected one of: {}",
                   CANONICAL_VEHICLE_IDS.join(", ")
               )
           })
   }
   ```
4. Add a unit test pinning the exact 26 IDs in unchanged order and verifying every ID round-trips through `VehicleSpec::parse` (with `body_width` for 4-strike vehicles) back to its table `(id, kind, direction, option_type)`.

### Step 3 — Single Short-Strangle Margin Formula, Exhaustive Capital/Bounded-Risk Rules & Capital Docs (`STR-09`, `STR-06`, `DOM-04`)

1. **`cs-domain/src/accounting/margin.rs`:**
   - Add `pub fn short_strangle_margin(&self, call_premium: Decimal, put_premium: Decimal, underlying_price: Decimal, call_strike: Decimal, put_strike: Decimal) -> Decimal`:
     ```rust
     pub fn short_strangle_margin(
         &self,
         call_premium: Decimal,
         put_premium: Decimal,
         underlying_price: Decimal,
         call_strike: Decimal,
         put_strike: Decimal,
     ) -> Decimal {
         let call_margin =
             self.naked_short_equity_margin(call_premium, underlying_price, call_strike, true);
         let put_margin =
             self.naked_short_equity_margin(put_premium, underlying_price, put_strike, false);
         (call_margin + put_premium).max(put_margin + call_premium)
     }
     ```
   - Have `MarginCalculator::short_straddle_margin` delegate to `self.short_strangle_margin(call_premium, put_premium, underlying_price, strike, strike)`.
   - Document in the module doc comment (`//!`) which capital figure is authoritative for each report:
     - **Entry initial capital (`StructuredTradeResult::capital_required_val` / `HasAccounting::try_capital_required`)**: computed via `MarginCalculator` at settlement; authoritative for `capital-required` basis in `cs backtest`/`cs matrix` and Stage 2 causal sizing (`entry_initial_margin`).
     - **BPR timeline (`RegTOptionEngine` + `RegTStockEngine` in `accounting/bpr/mod.rs`)**: mark-to-market Reg-T option + stock hedge margin across the holding window; authoritative for `bpr-peak` and `bpr-avg` bases.
     - **Combined ex-post capital floor (`compute_min_capital_floor` in `cs-position/src/sizing/unit_risk.rs`)**: option floor (carrying `max(RegT_Initial, BPR_Peak_Option)` for undefined-risk shorts) + hedge capital when included; authoritative for Stage 1 `PureSignalReport` and ex-post hygiene.
     - **Premium basis (`ReturnBasis::Premium`)**: `|entry_net_cost|`; authoritative only for the `premium` return row, never as a margin or risk floor.
   - Add unit tests for `short_strangle_margin` (distinct OTM call/put strikes, asymmetric premiums, and parity with `short_straddle_margin` when `call_strike == put_strike`).
2. **`cs-domain/src/accounting/bpr/mod.rs`:**
   - Update `RegTOptionEngine::short_strangle_margin` (`:438–444`) and `RegTOptionEngine::calendar_straddle_margin` (`:734–740`) to call `self.calc.short_strangle_margin(call_premium, put_premium, spot, call.strike, put.strike)`.
3. **`cs-domain/src/value_objects/structure_spec.rs` & `cs-domain/src/entities/accounting_impls.rs`:**
   - Add exhaustive `pub fn is_unbounded_when_short(&self) -> bool` on `StructureKind` (matching all 9 variants without `_`: `true` for `Straddle | Strangle | Calendar | CalendarStraddle`, `false` for `Butterfly | IronButterfly | Condor | IronCondor | Vertical`).
   - Replace `matches!(self.structure_kind, ...)` in `accounting_impls.rs:18–24` with `self.structure_kind.is_unbounded_when_short()`.
4. **`cs-position/src/settlement/structured_trade_impl.rs`:**
   - Update `StructureKind::Strangle` (`:143–145`) and `StructureKind::Calendar | StructureKind::CalendarStraddle` (`:165–167`) in `capital_required_per_contract` to call `calc.short_strangle_margin(...) * mult`.
   - Remove the `_ => None` wildcards in `capital_required_per_contract` (`:129` and `:147`), replacing them with explicit `None` arms (e.g., `(None, _, _) | (_, None, _) | (_, _, None) => None` and `(None, _) | (_, None) => None`) so malformed straddle/strangle legs (e.g., two calls, two puts, or wrong leg count) return `None` explicitly.
   - Add unit tests in `structured_trade_impl.rs`:
     - Settlement `capital_required_val` for a short strangle equals `RegTOptionEngine::compute` for the exact same legs and spot.
     - Malformed short straddle (e.g., two calls instead of call+put, and 3-leg straddle) explicitly returns `capital_required_val == None`.

### Step 4 — Single Entry Static-Arbitrage Owner (`STR-09`, R4)

Under `D-S04-2 = A`:
1. **`cs-domain/src/payoff.rs` & `cs-domain/src/lib.rs`:**
   - Add and re-export `pub fn has_entry_static_arb_violation(structure_kind: StructureKind, direction: TradeDirection, option_type: CallPut, legs: &[(&OptionLeg, LegPosition)], entry_net_cost_per_share: Decimal) -> bool`:
     - Match `structure_kind` **exhaustively without `_`**:
       - `StructureKind::Calendar`: if `option_type == CallPut::Call`, check `Long => entry_net_cost_per_share <= Decimal::ZERO`, `Short => entry_net_cost_per_share >= Decimal::ZERO`; else `false`.
       - `StructureKind::CalendarStraddle`: `false`.
       - `StructureKind::Straddle | StructureKind::Strangle | StructureKind::Butterfly | StructureKind::IronButterfly | StructureKind::Condor | StructureKind::IronCondor | StructureKind::Vertical`: if `legs.is_empty()` return `false`; otherwise `riskless_entry || dominated_entry` via `unclamped_min_terminal_pnl_per_share` / `unclamped_max_terminal_pnl_per_share`.
2. **`cs-domain/src/entities/structured_trade.rs`:**
   - Add `pub fn has_entry_static_arb_violation(&self, entry_net_cost_per_share: Decimal) -> bool` delegating to `crate::payoff::has_entry_static_arb_violation(self.structure_kind, self.direction, self.option_type, &self.legs(), entry_net_cost_per_share)`.
3. **`cs-position/src/settlement/structured_trade_impl.rs`:**
   - Rewrite `has_static_arb_violation` to call `trade.has_entry_static_arb_violation(entry_net_cost_per_share)` for the entry condition, and match `trade.structure_kind` exhaustively (no `_`) for the exit-time condition (`Calendar` call exit sign; `CalendarStraddle` false; single-expiry `exceeded_max_loss || inverted_exit`).
4. **`cs-position/src/sizing/unit_risk.rs`:**
   - Rewrite `entry_static_arb_from_result` (`:337–382`) to delegate directly to `cs_domain::has_entry_static_arb_violation(result.structure_kind, result.direction, result.option_type, &leg_refs, entry_net_cost_per_share)` (removing the duplicated `Calendar`/`Call` check, the throwaway `StructuredTrade::new` reconstruction, and the duplicated `unclamped_*` calls).
5. Add unit tests verifying parity between `StructuredTrade::has_entry_static_arb_violation`, settlement's `has_static_arb_violation` (with benign exit), and `unit_risk`'s `entry_static_arb_violation` across single-expiry (riskless/dominated/valid), call calendar, put calendar, and calendar straddle cases.

### Step 5 — Retire `TradeType` (`DOM-09`)

Under `D-S04-1 = A`:
1. **`cs-domain/src/trading_costs/context.rs`, `cs-domain/src/trading_costs/mod.rs`, `cs-domain/src/lib.rs`:**
   - Delete `pub enum TradeType` and its `Display` impl.
   - Change `TradingContext::trade_type: TradeType` → `pub structure_kind: StructureKind` and `TradingContext::new(..., structure_kind: StructureKind)`.
   - Remove `TradeType` from `trading_costs/mod.rs` and `cs-domain/src/lib.rs` re-exports.
2. **`cs-domain/src/entities/structured_trade.rs`:**
   - Delete `StructuredTrade::trade_type(&self) -> TradeType` and `use crate::trading_costs::TradeType;`.
   - Update the 4 test assertions (`:575, 664, 1003, 1075`) to check `trade.structure_kind` directly (or remove redundant `trade_type()` assertions if `structure_kind` is already asserted).
3. **`cs-position/src/settlement/traits.rs` & `cs-position/src/settlement/structured_trade_impl.rs`:**
   - Replace `fn trade_type() -> TradeType;` and `fn instance_trade_type(&self) -> TradeType` on `ExecutableTrade` with `fn structure_kind(&self) -> StructureKind;`.
   - Implement `fn structure_kind(&self) -> StructureKind { self.structure_kind }` for `StructuredTrade`.
   - Update the 5 test assertions in `structured_trade_impl.rs` (`:804, 888, 989, 1455, 1629`) to assert `ExecutableTrade::structure_kind(&trade) == StructureKind::*`.
4. **`cs-position/src/settlement/types.rs`, `cs-pricing/src/composite_pricer.rs`, `cs-backtest/src/engine/runner.rs`, `cs-backtest/src/engine/matrix.rs`:**
   - Thread `structure_kind: StructureKind` instead of `trade_type: TradeType` through `CompositePricing::to_trading_context`, `ExecutionConfig::apply_trading_costs`, `simulate_and_finalize_trade`, `execute_priced_trade` (`trade.structure_kind()`), and `matrix.rs` (`trade.structure_kind`).
5. **Update all 13 test-only call sites** (listed in Phase 0 inventory) to import `StructureKind` and pass the corresponding `StructureKind::*` variant (`StructureKind::Straddle` for former `TradeType::Single` 1-leg cost unit tests, `StructureKind::Calendar` for `TradeType::CalendarSpread`, `StructureKind::Vertical` for `TradeType::VerticalSpread`).

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT touch S05 scope:** `BacktestConfig::spread` entry floors/IV caps, `compose.rs`, `MinEntryCost`, `SignalSpec.timing`, or `TimingStrategy`.
- **Do NOT touch S06 scope:** `Strike` or `TimingConfig` serde validation (`DOM-04` R7), `StructuredTrade::new` empty-legs error variant (`InvalidOptionType`), or attribution `PricingModel` (`STR-08` D3).
- **Do NOT rewrite `StructureKind` into `dyn Trait`** or change any of the 26 canonical vehicle IDs or their order.
- **Do NOT modify `RegTOptionEngine::iron_butterfly_margin` multi-contract `qty` scaling** (already logged in `work/review/2026-12-27/regt-iron-butterfly-multi-contract-qty.md`, out of scope).
- **Do NOT touch `cs-cli/src/output/investment_io.rs`'s `parse_structure_kind`** unless needed (not a duplicate vehicle table; out of scope for S04 unless we want `StructureKind::from_str`, keep diff tight).
- **Do NOT touch pre-existing untracked `docs/models/`** directory in the worktree.

---

## Verification & Parity Checklist

1. **Red phase (before code edits):**
   - `bash scripts/check_arch.sh` fails on all 4 new S04 guards (`TradeType`, duplicate vehicle table `"straddle-long"`, inline short-strangle margin, duplicate entry static-arb in `unit_risk.rs`).
2. **Targeted crate tests (green phase):**
   - `cargo test --locked -p cs-domain -p cs-strategy -p cs-pricing -p cs-position -p cs-backtest --no-fail-fast`
3. **Full quality & architecture gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full` (exit `0`, 0 warnings across all 14 crates, `guard: ok`, `experimental-cli` & `demo_smoke` green).
4. **Strict parity checks (`R8` — Numbers Move: No):**
   - `shasum -a 256 fixtures/demo_golden.txt` equals `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (unchanged).
   - Reference run (`configs/reference.toml`, `2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`) matches **every** post-S03 anchor metric in [`STATUS.md`](../STATUS.md) (`9` opportunities, `8` entered, `1` dropped, Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, `premium`/`capital-required` `$1969.85`).
5. **Initiative docs updated (uncommitted):**
   - `sessions/S04-single-structure-definition-and-margin-rules.md`, `STATUS.md`, `audits/AUDIT-one-definition.md`, `README.md`, and `sessions/S04-plan.md` (`State: Implemented (uncommitted, awaiting validation)`).

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Agent Session 2), 2026-12-28.
- **HEAD == Base Commit (`fa2573b`) & all changes uncommitted:** yes. Nothing was staged or committed. `docs/models/` was not touched.

### Red-Phase Outputs

The guards were added first and `bash scripts/check_arch.sh` was run with no code change (exit 1):

```text
FAIL [no TradeType in cs-domain]: pattern '\bTradeType\b' found in cs-domain/src/
FAIL [no TradeType across workspace]
FAIL [one canonical vehicle table]        vehicle.rs:29, :224, :225
FAIL [no inline short-strangle margin formula]
     structured_trade_impl.rs:145, :167 · bpr/mod.rs:443, :739
FAIL [one entry static-arb owner]         unit_risk.rs:380, :383
FAIL cs-python: cargo check failed
```

The last line is not a finding: the script was run directly, without the `PYO3_PYTHON` setting that `check.sh` provides.

The new behavior tests (vehicle table, margin, settlement parity, malformed straddle, entry static-arb parity) pin behavior that must not change. They were written with the code and have no failing phase; the guards are the red phase of this session.

### Files Modified (grouped by step)

- **Step 1 (guards):** `scripts/check_arch.sh`.
- **Step 2 (vehicle table):** `cs-strategy/src/vehicle.rs`.
- **Step 3 (margin, capital, bounded risk, docs):** `cs-domain/src/accounting/margin.rs`, `accounting/bpr/mod.rs`, `value_objects/structure_spec.rs`, `entities/accounting_impls.rs`, `cs-position/src/settlement/structured_trade_impl.rs`.
- **Step 4 (entry static-arb):** `cs-domain/src/payoff.rs`, `lib.rs`, `entities/structured_trade.rs`, `cs-position/src/settlement/structured_trade_impl.rs`, `sizing/unit_risk.rs`.
- **Step 5 (retire `TradeType`):** `cs-domain` (`trading_costs/context.rs`, `trading_costs/mod.rs`, `lib.rs`, `entities/structured_trade.rs`, cost-model tests), `cs-pricing/src/composite_pricer.rs`, `cs-position` (`settlement/{traits,types,structured_trade_impl}.rs`, `sizing/position_sizer.rs`, `tests/position_mechanics.rs`), `cs-backtest` (`engine/{runner,matrix}.rs`, `investment/risk_target.rs`, `tests/deterministic_core_calculations_spec.rs`).

### Verification & Parity Outputs

- `cargo check --locked --workspace --all-targets --all-features`: finished, no compiler warnings.
- `cargo test --locked -p cs-domain -p cs-strategy -p cs-pricing -p cs-position -p cs-backtest --no-fail-fast`: 535 passed, 0 failed, 6 ignored.
- `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`: exit 0; `guard: ok`; all architecture checks passed. Workspace tests: 41 suites, 884 passed (879 after S03, plus 5 new), 0 failed, 14 ignored. All 50 `test result` lines in the run, including the extra gates: 998 passed, 0 failed. The log carries macOS linker notices (`__eh_frame section too large`); the warning-budget check passed.
- `shasum -a 256 fixtures/demo_golden.txt`: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (unchanged).
- Reference run (`configs/reference.toml`, `2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): exit 0, every post-S03 anchor metric matches (`9/8/1`, Win Rate `50.00%`, P&L `$66.55`, Avg `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe `-0.12`, Daily-Normalized Sharpe `-1.37`, Daily `-4.1027% / 47.4371%`, Avg Winner `$165.88 (62.67%)`, Avg Loser `$-149.24 (-84.68%)`, Profit Factor `1.11`, Return on basis `3.38%`, basis `$1969.85` `8/8`).

### Deviations / Out-of-Scope Observations

- **Assertion changes (name these in the commit message):** the `trade_type()` / `instance_trade_type()` assertions in `structured_trade.rs` and `structured_trade_impl.rs` now assert `structure_kind`, because `TradeType` no longer exists.
- **`has_static_arb_violation` signature:** dropped the now-unused `entry_net_cost` (total) parameter; the entry rule uses the per-share figure, which has the same sign.
- **Calendar with one expiry (edge case):** settlement used to choose its rule from the legs' expiry dates, and now chooses it from `structure_kind`, as the plan specifies. The two differ only for a `Calendar` or `CalendarStraddle` whose legs share one expiry. `StructuredTrade::new` allows that, but the vehicle builder cannot produce it (each later slot must be strictly after the earlier one, `vehicle.rs` slot resolution). Sizing already chose by `structure_kind`.
- **RegT parity test:** uses the public `margin_engine_for_config` because `RegTOptionEngine` is not re-exported.
- **Capital docs:** the margin module doc distinguishes the result's `capital_required_val` (entry margin) from the unit snapshot's, which also takes peak option BPR.
- **Observation, not fixed (read from the code, not tested):** a malformed "short straddle" made of two puts has bounded loss, so it returns a credit-spread capital figure before reaching the straddle arm, not `None`.
- **Observation, not fixed:** `StructuredTrade::new` does not check leg count, option types or expiries for structures other than the two four-strike ones.

---

## Validation Report

- **Validator:** Gemini Neon (Agent Session 3, 2026-12-28)
- **Verdict:** `PASS`
- **Audit Checklist:**
  - **Owner Decisions (`D-S04-1`, `D-S04-2`):** PASS.
    - `D-S04-1 = A`: `TradeType` and its `Display` impl are deleted (`0` matches across `cs-*/`); `TradingContext::structure_kind: StructureKind` and `ExecutableTrade::structure_kind(&self) -> StructureKind` replace `trade_type` / `instance_trade_type`; all production and 13 test call sites updated cleanly.
    - `D-S04-2 = A`: `cs_domain::has_entry_static_arb_violation` in `cs-domain/src/payoff.rs` is the sole entry static-arb owner (exhaustive `StructureKind` match without `_`, empty-legs safe via `terminal_pnl_breakpoints`); `StructuredTrade::has_entry_static_arb_violation`, settlement's `has_static_arb_violation` (exhaustive exit match), and `cs-position/src/sizing/unit_risk.rs` all delegate to it without throwaway `StructuredTrade` reconstruction.
  - **Spec Rules (`R4`, `R8`) & Acceptance Invariants:** PASS.
    - Single canonical vehicle table (`CANONICAL_VEHICLES`) in `cs-strategy/src/vehicle.rs` derives `CANONICAL_VEHICLE_IDS` at compile time and drives `lookup_canonical_vehicle`; new unit test pins all 26 IDs in unchanged order and verifies `VehicleSpec::parse` round-trip.
    - Single short-strangle margin owner (`MarginCalculator::short_strangle_margin`) in `cs-domain/src/accounting/margin.rs` with `short_straddle_margin` delegating to it, authoritative capital-figure docs in module header, and all 4 prior inline copies (`bpr/mod.rs` ×2, `structured_trade_impl.rs` ×2) replaced; parity test confirms settlement equals `RegTOptionEngine`.
    - `StructureKind::is_unbounded_when_short` matches all 9 variants exhaustively; `capital_required_per_contract` matches all 9 variants exhaustively and spells out `(None, _, _) | (_, None, _) | (_, _, None) => None` / `(None, _) | (_, None) => None` (zero `_ => None` fallthroughs); malformed short-straddle test verifies `None` capital.
  - **Guards & Tests:** PASS. All 4 new guard groups (5 checks) in `scripts/check_arch.sh` match the approved plan, use `prod_code_check` / `strip_comments_check` with zero false positives on test literals, and pass cleanly.
  - **Scope & Hygiene:** PASS. `HEAD` equals base commit `fa2573b`; all 34 modified files + `S04-plan.md` remain uncommitted; `docs/models/` untouched; `guard: ok` confirms zero new `#[ignore]`, `#[allow(..)]`, `todo!()`, `unimplemented!()`, or raised warning baselines; zero scope creep into S05/S06.
  - **Parity (`R8` — Numbers Move: No):** PASS. `fixtures/demo_golden.txt` SHA-256 unchanged (`2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`); independent `configs/reference.toml` re-run matches every post-S03 anchor metric in `STATUS.md` verbatim.
  - **Initiative Docs & Links:** PASS. `README.md`, `STATUS.md`, `AUDIT-one-definition.md`, `S04-single-structure-definition-and-margin-rules.md`, and `S04-plan.md` are consistent with `0` broken relative links.
- **Independent Verification Outputs:**
  - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`: exit `0` — `fmt` clean, `test_check_dependencies.py` `17` OK, `api-purity` `5` passed (`75` files clean), `check_arch.sh` all OK (incl. all 5 new S04 checks and `0` warnings across all `14` crates), workspace tests **`41` suites, `884` passed, `0` failed, `14` ignored** (ceiling `15`), `experimental-cli` **`106` passed** (`94+4+1+3+4`), `demo_smoke` **`3` passed**, `cs-domain` clippy `-D warnings` clean, `guard: ok`.
  - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked --workspace --all-targets --all-features`: exit `0` (`0` warnings).
  - `shasum -a 256 fixtures/demo_golden.txt`: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (unchanged).
  - `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`: exit `0`, exact match on every post-S03 anchor metric (`9/8/1`, Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe `-0.12`, Daily-Normalized Sharpe `-1.37`, Mean/Std Daily Return `-4.1027% / 47.4371%`, Avg Winner `$165.88 (62.67%)`, Avg Loser `$-149.24 (-84.68%)`, Profit Factor `1.11`, Return on basis `3.38%`, `premium`/`capital-required` `$1969.85` `8/8`).
- **Blocking Issues (if any):** None. *(Commit-message reminder per `CONSTRAINTS.md`: note that the 9 `trade_type()` / `instance_trade_type()` test assertions in `structured_trade.rs` and `structured_trade_impl.rs` were replaced with `structure_kind` assertions because `TradeType` was retired.)*
- **Provisional Review Notes Logged (if any):** [`s04-structured-trade-leg-validation-and-malformed-put-straddle.md`](../../../review/2026-12-28/s04-structured-trade-leg-validation-and-malformed-put-straddle.md) (out-of-scope observations on `StructuredTrade::new` leg-shape validation and malformed two-put short straddle capital).
