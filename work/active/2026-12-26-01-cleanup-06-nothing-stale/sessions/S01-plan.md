# S01 Plan: dead code, unused dependencies, stub commands, and vestigial abstractions

- **Session Card:** [`S01-dead-code-deps-and-stubs.md`](S01-dead-code-deps-and-stubs.md)
- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R1)
- **State:** Committed
- **Target Branch:** `refactor/nothing-stale`
- **Base Commit:** `960be7d`
- **Numbers Move:** None expected (pure removal of unused dependencies, dead/test-only public APIs, vestigial strategy wrappers, and unimplemented CLI stubs)
- **Planner:** Gemini Neon (Medium) — 2026-12-29
- **Implementer:** Claude Sonnet 5.6 — 2026-12-29
- **Validator:** Gemini Neon (Medium) — 2026-12-29

---

## Owner Decisions

### Locked Initiative Decisions Applying to S01

| ID | Topic | Decision |
|---|---|---|
| **D3** | `PRG-05` stub commands & `atm_iv --plot` | **A (Locked 2026-12-29):** Delete the 3 unimplemented TODO stub commands (`price`, `analyze`, `earnings`) and remove the unimplemented `--plot` flag from `atm_iv`. |

### Session Decisions (`D-S01-1`..`D-S01-4`) — Locked (Owner, 2026-12-29: `"signed off"`)

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| **D-S01-1** | `LAY-04`: `cs-backtest/Cargo.toml` → `tokio` (`:15`) | **A:** Remove `tokio` from `cs-backtest/Cargo.toml` now (zero callers in `cs-backtest/src/` or `tests/`; tests use `tokio-test`) so `LAY-04` and `clean-design` R11 hold cleanly after S01; re-add in S04 if `BatchRunner` uses `tokio::task::spawn_blocking`.<br>**B:** Keep `tokio` in `cs-backtest/Cargo.toml` as an explicit R11 exception anchored to S04 (`APP-15`). | **A** — keeps S01 R11-clean with zero unused deps across all 15 crates; re-adding 1 line in S04 is trivial. | **A (Approved — owner: `"signed off"`)** |
| **D-S01-2** | `PRC-14`: `SelectionModel`, `DeltaSpaceSelection`, `SelectionIVProvider` in `cs-analytics/src/selection_model.rs` | **A:** Delete `OpportunityAnalyzer::with_selection_model`, `SelectionModel`, `DeltaSpaceSelection` (documented in-code as "incorrect ... preserved for comparison"), and the single-impl `SelectionIVProvider` trait; keep concrete `StrikeSpaceSelection::get_iv_pair` + `SelectionIVPair` (used in production by `OpportunityAnalyzer` via `cs-strategy/src/selection/delta.rs`) and its tests.<br>**B:** Delete only `OpportunityAnalyzer::with_selection_model` and leave `SelectionModel` / `DeltaSpaceSelection` / `SelectionIVProvider` exported (leaves unused public API, breaching `clean-design` R11). | **A** — removes the dead "incorrect" comparison path and single-impl trait indirection (`clean-design` R2 + R11). | **A (Approved — owner: `"signed off"`)** |
| **D-S01-3** | `STR-12`: `OptionsStrategy` trait (`cs-strategy/src/strategy.rs:102`) | **A:** Delete `pub trait OptionsStrategy` (1 implementor: `ComposedStrategy`; 0 polymorphic callers; `name()`, `rules()`, `validate_structure()` have 0 callers); move `check_entry_metrics` onto `ComposedStrategy` as an inherent method (`matrix.rs:363` already holds `&ComposedStrategy`); update the 5 test callers of `strat.select_trade(&ctx, &selector)` to call `VehicleBuilder::build_trade(strat.vehicle(), &ctx, &selector)` directly. Keep `StrikeSelector` (already narrowed to 2 methods with 2 real production impls: `ATMStrategy` and `DeltaStrategy`).<br>**B:** Keep `OptionsStrategy` trait as-is (leaves single-impl vestigial trait and 3 dead trait methods). | **A** — completes `STR-12` cleanly without breaking any production caller. | **A (Approved — owner: `"signed off"`)** |
| **D-S01-4** | `DOM-12`: `EarningsOutcome` & `MoveDirection` (`cs-domain/src/value_objects.rs:509-676`) | **A:** Delete `EarningsOutcome` and `MoveDirection` alongside `EarningsSummaryStats` (verified 0 callers anywhere outside `cs-domain/src/value_objects.rs` and `cs-domain/src/lib.rs`; deleting them now avoids splitting dead types in S03).<br>**B:** Delete only `EarningsSummaryStats` and leave `EarningsOutcome` + `MoveDirection` in `value_objects.rs` (log as loose note). | **A** — `EarningsSummaryStats` was their only consumer; removing them avoids carrying dead code into S03's `value_objects.rs` split. | **A (Approved — owner: `"signed off"`)** |

---

## Finding Provenance & Phase 0 Discovery

Every symbol and manifest entry below was audited read-only across `cs-*`, `tools/`, `scripts/`, `notebooks/`, and `docs/` at `960be7d`.

