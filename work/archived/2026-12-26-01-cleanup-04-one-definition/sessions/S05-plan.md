# S05 Execution Plan: per-structure entry rules and single timing owner

- **Session Card:** [`S05-per-structure-entry-rules-and-single-timing-owner.md`](S05-per-structure-entry-rules-and-single-timing-owner.md)
- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (R5, R8)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **State:** Committed
- **Target Branch:** `refactor/one-definition` · **Base Commit:** `fb3e0a3` (`CHECK_BASE=0917d9c`)
- **Numbers Move:** Yes (`cs matrix` per-vehicle entry-cost floors move from calendar's `$0.05` default to each vehicle's `StructureKind` floor; `cs backtest` parity with post-S03 anchor and frozen `fixtures/demo_golden.txt` holds identically)
- **Planner:** Gemini Neon (Agent Session 1) · **Implementer:** Claude Sonnet 5.6 · **Validator:** Gemini Neon (Agent Session 3)
- **Pre-Existing Planning Doc Edits (Planner Session 1):** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (`D4`, `D5` approved), [`PROGRAM-review-remediation.md`](../../../specs/PROGRAM-review-remediation.md) (`DOM-07` deferred to #5), and [`work/review/2026-12-28/s05-deferred-dom07-interface-hygiene.md`](../../../review/2026-12-28/s05-deferred-dom07-interface-hygiene.md) (provisional handoff catalog). Not Implementer scope creep.

---

## Owner Decisions

> Recorded from the owner's reply of 2026-12-28: "validate with recommendations"

| ID | Question | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D4` | `DOM-07` (`SPEC-one-definition.md`): `TradeTiming` was already deleted in S01 (`e52f7a9`, `D-S01-1 = A`). Confirm deferring the remaining two `DOM-07` items (`OptionsDataRepository` trait splitting and `TradeResult` mutation cleanup) to Initiative #5 (`layers-hold`)? | **A:** Defer both to Initiative #5 (`layers-hold`) and anchor them in [`PROGRAM-review-remediation.md`](../../../specs/PROGRAM-review-remediation.md) (#5) and [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md).<br>**B:** Pull `OptionsDataRepository` splitting and `TradeResult` mutation cleanup into S05. | **A** (matches `SPEC-one-definition.md` `D4` and S05 card non-goals; both are layer/interface hygiene, not duplicate definitions) | **A** (owner, 2026-12-28) |
| `D5` | Entry-cost floors for structures with no dedicated `MinEntryCost` TOML key (`Strangle`, `Butterfly`, `Condor`, `IronCondor`, `Vertical`): how should `MinEntryCost::for_structure(&self, kind: StructureKind) -> Decimal` map them? | **A:** Exhaustive match with no `_`: `Calendar => calendar`, `CalendarStraddle => calendar_straddle`, `Straddle \| Strangle => straddle`, `IronButterfly \| Butterfly \| Condor \| IronCondor \| Vertical => iron_butterfly`. Add no new `MinEntryCost` TOML keys.<br>**B:** Add new TOML keys to `MinEntryCost` for each structure kind. | **A** (matches `SPEC-one-definition.md` `D5` and S05 card non-goal: no new `MinEntryCost` config keys) | **A** (owner, 2026-12-28) |
| `D-S05-1` | `ExecutionConfig` shape & spread presets: Phase 0 confirmed that across all four `ExecutionConfig::for_*` constructors, `max_leg_iv` is structure-independent (`config.max_leg_iv.or(config.max_entry_iv)`), `min_credit` is completely dead (set only in `for_iron_butterfly` and never read anywhere), and the **only** spread-dependent parameter is `min_entry_cost`. How should `ExecutionConfig` and `ExecutableTrade::validate_entry` change? | **A:** Replace `ExecutionConfig::min_entry_cost: Decimal` with `pub min_entry_cost: MinEntryCost`, delete dead `pub min_credit: Option<Decimal>`, replace the four `ExecutionConfig::for_*` constructors with a single structure-agnostic `ExecutionConfig::new(max_leg_iv: Option<f64>)` + `with_min_entry_cost(MinEntryCost)` (plus `MinEntryCost::uniform(Decimal)` for tests), retire `MinEntryCostExt::for_spread`, and change `ExecutableTrade::validate_entry(&self, pricing, config)` to take `&self` so `StructuredTrade::validate_entry` resolves `config.min_entry_cost.for_structure(self.structure_kind)` directly.<br>**B:** Keep `ExecutionConfig::min_entry_cost: Decimal` and rebuild a per-vehicle `ExecutionConfig` inside `matrix.rs` (retains spread-specific presets and duplicates config construction per vehicle). | **A** (eliminates `BacktestConfig::spread` coupling completely, deletes dead `min_credit`, and ensures every entry-validation call site — both `validate_structured_entry` and `execute_priced_trade` — resolves per-structure floors identically) | **A** (owner, 2026-12-28) |
| `D-S05-2` | Orphaned domain timing structs: Phase 0 confirmed that `EarningsTradeTiming` (`cs-domain/src/timing/earnings.rs`), `StraddleTradeTiming` (`cs-domain/src/timing/straddle.rs`), and `PostEarningsStraddleTiming` (`cs-domain/src/timing/post_earnings.rs`) have **zero callers anywhere in the workspace** outside `cs-strategy/src/timing.rs` (`TimingStrategy`). Delete them in S05 alongside `TimingStrategy`? | **A:** Delete `earnings.rs`, `straddle.rs`, and `post_earnings.rs` from `cs-domain/src/timing/` (keeping `trading_calendar.rs` and `TradingCalendar` intact) and guard all 4 retired timing types in `scripts/check_arch.sh` so `TradingPeriodSpec` is truly the sole timing definition in the workspace (R1 + R5).<br>**B:** Delete only `cs-strategy/src/timing.rs` (`TimingStrategy`) and leave the 3 orphaned `cs-domain/src/timing/*` structs for Initiative #6 (`nothing-stale`). | **A** (directly fulfills R1 and R5 without leaving three dead parallel timing implementations in `cs-domain`) | **A** (owner, 2026-12-28) |

---

## Finding Provenance & Phase 0 Discovery

### Provenance

| Finding | Source Review Report | Crates / Layers in S05 |
|---|---|---|
| `STR-07` (`build_execution_config` resolves `min_entry_cost` from `config.spread`, forcing calendar's `$0.05` floor onto all `cs matrix` vehicles; dead `SignalSpec.timing` / `TimingStrategy` alongside live `TradingPeriodSpec`) | [`work/review/2026-12-26/01-cleanup/04-strategy-and-position.md`](../../../review/2026-12-26/01-cleanup/04-strategy-and-position.md) | `cs-position` (`settlement/entry_checks.rs`, `settlement/types.rs`, `settlement/traits.rs`, `settlement/structured_trade_impl.rs`), `cs-backtest` (`config/entry_checks.rs`, `config/compose.rs`, `config/mod.rs`, `engine/runner.rs`, `engine/matrix.rs`, `engine/backtest_use_case.rs`), `cs-strategy` (`timing.rs`, `signal.rs`, `strategy.rs`, `vehicle.rs`, `lib.rs`), `cs-domain` (`timing/`), `cs-cli` (`commands/matrix.rs`) |
| `DOM-07` (`TradeTiming` already deleted in S01 `e52f7a9`; `OptionsDataRepository` splitting and `TradeResult` mutation cleanup deferred per `D4`) | [`work/review/2026-12-26/01-cleanup/02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md) | No code edits for `OptionsDataRepository` / `TradeResult` (deferred to Initiative #5 `layers-hold` per `D4`) |

### Exact Production Site & Caller Inventory

#### 1. Entry Validation & `ExecutionConfig` (`STR-07`, R5, D5)

- **Audit of `build_execution_config` and all `for_*` presets (settling S05 card risk #1):**
  - `cs-position/src/settlement/types.rs:84–166`:
    - `max_leg_iv: Option<f64>`: passed identically from `config.max_leg_iv.or(config.max_entry_iv)` across all four `for_*` constructors (`compose.rs:219–229`). **Not** spread-dependent.
    - `min_credit: Option<Decimal>` (`:94`): set to `Some(0.10)` only in `for_iron_butterfly` (`:146`) and `None` in the other three. **Zero readers anywhere in the workspace** (dead field).
    - `min_entry_cost: Decimal` (`:91`): the **sole** spread-dependent parameter in `ExecutionConfig`, initialized by `for_*` and immediately overwritten by `compose.rs:232` using `config.entry_checks.min_entry_cost.for_spread(config.spread)`.
    - All other fields (`trading_costs`, `hedge_config`, `margin_config`, `attribution_config`, `capture_daily_marks`) are identical across all four `for_*` presets.
  - Because `cs matrix` leaves `StrategyArgs::spread = None` (`cs-cli/src/args/matrix.rs:274`), `config.spread` defaults to `SpreadType::Calendar`, so every vehicle in `cs matrix` currently inherits `min_entry_cost.calendar` (`$0.05`) instead of its own `StructureKind` floor (`$0.50` for straddles/strangles/calendar-straddles, `$0.10` for iron-butterflies/butterflies/condors/iron-condors/verticals).
- **Production sites to change:**
  - `cs-position/src/settlement/entry_checks.rs`: add exhaustive `MinEntryCost::for_structure(&self, kind: StructureKind) -> Decimal`, `MinEntryCost::uniform(floor: Decimal) -> Self`, and `fmt::Display` for logging.
  - `cs-position/src/settlement/types.rs`: change `min_entry_cost: Decimal` → `min_entry_cost: MinEntryCost`; delete dead `min_credit`; replace `for_straddle` / `for_calendar_spread` / `for_iron_butterfly` / `for_calendar_straddle` with `ExecutionConfig::new(max_leg_iv: Option<f64>)` (and `Default`); update `with_min_entry_cost(mut self, min_entry_cost: MinEntryCost) -> Self`.
  - `cs-position/src/settlement/traits.rs:28–31`: change `ExecutableTrade::validate_entry(&self, pricing: &Self::Pricing, config: &ExecutionConfig) -> Result<(), ExecutionError>`.
  - `cs-position/src/settlement/structured_trade_impl.rs:42, 304–342`: call `trade.validate_entry(pricing, config)?` in `validate_structured_entry`; resolve `let min_cost = config.min_entry_cost.for_structure(self.structure_kind);` inside `StructuredTrade::validate_entry`.
  - `cs-backtest/src/config/entry_checks.rs`: delete `MinEntryCostExt` trait & impl (keep `pub use cs_position::settlement::{EntryChecks, MinEntryCost};` and update unit tests to test `MinEntryCost::for_structure` or keep serde tests).
  - `cs-backtest/src/config/mod.rs:21`: stop re-exporting `MinEntryCostExt`.
  - `cs-backtest/src/config/compose.rs:1, 218–235`: remove `MinEntryCostExt` and `match config.spread` from `build_execution_config`; use `ExecutionConfig::new(max_leg_iv).with_min_entry_cost(config.entry_checks.min_entry_cost.clone())`.
  - `cs-backtest/src/engine/runner.rs:406`: update `T::validate_entry(&entry_pricing, exec_config)` → `trade.validate_entry(&entry_pricing, exec_config)`.
  - `cs-backtest/src/engine/backtest_use_case.rs:665–672`: update entry-check info log to format `exec_config.min_entry_cost` via its `Display` impl (no single scalar `$` prefix).
- **Test-only callers of `ExecutionConfig::for_*` / `with_min_entry_cost(Decimal)` (5 files):**
  - `cs-position/src/settlement/structured_trade_impl.rs:622`
  - `cs-position/tests/position_mechanics.rs:199`
  - `cs-backtest/src/engine/runner.rs:730, 857, 896, 913, 979, 1082, 1173, 1289, 1334, 1404, 1646`
  - `cs-backtest/src/engine/matrix.rs:736, 865, 924, 994, 1079, 1135, 1313, 1491, 1594, 1709, 1794, 1864, 2061`
  - `cs-backtest/tests/read_failures_stay_loud.rs:112–113`
  - Doc comment update: `cs-domain/src/testing.rs:19` (references the four `for_*` methods).

#### 2. Single Timing Owner (`STR-07`, `DOM-07`, R5)

- **Audit of `cs-strategy/src/timing.rs` (settling S05 card risk #2):**
  - **Zero** runtime readers of `SignalSpec.timing`, `OptionsStrategy::timing()`, or any method on `TimingStrategy` exist anywhere in the workspace (`cs-*/src`, `cs-*/tests`, `cs-python/`, `scripts/`).
  - All runtime scheduling uses `BacktestDependencies::timing_spec: TradingPeriodSpec` (`cs-backtest/src/engine/backtest_use_case.rs:603, 613, 646`).
  - `TradeTiming` (`DOM-07`) is already deleted (`e52f7a9`) and guarded in `scripts/check_arch.sh:172`.
  - Removing `cs-strategy/src/timing.rs` leaves `EarningsTradeTiming`, `StraddleTradeTiming`, and `PostEarningsStraddleTiming` in `cs-domain/src/timing/` with **zero** callers anywhere in the workspace (only `TradingCalendar` in `cs-domain/src/timing/trading_calendar.rs` is live).
- **Production sites to change:**
  - Delete `cs-strategy/src/timing.rs`.
  - `cs-strategy/src/lib.rs:12, 21`: remove `pub mod timing;` and `pub use timing::TimingStrategy;`.
  - `cs-strategy/src/signal.rs`: remove `pub timing: TimingStrategy` field; update `SignalSpec::new(name: impl Into<String>, rules: RuleEvaluator) -> Self`.
  - `cs-strategy/src/strategy.rs:8, 111`: remove `use crate::timing::TimingStrategy;` and `fn timing(&self) -> &TimingStrategy;` from `OptionsStrategy`.
  - `cs-strategy/src/vehicle.rs:25, 1088–1090`: remove `use crate::timing::TimingStrategy;` and `ComposedStrategy::timing`.
  - `cs-backtest/src/config/compose.rs:10, 125–189`: remove `TimingStrategy` import and construction in `build_composed_strategy`; call `SignalSpec::new(signal_name, rules)`.
  - `cs-cli/src/commands/matrix.rs:10, 244–248`: remove `TimingStrategy` import and dummy `TimingStrategy::for_earnings(config.timing)`; call `SignalSpec::new(signal_name, RuleEvaluator::new(rules_cfg))`.
  - Delete `cs-domain/src/timing/earnings.rs`, `cs-domain/src/timing/straddle.rs`, `cs-domain/src/timing/post_earnings.rs`, and remove their module declarations / re-exports in `cs-domain/src/timing/mod.rs` (keeping `trading_calendar` and `TradingCalendar`).
- **Test-only callers of `SignalSpec::new` / `TimingStrategy` (4 files):**
  - `cs-strategy/src/vehicle.rs:1934–1936, 1969–1971, 2119–2121`
  - `cs-backtest/src/engine/runner.rs:452, 547–549, 1117–1119`
  - `cs-backtest/src/engine/matrix.rs:462` and 18 `SignalSpec::new(...)` calls (`:662–2118`)
  - `cs-backtest/tests/read_failures_stay_loud.rs:34, 121–123`
  - Doc comment cleanup: `cs-position/src/hedging/engine.rs:32` (example comment referencing `self.timing()`).

---

## Implementation Plan (Logical Steps)

> Execute all steps uncommitted on `refactor/one-definition`. Do **not** commit between steps.
> Before editing any code, capture the **before** `cs matrix` reference-window baseline (see Verification & Parity Checklist) so the exact before/after delta can be recorded in `STATUS.md`.

### Step 1 — Architecture Guards (`scripts/check_arch.sh`) [Red Phase First]

Add S05 architecture guards to `scripts/check_arch.sh` and run `bash scripts/check_arch.sh` to verify **all new guards FAIL** before code edits:
1. `strip_comments_check "no TimingStrategy in cs-strategy" '\bTimingStrategy\b' cs-strategy/src/`
2. `prod_code_check "no TimingStrategy across workspace" '\bTimingStrategy\b'`
3. `strip_comments_check "no legacy domain timing structs in cs-domain" '\b(EarningsTradeTiming|StraddleTradeTiming|PostEarningsStraddleTiming)\b' cs-domain/src/`
4. `prod_code_check "no spread-specific ExecutionConfig presets" 'ExecutionConfig::for_(straddle|calendar_spread|iron_butterfly|calendar_straddle)\b'`
5. `prod_code_check "no SpreadType dispatch in entry checks" '\bMinEntryCostExt\b|\.for_spread\(' cs-backtest/src/config/`
6. `prod_code_check "no dead min_credit field on ExecutionConfig" '\bmin_credit\b' cs-position/src/settlement/`

### Step 2 — Red-Phase Behavior Tests (`STR-07`, R5)

Before changing production logic, add failing tests:
1. In `cs-position/src/settlement/entry_checks.rs`: unit test verifying `MinEntryCost::for_structure` maps all 9 `StructureKind` variants per `D5` (`Calendar` → `calendar`, `CalendarStraddle` → `calendar_straddle`, `Straddle`/`Strangle` → `straddle`, `IronButterfly`/`Butterfly`/`Condor`/`IronCondor`/`Vertical` → `iron_butterfly`).
2. In `cs-position/src/settlement/structured_trade_impl.rs`: unit test verifying `validate_structured_entry` drops a `Calendar` trade when `min_entry_cost.calendar` exceeds its net cost while accepting a `Straddle` trade under the same `ExecutionConfig` when `min_entry_cost.straddle = 0`.
3. In `cs-backtest/src/engine/matrix.rs`: mixed-vehicle matrix test with a high `calendar` floor (e.g., `$100.00`) and zero `straddle` floor (`$0.00`) verifying only calendar vehicles are dropped (`ENTRY_VALIDATION_FAILED`) while straddle vehicles execute cleanly.

Record exact red-phase failure output in `## Implementation Report`.

### Step 3 — Per-Structure Entry Validation & `ExecutionConfig` Cleanup (`STR-07`, R5, D5, D-S05-1)

1. **`cs-position/src/settlement/entry_checks.rs`:**
   - Import `cs_domain::StructureKind` and `std::fmt`.
   - Implement `MinEntryCost::for_structure(&self, kind: StructureKind) -> Decimal` with exhaustive match (no `_`) per `D5`.
   - Implement `MinEntryCost::uniform(floor: Decimal) -> Self` (sets all 4 fields to `floor`).
   - Implement `fmt::Display for MinEntryCost` (e.g., `calendar=$0.05, calendar_straddle=$0.50, straddle=$0.50, iron_butterfly=$0.10`).
2. **`cs-position/src/settlement/types.rs`:**
   - Change `ExecutionConfig::min_entry_cost` from `Decimal` to `MinEntryCost`.
   - Delete dead `ExecutionConfig::min_credit`.
   - Replace `for_straddle`, `for_calendar_spread`, `for_iron_butterfly`, `for_calendar_straddle` with `ExecutionConfig::new(max_leg_iv: Option<f64>) -> Self` (using `MinEntryCost::default()`) and `impl Default for ExecutionConfig`.
   - Update `with_min_entry_cost(mut self, min_entry_cost: MinEntryCost) -> Self`.
3. **`cs-position/src/settlement/traits.rs` & `cs-position/src/settlement/structured_trade_impl.rs`:**
   - Change `ExecutableTrade::validate_entry(&self, pricing: &Self::Pricing, config: &ExecutionConfig) -> Result<(), ExecutionError>`.
   - In `validate_structured_entry`, call `trade.validate_entry(pricing, config)?`.
   - In `StructuredTrade::validate_entry`, resolve `let min_cost = config.min_entry_cost.for_structure(self.structure_kind);` and check `pricing.net_cost.abs() < min_cost` (include `self.structure_kind` in the error message for clarity).
4. **`cs-backtest/src/config/{entry_checks.rs, mod.rs, compose.rs}`:**
   - Delete `MinEntryCostExt` from `cs-backtest/src/config/entry_checks.rs` and remove its re-export from `cs-backtest/src/config/mod.rs`.
   - Update `build_execution_config` in `cs-backtest/src/config/compose.rs` to construct `ExecutionConfig::new(max_leg_iv).with_min_entry_cost(config.entry_checks.min_entry_cost.clone())` with zero `match config.spread`.
5. **`cs-backtest/src/engine/{runner.rs, backtest_use_case.rs}`:**
   - Update `runner.rs:406` to `trade.validate_entry(&entry_pricing, exec_config)`.
   - Update `backtest_use_case.rs:665–672` log line to format `exec_config.min_entry_cost` cleanly.
6. **Update test callers** across `cs-position` and `cs-backtest` (`ExecutionConfig::new(...)`, `MinEntryCost::uniform(...)`) and the stale doc comment in `cs-domain/src/testing.rs:19`.

### Step 4 — Retire `SignalSpec.timing` & `TimingStrategy` (Single Timing Owner) (`STR-07`, R5, D-S05-2)

1. Delete `cs-strategy/src/timing.rs` and remove `pub mod timing;` / `pub use timing::TimingStrategy;` from `cs-strategy/src/lib.rs`.
2. In `cs-strategy/src/signal.rs`, delete `pub timing: TimingStrategy` and change `SignalSpec::new(name: impl Into<String>, rules: RuleEvaluator) -> Self`.
3. In `cs-strategy/src/strategy.rs` and `cs-strategy/src/vehicle.rs`, remove `OptionsStrategy::timing` and `ComposedStrategy::timing`.
4. In `cs-backtest/src/config/compose.rs` (`build_composed_strategy`) and `cs-cli/src/commands/matrix.rs`, remove all `TimingStrategy` imports/constructions and pass `(name, rules)` to `SignalSpec::new`.
5. Delete `cs-domain/src/timing/{earnings.rs, straddle.rs, post_earnings.rs}` and remove their declarations/re-exports in `cs-domain/src/timing/mod.rs` (keep `trading_calendar` / `TradingCalendar`).
6. Update test callers of `SignalSpec::new` in `cs-strategy/src/vehicle.rs`, `cs-backtest/src/engine/{runner.rs, matrix.rs}`, and `cs-backtest/tests/read_failures_stay_loud.rs`.

### Step 5 — Update Initiative Docs (Uncommitted)

Update `S05-per-structure-entry-rules-and-single-timing-owner.md`, `STATUS.md` (including exact before/after `cs matrix` reference-window table + root cause + `cs backtest` parity confirmation), `audits/AUDIT-one-definition.md`, `README.md`, and `## Implementation Report` below; flip `- **State:**` to `Implemented (uncommitted, awaiting validation)`.

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT** split `OptionsDataRepository` or clean up `TradeResult` mutation methods (`DOM-07` — deferred to Initiative #5 `layers-hold` per `D4`).
- **Do NOT** add new TOML keys to `MinEntryCost` (per `D5`).
- **Do NOT** change `BacktestConfig::timing_spec` behavior or `TradingPeriodSpec` scheduling logic.
- **Do NOT** touch attribution `PricingModel` (`STR-08`) or `Strike`/`TimingConfig` serde validation (`DOM-04`) — those belong to S06.
- **Do NOT** alter `fixtures/demo_golden.txt` or `configs/reference.toml`.
- **Do NOT** weaken `CONSTRAINTS.md`, `scripts/warning_baseline.json`, or introduce `#[ignore]` / `#[allow(..)]` / `todo!()`.

---

## Verification & Parity Checklist

1. **Before-change `cs matrix` reference-window baseline** (captured before code edits on `fb3e0a3`):
   - Run `cs matrix` on the reference window (`2025-07-21..2025-07-25`, same 10 symbols as `configs/reference.toml` baseline, `--conf configs/reference.toml`, `--no-parallel`) and record per-vehicle trade counts, drops (`ENTRY_VALIDATION_FAILED`), and P&L.
2. **Targeted tests:**
   - `cargo test -p cs-domain --locked`
   - `cargo test -p cs-strategy --locked`
   - `cargo test -p cs-position --locked`
   - `cargo test -p cs-backtest --locked`
   - `cargo test -p cs-cli --locked`
3. **Full gate suite:**
   - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full` (exit 0; zero warnings across all 14 crates; `guard: ok`; `check_arch.sh` green; `demo_smoke` green).
4. **Parity & moving-number verification (R8):**
   - `shasum -a 256 fixtures/demo_golden.txt` matches `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`.
   - `cs backtest` on `configs/reference.toml` (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`) matches every post-S03 anchor metric in `STATUS.md` identically.
   - `cs matrix` on the same reference window after S05 changes: record exact before/after per-vehicle deltas and root cause in `STATUS.md`.

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Agent Session 2)
- **Git check:** `HEAD` == `fb3e0a3`, all changes uncommitted (`yes`)
- **Red-phase failure outputs:**
  - `bash scripts/check_arch.sh`, guards added and no code change: all 6 new guards `FAIL` (`no TimingStrategy in cs-strategy`, `no TimingStrategy across workspace`, `no legacy domain timing structs in cs-domain`, `no spread-specific ExecutionConfig presets`, `no SpreadType dispatch in entry checks`, `no dead min_credit field on ExecutionConfig`). That direct run also reported `cs-python: cargo check failed`, because it lacked the `PYO3_PYTHON` setting that `check.sh` adds; it passes under `check.sh`.
  - `cargo test -p cs-position --lib settlement`: compile errors (`cannot find type StructureKind`, `cannot find struct ... MinEntryCost`).
  - `cargo test -p cs-backtest --lib matrix`: `E0599 no associated function new found for struct ExecutionConfig`, `E0061 this function takes 3 arguments but 2 arguments were supplied`.
  - The red phase for the three behaviour tests is a compile failure, not a failed assertion, because they use the new API. The behaviour change itself is shown by the before/after `cs matrix` run.
