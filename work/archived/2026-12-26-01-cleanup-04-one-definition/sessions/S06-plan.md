# S06 Execution Plan: attribution pricing model and load invariants

- **Session Card:** [`S06-attribution-pricing-model-and-load-invariants.md`](S06-attribution-pricing-model-and-load-invariants.md)
- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (R6, R7, R8)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **State:** Committed
- **Target Branch:** `refactor/one-definition` · **Base Commit:** `8706874` (`CHECK_BASE=0917d9c`)
- **Numbers Move:** Yes (`D3` — daily P&L attribution on runs with `--attribution` enabled and a non-`StickyMoneyness` `PricingModel` such as `StickyStrike` or `StickyDelta`; default `configs/reference.toml` and `fixtures/demo_golden.txt` have attribution off and remain byte-identical)
- **Planner:** Gemini Neon (Agent Session 1) · **Implementer:** Claude Sonnet 5.6 (Claude Code) · **Validator:** Gemini Neon (Agent Session 3)
- **Pre-Existing Planning Doc Edits (Planner Session 1):** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (`D3` approved). Not Implementer scope creep.

---

## Owner Decisions

> Recorded from the owner's reply of 2026-12-28: "sign off"

| ID | Question | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D3` | `SPEC-one-definition.md`: Attribution currently hard-codes `PricingModel::StickyMoneyness` in `SnapshotValuator::resolve` (`cs-position/src/attribution/valuation.rs:81`) regardless of the run's configured `PricingModel`. Follow the run's `PricingModel`? | **A:** Yes — propagate `pricer.inner().pricing_model()` into `attach_position_attribution` → `compute_position_attribution` → `SnapshotValuator::resolve` so `CurrentMarketIV` attribution evaluates snapshots with the run's configured `PricingModel`. Attribution numbers move on non-`StickyMoneyness` runs.<br>**B:** Keep `StickyMoneyness` hard-coded in attribution. | **A** (matches `SPEC-one-definition.md` `D3` and R6) | **A** (owner, 2026-12-28) |
| `D-S06-1` | Load-time `TimingConfig` deserialization (`cs-cli` DTO): Phase 0 confirmed `cs-domain/src/value_objects.rs:69` (`cs_domain::TimingConfig`) and `cs-cli/src/config/app.rs:81` (`cs_cli::config::app::TimingConfig`, the TOML `[timing]` DTO) are two separate structs, both deriving `Deserialize` unchecked today (`cs-cli` only validates later inside `AppConfig::to_backtest_config`). Validate both on deserialization? | **A:** Validate both `cs_domain::TimingConfig` and `cs_cli::config::app::TimingConfig` on deserialization via `#[serde(try_from = "...")]` delegating to `cs_domain::TimingConfig::validate()`, preserving exact wire keys, `#[serde(default, deny_unknown_fields)]` on the CLI DTO, and existing `to_backtest_config()` validation for programmatic mutations.<br>**B:** Validate only `cs_domain::TimingConfig` on deserialization and leave `cs_cli::config::app::TimingConfig` validated only in `to_backtest_config()`. | **A** (ensures both direct domain JSON/TOML loads and CLI TOML `[timing]` loads fail immediately on invalid hours/minutes, naming the offending field) | **A** (owner, 2026-12-28) |
| `D-S06-2` | Dedicated no-legs error variant (`DOM-04`, R7): `StructuredTrade::new` (`cs-domain/src/entities/structured_trade.rs:233`) currently returns `ValidationError::InvalidOptionType("StructuredTrade requires at least one leg".to_string())`. Which variant name to add to `cs_domain::ValidationError`? | **A:** Add unit variant `ValidationError::NoLegs` with `#[error("StructuredTrade requires at least one leg")]`.<br>**B:** Add unit variant `ValidationError::EmptyLegs` with `#[error("StructuredTrade requires at least one leg")]`. | **A** (`NoLegs` directly matches the spec/card wording; zero exhaustive matches on `cs_domain::ValidationError` exist outside `cs-domain`) | **A** (owner, 2026-12-28) |

---

## Finding Provenance & Phase 0 Discovery

### Provenance