### 1. `LAY-04` — Unused and Phantom Dependencies
- **Provenance:** [`01-workspace-layout-and-crate-architecture.md`](../../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md#L225-L240)
- **Verified live inventory:**
  - `Cargo.toml:54` — `tokio-stream = "0.1"` (0 workspace member users; transitive dep in `Cargo.lock` remains unaffected).
  - `Cargo.toml:80` — empty `# Parallelism` section comment.
  - `cs-cli/Cargo.toml:36` — `cs-pricing = { workspace = true }` (0 references in `cs-cli/src/` or `cs-cli/tests/`). Also remove `"cs-pricing"` from `ALLOWED_INTERNAL_DEPS["cs-cli"]` in `scripts/check_dependencies.py:61` (`cs-pricing` remains transitively allowed via `cs-position`, `cs-studies`, `cs-backtest`, so direct re-introduction will fail closed).
  - `cs-pricing/Cargo.toml:15` — `serde = { workspace = true }` (0 references in `cs-pricing/`).
  - `cs-strategy/Cargo.toml:14` — `thiserror = { workspace = true }` (0 references in `cs-strategy/`).
  - `cs-studies/Cargo.toml:15` — `tracing = { workspace = true }` (0 references in `cs-studies/`).
  - `cs-backtest/Cargo.toml:15` — `tokio = { workspace = true }` (0 references in `cs-backtest/src/` or `tests/`; tests use `tokio-test` from `[dev-dependencies]`; subject to **D-S01-1**).
- **Lockfile note:** Removing member dependencies updates `Cargo.lock` workspace package edges; run `cargo check --workspace` once to refresh `Cargo.lock` before running `CARGO_LOCKED=1` gates.

### 2. `DOM-12` + `one-definition` S01 Handoff — Unused / Test-Only Domain Types
- **Provenance:** [`02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md#L619-L622) + `one-definition` S01 handoff
- **Verified live inventory (all 0 production callers):**
  - `cs-domain/src/trading_costs/calculator.rs:76-85` — `pub trait ClonableCostCalculator` + blanket impl (already marked `#[allow(dead_code)]`; 0 callers).
  - `cs-domain/src/strike_selection/mod.rs:215-220` — `pub struct MultiLegStrikeSelection` (0 callers).
  - `cs-domain/src/value_objects.rs:679-784` — `pub struct EarningsSummaryStats` + `impl EarningsSummaryStats` (0 callers; re-exported at `cs-domain/src/lib.rs:42`).
  - `cs-domain/src/value_objects.rs:790-911` — `pub enum WingSelectionMode` (incl. `from_cli_arg`) and `pub struct IronButterflyConfig` (incl. `from_cli_arg`, `from_cli_arg_optional`) + unit tests at `value_objects.rs:1142-1234` (0 production callers; re-exported at `cs-domain/src/lib.rs:43,46`).
  - *(Subject to **D-S01-4**)* `cs-domain/src/value_objects.rs:509-676` — `pub enum MoveDirection` and `pub struct EarningsOutcome` (0 callers outside `value_objects.rs` and `lib.rs:42,44`).
- **Already resolved (confirmed absent):** `TradeOpportunity`, `TradeStructure`, `FailedTrade`, `StraddleTrade`, `SessionSchedule`, `capital_from_debit`.
- **Docs note:** `docs/architecture/canonical-domain-vocabulary.md:111` and `docs/adr/0001-bounded-contexts.md:19` mention `IronButterflyConfig` in prose; left to S06 (`PRG-03`/`LAY-16`).

### 3. `PRC-14` — Unused / Test-Only Public APIs in `cs-analytics` & `cs-pricing`
- **Provenance:** [`03-analytics-and-pricing.md`](../../../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md#L338-L357)
- **Verified live inventory (all 0 production callers, 0 callers in `cs-pricing/examples/` or `cs-app/examples/`):**
  - `cs-analytics/src/iv_surface.rs:126-134` — `IVSurface::get_iv_with_model` (0 callers; also remove unused `PricingIVProvider` import at `iv_surface.rs:5` if no longer referenced in `iv_surface.rs`).
  - `cs-analytics/src/iv_surface.rs:152-173` — `IVSurface::get_atm_term_structure` (1 unit test at `iv_surface.rs:369`, 0 production callers).
  - `cs-analytics/src/delta_surface.rs:226-235` — `DeltaVolSurface::forward_variance` (1 unit test at `delta_surface.rs:432`, 0 production callers).
  - `cs-analytics/src/opportunity.rs:81-84` — `OpportunityAnalyzer::with_selection_model` (0 callers).
  - `cs-analytics/src/opportunity.rs:152-171` — `OpportunityAnalyzer::find_best_opportunity` (1 unit test at `opportunity.rs:335`, 0 production callers).
  - *(Subject to **D-S01-2**)* `cs-analytics/src/selection_model.rs` — `SelectionModel`, `DeltaSpaceSelection`, `SelectionIVProvider` (0 callers outside `selection_model.rs` tests; `StrikeSpaceSelection` + `SelectionIVPair` ARE used in production by `OpportunityAnalyzer`).
  - `cs-analytics/src/svi.rs:72-111` — `SVIParams::{dw_dk, d2w_dk2, has_butterfly_arbitrage, atm_variance, atm_iv, k_to_strike, strike_to_k}` (0 production callers; `has_butterfly_arbitrage` is also mathematically wrong per `PRC-14`, and deleting it leaves `d2w_dk2` with only 1 unit test at `svi.rs:211`; `atm_iv` has 0 callers anywhere).
  - `cs-analytics/src/straddle.rs:228-265` — `StraddlePriceComputer::{expected_1day_move_from_iv, expected_move_from_iv, iv_from_straddle}` (unit tests at `straddle.rs:321-340`, 0 production callers).
  - `cs-analytics/src/greeks.rs:44-46` — `Greeks::spread` (1 unit test at `greeks.rs:196`, 0 production callers).
  - `cs-pricing/src/iv_validation.rs` & `cs-pricing/src/lib.rs:22`:
    - **Keep (used in production by `cs-pricing/src/iv_surface_builder.rs:11,224-225`):** `IVValidator::DEFAULT_MIN_IV`, `IVValidator::DEFAULT_MAX_IV`, `validate_iv_for_surface` (and `IVValidator::default()` / `is_valid()` used internally by `validate_iv_for_surface`).
    - **Remove (0 production callers):** `IVValidator::with_bounds` (`:23`), `IVValidator::filter_valid` (`:52`), `IVValidator::validate` (`:36`), `IVValidationError` (`:5`), and `validate_entry_iv` (`:69`), plus their re-exports in `cs-pricing/src/lib.rs:22` and their unit tests in `iv_validation.rs`.
- **Already resolved / active (confirmed keep):** `CompositePricing::iv_ratio` (active caller), `TradeExecutorFactory`, `calculate_spread_pnl_attribution`, `PnLAttribution`, `from_string`, `price_spread` (all already deleted).

### 4. `STR-12` — Vestigial Strategy Abstractions
- **Provenance:** [`04-strategy-and-position.md`](../../../review/2026-12-26/01-cleanup/04-strategy-and-position.md#L351-L357)
- **Verified live inventory:**
  - `cs-strategy/src/market_snapshot.rs:14` & `cs-strategy/src/lib.rs:14` — `pub type MarketSnapshot = PreparedData;` (0 callers in code; all callers use `PreparedData`). **Remove.**
  - `cs-strategy/src/strategy.rs:102-132` & `cs-strategy/src/lib.rs:18` — `pub trait OptionsStrategy` (1 implementor `ComposedStrategy` at `cs-strategy/src/vehicle.rs:1076`; 0 polymorphic callers; `name()`, `rules()`, `validate_structure()` have 0 callers; `check_entry_metrics` is called on concrete `&ComposedStrategy` at `cs-backtest/src/engine/matrix.rs:363`; `select_trade` has 5 test-only callers). **Remove per D-S01-3.**
  - `cs-strategy/src/selection/mod.rs:71-88` — `pub trait StrikeSelector`. **Honest discovery — KEEP:** already pared down from the wide trait in the Dec 26 review to 2 methods (`is_delta_selector`, `select_calendar_spread_for_expiries`) with 2 real production implementations (`ATMStrategy`, `DeltaStrategy`) dispatched polymorphically via `Box<dyn StrikeSelector>` in `cs-backtest/src/config/compose.rs:16,156`.
  - **Already resolved:** `execute_trade_lifecycle` and `StructuredTrade::trade_type()` are already gone.

### 5. `PRG-05` — Unimplemented CLI Stub Commands & `atm_iv --plot` (`D3 = A`)
- **Provenance:** [`06-program-library-examples-and-python.md`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L167-L172)
- **Verified live inventory:**
  - Delete files:
    - `cs-cli/src/commands/price.rs` (33L), `cs-cli/src/commands/analyze.rs` (33L), `cs-cli/src/commands/earnings.rs` (31L)
    - `cs-cli/src/args/price.rs`, `cs-cli/src/args/analyze.rs`, `cs-cli/src/args/earnings.rs`
  - Update wiring:
    - `cs-cli/src/commands/mod.rs` (remove `analyze`, `earnings`, `price` module decls & doc lines)
    - `cs-cli/src/args/mod.rs` (remove `analyze`, `earnings`, `price` module decls & `AnalyzeArgs`, `EarningsAnalysisArgs`, `PriceArgs` re-exports)
    - `cs-cli/src/cli.rs` (remove `Analyze`, `Price`, `EarningsAnalysis` enum variants & imports)
    - `cs-cli/src/lib.rs` (remove match arms & imports for `AnalyzeCommand`, `PriceCommand`, `EarningsAnalysisCommand`)
  - Remove `--plot` flag from `atm-iv`:
    - `cs-cli/src/args/atm_iv.rs:43,47-48` (remove `pub plot: bool` and `"and plots"` from `--output` doc comment)
    - `cs-cli/src/commands/atm_iv.rs:147-153,203-209` (remove both `if self.args.plot` `"not yet implemented"` blocks)
  - Update CLI tests:
    - `cs-cli/tests/canonical_help.rs` — update `experimental_help_labels_non_canonical_commands` (no longer expects `Analyze`, `Price`, `EarningsAnalysis`; asserts `atm-iv` and `pricing-study` remain labeled `[experimental]`, and asserts `price`, `analyze`, `earnings-analysis`, and `atm-iv --plot` are rejected by clap with non-zero exit code).
  - Note: `experimental-cli` feature remains active for the two real implemented commands (`atm-iv` and `pricing-study`), tested by `cs-cli/tests/config_layering.rs`.

---

## Design (`clean-design`)

1. **Modules (R3, R10):** No new modules are added. Six dead CLI files (`cs-cli/src/{commands,args}/{price,analyze,earnings}.rs`) are deleted. All modified modules (`cs-domain`, `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-cli`, `scripts/check_dependencies.py`, `scripts/check_arch.sh`) keep their existing single-sentence responsibilities and become smaller and cleaner.
2. **Boundaries and dependency direction (R3, R4):** Removing `cs-cli → cs-pricing` (and tightening `ALLOWED_INTERNAL_DEPS["cs-cli"]` in `scripts/check_dependencies.py`) narrows `cs-cli`'s direct dependency surface so `cs-cli` cannot depend directly on `cs-pricing`. Removing unused external dependencies (`serde` from `cs-pricing`, `thiserror` from `cs-strategy`, `tracing` from `cs-studies`, `tokio-stream` from workspace, and `tokio` from `cs-backtest` per D-S01-1) removes unused dependency edges without shifting any layer boundary.
3. **Interfaces (R5, R7, R8, R11):**
   - `ComposedStrategy::check_entry_metrics(&self, metrics: &EntryMetrics) -> Result<(), StrategyRejection>` becomes an inherent method on `ComposedStrategy` (production caller: `cs-backtest/src/engine/matrix.rs:363`).
   - `StrikeSpaceSelection::get_iv_pair(surface, delta, short_exp, long_exp) -> Option<SelectionIVPair>` becomes a concrete method (production caller: `OpportunityAnalyzer::find_opportunities` via `cs-strategy/src/selection/delta.rs:156`).
   - Every removed CLI subcommand (`price`, `analyze`, `earnings-analysis`) and flag (`atm-iv --plot`) is now rejected by `clap` before any work starts (R7).
   - Zero new public items, options, or abstractions are introduced (R11).
4. **Error handling (R6):** No runtime error paths change. Deleted CLI stub commands previously printed a message and exited `0` (silent no-op); after removal, `clap` rejects them with a non-zero exit code and unrecognized-subcommand/flag error.
5. **Reuse and removal (R1, R2, R9):** Searched the entire workspace (`cs-*`, `tools/`, `scripts/`, `notebooks/`, `docs/`) for every candidate symbol and dependency before scheduling removal. Removes duplicate/dead aliases (`MarketSnapshot`), single-impl vestigial traits (`OptionsStrategy`, `SelectionIVProvider` per D-S01-2/3), dead "incorrect" comparison code (`DeltaSpaceSelection`), dead domain VOs, dead analytics/pricing helpers, and dead CLI stubs. Keeps `StrikeSelector` (active 2-impl polymorphism) and `validate_iv_for_surface` / `IVValidator::DEFAULT_{MIN,MAX}_IV` (active production callers).
6. **Tests and checks (R12):**
   - **Red-phase tests:** Add CLI integration tests in `cs-cli/tests/canonical_help.rs` asserting that `cs price`, `cs analyze`, `cs earnings-analysis`, and `cs atm-iv --plot` fail with non-zero exit codes under `--features experimental-cli` (fail before removal because stubs exit 0 / `--plot` is accepted).
   - **Boundary guards:**
     - Tighten `ALLOWED_INTERNAL_DEPS["cs-cli"]` in `scripts/check_dependencies.py` (remove `"cs-pricing"`) so direct `cs-cli → cs-pricing` fails closed.
     - Add `vocab_check` / `strip_comments_check` entries in `scripts/check_arch.sh` preventing reintroduction of `pub type MarketSnapshot`, `pub trait OptionsStrategy`, `pub trait ClonableCostCalculator`, and `pub struct IronButterflyConfig`.
   - **Test deletions:** Unit tests that exclusively tested deleted dead functions/types will be deleted along with those functions/types; the commit message will explicitly list and justify these deletions per `CONSTRAINTS.md`.

---

## Implementation Plan (Logical Steps)

### Step 1 — `PRG-05`: Remove CLI Stub Commands & `atm_iv --plot` (`D3 = A`)
1. **Red phase:** In `cs-cli/tests/canonical_help.rs`, add tests under `#[cfg(feature = "experimental-cli")]` verifying:
   - `cs price --help`, `cs analyze --help`, `cs earnings-analysis --help` fail (non-zero exit, unrecognized subcommand).
   - `cs atm-iv --plot --help` (or `cs atm-iv --symbols AAPL --start 2024-01-02 --end 2024-01-03 --output /tmp/out --plot`) fails with unexpected argument `--plot`.
   - Run `cargo test -p cs-cli --features experimental-cli --test canonical_help` and record failure.
2. **Green phase:**
   - Delete `cs-cli/src/commands/{price,analyze,earnings}.rs` and `cs-cli/src/args/{price,analyze,earnings}.rs`.
   - Remove their module declarations, re-exports, `Commands` enum variants, and match arms in `cs-cli/src/commands/mod.rs`, `cs-cli/src/args/mod.rs`, `cs-cli/src/cli.rs`, and `cs-cli/src/lib.rs`.
   - Remove `pub plot: bool` from `cs-cli/src/args/atm_iv.rs` (update `--output` doc comment) and remove both `if self.args.plot` blocks in `cs-cli/src/commands/atm_iv.rs`.
   - Update `experimental_help_labels_non_canonical_commands` in `cs-cli/tests/canonical_help.rs` to assert `atm-iv` and `pricing-study` are labeled `[experimental]` and `analyze`/`price`/`earnings-analysis` are absent.
   - Verify `cargo test -p cs-cli --features experimental-cli` passes.

### Step 2 — `LAY-04`: Remove Unused Dependencies & Tighten Dependency Allow-List
1. **Red phase:** Remove `"cs-pricing"` from `ALLOWED_INTERNAL_DEPS["cs-cli"]` in `scripts/check_dependencies.py:61`, run `python3 scripts/check_dependencies.py`, and record the fail-closed violation (`cs-cli has disallowed direct internal dep cs-pricing`).
2. **Green phase:**
   - Remove unused deps from manifests:
     - `Cargo.toml`: delete `tokio-stream = "0.1"` (`:54`) and empty `# Parallelism` comment (`:80`).
     - `cs-cli/Cargo.toml`: delete `cs-pricing = { workspace = true }` (`:36`).
     - `cs-pricing/Cargo.toml`: delete `serde = { workspace = true }` (`:15`).
     - `cs-strategy/Cargo.toml`: delete `thiserror = { workspace = true }` (`:14`).
     - `cs-studies/Cargo.toml`: delete `tracing = { workspace = true }` (`:15`).
     - `cs-backtest/Cargo.toml`: delete `tokio = { workspace = true }` (`:15`) (`D-S01-1 = A`).
   - Run `cargo check --workspace` once to update `Cargo.lock`, then verify `python3 scripts/check_dependencies.py` and `python3 scripts/test_check_dependencies.py` pass.

### Step 3 — `DOM-12` (+ #4 S01 Handoff): Remove Unused Domain Types
1. **Red phase:** Add `vocab_check` guards in `scripts/check_arch.sh` for `pub trait ClonableCostCalculator` and `pub struct IronButterflyConfig` in `cs-domain/src/`, run `bash scripts/check_arch.sh`, and record failures.
2. **Green phase:**
   - `cs-domain/src/trading_costs/calculator.rs`: delete `ClonableCostCalculator` trait and blanket impl (`:70-85`).
   - `cs-domain/src/strike_selection/mod.rs`: delete `MultiLegStrikeSelection` (`:213-220`).
   - `cs-domain/src/value_objects.rs`: delete `MoveDirection` (`:509-534`), `EarningsOutcome` (`:541-676`), `EarningsSummaryStats` (`:679-784`), `WingSelectionMode` (`:790-854`), `IronButterflyConfig` (`:858-911`), and their unit tests (`:1142-1234` and any unit tests exclusively testing `MoveDirection`/`EarningsOutcome`) (`D-S01-4 = A`).
   - `cs-domain/src/lib.rs`: remove deleted re-exports (`EarningsOutcome`, `EarningsSummaryStats`, `IronButterflyConfig`, `MoveDirection`, `WingSelectionMode`).
   - Verify `cargo test -p cs-domain` and `cargo clippy -p cs-domain -- -D warnings` pass.

### Step 4 — `PRC-14`: Remove Unused `cs-analytics` & `cs-pricing` Public Functions
1. **Green phase (compile + test verified):**
   - `cs-analytics/src/iv_surface.rs`: delete `get_iv_with_model` (`:126-134`), `get_atm_term_structure` (`:152-173`), its unit test (`:369`), and unused `PricingIVProvider` import (`:5`).
   - `cs-analytics/src/delta_surface.rs`: delete `forward_variance` (`:226-235`) and its unit test (`:432`).
   - `cs-analytics/src/opportunity.rs`: delete `with_selection_model` (`:81-84`), `find_best_opportunity` (`:152-171`), and its unit test (`:335`); remove the `Box<dyn SelectionIVProvider>` field and call `StrikeSpaceSelection::get_iv_pair(...)` directly (`D-S01-2 = A`).
   - `cs-analytics/src/selection_model.rs` & `cs-analytics/src/lib.rs`: delete `SelectionModel`, `DeltaSpaceSelection`, and `SelectionIVProvider`, make `StrikeSpaceSelection::get_iv_pair` an inherent method, update `cs-analytics/src/lib.rs:43` re-exports, and remove unit tests that only tested `SelectionModel`/`DeltaSpaceSelection` while keeping all `StrikeSpaceSelection` tests (including the SVI vs Linear test) (`D-S01-2 = A`).
   - `cs-analytics/src/svi.rs`: delete `dw_dk`, `d2w_dk2`, `has_butterfly_arbitrage`, `atm_variance`, `atm_iv`, `k_to_strike`, `strike_to_k` (`:72-111`) and their unit tests (`:211,222,230-231`).
   - `cs-analytics/src/straddle.rs`: delete `expected_1day_move_from_iv`, `expected_move_from_iv`, `iv_from_straddle` (`:228-265`) and their unit tests (`:321-340`).
   - `cs-analytics/src/greeks.rs`: delete `Greeks::spread` (`:44-46`) and its unit test (`:196`).
   - `cs-pricing/src/iv_validation.rs` & `cs-pricing/src/lib.rs`: delete `IVValidationError`, `IVValidator::with_bounds`, `IVValidator::validate`, `IVValidator::filter_valid`, `validate_entry_iv`, their re-exports in `cs-pricing/src/lib.rs:22`, and their unit tests; keep `IVValidator::DEFAULT_MIN_IV`, `IVValidator::DEFAULT_MAX_IV`, `IVValidator::default()`, `IVValidator::is_valid()`, and `validate_iv_for_surface`.
   - Verify `cargo test -p cs-analytics -p cs-pricing` and `cargo run -p cs-pricing --example price_and_greeks` pass.

### Step 5 — `STR-12`: Remove Vestigial Strategy Alias & Single-Impl Trait
1. **Red phase:** Add `vocab_check` guards in `scripts/check_arch.sh` for `pub type MarketSnapshot` and `pub trait OptionsStrategy` in `cs-strategy/src/`, run `bash scripts/check_arch.sh`, and record failures.
2. **Green phase:**
   - `cs-strategy/src/market_snapshot.rs` & `cs-strategy/src/lib.rs`: delete `pub type MarketSnapshot = PreparedData;` and its re-export.
   - `cs-strategy/src/strategy.rs` & `cs-strategy/src/lib.rs`: delete `pub trait OptionsStrategy` (`:102-132`) and its re-export (keep `StrategyContext`, `EntryMetrics`, `StrategyRejection`) (`D-S01-3 = A`).
   - `cs-strategy/src/vehicle.rs`: move `pub fn check_entry_metrics(&self, metrics: &EntryMetrics) -> Result<(), StrategyRejection>` into `impl ComposedStrategy`, remove `impl OptionsStrategy for ComposedStrategy` (`:1076-1122`), and update test calls at `vehicle.rs:1983,2001` to `VehicleBuilder::build_trade(strat.vehicle(), &ctx, &selector)`.
   - Update imports and test calls in `cs-backtest/src/engine/matrix.rs:15`, `cs-backtest/src/engine/runner.rs:1,452,540,1128`, and `cs-backtest/tests/read_failures_stay_loud.rs:34,264` (remove `OptionsStrategy` imports; call `VehicleBuilder::build_trade(strat.vehicle(), &ctx, &selector)` directly in tests).
   - Verify `cargo test -p cs-strategy -p cs-backtest` and `bash scripts/check_arch.sh` pass.

---

## Strict Scope Boundaries & Non-Goals

Do **NOT** touch any of the following in S01:
- `StructuredTrade` leg-validation invariants, `Deserialize` validation, `PerShare`/`PerContract` newtypes, `OptionLeg::occ_ticker()`, `SpotPrice::to_f64()`, or `.unwrap_or(0.0)` conversion sites (**S02**).
- Splitting `cs-domain` god files (`hedging/mod.rs`, `value_objects.rs`, `entities/structured_trade.rs`) (**S03**).
- Splitting `cs-backtest/src/engine/` god files, implementing real `BatchRunner` concurrency, or decoupling hedging option ports (**S04**).
- Notebooks or stray root folders (`tasks/`, `plans/`, `research/`, `skills/`, `examples/configs/`) (**S05**).
- Repo documentation (`README.md`, `CONSTRAINTS.md`, `docs/execution_paths.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/adr/0002*`, `configs/README.md`) (**S06**).
- `StrikeSelector` (`ATMStrategy` / `DeltaStrategy`) or `experimental-cli` implemented commands (`atm-iv`, `pricing-study`).

---

## Verification & Parity Checklist

- [ ] **Targeted unit & integration tests:**
  - `cargo test -p cs-cli --features experimental-cli`
  - `cargo test -p cs-domain -p cs-analytics -p cs-pricing -p cs-strategy -p cs-studies -p cs-backtest`
  - `python3 scripts/test_check_dependencies.py`
- [ ] **Full gate (`CONSTRAINTS.md`):**
  - Refresh `Cargo.lock` once via `cargo check --workspace`, then run:
  - `CARGO_LOCKED=1 CHECK_BASE=960be7d bash scripts/check.sh full`
  - Includes: `cargo fmt --all -- --check`, `scripts/check_dependencies.py`, `scripts/check_public_api.sh`, `scripts/check_arch.sh`, `scripts/check_warning_budget.py`, `cargo clippy -p cs-domain -- -D warnings`, `cargo test --workspace --no-fail-fast`, `cs-cli --features experimental-cli`, 3 library examples, `demo_smoke`, and `scripts/check.sh guard`.
- [ ] **Reference runs (`CONSTRAINTS.md`, before & after; zero movement expected on every counted number):**
  1. **Demo:** `bash scripts/demo_command.sh` — `Results:` section must match `fixtures/demo_golden.txt` identically.
  2. **Reference config:** `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel` — `Results:` down to `Sample Trades` unchanged.
  3. **Attribution, sticky strike:** same command with `--pricing-model sticky-strike --attribution --output <tmp>` + `jq` totals unchanged.
  4. **Matrix, all default vehicles:** `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- matrix --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel` — `Matrix Results:` to end unchanged.
- [ ] **Ignored test baseline:** remains `<= 15` (0 `#[ignore]` tests in any deleted code).

---

## Implementation Report

- **Implementer model / session:** Claude Sonnet 5.6, Claude Code, 2026-12-29.
- **HEAD == Base Commit (`960be7d`) & all changes uncommitted:** yes. `HEAD` is `960be7d`; nothing is staged or committed.

### Red-phase failure outputs

- **Step 1** (`cargo test -p cs-cli --features experimental-cli --test canonical_help`): `0 passed; 3 failed` — `experimental_help_labels_non_canonical_commands`, `removed_atm_iv_plot_flag_is_rejected`, `removed_stub_commands_are_rejected`.
- **Step 2** (`python3 scripts/check_dependencies.py`): `FAIL [internal allow-list]: cs-cli has disallowed direct internal dep cs-pricing` (exit 1).
- **Step 3** (`bash scripts/check_arch.sh`): `FAIL [no ClonableCostCalculator in cs-domain]` (`calculator.rs:76`) and `FAIL [no IronButterflyConfig in cs-domain]` (`value_objects.rs:858`).
- **Step 4:** no red phase, as planned (pure removal, checked by compile and tests).
- **Step 5** (`bash scripts/check_arch.sh`): `FAIL [no MarketSnapshot alias in cs-strategy]` (`market_snapshot.rs:14`) and `FAIL [no OptionsStrategy trait in cs-strategy]` (`strategy.rs:102`).

### Files modified (by step; 43 files, +89 / -1427 lines before the docs)

1. **PRG-05:** deleted `cs-cli/src/{commands,args}/{price,analyze,earnings}.rs`; changed `cs-cli/src/{cli.rs,lib.rs,args/mod.rs,args/atm_iv.rs,commands/mod.rs,commands/atm_iv.rs}` and `cs-cli/tests/canonical_help.rs`.
2. **LAY-04:** `Cargo.toml`, `Cargo.lock`, `cs-{backtest,cli,pricing,strategy,studies}/Cargo.toml`, `scripts/check_dependencies.py`.
3. **DOM-12:** `cs-domain/src/{lib.rs,value_objects.rs,strike_selection/mod.rs,trading_costs/calculator.rs}`, `scripts/check_arch.sh`.
4. **PRC-14:** `cs-analytics/src/{lib,iv_surface,delta_surface,opportunity,selection_model,svi,straddle,greeks}.rs`, `cs-pricing/src/{lib,iv_validation}.rs`.
5. **STR-12:** `cs-strategy/src/{lib,market_snapshot,strategy,vehicle}.rs`, `cs-backtest/src/engine/{matrix,runner}.rs`, `cs-backtest/tests/read_failures_stay_loud.rs`, `scripts/check_arch.sh`.

### Tests removed (the commit message must list and justify them)

25 tests went with the code they tested: `test_delta_space_selection_same_delta`, `test_selection_model_default`, `test_selection_model_parse`, `test_selection_model_to_provider`, `test_delta_surface_forward_variance`, `test_expected_move_from_iv`, `test_iv_from_straddle`, `test_greeks_spread_helper`, `test_iv_surface_atm_term_structure`, `test_opportunity_analyzer_find_best`, `test_strike_log_moneyness_roundtrip`, `test_svi_no_butterfly_arbitrage`, `test_svi_second_derivative_positive`, `test_custom_bounds`, `test_filter_valid`, `test_validate_valid_iv`, `test_validate_invalid_iv`, the five `test_wing_selection_mode_*` and the three `test_iron_butterfly_config_*`.

Three tests kept their `StrikeSpaceSelection` half and were renamed: `delta_space_put_selection_reads_put_wing_iv` → `put_selection_reads_put_wing_iv`; `test_strike_space_selection_vs_delta_space` → `strike_space_selection_is_not_delta_space` (it now compares with the literal 0.28 that the delta-space result asserted); `test_selection_providers_return_none_on_empty_surface` → `test_selection_returns_none_on_empty_surface`.

One assertion removed: `composed.name()` in `composed_strategy_exposes_signal_and_vehicle`. The next-but-one line asserts the same value through `composed.vehicle().id`.

### Verification & parity

- `CARGO_LOCKED=1 CHECK_BASE=960be7d bash scripts/check.sh full` → exit 0. All architecture checks passed, `library_examples: ok`, `guard: ok`. Test lines sum to 995 passed, 0 failed, 14 ignored (this sum includes the repeated `experimental-cli` run).
- Ignored tests in source: 14 matching lines at `960be7d` and 14 now.
- `python3 scripts/test_check_dependencies.py` → 17 tests OK.
- `cargo run -p cs-pricing --example price_and_greeks` → runs.
- Reference runs, before and after on this machine:
  - **Demo:** identical; `Results:` onward also equals `fixtures/demo_golden.txt`.
  - **Reference config:** identical from `Results:` down to `Sample Trades` (Total P&L `$66.55`, Mean Return `-11.00%`).
  - **Attribution, sticky strike:** tables identical; `jq` totals identical.
  - **Matrix:** identical from `Matrix Results:` to the end.
- **Significant results:** none.
- **Checks not run:** none.

### Deviations / Out-of-Scope Observations

- **Deviation:** `PreEarnings` (`value_objects.rs`) was also removed. It was only the input struct of `EarningsOutcome::new` and lay inside the planned line range.
- **Deviation:** the plan said `OptionsStrategy::name()` had no callers; one unit test called it (see "Tests removed").
- **Small follow-ons:** `use crate::rules::RuleEvaluator` moved into the `vehicle.rs` test module, and unused imports were dropped in `iv_surface.rs` and `straddle.rs`.
- **For S06 (docs):** removed names are still mentioned in `CONSTRAINTS.md:20` (`analyze`, `price`, `earnings-analysis`), `docs/execution_paths.md:79`, `docs/architecture/bounded-context-map.md:36` (`MarketSnapshot`), `docs/architecture/canonical-domain-vocabulary.md:111` and `docs/adr/0001-bounded-contexts.md:19` (`IronButterflyConfig`).
- **Gate observation (not changed):** `bash scripts/check.sh guard` without `CHECK_BASE` compares with `origin/main`/`main` and fails on old lines. With `CHECK_BASE=960be7d` it passes. This repository has no pre-commit hook.

---

## Validation Report

- **Validator model / session:** Gemini Neon (Medium) — 2026-12-29
- **Verdict:** **PASS** (`Validated: PASS (awaiting owner commit approval)`)
- **HEAD == Base Commit (`960be7d`) & uncommitted:** Confirmed (`HEAD` = `960be7dac9e9a2d39b844900e736b804ac09523c`; 47 modified/deleted files + `S01-plan.md`, nothing staged or committed).

### Audit Checklist

- **Owner Decisions (`D3`, `D-S01-1`..`D-S01-4`):** PASS — all 5 locked decisions implemented faithfully:
  - `D3 = A`: Deleted `cs-cli/src/{commands,args}/{price,analyze,earnings}.rs`, unwired enum/dispatch, removed `atm-iv --plot`, added rejection tests in `cs-cli/tests/canonical_help.rs`.
  - `D-S01-1 = A`: Removed `tokio` from `cs-backtest/Cargo.toml` (plus root `tokio-stream` & `# Parallelism`, `cs-cli → cs-pricing`, `cs-pricing → serde`, `cs-strategy → thiserror`, `cs-studies → tracing`), refreshed `Cargo.lock`, and tightened `ALLOWED_INTERNAL_DEPS["cs-cli"]` in `scripts/check_dependencies.py`.
  - `D-S01-2 = A`: Deleted `OpportunityAnalyzer::with_selection_model`, `SelectionModel`, `DeltaSpaceSelection`, `SelectionIVProvider`; kept concrete `StrikeSpaceSelection::get_iv_pair` + `SelectionIVPair`.
  - `D-S01-3 = A`: Deleted `pub trait OptionsStrategy`, moved `check_entry_metrics` onto `ComposedStrategy` as an inherent `pub fn`, updated 5 test callers to `VehicleBuilder::build_trade(...)`, kept `StrikeSelector`.
  - `D-S01-4 = A`: Deleted `MoveDirection`, `EarningsOutcome`, `PreEarnings` (its sole input struct), `EarningsSummaryStats`, `WingSelectionMode`, `IronButterflyConfig` and their re-exports/tests.
- **Spec Rules (`SPEC-nothing-stale.md` R1) & Acceptance Invariants:** PASS — zero unused manifest deps, zero targeted dead/test-only public APIs remaining (`rg` confirmed zero leftover references across `cs-*`, `tools/`, `scripts/`), and stub commands/`--plot` rejected by `clap`.
- **Guards & Tests:** PASS — `scripts/check_dependencies.py` tightened (17/17 unit tests OK); 4 new `strip_comments_check` guards in `scripts/check_arch.sh:330-333` catch reintroduction without false-positiving on comments or test literals; zero new suppressions/skips/stubs (`guard: ok`; 14 ignored <= 15 ceiling). All 25 removed dead-code tests + 3 narrowed tests + 1 redundant assertion are documented in `## Implementation Report` for the commit message.
- **Scope:** PASS — zero scope creep; both minor deviations (`PreEarnings` removal and 1 redundant `composed.name()` assertion) are clean and justified.
- **Parity & Significant Results:** PASS — all 4 reference runs verified with zero movement; significant results: none.
- **Docs & Links:** PASS — `README.md`, `STATUS.md`, `AUDIT-nothing-stale.md`, `S01-dead-code-deps-and-stubs.md`, and `S01-plan.md` are consistent with 0 broken relative links.

### `clean-design` Checklist (R1–R12)

| Rule | Verdict | Evidence |
|---|---|---|
| **R1** | **yes** | No new concept introduced; `rg` across `cs-*`, `tools/`, `scripts/` confirms zero duplicate definitions of removed symbols; `StrikeSpaceSelection` (`cs-analytics/src/selection_model.rs:26`) and `ComposedStrategy::check_entry_metrics` (`cs-strategy/src/vehicle.rs:1077`) are sole owners. |
| **R2** | **yes** | Replaced paths deleted in full (`cs-cli/src/{commands,args}/{price,analyze,earnings}.rs`, `DeltaSpaceSelection`/`SelectionModel`/`SelectionIVProvider` in `cs-analytics/src/selection_model.rs`, `OptionsStrategy` in `cs-strategy/src/strategy.rs`, `MarketSnapshot` in `cs-strategy/src/market_snapshot.rs`, `--plot` in `cs-cli/src/{args,commands}/atm_iv.rs`). |
| **R3** | **yes** | Changed CLI files (`cs-cli/src/cli.rs`, `cs-cli/src/lib.rs`, `cs-cli/src/args/atm_iv.rs`, `cs-cli/src/commands/atm_iv.rs`) only parse, call, and print; direct `cs-cli → cs-pricing` dep removed (`cs-cli/Cargo.toml`). |
| **R4** | **yes** | Dependency surface narrowed inward (`scripts/check_dependencies.py:62` removes `cs-pricing` from `cs-cli`); `check_dependencies.py` passes 4/4 with zero violations. |
| **R5** | **n/a** | Pure deletion/narrowing; no new value types or constructors added. |
| **R6** | **yes** | Removed stub commands and `atm-iv --plot` previously printed a message and exited 0; `clap` now rejects them with non-zero exit and explicit error (`cs-cli/tests/canonical_help.rs:43-61`). |
| **R7** | **yes** | Dead commands (`price`, `analyze`, `earnings-analysis`) and `--plot` flag removed and rejected (`cs-cli/tests/canonical_help.rs:43-61`); remaining `[experimental]` commands (`atm-iv`, `pricing-study`) are real and tested. |
| **R8** | **n/a** | Single-impl traits (`OptionsStrategy`, `SelectionIVProvider`) were deleted; no multi-impl interface was added or changed. |
| **R9** | **yes** | `Commands` enum (`cs-cli/src/cli.rs`) and its exhaustive `match` (`cs-cli/src/lib.rs:36-50`) have no catch-all branch. |
| **R10** | **yes** | Every edited module has one single-sentence job: `cs-analytics/src/selection_model.rs` (compare IVs at one strike across two expirations), `cs-pricing/src/iv_validation.rs` (enforce surface IV bounds), `cs-strategy/src/market_snapshot.rs` (define `PreparedData`), `cs-strategy/src/strategy.rs` (define strategy context, entry metrics, and rejection types), `cs-cli/src/commands/atm_iv.rs` (run `atm-iv` command). |
| **R11** | **yes** | Zero new abstractions, options, or dependencies added; every retained changed public item has a production caller (`ComposedStrategy::check_entry_metrics` at `cs-backtest/src/engine/matrix.rs:363`, `StrikeSpaceSelection::get_iv_pair` at `cs-analytics/src/opportunity.rs:95`, `IVValidator::DEFAULT_{MIN,MAX}_IV` & `validate_iv_for_surface` at `cs-pricing/src/iv_surface_builder.rs:53,224-225`). |
| **R12** | **yes** | Red-phase failures recorded for Steps 1, 2, 3, and 5; new boundary guards (`scripts/check_dependencies.py:62`, `scripts/check_arch.sh:330-333`) fail closed and independently passed. |

### Independent Verification Outputs

- `CARGO_LOCKED=1 CHECK_BASE=960be7d bash scripts/check.sh full` → **exit 0** (34s):
  - `scripts/test_check_dependencies.py`: 17/17 OK
  - `tools/api-purity`: 5/5 OK; 73 domain files clean
  - `scripts/check_dependencies.py`: 4 passed, 0 failed
  - `scripts/check_arch.sh`: all checks OK (incl. all 4 new S01 `strip_comments_check` rules)
  - `workspace test totals: 43 suites, 877 passed, 0 failed, 14 ignored (ceiling 15)`
  - `cs-cli --features experimental-cli`: all suites passed (incl. `canonical_help`: 3 passed)
  - `library_examples: ok`
  - `guard: ok`
- **Reference runs (independent re-run):**
  - **Demo (`scripts/demo_command.sh`):** `Results:` matches `fixtures/demo_golden.txt` identically (`Total P&L $-99.00`, `Mean Return -6.45%`).
  - **Reference config:** `Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Total P&L $66.55`, `Mean Return -11.00%`, `Std Dev 93.70%`, `Sharpe -0.12` (matches Implementer's before/after).
  - **Attribution, sticky strike:** `Total P&L $60.82`, `Mean Return -11.27%`; `jq` totals: `total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`.
  - **Matrix (11 default vehicles):** `Opportunities: 99 | Executed: 91 | Dropped: 8` (`calendar-call` `$66.55`, `calendar-put` `$-23.91`, `calendar-straddle` `$1036.34`, etc.).
- **Blocking issues:** none.
- **Checks still not run:** none.
- **Provisional review notes logged:** none (out-of-scope stale doc mentions noted by Implementer are already assigned to S06).