- **Files modified (by step):**
  - Step 1: `scripts/check_arch.sh`.
  - Step 2 (tests): `cs-position/src/settlement/{entry_checks.rs, structured_trade_impl.rs}`, `cs-backtest/src/engine/matrix.rs`.
  - Step 3: `cs-position/src/settlement/{entry_checks.rs, types.rs, traits.rs, structured_trade_impl.rs}`, `cs-position/tests/position_mechanics.rs`, `cs-backtest/src/config/{entry_checks.rs, mod.rs, compose.rs}`, `cs-backtest/src/engine/{runner.rs, backtest_use_case.rs, matrix.rs}`, `cs-backtest/tests/read_failures_stay_loud.rs`, `cs-domain/src/testing.rs`.
  - Step 4: deleted `cs-strategy/src/timing.rs` and `cs-domain/src/timing/{earnings.rs, straddle.rs, post_earnings.rs}`; edited `cs-strategy/src/{lib.rs, signal.rs, strategy.rs, vehicle.rs}`, `cs-domain/src/timing/mod.rs`, `cs-cli/src/commands/matrix.rs`, `cs-position/src/hedging/engine.rs` (two stale doc-comment lines).
  - Step 5: `STATUS.md`, `README.md`, the session card, the audit, this file.
- **Verification & parity outputs:**
  - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`: exit 0; 50 test suites, 982 passed, 0 failed, 14 ignored; `All architecture checks passed`; `guard: ok`. The log shows linker `__eh_frame` notices on macOS.
  - `fixtures/demo_golden.txt` SHA-256 `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (unchanged).
  - `cs backtest` reference run: 9 / 8 / 1, win rate 50.00%, total P&L $66.55, mean return -11.00%, Sharpe -0.12, daily-normalized Sharpe -1.37, profit factor 1.11, basis $1969.85. All match the anchor.
  - `cs matrix` before/after: recorded in [`STATUS.md`](../STATUS.md).