| Finding | Source Review Report | Crates / Layers in S06 |
|---|---|---|
| `STR-08` (rate literals closed in S02 `4aabfdf`; attribution still hard-codes `PricingModel::StickyMoneyness` in `SnapshotValuator::resolve`) | [`work/review/2026-12-26/01-cleanup/04-strategy-and-position.md`](../../../review/2026-12-26/01-cleanup/04-strategy-and-position.md) | `cs-position` (`attribution/valuation.rs`, `attribution/mod.rs`, `attribution/snapshot_collector.rs`, `tests/position_mechanics.rs`), `cs-backtest` (`engine/enrichment.rs`) |
| `DOM-04` (`Strike` and `TimingConfig` derive `Deserialize` unchecked; `StructuredTrade::new` reports empty legs as `ValidationError::InvalidOptionType`) | [`work/review/2026-12-26/01-cleanup/02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md) | `cs-domain` (`value_objects.rs`, `entities/structured_trade.rs`), `cs-cli` (`config/app.rs` per `D-S06-1`) |

### Exact Production Site & Caller Inventory

#### 1. Attribution `PricingModel` Propagation (`STR-08`, R6, D3)

- **Verified live defect:**
  - `cs-position/src/attribution/valuation.rs:22-27`: `SnapshotValuator::CurrentMarketIV` already stores `pricing_model: PricingModel` and evaluates with `pricing_model.to_provider()` at line 137.
  - `cs-position/src/attribution/valuation.rs:43-82`: `SnapshotValuator::resolve` does not accept `pricing_model: PricingModel` and hard-codes `pricing_model: PricingModel::StickyMoneyness` at line 81.
  - `cs-position/src/attribution/mod.rs:47-76`: `compute_position_attribution` does not accept `pricing_model: PricingModel` and calls `SnapshotValuator::resolve(...)` without it.
  - `cs-backtest/src/engine/enrichment.rs:215-249`: `attach_post_trade_enrichments` already receives `pricer: &CompositePricer` (whose `pricer.inner().pricing_model()` holds the run's configured `PricingModel` from `BacktestUseCase` at `cs-backtest/src/engine/backtest_use_case.rs:563`), but calls `attach_position_attribution(...)` without passing it.
  - `cs-backtest/src/engine/enrichment.rs:75-110`: `attach_position_attribution` calls `compute_position_attribution(...)` without a `PricingModel`.
- **Verified caller counts across entire workspace:**
  - Production callers of `attach_position_attribution`: **1** (`cs-backtest/src/engine/enrichment.rs:239`, inside `attach_post_trade_enrichments`).
  - Production callers of `compute_position_attribution`: **1** (`cs-backtest/src/engine/enrichment.rs:98`).
  - Test callers of `compute_position_attribution`: **5** across 2 files (`cs-position/src/attribution/snapshot_collector.rs:604, 703, 751, 772`; `cs-position/tests/position_mechanics.rs:250`).
  - Production callers of `SnapshotValuator::resolve`: **1** (`cs-position/src/attribution/mod.rs:68`).
  - Test callers of `SnapshotValuator::resolve`: **1** (`cs-position/src/attribution/snapshot_collector.rs:653`).
  - Note on `cs-position/src/attribution/snapshot_collector.rs:348`: this `PricingModel::StickyMoneyness` literal is inside `#[cfg(test)] mod tests` (`fn collector(...)` helper for unit tests of hedge timeline / snapshot times), not production code.
  - Note on `cs-studies/src/pricing_study.rs:626`: inside a unit test for `pricing_study`; unrelated to attribution.
- **Why `StickyStrike` vs `StickyMoneyness` measurably differs in attribution:**
  - `SnapshotValuator::evaluate` builds a minute-aligned surface via `build_iv_surface_minute_aligned`, where each `IVPoint` records `spot_at_bar` at its print minute while `surface.spot_price()` is the spot at the snapshot timestamp. When option bars print at different minutes (different `spot_at_bar`) on a skewed smile, `StickyStrikePricing` interpolates in absolute strike `K` while `StickyMoneynessPricing` interpolates in `K / spot`, yielding distinct snapshot IVs and Greeks.

#### 2. Load-Time & Construction Invariants (`DOM-04`, R7)

- **`Strike` (`cs-domain/src/value_objects.rs:33-66`):**
  - Currently `#[derive(..., Serialize, Deserialize)] pub struct Strike(Decimal);` with `Strike::new(Decimal) -> Result<Self, ValidationError>` rejecting `value <= Decimal::ZERO` with `ValidationError::InvalidStrike(value)` (`"Strike must be positive, got {0}"`).
  - Adding `impl TryFrom<Decimal> for Strike` (calling `Strike::new`) and `#[serde(try_from = "Decimal")]` preserves exact JSON/TOML wire representation (transparent `Decimal`) while rejecting `0` and negative strikes on deserialization with an error naming `Strike` and the invalid value.
  - Verified zero direct `Strike(...)` tuple constructions outside `cs-domain/src/value_objects.rs`.
- **`TimingConfig` (`cs-domain/src/value_objects.rs:69-125` and `cs-cli/src/config/app.rs:80-95`):**
  - `cs_domain::TimingConfig` currently derives `Deserialize` directly over `{ entry_hour, entry_minute, exit_hour, exit_minute }` (`u32`). Its existing `validate(&self) -> Result<(), String>` rejects `hour > 23` (`"{key}_hour must be 0-23 (got {hour})"`) and `minute > 59` (`"{key}_minute must be 0-59 (got {minute})"`), naming the exact offending field and value.
  - Using `#[serde(try_from = "RawTimingConfig")]` (private struct with the exact same 4 fields) calls `validate()?` on every JSON/TOML deserialization, while keeping the 4 fields `pub` so existing programmatic-mutation tests (`cs-backtest/tests/deterministic_core_calculations_spec.rs:141`, `cs-domain/src/value_objects.rs:1007`) remain intact.
  - `cs_cli::config::app::TimingConfig` (`cs-cli/src/config/app.rs:81`) is the TOML `[timing]` DTO (`#[serde(default, deny_unknown_fields)]`). Per `D-S06-1`, adding `#[serde(try_from = "RawCliTimingConfig")]` with `#[serde(default, deny_unknown_fields)]` on the private helper struct preserves partial `[timing]` tables (e.g. `app.rs:973`), unknown-field rejection, and exact wire keys while failing immediately on TOML deserialization for invalid hours/minutes.
  - Verified all stored configs and fixtures (`configs/demo.toml`, `configs/reference.toml`, `configs/README.md`, `fixtures/`): `configs/demo.toml` has `14:30 / 14:30` (valid); `configs/reference.toml` omits `[timing]` (uses defaults `10:00 / 15:55`, valid). No stored config or fixture contains an invalid `Strike` or `TimingConfig`.
- **`StructuredTrade::new` empty-leg error (`cs-domain/src/entities/structured_trade.rs:232-236`):**
  - Currently returns `Err(ValidationError::InvalidOptionType("StructuredTrade requires at least one leg".to_string()))`.
  - Verified across entire workspace (`rg ValidationError`): zero exhaustive `match` expressions on `cs_domain::ValidationError` outside `cs-domain`; `SelectionError::SpreadCreation(#[from] ValidationError)` wraps it transparently.
  - Adding `ValidationError::NoLegs` (per `D-S06-2`) in `cs-domain/src/value_objects.rs` and returning `Err(ValidationError::NoLegs)` in `StructuredTrade::new` cleanly separates empty-leg errors from `InvalidOptionType`.

---

## Implementation Plan (Logical Steps)

### Step 1 — Red Phase: Guards & Failing Tests

Before modifying any production code, add the new architecture guard and failing behavior tests, run them, and record exact failure outputs:

1. **Architecture guard in `scripts/check_arch.sh`:**
   - Add under the `one-definition` guards section:
     ```bash
     # one-definition S06: attribution uses the run's PricingModel (no hard-coded StickyMoneyness)
     prod_code_check "no hard-coded StickyMoneyness in attribution" 'PricingModel::StickyMoneyness' cs-position/src/attribution/
     ```
   - Verify it **fails** on `cs-position/src/attribution/valuation.rs:81` (and does **not** false-positive on test helper `snapshot_collector.rs:348`).
2. **Failing unit tests in `cs-domain/src/value_objects.rs`:**
   - `strike_deserialize_rejects_zero_and_negative`: assert `serde_json::from_str::<Strike>("0")` and `serde_json::from_str::<Strike>("-10.5")` return `Err`, and the error message names `"Strike"` and the offending value; assert positive `"100.5"` round-trips cleanly.
   - `timing_config_deserialize_rejects_out_of_range_fields`: assert JSON deserialization fails for `entry_hour: 24`, `entry_minute: 60`, `exit_hour: 24`, `exit_minute: 60`, naming each offending field (`entry_hour`, `entry_minute`, `exit_hour`, `exit_minute`); assert valid `TimingConfig` round-trips cleanly with exact wire keys.
3. **Failing unit test in `cs-cli/src/config/app.rs` (`D-S06-1 = A`):**
   - `timing_toml_deserialize_rejects_out_of_range_hour_and_minute`: assert TOML deserialization of `[timing]\nentry_hour = 24\n` (and `exit_minute = 60`) into `AppConfig` fails on load and names the offending field; assert partial valid `[timing]\nentry_hour = 10\n` and unknown-field rejection still work.
4. **Failing unit test in `cs-domain/src/entities/structured_trade.rs`:**
   - `structured_trade_empty_legs_returns_no_legs_error`: assert `StructuredTrade::new(..., vec![], None, false)` returns `Err(ValidationError::NoLegs)` (fails today because `NoLegs` does not exist / returns `InvalidOptionType`).
5. **Failing unit test in `cs-position/src/attribution/snapshot_collector.rs`:**
   - `current_market_iv_attribution_uses_configured_pricing_model`: construct a skewed option chain with bars printed at two different minutes (different `spot_at_bar` vs snapshot `spot`) and verify that `compute_position_attribution` with `PricingModel::StickyStrike` produces a measurably different snapshot IV and Greeks than `PricingModel::StickyMoneyness` (and matches direct `StickyStrikePricing` evaluation).

### Step 2 — Propagate Run's `PricingModel` into Attribution (`STR-08`, R6, D3)

1. **`cs-position/src/attribution/valuation.rs`:**
   - Add `pricing_model: PricingModel` parameter to `SnapshotValuator::resolve(...)`.
   - In the `VolatilitySource::CurrentMarketIV` arm (line 81), store `pricing_model` instead of hard-coding `PricingModel::StickyMoneyness`.
2. **`cs-position/src/attribution/mod.rs`:**
   - Add `pricing_model: PricingModel` parameter to `compute_position_attribution(...)` (import `cs_analytics::PricingModel` alongside `DEFAULT_RISK_FREE_RATE`, and update doc comment).
   - Forward `pricing_model` into `SnapshotValuator::resolve(...)`.
3. **`cs-backtest/src/engine/enrichment.rs`:**
   - Add `pricing_model: PricingModel` (or pass `pricer.inner().pricing_model()`) to `attach_position_attribution(...)` and forward it into `compute_position_attribution(...)`.
   - In `attach_post_trade_enrichments(...)`, pass `pricer.inner().pricing_model()` into `attach_position_attribution(...)`.
4. **Update existing test callers** to pass `PricingModel` explicitly:
   - `cs-position/src/attribution/snapshot_collector.rs:604, 653, 703, 751, 772`
   - `cs-position/tests/position_mechanics.rs:250`
5. **Add end-to-end enrichment test in `cs-backtest/src/engine/runner.rs` (or `enrichment.rs`):**
   - Verify that `attach_post_trade_enrichments` with `CompositePricer::with_pricing_model(PricingModel::StickyStrike)` propagates `StickyStrike` into `result.position_attribution` (producing a different attribution than `CompositePricer::with_pricing_model(PricingModel::StickyMoneyness)` on the same skewed minute-aligned chain).

### Step 3 — Enforce Load-Time & Construction Invariants (`DOM-04`, R7)

1. **`cs-domain/src/value_objects.rs`:**
   - Add `ValidationError::NoLegs` with `#[error("StructuredTrade requires at least one leg")]` (per `D-S06-2`).
   - Add `impl TryFrom<Decimal> for Strike` delegating to `Strike::new`, and add `#[serde(try_from = "Decimal")]` to `pub struct Strike(Decimal);`.
   - Add private `#[derive(Deserialize)] struct RawTimingConfig { entry_hour: u32, entry_minute: u32, exit_hour: u32, exit_minute: u32 }`, `impl TryFrom<RawTimingConfig> for TimingConfig` calling `cfg.validate()?`, and `#[serde(try_from = "RawTimingConfig")]` on `pub struct TimingConfig`.
2. **`cs-cli/src/config/app.rs` (`D-S06-1 = A`):**
   - Add private `#[derive(Deserialize)] #[serde(default, deny_unknown_fields)] struct RawCliTimingConfig` with the exact same fields and `Default` as `TimingConfig`, `impl TryFrom<RawCliTimingConfig> for TimingConfig` validating `(entry_hour, entry_minute, exit_hour, exit_minute)` via `cs_domain::TimingConfig::validate()`, and `#[serde(try_from = "RawCliTimingConfig")]` on `pub struct TimingConfig` (removing the redundant `#[serde(default, deny_unknown_fields)]` from the outer struct since `try_from` delegates deserialization to `RawCliTimingConfig`).
3. **`cs-domain/src/entities/structured_trade.rs`:**
   - Line 233: replace `Err(ValidationError::InvalidOptionType("StructuredTrade requires at least one leg".to_string()))` with `Err(ValidationError::NoLegs)`.

### Step 4 — Before/After Attribution Delta Measurement & Final `R1`–`R8` Audit

1. **Before/after attribution delta (`D3`, R8):**
   - Measure attribution on a `StickyStrike` run with `--attribution` enabled (e.g., `configs/reference.toml` with `--pricing-model sticky-strike --attribution --no-parallel`, or if external market data is unavailable in the environment, using the demo fixture / deterministic `StickyStrike` vs `StickyMoneyness` attribution comparison — record exact command and before/after numbers honestly in `STATUS.md`).
   - Verify `fixtures/demo_golden.txt` SHA-256 (`2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`) and default `configs/reference.toml` (post-S03 anchor) are **unchanged**.
2. **Initiative docs update (uncommitted, awaiting validation):**
   - Update `work/active/one-definition/STATUS.md` with S06 Notes (before/after attribution deltas + final `R1`–`R8` compliance audit table across S01–S06).
   - Update `work/active/one-definition/README.md`, `work/active/one-definition/audits/AUDIT-one-definition.md`, and `work/active/one-definition/sessions/S06-attribution-pricing-model-and-load-invariants.md` with status `Implemented (uncommitted, awaiting validation)`.

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT** privatize `StructuredTrade` fields or add getters (`SPEC-one-definition.md` Out of Scope; every construction already routes through `StructuredTrade::new`).
- **Do NOT** change `HedgingEngine` provider dispatch, `CurrentMarketIVProvider`, or `RehedgeSchedule` (`S06` card Non-Goal; rate literals were already closed in S02).
- **Do NOT** change TOML/JSON wire keys for `Strike` or `TimingConfig` (`S06` card Non-Goal).
- **Do NOT** privatize `TimingConfig` fields (existing programmatic validation tests mutate `timing.entry_hour = 99` / `25` directly).
- **Do NOT** touch `cs-studies/src/pricing_study.rs:626` (test-only study code, not attribution).
- **Do NOT** run `git add` or `git commit` during `implement`.

---

## Verification & Parity Checklist

1. **Targeted red → green tests:**
   - `cargo test -p cs-domain value_objects::tests`
   - `cargo test -p cs-domain entities::structured_trade::tests`
   - `cargo test -p cs-position attribution`
   - `cargo test -p cs-position --test position_mechanics`
   - `cargo test -p cs-backtest enrichment`
   - `cargo test -p cs-cli config::app::tests`
2. **Full workspace & architecture gates (`CONSTRAINTS.md`):**
   - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full` (exit `0`; zero warnings across all 14 crates; zero new `#[ignore]`, `#[allow(..)]`, `todo!()`, `unimplemented!()`; `guard: ok`; `check_arch.sh` passes including new S06 guard; `cs-cli --features experimental-cli` passes; `demo_smoke` passes).
3. **Parity & D3 delta check:**
   - `shasum -a 256 fixtures/demo_golden.txt` equals `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`.
   - Default `configs/reference.toml` (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`) matches post-S03 anchor identically.
   - `StickyStrike` + `--attribution` run delta recorded in `STATUS.md` (before = `StickyMoneyness` attribution vs after = `StickyStrike` attribution).

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Claude Code)
- **HEAD / Uncommitted Confirmation:** `HEAD` is `8706874`, the base commit. Nothing is staged or committed.
- **Red-Phase Failure Outputs** (before any behaviour change):
  - `check_arch.sh`: `FAIL [no hard-coded StickyMoneyness in attribution]` at `cs-position/src/attribution/valuation.rs:81`.
  - `strike_deserialize_rejects_zero_and_negative`: ``called `Result::unwrap_err()` on an `Ok` value: Strike(0)``.
  - `timing_config_deserialize_rejects_out_of_range_fields`: the same, with `entry_hour: 24` accepted.
  - `timing_toml_deserialize_rejects_out_of_range_hour_and_minute`: the same, with `AppConfig` loading `entry_hour: 24`.
  - `structured_trade_empty_legs_returns_no_legs_error`: got `InvalidOptionType("StructuredTrade requires at least one leg")`. The bare `NoLegs` variant was added first so the test would compile.
  - `attribution_follows_the_run_pricing_model`: `sticky strike 0.5804995933911155 vs sticky moneyness 0.5804995933911155`.
  - `current_market_iv_attribution_uses_configured_pricing_model`: compile error `E0061` only (new parameter), so it is not a behavioural red.
- **Files Modified (by Step):**
  - Step 1: `scripts/check_arch.sh` and the tests listed above.
  - Step 2: `cs-position/src/attribution/{valuation,mod}.rs`, `cs-backtest/src/engine/enrichment.rs`; test callers in `snapshot_collector.rs` and `cs-position/tests/position_mechanics.rs`; end-to-end test in `cs-backtest/src/engine/runner.rs`.
  - Step 3: `cs-domain/src/value_objects.rs`, `cs-domain/src/entities/structured_trade.rs`, `cs-cli/src/config/app.rs`.
  - Step 4: `STATUS.md`, `README.md`, the audit, the session card, this report.
- **Verification & Parity Outputs:**
  - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`: exit 0; 41 suites, 874 passed, 0 failed, 14 ignored; `All architecture checks passed`; `guard: ok`. The log has macOS linker `__eh_frame` notices.
  - `fixtures/demo_golden.txt` SHA-256 `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`, unchanged.
  - Default reference run: matches the current anchor. Attribution delta: see [`STATUS.md`](../STATUS.md#s06-notes).
- **Deviations / Out-of-Scope Observations:**
  - **The plan is wrong on one fact.** Phase 0 says `surface.spot_price()` is the spot at the snapshot timestamp. It is the spot at the latest option print in the chain (`cs-pricing/src/iv_surface_builder.rs`, `latest_spot`). Sticky strike and sticky moneyness therefore agree when all prints share one minute. Both new attribution tests print on two different minutes for this reason. Whether the surface should carry the snapshot spot is a separate question, not changed here.
  - The end-to-end test asserts a difference above `1e-6` (the fixture's gap is about `0.0005`). The hard-coded model gave exactly zero.
  - `StructuredTrade` still derives `Deserialize` with public fields, so a JSON load can bypass `new` and hold no legs. The spec keeps the fields as they are.
  - The order of `Sample Trades` differs between two identical `--no-parallel` runs.

---

## Validation Report

- **Validator:** Gemini Neon (Agent Session 3)
- **Verdict:** **PASS**
- **HEAD / Uncommitted Confirmation:** `HEAD` is `8706874641c165e9acefac5060a05d733de1b16f` (`8706874`, matching `Base Commit`); all 15 modified files and 2 untracked files (`S06-plan.md` and the provisional review note) remain uncommitted and unstaged.
- **Audit Checklist:**
  - **Owner Decisions (`D3`, `D-S06-1`, `D-S06-2`):**
    - `D3 = A`: `pricer.inner().pricing_model()` is wired from `attach_post_trade_enrichments` → `attach_position_attribution` → `compute_position_attribution` → `SnapshotValuator::resolve` → `SnapshotValuator::CurrentMarketIV { pricing_model, .. }`. Workspace `rg` confirms zero remaining production `PricingModel::StickyMoneyness` sites in `cs-position/src/attribution/` (only `#[cfg(test)]` helpers/tests).
    - `D-S06-1 = A`: Both `cs_domain::TimingConfig` and `cs_cli::config::app::TimingConfig` validate on deserialization via `#[serde(try_from = "RawTimingConfig")]` delegating to `cs_domain::TimingConfig::validate()`. CLI `RawTimingConfig` retains `#[serde(default, deny_unknown_fields)]`, destructures `TimingConfig::default()` exhaustively, preserves exact wire keys, and leaves fields `pub`.
    - `D-S06-2 = A`: `ValidationError::NoLegs` added with `#[error("StructuredTrade requires at least one leg")]` and returned by `StructuredTrade::new` when `legs.first()` is `None`.
  - **Spec Rules (`R6`, `R7`, `R8` + final `R1`–`R8` audit):**
    - `R6` holds: attribution uses the run's configured `PricingModel` (rate already consolidated in S02).
    - `R7` holds: `Strike` (`#[serde(try_from = "Decimal")]`) rejects `<= 0` on load; both `TimingConfig` structs reject invalid hours/minutes on load and name the offending field; empty-leg `StructuredTrade::new` returns `ValidationError::NoLegs`.
    - `R8` holds: `fixtures/demo_golden.txt` and default `configs/reference.toml` parity match post-S03 anchor identically; `StickyStrike` + `--attribution` delta is recorded in `STATUS.md`; `scripts/check.sh full` passes cleanly.
    - Final `R1`–`R8` audit table in `STATUS.md` is accurate and backed by passing `check_arch.sh` guards across S01–S06, dependency/API purity checks, and full workspace tests.
  - **Guards & Tests:**
    - `scripts/check_arch.sh` adds `prod_code_check "no hard-coded StickyMoneyness in attribution" 'PricingModel::StickyMoneyness' cs-position/src/attribution`, which passes with zero false positives on `#[cfg(test)]` callers in `snapshot_collector.rs`.
    - All 6 new tests cover the plan's exact behaviors (`strike_deserialize_rejects_zero_and_negative`, `timing_config_deserialize_rejects_out_of_range_fields`, `timing_toml_deserialize_rejects_out_of_range_hour_and_minute`, `structured_trade_empty_legs_returns_no_legs_error`, `current_market_iv_attribution_uses_configured_pricing_model` including `< 1e-9` equality vs direct `StickyStrikePricing.get_iv`, and end-to-end `attribution_follows_the_run_pricing_model`).
  - **Scope & Hygiene:** Strictly within S06 scope (including the pre-existing Planner edit to `SPEC-one-definition.md` for `D3`). Zero new `#[ignore]`, `#[allow(..)]`, `todo!()`, `unimplemented!()`, or weakened assertions/baselines.
  - **Parity & Attribution Deltas:** Independently reproduced:
    - `fixtures/demo_golden.txt` SHA-256: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (unchanged).
    - Default `configs/reference.toml` (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): `9 / 8 / 1`, Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, Return on basis `3.38%`, `premium`/`capital-required` `$1969.85` (`8/8`) — byte-for-metric match to post-S03 anchor.
    - `--pricing-model sticky-strike --attribution` JSON totals across 8 trades independently summed: `total_gross_delta_pnl = 103.80`, `total_net_delta_pnl = 103.80`, `total_gamma_pnl = -25.50`, `total_theta_pnl = 2597.98`, `total_vega_pnl = -1043.66`, `total_unexplained = -1571.79` — exact match to `STATUS.md`.
  - **Initiative Docs & Links:** `STATUS.md`, `README.md`, `AUDIT-one-definition.md`, `S06-attribution-pricing-model-and-load-invariants.md`, `S06-plan.md`, and `SPEC-one-definition.md` are mutually consistent with `0` broken relative links (verified programmatically).
- **Independent Verification Outputs:**
  - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`: exit `0` (32s); 17 dependency-check tests + 5 api-purity tests passed; 4 dependency direction checks passed; 72 `cs-domain` files clean on public API purity; all `check_arch.sh` guards passed (including `no hard-coded StickyMoneyness in attribution`); `0` compiler warnings across all 14 crates; workspace tests `41 suites, 874 passed, 0 failed, 14 ignored (ceiling 15)`; `cs-cli --features experimental-cli` `107 passed, 0 failed`; `demo_smoke` `3 passed, 0 failed`; `guard: ok`.
  - Link audit across `work/active/one-definition/**/*.md`, `work/specs/SPEC-one-definition.md`, and `work/review/2026-12-28/s06-surface-spot-serde-and-sample-order.md`: `0` broken relative links.
- **Blocking Issues (if any):** None.
- **Provisional Review Notes Logged:** [`work/review/2026-12-28/s06-surface-spot-serde-and-sample-order.md`](../../../review/2026-12-28/s06-surface-spot-serde-and-sample-order.md) (minute-aligned surface `latest_spot` semantics, `StructuredTrade` direct `Deserialize` bypass, and `--no-parallel` `Sample Trades` ordering).
