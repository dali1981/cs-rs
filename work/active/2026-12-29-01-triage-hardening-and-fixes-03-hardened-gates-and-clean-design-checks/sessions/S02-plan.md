# Session S02 Plan: production `.unwrap()` audit and `PROD_MAX` ceiling reduction

- **Session Card:** [`S02-prod-unwrap-audit-and-ceiling-reduction.md`](S02-prod-unwrap-audit-and-ceiling-reduction.md)
- **Implements Spec:** [`README.md`](../README.md) (Initiative 03: hardened gates and clean-design checks)
- **Plan:** [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-hardened-gates-and-clean-design-checks.md`](../audits/AUDIT-hardened-gates-and-clean-design-checks.md)
- **State:** `Committed`
- **Target Branch:** `chore/hardened-gates-and-clean-design-checks`
- **Base Commit:** `bc9c13648f81cad06ee889c5e17e7c7a6c878d29`
- **Numbers Move:** None (no changes to pricing, selection, margin, or P&L calculations; `standard_normal_cdf` uses the exact same `0.5 * statrs::function::erf::erfc(-x / SQRT_2)` formula as `statrs::distribution::Normal::cdf`; all four `CONSTRAINTS.md` reference runs must be identical before and after).
- **Roles:**
  - **Planner:** Gemini Neon (Medium) — 2026-12-30
  - **Implementer:** Claude Sonnet 5.6 — 2026-12-30
  - **Validator:** Gemini Neon (Medium) — 2026-12-30

---

## Owner Decisions

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D-S02-1` | Encapsulating `MarketTime` and `TimingConfig` (`TRG-08`, `clean-design` R5) | **A:** Enforce R5 on both types. Make `MarketTime` store `time: NaiveTime` (private) with `MarketTime::new(hour, minute) -> Result<Self, ValidationError>`, `#[serde(try_from = "RawMarketTime", into = "RawMarketTime")]`, and `hour(&self) -> u32` / `minute(&self) -> u32` accessors (making `to_naive_time()` and `TradingDate::with_time()` infallible and removing `datetime.rs:109`'s `.expect()` too). Make `TimingConfig` store private `entry: MarketTime` and `exit: MarketTime` with `TimingConfig::new(entry_hour, entry_minute, exit_hour, exit_minute) -> Result<Self, ValidationError>`, `#[serde(try_from = "RawTimingConfig", into = "RawTimingConfig")]`, and `entry_hour()`/`entry_minute()`/`exit_hour()`/`exit_minute()` accessors (making `entry_time()`/`exit_time()` infallible, removing `TimingConfig::validate() -> Result<(), String>` and unreachable `TimingSpecError::InvalidTime`, and updating the 5 callers in `cs-cli`, `cs-python`, 2 `cs-app` examples, and `cs-backtest/tests/deterministic_core_calculations_spec.rs`).<br>**B:** Encapsulate `MarketTime` as in A, but keep `TimingConfig`'s four `pub u32` fields and change `TimingConfig::entry_time()`/`exit_time()`/`entry_datetime()`/`exit_datetime()` to return `Result<_, ValidationError>`. Avoids touching `TimingSpecError::InvalidTime` and `deterministic_core_calculations_spec.rs`, but leaves an explicit R5 exception on `TimingConfig` (Rust callers can still build invalid struct literals). | **A** | **A** (Owner 2026-12-30: `"agreed"`) |
| `D-S02-2` | Target `PROD_MAX` ceiling in `scripts/check_arch.sh` and `CONSTRAINTS.md` (`TRG-08`) | **A:** Eliminate all 27 counted sites — 6 input-reachable/non-constant sites, 6 already-`#[cfg(test)]` sites in `cs-domain/src/entities/test_fixtures.rs` (skipped in `prod_code_check` paired with a `check_arch.sh` guard pinning `#[cfg(test)]` on `test_fixtures`), and all 15 constant-literal sites (compile-time `const` `NaiveDate`/`NaiveTime`, `MarketTime::MARKET_OPEN`, and `statrs::function::erf::erfc` in `black_scholes.rs`) — driving `PROD_MAX` from `27` to **`0`**. <br>**B:** Fix only the 6 non-constant sites and `test_fixtures.rs`, leaving the 15 constant-literal `.unwrap()` calls and lowering `PROD_MAX` from `27` to `15`. | **A** | **A** (Owner 2026-12-30: `"agreed"`) |

*(Initiative-level decisions `D1` and `D2` in [`PLAN.md`](../PLAN.md) belong to `S03` and are already locked.)*

---

## Finding Provenance & Phase 0 Discovery

Finding `TRG-08` originates from [01-findings.md](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-08-27-pre-existing-production-unwrap-calls-remain-prod_max27) and [s02-remaining-prod-unwraps.md](../../../review/2026-12-28/s02-remaining-prod-unwraps.md). Running the exact `prod_code_check` script from [`scripts/check_arch.sh:219-247`](../../../../scripts/check_arch.sh#L219-L247) at `bc9c136` confirms **27** production `.unwrap()` lines across 4 distinct categories:

### 1. Truly input-reachable panic sites (3 sites across 2 files)

| File:Line | Code | Reachability & Caller Inventory |
|---|---|---|
| [`cs-domain/src/datetime.rs:233`](../../../../cs-domain/src/datetime.rs#L233) | `NaiveTime::from_hms_opt(self.hour, self.minute, 0).unwrap()` | **Input-reachable:** `MarketTime` has `pub hour: u32, pub minute: u32`, an unvalidated `MarketTime::new(hour, minute)`, and unvalidated `#[derive(Deserialize)]`. Any out-of-range `hour > 23` or `minute > 59` panics in `to_naive_time()` (and in `TradingDate::with_time()` at line 109 via `.expect("Valid market time")`). Verified callers: `MarketTime::new` has 0 production callers (only tests in `cs-domain`, `cs-pricing`, `cs-studies`, `cs-backtest`); `.hour`/`.minute` field reads exist in `cs-domain/src/value_objects/timing.rs:45-48,125-128`, `cs-cli/src/config/app.rs:299-302`, `cs-cli/src/config/builder/tests.rs:947`, and `cs-python/src/backtest.rs:85-88`. |
| [`cs-domain/src/value_objects/timing.rs:72,76`](../../../../cs-domain/src/value_objects/timing.rs#L72-L76) | `NaiveTime::from_hms_opt(self.entry_hour, self.entry_minute, 0).unwrap()` and `NaiveTime::from_hms_opt(self.exit_hour, self.exit_minute, 0).unwrap()` | **Input-reachable from Rust callers:** Deserialization goes through `#[serde(try_from = "RawTimingConfig")]`, but `entry_hour`/`entry_minute`/`exit_hour`/`exit_minute` are `pub`, so a Rust caller constructing `TimingConfig { entry_hour: 25, .. }` panics in `entry_time()`, `exit_time()`, `entry_datetime()`, or `exit_datetime()`. Verified callers: struct-literal construction exists in `cs-cli/src/config/app.rs:145,649`, `cs-python/src/backtest.rs:271`, `cs-app/examples/run_backtest.rs:22`, `cs-app/examples/run_matrix_and_evaluate.rs:39`, `cs-backtest/tests/deterministic_core_calculations_spec.rs:152` (mutates `.entry_hour = 99`), and `cs-domain/src/value_objects/timing.rs` tests. `entry_time()`/`exit_time()` are called in `timing.rs`, `cs-backtest/src/engine/matrix/fixtures_tests.rs:185-186`, and `cs-backtest/tests/read_failures_stay_loud.rs:57-58`. |

### 2. Structurally non-empty / unreachable panic sites (3 sites across 2 files — honest non-reproducibility note)

| File:Line | Code | Honest Reachability Analysis |
|---|---|---|
| [`cs-domain/src/value_objects/fill.rs:145`](../../../../cs-domain/src/value_objects/fill.rs#L145) | `let longest = positive[2..].iter().max_by_key(\|(_, v)\| *v).unwrap();` | **Unreachable panic (not input-reachable):** `positive` is a fixed 6-element local array `[("surface_window_minutes", ...), ..., ("thin_max_age_minutes", ...)]`, so `positive[2..]` always has length 4 and `.max_by_key(...)` can never return `None`. Do **not** invent a contrived panic test; rewrite with `if let Some(&(key, age)) = positive[2..].iter().max_by_key(...)` to eliminate `.unwrap()` cleanly with identical validation behavior. |
| [`cs-studies/src/minute_aligned_iv_use_case.rs:677-678`](../../../../cs-studies/src/minute_aligned_iv_use_case.rs#L677-L678) | `let first_date = observations.iter().map(\|o\| o.date).min().unwrap();` / `.max().unwrap();` | **Unreachable panic (not input-reachable):** Line 673 returns `Ok(())` when `observations.is_empty()`, so `observations` is guaranteed non-empty at lines 677–678. Do **not** invent a contrived panic test; rewrite with `let Some((first, rest)) = observations.split_first() else { return Ok(()); };` + single-pass `fold` to eliminate both `.unwrap()` calls cleanly. |

### 3. Already-`#[cfg(test)]` fixture module miscounted as production (6 sites in 1 file)

| File:Line | Code | Discovery |
|---|---|---|
| [`cs-domain/src/entities/test_fixtures.rs:36,38,39,41,44,112`](../../../../cs-domain/src/entities/test_fixtures.rs#L36-L112) | 6 fixture construction `.unwrap()` calls | Already declared `#[cfg(test)] pub(crate) mod test_fixtures;` in [`cs-domain/src/entities.rs:41-42`](../../../../cs-domain/src/entities.rs#L41-L42), with 3 test-only callers (`cost_impls.rs:63`, `accounting_impls.rs:75`, `pnl/convert.rs:84`). `prod_code_check` only skips `tests.rs`, `testing.rs`, `*_tests.rs`, and `tests/` directories — `test_fixtures.rs` is the sole external `#[cfg(test)]` module in the workspace not matching that filter. |

### 4. Constant-literal sites (15 sites across 5 files)

| File:Line | Code | Safe Replacement (Verified against pinned `chrono 0.4.39` & `statrs 0.16.1`) |
|---|---|---|
| [`cs-analytics/src/black_scholes.rs:96,208,242`](../../../../cs-analytics/src/black_scholes.rs#L96) | `let norm = Normal::new(0.0, 1.0).unwrap();` (3 sites) | `statrs 0.16.1` has no `Normal::standard()` or `Default` impl, and `Normal::cdf(x)` delegates directly to `0.5 * statrs::function::erf::erfc((mean - x) / (std_dev * SQRT_2))`. Define a private `#[inline] fn standard_normal_cdf(x: f64) -> f64 { 0.5 * statrs::function::erf::erfc(-x / std::f64::consts::SQRT_2) }` — identical formula, zero `.unwrap()`, zero per-call distribution construction, keeps `statrs` used. |
| [`cs-backtest/src/config/mod.rs:313-314`](../../../../cs-backtest/src/config/mod.rs#L313-L314) & [`cs-cli/src/config/app.rs:660-661`](../../../../cs-cli/src/config/app.rs#L660-L661) | `NaiveDate::from_ymd_opt(2020, 1, 1).unwrap()` / `(2020, 12, 31).unwrap()` (4 sites total, duplicated across 2 crates) | `NaiveDate::from_ymd_opt` is `pub const fn` in `chrono 0.4.39`. Define compile-time `pub const DEFAULT_START_DATE: NaiveDate` and `pub const DEFAULT_END_DATE: NaiveDate` on `BacktestConfig` (one owner, R1), and reuse them in `cs-cli/src/config/app.rs:660-661`. |
| [`cs-domain/src/datetime.rs:62`](../../../../cs-domain/src/datetime.rs#L62) | `NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()` (1 site) | Replace with compile-time `const UNIX_EPOCH: NaiveDate = match NaiveDate::from_ymd_opt(1970, 1, 1) { Some(d) => d, None => panic!("invalid unix epoch") };` (or `chrono::NaiveDateTime::UNIX_EPOCH.date()`). |
| [`cs-domain/src/trading_period/spec.rs:93,94,103,104,113,114`](../../../../cs-domain/src/trading_period/spec.rs#L93-L114) | `NaiveTime::from_hms_opt(9, 35, 0).unwrap()` / `(15, 55, 0).unwrap()` (6 sites) | `NaiveTime::from_hms_opt` is `pub const fn` in `chrono 0.4.39`. Define module-private compile-time `const DEFAULT_PERIOD_ENTRY_TIME: NaiveTime` (`09:35`) and `const DEFAULT_PERIOD_EXIT_TIME: NaiveTime` (`15:55`), eliminating all 6 `.unwrap()` calls and deduplicating the 3 repeated literals. |
| [`cs-pricing/src/condition_pricer.rs:72`](../../../../cs-pricing/src/condition_pricer.rs#L72) | `NaiveTime::from_hms_opt(9, 30, 0).unwrap()` (1 site) | Reuse `MarketTime::MARKET_OPEN.to_naive_time()` (R1: one owner for 09:30 ET market open). |

---

## Design (`clean-design`)

*(Locked with `D-S02-1 = A` and `D-S02-2 = A`.)*

1. **Modules (R3, R10):**
   - `cs-domain/src/value_objects/primitives.rs` — Domain validation error enum (`ValidationError`): adds typed variants for invalid market time / timing config.
   - `cs-domain/src/datetime.rs` — Market date/time value objects: makes `MarketTime` validate on construction and deserialization, stores `NaiveTime`, and uses a compile-time `UNIX_EPOCH` constant.
   - `cs-domain/src/value_objects/timing.rs` — Entry/exit timing config: backs `TimingConfig` with two validated `MarketTime` values so invalid timing configs cannot be built.
   - `cs-domain/src/value_objects/fill.rs` — Fill policy validation: replaces unreachable `.unwrap()` with `if let Some(...)`.
   - `cs-domain/src/trading_period/spec.rs` — Trading period spec defaults: uses compile-time `const` `NaiveTime` values.
   - `cs-analytics/src/black_scholes.rs` — Black-Scholes pricing/Greeks: uses `standard_normal_cdf` via `statrs::function::erf::erfc`.
   - `cs-pricing/src/condition_pricer.rs` — Same-day session lookback: reuses `MarketTime::MARKET_OPEN`.
   - `cs-backtest/src/config/mod.rs` — Backtest config defaults & timing spec: owns `BacktestConfig::DEFAULT_START_DATE` / `DEFAULT_END_DATE` and consumes `TimingConfig`'s infallible times.
   - `cs-cli/src/config/app.rs`, `cs-python/src/backtest.rs`, `cs-app/examples/run_backtest.rs`, `cs-app/examples/run_matrix_and_evaluate.rs` — Entrypoint/example callers: construct `cs_domain::TimingConfig::new(...)`, read `MarketTime::hour()`/`minute()`, and reuse `BacktestConfig::DEFAULT_START_DATE`/`DEFAULT_END_DATE`.
   - `cs-studies/src/minute_aligned_iv_use_case.rs` — HV enrichment: single-pass `split_first` + `fold` over `observations`.
   - `scripts/check_arch.sh` & `CONSTRAINTS.md` — Architecture floor: skips `test_fixtures.rs` while pinning its `#[cfg(test)]` gate, and lowers `PROD_MAX` from `27` to `0`.
2. **Boundaries and dependency direction (R3, R4):**
   - Zero new crate dependencies. All imports continue pointing inward (`cs-cli` / `cs-python` / `cs-app` → `cs-backtest` → `cs-domain`; `cs-pricing` → `cs-domain`).
   - Default backtest date constants live in `cs-backtest`, not duplicated in `cs-cli` (R3).
3. **Interfaces (R5, R7, R8, R11):**
   - `ValidationError::InvalidMarketTime { hour: u32, minute: u32 }` and `ValidationError::InvalidTiming { field: &'static str, value: u32, max: u32 }` (or field-naming `InvalidTimeField` so existing `entry_hour`/`exit_minute` error message assertions stay intact). Production callers: `MarketTime::new`, `TimingConfig::new`, `cs-cli`, `cs-python`, `cs-app` examples.
   - `MarketTime::new(hour: u32, minute: u32) -> Result<Self, ValidationError>`, `MarketTime::hour(&self) -> u32`, `MarketTime::minute(&self) -> u32`, `MarketTime::to_naive_time(&self) -> NaiveTime` (infallible). Wire format preserved via `#[serde(try_from = "RawMarketTime", into = "RawMarketTime")]`.
   - `TimingConfig::new(entry_hour: u32, entry_minute: u32, exit_hour: u32, exit_minute: u32) -> Result<Self, ValidationError>`, `entry_hour(&self) -> u32`, `entry_minute(&self) -> u32`, `exit_hour(&self) -> u32`, `exit_minute(&self) -> u32`, `entry_time(&self) -> NaiveTime` (infallible), `exit_time(&self) -> NaiveTime` (infallible). Wire format preserved via `#[serde(try_from = "RawTimingConfig", into = "RawTimingConfig")]`.
   - `BacktestConfig::DEFAULT_START_DATE: NaiveDate` and `BacktestConfig::DEFAULT_END_DATE: NaiveDate`. Production callers: `BacktestConfig::default()` and `cs-cli/src/config/app.rs::AppConfig::to_backtest_config()`.
   - Zero unused public items or options.
4. **Error handling (R6):**
   - Out-of-range `hour > 23` or `minute > 59` in `MarketTime::new`, `TimingConfig::new`, or serde deserialization returns a typed `ValidationError` naming the offending field/value instead of panicking.
   - Compile-time `const` date/time definitions fail compilation if a literal is ever mistyped (zero runtime panic paths).
   - No substituted values or silent defaults.
5. **Reuse and removal (R1, R2, R9):**
   - Searched all callers of `MarketTime`, `TimingConfig`, `ValidationError`, `InvalidTime`, `test_fixtures`, and `Normal::` across `cs-*/src`, `cs-*/tests`, and `cs-*/examples`.
   - Reuses `MarketTime::MARKET_OPEN` in `cs-pricing/src/condition_pricer.rs` (removes duplicate `9:30:00` literal) and `BacktestConfig::DEFAULT_START_DATE`/`DEFAULT_END_DATE` in `cs-cli/src/config/app.rs` (removes duplicate `2020-01-01`/`2020-12-31` literals).
   - Removes `TimingConfig::validate() -> Result<(), String>` and unreachable `TimingSpecError::InvalidTime` (R2/R11), plus `TradingDate::with_time`'s `.expect("Valid market time")`.
6. **Tests and checks (R12):**
   - Red-phase tests before green-phase fixes:
     - `MarketTime`: unit tests for `MarketTime::new(24, 0)` / `MarketTime::new(10, 60)` returning `Err(ValidationError::InvalidMarketTime { .. })`, and serde deserialization of `{"hour":25,"minute":0}` failing instead of producing a panicking `MarketTime`.
     - `TimingConfig`: unit tests for `TimingConfig::new(25, 0, 15, 45)` / `TimingConfig::new(10, 60, 15, 45)` / `TimingConfig::new(10, 0, 24, 0)` / `TimingConfig::new(10, 0, 15, 60)` returning typed `Err(ValidationError::...)` naming the bad field, and round-trip serde test.
     - `cs-analytics`: unit test verifying `standard_normal_cdf` matches `Normal::new(0.0, 1.0).unwrap().cdf(x)` across `[-6.0, -2.0, -1.0, 0.0, 1.0, 2.0, 6.0]` to within `1e-15`.
     - Architecture guard: `bash scripts/check_arch.sh` with `PROD_MAX=0` fails before the cleanup (reporting 27 sites), passes after (0 sites), and a temporary probe adding one `.unwrap()` in production code fails closed; `cs-domain::entities::test_fixtures` `#[cfg(test)]` guard fails if `#[cfg(test)]` is removed.

---

## Implementation Plan (Logical Steps)

*(Ordered by concept; locked for `D-S02-1 = A` and `D-S02-2 = A`.)*

### Step 1 — `MarketTime` & `TimingConfig` validation and infallible accessors (`cs-domain` + callers)
- **Files:**
  - [`cs-domain/src/value_objects/primitives.rs`](../../../../cs-domain/src/value_objects/primitives.rs): add `ValidationError::InvalidMarketTime { hour: u32, minute: u32 }` and `ValidationError::InvalidTimingField { field: &'static str, value: u32, max: u32 }` (displaying e.g. `"{field} must be 0-{max} (got {value})"` so every existing field-name assertion in `cs-cli` and `cs-domain` continues to match).
  - [`cs-domain/src/datetime.rs`](../../../../cs-domain/src/datetime.rs):
    - Replace `TradingDate::unix_epoch()`'s `.unwrap()` with a compile-time `const UNIX_EPOCH: NaiveDate`.
    - Change `MarketTime` to store private `time: NaiveTime`, with `const fn from_hm_const(hour: u32, minute: u32) -> Self` for the 5 `pub const` constants (`DEFAULT_ENTRY`, `DEFAULT_HEDGE_CHECK`, `MARKET_OPEN`, `MARKET_CLOSE`, `EARLY_CLOSE`).
    - Add `#[serde(try_from = "RawMarketTime", into = "RawMarketTime")]` (`RawMarketTime { hour: u32, minute: u32 }`) to preserve JSON/TOML wire compatibility and validate on deserialize.
    - Change `MarketTime::new(hour: u32, minute: u32) -> Result<Self, ValidationError>`.
    - Add `pub fn hour(&self) -> u32` and `pub fn minute(&self) -> u32` (using `chrono::Timelike`).
    - Change `MarketTime::to_naive_time(&self) -> NaiveTime` to return `self.time` (removes line 233 `.unwrap()`).
    - Update `TradingDate::with_time(&self, time: &MarketTime)` to call `time.to_naive_time()` (removes line 109 `.expect("Valid market time")`).
    - Update `Display for MarketTime` and unit tests in `datetime.rs`.
  - [`cs-domain/src/value_objects/timing.rs`](../../../../cs-domain/src/value_objects/timing.rs):
    - Back `TimingConfig` with private `entry: MarketTime` and `exit: MarketTime`, with `#[serde(try_from = "RawTimingConfig", into = "RawTimingConfig")]`.
    - Add `TimingConfig::new(entry_hour: u32, entry_minute: u32, exit_hour: u32, exit_minute: u32) -> Result<Self, ValidationError>` (checking `entry_hour <= 23`, `entry_minute <= 59`, `exit_hour <= 23`, `exit_minute <= 59` with field-naming `ValidationError::InvalidTimingField`).
    - Add `entry_hour(&self) -> u32`, `entry_minute(&self) -> u32`, `exit_hour(&self) -> u32`, `exit_minute(&self) -> u32`.
    - Update `entry_time(&self) -> NaiveTime` and `exit_time(&self) -> NaiveTime` to return `self.entry.to_naive_time()` / `self.exit.to_naive_time()` (removes lines 72 and 76 `.unwrap()`).
    - Remove `TimingConfig::validate() -> Result<(), String>` (superseded by `TimingConfig::new`).
  - **Callers updated in the same step:**
    - [`cs-backtest/src/config/mod.rs`](../../../../cs-backtest/src/config/mod.rs): simplify `timing_spec()` to use `self.timing.entry_time()` and `self.timing.exit_time()`, and remove unreachable `TimingSpecError::InvalidTime`.
    - [`cs-backtest/tests/deterministic_core_calculations_spec.rs`](../../../../cs-backtest/tests/deterministic_core_calculations_spec.rs): replace `invalid_time.timing.entry_hour = 99` with `TimingConfig::new(99, 0, 15, 45).unwrap_err()` assertion.
    - [`cs-cli/src/config/app.rs`](../../../../cs-cli/src/config/app.rs): use `MarketTime::DEFAULT_ENTRY.hour()`/`minute()` and `cs_domain::TimingConfig::new(...)` in `TryFrom<RawTimingConfig>` and `to_backtest_config()`.
    - [`cs-cli/src/config/builder/tests.rs`](../../../../cs-cli/src/config/builder/tests.rs): use `t.hour()`/`t.minute()`.
    - [`cs-python/src/backtest.rs`](../../../../cs-python/src/backtest.rs): use `MarketTime::DEFAULT_ENTRY.hour()`/`minute()` in `#[pyo3(signature = ...)]` and `TimingConfig::new(...).map_err(|e| PyValueError::new_err(e.to_string()))?`.
    - [`cs-app/examples/run_backtest.rs`](../../../../cs-app/examples/run_backtest.rs) & [`cs-app/examples/run_matrix_and_evaluate.rs`](../../../../cs-app/examples/run_matrix_and_evaluate.rs): use `TimingConfig::new(14, 30, 14, 30)?`.
    - Test callers of `MarketTime::new(...)` in `cs-pricing/src/spread_pricer/tests.rs`, `cs-pricing/src/composite_pricer.rs`, `cs-studies/src/pricing_study.rs`, `cs-backtest/src/engine/matrix/fixtures_tests.rs`, `cs-backtest/tests/read_failures_stay_loud.rs` (switch to `MarketTime::MARKET_CLOSE` or `MarketTime::new(...).unwrap()` inside tests).
- **Red-phase tests:** Write tests in `cs-domain/src/datetime.rs` and `cs-domain/src/value_objects/timing.rs` asserting out-of-range `MarketTime` and `TimingConfig` inputs return `Err(ValidationError::...)` and serde rejects invalid `MarketTime` JSON.

### Step 2 — Non-constant unreachable `.unwrap()` cleanups (`fill.rs`, `minute_aligned_iv_use_case.rs`)
- **Files:**
  - [`cs-domain/src/value_objects/fill.rs:145`](../../../../cs-domain/src/value_objects/fill.rs#L145): replace `let longest = positive[2..].iter().max_by_key(|(_, v)| *v).unwrap();` with `if let Some(&(key, age)) = positive[2..].iter().max_by_key(|(_, v)| *v) { if age > self.surface_window_minutes { ... } }`.
  - [`cs-studies/src/minute_aligned_iv_use_case.rs:672-679`](../../../../cs-studies/src/minute_aligned_iv_use_case.rs#L672-L679): replace `if observations.is_empty() { return Ok(()); }` + `.min().unwrap()` / `.max().unwrap()` with `let Some((first, rest)) = observations.split_first() else { return Ok(()); };` + single-pass `fold` computing `(first_date, last_date)`.
- **Verification:** Existing `density_fill_validate_names_the_key_it_rejects` test and `cs-studies` test suite pass unchanged.

### Step 3 — Constant-literal `.unwrap()` cleanups (`black_scholes.rs`, `config/mod.rs`, `app.rs`, `spec.rs`, `condition_pricer.rs`)
- **Files:**
  - [`cs-analytics/src/black_scholes.rs:96,208,242`](../../../../cs-analytics/src/black_scholes.rs#L96): replace `Normal::new(0.0, 1.0).unwrap()` + `norm.cdf(...)` with private `#[inline] fn standard_normal_cdf(x: f64) -> f64 { 0.5 * statrs::function::erf::erfc(-x / std::f64::consts::SQRT_2) }`; remove unused `Normal`/`ContinuousCDF` imports if no longer referenced in non-test code. Add unit test checking exact parity against `Normal::new(0.0, 1.0).unwrap().cdf(x)`.
  - [`cs-backtest/src/config/mod.rs:313-314`](../../../../cs-backtest/src/config/mod.rs#L313-L314): define `BacktestConfig::DEFAULT_START_DATE` (`2020-01-01`) and `BacktestConfig::DEFAULT_END_DATE` (`2020-12-31`) via `const` `match NaiveDate::from_ymd_opt(...)` and use them in `BacktestConfig::default()`.
  - [`cs-cli/src/config/app.rs:660-661`](../../../../cs-cli/src/config/app.rs#L660-L661): reuse `cs_backtest::BacktestConfig::DEFAULT_START_DATE` and `cs_backtest::BacktestConfig::DEFAULT_END_DATE`.
  - [`cs-domain/src/trading_period/spec.rs:93-114`](../../../../cs-domain/src/trading_period/spec.rs#L93-L114): define module-private `const DEFAULT_PERIOD_ENTRY_TIME: NaiveTime` (`09:35`) and `const DEFAULT_PERIOD_EXIT_TIME: NaiveTime` (`15:55`) and use them in `pre_earnings_default`, `post_earnings_default`, and `cross_earnings_default`.
  - [`cs-pricing/src/condition_pricer.rs:72`](../../../../cs-pricing/src/condition_pricer.rs#L72): replace `NaiveTime::from_hms_opt(9, 30, 0).unwrap()` with `cs_domain::MarketTime::MARKET_OPEN.to_naive_time()`.

### Step 4 — Pin `test_fixtures.rs` `#[cfg(test)]` gate and lower `PROD_MAX` to `0` (`scripts/check_arch.sh`, `CONSTRAINTS.md`)
- **Files:**
  - [`scripts/check_arch.sh:230`](../../../../scripts/check_arch.sh#L230): add `"test_fixtures.rs"` to the test-filename skip tuple in `prod_code_check`.
  - [`scripts/check_arch.sh`](../../../../scripts/check_arch.sh) (beside `cs-domain::testing is feature-gated` at line 300): add a fail-closed guard checking `grep -B1 '^pub(crate) mod test_fixtures;' cs-domain/src/entities.rs | grep -q 'cfg(test)'` so `test_fixtures.rs` can never silently become production code.
  - [`scripts/check_arch.sh:267`](../../../../scripts/check_arch.sh#L267): change `PROD_MAX=27 prod_code_check "no new unwrap() in production code" '\.unwrap\(\)'` to `prod_code_check "no unwrap() in production code" '\.unwrap\(\)'` (default `PROD_MAX=0`).
  - [`CONSTRAINTS.md:24`](../../../../CONSTRAINTS.md#L24): update the `.unwrap()` floor row from `at most 27 lines` to `0 lines` with the updated date and reason.
- **Verification:**
  - `bash scripts/check_arch.sh` passes at `PROD_MAX=0`.
  - Negative probe: temporarily inserting a `.unwrap()` in a production file causes `bash scripts/check_arch.sh` to fail on `"no unwrap() in production code"`, and reverting restores pass.

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT add** the new falling caps for `unwrap_or(0.0)` or `Result<_, String>`, the `env::var`/`home_dir` check, `cargo machete`, or the extended maths-in-entrypoint check (`TRG-09` — handled in `S03`).
- **Do NOT convert** unrelated `Result<_, String>` signatures (e.g., `DensityFill::validate`, `VehicleSpec::parse_for_schedule`) — out of scope for `S02`.
- **Do NOT change** `.unwrap()` calls inside `#[cfg(test)]` modules, `tests/` integration tests, or `test_fixtures.rs`.
- **Do NOT touch** pricing math, signal selection, BPR/margin calculations, or P&L semantics.

---

## Verification & Parity Checklist

1. **Targeted unit & integration tests:**
   - `cargo test -p cs-domain -p cs-analytics -p cs-pricing -p cs-studies -p cs-backtest -p cs-cli`
   - `cargo test -p cs-cli --features experimental-cli`
2. **Executable artifact runtime checks (modified examples & Python build):**
   - `cargo run --no-default-features -p cs-app --example run_backtest` (exit 0)
   - `cargo run --no-default-features -p cs-app --example run_matrix_and_evaluate` (exit 0)
   - `scripts/check.sh fast` (verifies `cs-python` compiles under `PYO3_PYTHON` Python 3.13 + `cargo fmt --all -- --check`)
3. **Architecture & guard checks:**
   - `bash scripts/check_arch.sh` (passes with `PROD_MAX=0` and `test_fixtures` `#[cfg(test)]` guard)
   - Negative guard probe confirming 1 added production `.unwrap()` fails `scripts/check_arch.sh` (reverted immediately)
4. **Full repository gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=bc9c13648f81cad06ee889c5e17e7c7a6c878d29 bash scripts/check.sh full`
5. **Reference runs (`CONSTRAINTS.md` — expected movement: none, exact equality on all counted values):**
   - Demo: `bash scripts/demo_command.sh` (matches `fixtures/demo_golden.txt`)
   - Reference config: `cs backtest $REF`
   - Attribution, sticky strike: `cs backtest $REF --pricing-model sticky-strike --attribution --output $OUT` + `jq` totals
   - Matrix, all default vehicles: `cs matrix $REF`

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6, 2026-12-30.
- **Git state:** `HEAD` equals the base commit `bc9c136`. Every change is uncommitted.

### Red phase
- `cargo test -p cs-domain --lib market_time_deserialize`: `called Result::unwrap_err() on an Ok value: MarketTime { hour: 25, minute: 0 }` (1 failed).
- `cargo test -p cs-domain --lib timing_config_new`: `error[E0599]: no associated function or constant named new found for struct TimingConfig`.
- `bash scripts/check_arch.sh` with the ceiling at 0: exit 1, `FAIL [no unwrap() in production code]`, listing the 27 sites of the plan.
- `fill.rs` and the HV date range have no red test: the plan shows they cannot panic.

### Files by step
1. `MarketTime` and `TimingConfig`: `cs-domain` (`datetime.rs`, `timing.rs`, `primitives.rs`), `cs-backtest` (`config/mod.rs`, three test files), `cs-cli` (`config/app.rs`, `config/builder/tests.rs`), `cs-python/src/backtest.rs`, both `cs-app` examples, and test callers in `cs-pricing` and `cs-studies` (including `atm_iv_use_case.rs`, which the plan did not list).
2. `fill.rs`, `minute_aligned_iv_use_case.rs`.
3. `black_scholes.rs`, `config/mod.rs`, `app.rs`, `spec.rs`, `condition_pricer.rs`.
4. `scripts/check_arch.sh`, `CONSTRAINTS.md`.

### Verification
- `CARGO_LOCKED=1 CHECK_BASE=bc9c136... bash scripts/check.sh full`: exit 0. 1037 passed, 0 failed, 14 ignored (baseline 15). Includes the experimental CLI tests, library examples and `guard`.
- `run_backtest` and `run_matrix_and_evaluate` with `--no-default-features`: exit 0.
- `bash scripts/check_arch.sh`: exit 0 at ceiling 0.
- Negative probe 1: one `.unwrap()` added to `spec.rs` fails the guard. Reverted.
- Negative probe 2: removing `#[cfg(test)]` from `test_fixtures` fails the new guard. Reverted.
- Reference runs before and after (demo, reference config, attribution with its `jq` totals, matrix): identical apart from the temporary output path in the attribution log.

### Significant results
None.

### Checks not run
None.

### Deviations / Out-of-Scope Observations
- **The plan was wrong about `spec.rs:114`.** The cross-earnings default exit is 09:35, not 15:55. The code keeps 09:35 (`DEFAULT_PERIOD_ENTRY_TIME`, with a comment). The validator may want the owner to confirm that 09:35 is intended.
- `TradingDate::unix_epoch` uses the `const` form of the plan.
- `standard_normal_cdf_matches_statrs` asserts exact equality, stricter than the planned `1e-15`.
- `timing_config_validate_names_the_bad_field` is replaced by `timing_config_new_names_the_bad_field`, because `validate()` is removed. In `deterministic_core_calculations_spec.rs` the assertion on `TimingSpecError::InvalidTime` is replaced by one on `TimingConfig::new`, because that variant is removed. The commit message must say so.
- Error text changed: a bad timing value in Python now reads `entry_hour must be 0-23 (got 25)` from `ValidationError`.

---

## Validation Report

- **Validator:** Gemini Neon (Medium) — 2026-12-30
- **Verdict:** **PASS**

### Audit Checklist

- **Git & Preflight:** `HEAD` equals `bc9c13648f81cad06ee889c5e17e7c7a6c878d29` (`Base Commit`) on branch `chore/hardened-gates-and-clean-design-checks`. All 26 modified files + `S02-plan.md` remain uncommitted (`S02-plan.md` is not ignored by `.gitignore`).
- **Owner Decisions:**
  - `D-S02-1 = A`: Faithfully implemented. `MarketTime` (`cs-domain/src/datetime.rs:48-76,249-265`) and `TimingConfig` (`cs-domain/src/value_objects/timing.rs:11-97`) store private validated fields with `new(...) -> Result<Self, ValidationError>`, `#[serde(try_from = ..., into = ...)]`, infallible `to_naive_time()`/`entry_time()`/`exit_time()`/`with_time()`, and all callers updated across `cs-backtest`, `cs-cli`, `cs-python`, `cs-app` examples, `cs-pricing`, and `cs-studies`. `TimingConfig::validate()` and unreachable `TimingSpecError::InvalidTime` are removed.
  - `D-S02-2 = A`: Faithfully implemented. All 27 counted production `.unwrap()` sites eliminated; `test_fixtures.rs` is the sole file of that name in the workspace (`find` verified) and is skipped in `prod_code_check` (`scripts/check_arch.sh:228`) paired with a fail-closed `#[cfg(test)]` guard (`scripts/check_arch.sh:319-323`); `PROD_MAX` lowered from `27` to `0` in `scripts/check_arch.sh:273` and `CONSTRAINTS.md:24`.
- **Spec Rules & Acceptance Invariants:** All `S02` card invariants and `TRG-08` requirements satisfied. Zero silent fallbacks, zero new suppressions/skips/stubs (`guard: ok`, 14 ignored <= 15 baseline, 0 compiler warnings across all 15 crates).
- **Scope:** Strictly scoped to `TRG-08` and callers of `MarketTime`/`TimingConfig`. Zero `S03` (`TRG-09`) or unrelated changes.
- **Parity & Significant Results:** All four `CONSTRAINTS.md` reference runs independently re-executed and match expected outputs with zero movement; `Significant results: none`.
- **Docs & Links:** `CONSTRAINTS.md`, `STATUS.md`, `AUDIT-hardened-gates-and-clean-design-checks.md`, `S02-prod-unwrap-audit-and-ceiling-reduction.md`, and `S02-plan.md` are consistent with **0 broken relative links** (verified programmatically across all 5 initiative docs).

### `clean-design` Checklist

| Rule | Answer | `file:line` Evidence |
|---|---|---|
| R1 | **yes** | `standard_normal_cdf` (`cs-analytics/src/black_scholes.rs:16`), `BacktestConfig::DEFAULT_START_DATE`/`DEFAULT_END_DATE` (`cs-backtest/src/config/mod.rs:312-313`, reused in `cs-cli/src/config/app.rs:655-656`), `MarketTime::MARKET_OPEN` reused in `cs-pricing/src/condition_pricer.rs:72`, `ValidationError::InvalidMarketTime`/`InvalidTimingField` (`cs-domain/src/value_objects/primitives.rs:29-36`), `DEFAULT_PERIOD_ENTRY_TIME`/`EXIT_TIME` (`cs-domain/src/trading_period/spec.rs:10-17`). Search: `rg -n 'standard_normal_cdf\|DEFAULT_START_DATE\|DEFAULT_END_DATE\|from_ymd_opt\(2020\|InvalidTimingField\|InvalidMarketTime\|InvalidTime\|test_fixtures' cs-*/src cs-*/tests cs-*/examples scripts/`. |
| R2 | **yes** | `TimingConfig::validate()` (`cs-domain/src/value_objects/timing.rs`), unreachable `TimingSpecError::InvalidTime` (`cs-backtest/src/config/mod.rs`), and `.expect("Valid market time")` (`cs-domain/src/datetime.rs:139`) deleted; all callers migrated. |
| R3 | **yes** | `cs-cli/src/config/app.rs:145-151,646-656` and `cs-python/src/backtest.rs:271-277` delegate validation and default dates to `cs-domain` and `cs-backtest`. |
| R4 | **yes** | Zero new crate dependencies; all imports point inward (`python3 scripts/check_dependencies.py`: 4 passed, 0 failed). |
| R5 | **yes** | `MarketTime` (`cs-domain/src/datetime.rs:48-76,249-253`) and `TimingConfig` (`cs-domain/src/value_objects/timing.rs:11-50,62-84`) validate in both `new(...)` and `#[serde(try_from = ...)]`; compile-time constants (`from_hm_const`, `const_date`, `UNIX_EPOCH`, `DEFAULT_PERIOD_*`) fail compilation on invalid literals. |
| R6 | **yes** | Invalid times return typed `ValidationError` (`cs-domain/src/datetime.rs:252`, `cs-domain/src/value_objects/timing.rs:75`) with no substituted values; structurally non-empty `.unwrap()` sites in `fill.rs:145` and `minute_aligned_iv_use_case.rs:673-678` use structural pattern matching. |
| R7 | **yes** | Every new constructor, accessor, and constant has production callers and works as documented; both modified `cs-app` examples execute cleanly. |
| R8 | **n/a** | No trait interface added or modified. |
| R9 | **yes** | `TimingConfig::new` validates all 4 wire fields in one table (`cs-domain/src/value_objects/timing.rs:68-77`); `TimingSpecError` has no dead variant (`cs-backtest/src/config/mod.rs:94-100`). |
| R10 | **yes** | Each changed module retains one clear job: `datetime.rs` (market date/time value objects), `timing.rs` (entry/exit timing config), `primitives.rs` (domain validation errors), `fill.rs` (fill policy validation), `spec.rs` (trading period spec), `black_scholes.rs` (BS pricing/Greeks), `condition_pricer.rs` (condition pricing/lookback), `config/mod.rs` (backtest config), `app.rs`/`backtest.rs` (CLI/Python config adapters), `minute_aligned_iv_use_case.rs` (minute-aligned IV/HV study), `check_arch.sh` (architecture guards). |
| R11 | **yes** | Every new public item (`MarketTime::new`/`hour`/`minute`, `TimingConfig::new`/`entry_hour`/`entry_minute`/`exit_hour`/`exit_minute`, `BacktestConfig::DEFAULT_START_DATE`/`DEFAULT_END_DATE`, `ValidationError::InvalidMarketTime`/`InvalidTimingField`) has production callers and 0 warnings across all 15 crates. |
| R12 | **yes** | Red-phase tests failed before the fix; `scripts/check_arch.sh:228,273,319` enforces `PROD_MAX=0` and `#[cfg(test)]` on `test_fixtures` fail-closed. |

### Independent Verification Results

- `CARGO_LOCKED=1 CHECK_BASE=bc9c13648f81cad06ee889c5e17e7c7a6c878d29 bash scripts/check.sh full`: **exit 0** (41s)
  - `check_dependencies.py`: 4 passed, 0 failed (`test_check_dependencies.py`: 17 passed)
  - `check_public_api.sh`: 89 files clean (`api-purity` tests: 5 passed)
  - `check_arch.sh`: `OK no unwrap() in production code` (ceiling 0), `OK cs-domain::entities::test_fixtures is test-only`, all 15 crates including `cs-python` at 0 warnings
  - `cargo test --workspace`: 43 suites, 912 passed, 0 failed, 14 ignored (ceiling 15)
  - `cargo test -p cs-cli --features experimental-cli`: 120 passed, 0 failed
  - `library_examples: ok`, `guard: ok`
- Modified examples run directly:
  - `cargo run --locked --no-default-features -p cs-app --example run_backtest`: **exit 0** (`opportunities: 1`, `trades entered: 1`, `total P&L: -99.00`)
  - `cargo run --locked --no-default-features -p cs-app --example run_matrix_and_evaluate`: **exit 0** (`2 opportunities, 2 executed, 0 dropped`)
- Reference runs (`CONSTRAINTS.md`):
  - **Demo** (`bash scripts/demo_command.sh`): **exit 0**, matches `fixtures/demo_golden.txt` (`Total P&L $-99.00`, `Mean Return (simple) -6.45%`, `Mean Daily Return -1.1043%`).
  - **Reference config**: **exit 0** (`Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Total P&L (with hedge) $66.55`, `Mean Return (simple) -11.00%`).
  - **Attribution, sticky strike**: **exit 0** (`Total P&L $60.82`; `jq` totals: `total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66`).
  - **Matrix, all default vehicles**: **exit 0** (`Opportunities: 99 | Executed: 91 | Dropped: 8`, all 11 vehicles identical).

### Disposition of Implementer Deviations

- **`spec.rs:114` (`cross_earnings_default` keeps `09:35` `DEFAULT_PERIOD_ENTRY_TIME`):** **Accepted.** Preserves exact pre-existing behavior (the plan misstated the original literal as `15:55`).
- **`TradingDate::unix_epoch` `const` form & exact equality in `standard_normal_cdf_matches_statrs`:** **Accepted.** Matches plan / strictly stronger test.
- **Test replacements (`timing_config_validate_names_the_bad_field` → `timing_config_new_names_the_bad_field`, `TimingSpecError::InvalidTime` → `TimingConfig::new` in `deterministic_core_calculations_spec.rs`):** **Accepted.** Direct consequence of `D-S02-1=A`; commit message must state both replacements per `CONSTRAINTS.md`.
- **Python error text (`entry_hour must be 0-23 (got 25)`) & `cs-studies/src/atm_iv_use_case.rs:409` test caller:** **Accepted.** Required by `D-S02-1=A`.

### Checks Still Not Run

None.

### Provisional Review Notes Logged

None.