- **Deviations / Out-of-Scope Observations:**
  - `impl Default for ExecutionConfig` (Step 3.2) was not added: nothing calls it, and `ExecutionConfig::new(None)` says the same.
  - `make_custom_strike_use_case` in the `matrix.rs` tests lost its now-unused `timing` parameter.
  - `cargo fmt` also reflowed a few lines touched by these edits.

---

## Validation Report

- **Validator:** Gemini Neon (Agent Session 3, 2026-12-28)
- **Verdict:** **PASS**
- **Audit checklist:**
  - **Owner Decisions (`D4`, `D5`, `D-S05-1`, `D-S05-2`):** PASS. `D4 = A` honored (`OptionsDataRepository` and `TradeResult` untouched; anchored in `PROGRAM-review-remediation.md`, `SPEC-one-definition.md`, and `work/review/2026-12-28/s05-deferred-dom07-interface-hygiene.md`); `D5 = A` honored (exhaustive `MinEntryCost::for_structure` with zero `_` and no new TOML keys); `D-S05-1 = A` honored (`ExecutionConfig::min_entry_cost: MinEntryCost`, dead `min_credit` deleted, single `ExecutionConfig::new`, `MinEntryCostExt` retired, `ExecutableTrade::validate_entry(&self, ...)` resolves per-trade floor; omitting unused `impl Default for ExecutionConfig` is a clean minor deviation); `D-S05-2 = A` honored (`cs-strategy/src/timing.rs` and `cs-domain/src/timing/{earnings,straddle,post_earnings}.rs` deleted while keeping `TradingCalendar`).
  - **Spec Rules (`R5`, `R8`):** PASS. Every entry validation path (`validate_structured_entry` and `execute_priced_trade` in `runner.rs`) resolves `min_entry_cost` from `self.structure_kind`, with zero `BacktestConfig::spread` dispatch in `build_execution_config`. `SignalSpec.timing`, `OptionsStrategy::timing`, `TimingStrategy`, and the three orphaned domain timing structs are gone; `TradingPeriodSpec` is the sole timing owner.
  - **Guards & Tests:** PASS. All 6 new `scripts/check_arch.sh` guards are in place, scoped cleanly, and pass; zero remaining workspace references to any retired symbol outside `scripts/check_arch.sh`. All 3 new behavior tests (`every_structure_resolves_to_its_floor`, `one_config_applies_each_structures_own_floor`, `vehicle_matrix_applies_each_structures_own_entry_floor`) verify the acceptance invariants directly.
  - **Scope & Hygiene:** PASS. `HEAD` == `fb3e0a344f194a3e50639d54cf1ba6aea95b3ece`, all changes uncommitted; zero scope creep, zero new `#[allow]` / `#[ignore]` / `todo!()`, zero warnings across all 14 crates, `guard: ok`.
  - **Parity & `cs matrix` Delta Documentation:** PASS. `fixtures/demo_golden.txt` SHA-256 unchanged (`2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`). Independent re-run of `cs backtest` matches every post-S03 anchor metric identically; independent re-run of `cs matrix` matches every "after" metric in `STATUS.md` verbatim (`99` opportunities, `91` executed, `8` dropped; `strangle-long`, `strangle-short`, `calendar-straddle` exact matches).
  - **Docs & Links:** PASS. `STATUS.md`, `README.md`, `S05` session card, `AUDIT-one-definition.md`, `SPEC-one-definition.md`, `PROGRAM-review-remediation.md`, `S05-plan.md`, and `s05-deferred-dom07-interface-hygiene.md` are consistent with `0` broken relative links across all 8 files.
- **Independent verification outputs:**
  - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`: exit `0`; `41` workspace suites (`868` passed, `0` failed, `14` ignored, ceiling `15`), `106` `experimental-cli` tests passed, `3` `demo_smoke` tests passed, `5` `api-purity` tests passed, `17` `test_check_dependencies.py` tests passed; `All architecture checks passed`; `0` warnings across all `14` crates; `guard: ok`.
  - `shasum -a 256 fixtures/demo_golden.txt`: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (unchanged).
  - `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`: exit `0`; `9/8/1`, Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe `-0.12`, Avg Winner `$165.88 (62.67%)`, Avg Loser `$-149.24 (-84.68%)` — exact match with post-S03 anchor.
  - `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- matrix --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`: exit `0`; `99` opportunities, `91` executed, `8` dropped (`strangle-long`: `8 | 50.0% | $-1268.29 | $-158.53 | 33.53%`; `strangle-short`: `8 | 50.0% | $1268.29 | $158.53 | -2.52%`; `calendar-straddle`: `7 | 71.4% | $1036.34 | $148.04 | 9.49%`) — exact match with `STATUS.md`.
- **Blocking issues (if NEEDS FIXES):** None.
- **Provisional review notes logged:** None new (`work/review/2026-12-28/s05-deferred-dom07-interface-hygiene.md` from Planner Session 1 verified with zero broken links).
