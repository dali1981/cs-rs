# S02 Execution Plan: pricing constants and checked conversions

- **Session Card:** [`S02-pricing-constants-and-checked-conversions.md`](S02-pricing-constants-and-checked-conversions.md)
- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (R2, R6 rate, R8)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **State:** Committed (`4aabfdf`)
- **Target Branch:** `refactor/one-definition` · **Base Commit:** `06553b6` (`CHECK_BASE=0917d9c`)
- **Numbers Move:** No (strict parity session)
- **Planner:** Gemini Neon (Agent Session 1) · **Implementer:** Agent Session 2 · **Validator:** Gemini Neon (Agent Session 3)

> **Note for Implementer & Validator on Pre-Existing Working Tree Docs:** Before `implement` begins, the planning step intentionally updated/created these planning & program-handoff docs (zero source code modified): `.agents/skills/session-execution/SKILL.md`, `work/active/one-definition/sessions/S02-plan.md`, `work/specs/SPEC-one-definition.md`, `work/specs/PROGRAM-review-remediation.md`, and `work/review/2026-12-28/s02-deferred-conversions-and-newtypes.md`. Preserve them as part of the uncommitted session work.

---

## Owner Decisions

> All decisions below were approved by the owner on **2026-12-28**. Zero `OPEN` decisions remain.

| ID | Question | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D1` | `DOM-06` money/unit newtypes (`PerShare`, `PerContract`, `Shares`, `Ratio`, `Symbol`) across 7 crates: in scope for S02? | **A:** Out of scope — defer to Initiative #6 (`nothing-stale`); do only R2's checked conversions here.<br>**B:** Implement money/unit newtypes in S02. | **A** (matches `SPEC-one-definition.md` & `S02` card) | **`A` (Approved 2026-12-28)** — tracked in [`PROGRAM-review-remediation.md`](../../../specs/PROGRAM-review-remediation.md) (#6) & [`s02-deferred-conversions-and-newtypes.md`](../../../review/2026-12-28/s02-deferred-conversions-and-newtypes.md) |
| `D-S02-1` | Market close canonical owner: S02 card says "market close in `cs-pricing`", but `cs_domain::MarketTime::MARKET_CLOSE` (`cs-domain/src/datetime.rs:216`) already defines `16:00 ET` and is used by `TradingTimestamp::years_to_market_close_expiry` & `TradingCalendar`. | **A:** Keep `cs_domain::MarketTime::MARKET_CLOSE` as the sole canonical owner; replace all 6 production `MarketTime::new(16, 0)` calls in `cs-pricing` & `cs-studies` with `MarketTime::MARKET_CLOSE` and ban `MarketTime::new(16, 0)` in production `cs-*/src/`.<br>**B:** Also add `pub const DEFAULT_MARKET_CLOSE: MarketTime = MarketTime::MARKET_CLOSE;` in `cs-pricing`. | **A** (avoids creating a second named definition) | **`A` (Approved 2026-12-28)** |
| `D-S02-2` | `Strike -> f64` (`DOM-06`): `Decimal -> f64` cannot fail for any constructible `Strike` in `rust_decimal 1.39.0`, yet `impl From<Strike> for f64` contains `.unwrap_or(0.0)`. | **A:** Remove `impl From<Strike> for f64`, add `Strike::to_f64(&self) -> Option<f64>` (`f64::try_from(self.0).ok().filter(\|v\| v.is_finite() && *v > 0.0)`), and update the 6 production + 3 test call sites (including propagating `Result`/`Option` from `delta_providers/common.rs` instead of `.unwrap_or(0.0)`).<br>**B:** Keep `From<Strike> for f64` with `.expect(...)` (no caller signature changes, but keeps infallible coercion flagged by `DOM-06`). | **A** (eliminates every silent `0.0` substitute on strike paths) | **`A` (Approved 2026-12-28)** |
| `D-S02-3` | `cs-python/src/analytics.rs:17,84` PyO3 signature `#[pyo3(signature = (..., risk_free_rate=0.05))]`. | **A:** Replace `0.05` with `DEFAULT_RISK_FREE_RATE` in `#[pyo3(signature = ...)]`; if PyO3 0.22 rejects a const path in `signature`, use `risk_free_rate = None` (`Option<f64>`) defaulting to `DEFAULT_RISK_FREE_RATE` in the body.<br>**B:** Leave the Python FFI signature literal `0.05` and exempt `cs-python/src/analytics.rs` in `check_arch.sh`. | **A** (zero production rate `0.05` literals anywhere) | **`A` (Approved 2026-12-28)** |

---

## Finding Provenance & Phase 0 Discovery

### Provenance

| Finding | Source Review Report | Crates / Layers in S02 |
|---|---|---|
| `PRC-13` | [`work/review/2026-12-26/01-cleanup/03-analytics-and-pricing.md`](../../../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md) | `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-backtest`, `cs-cli`, `cs-studies`, `cs-python` |
| `STR-08` (rate only; attribution model is S06) | [`work/review/2026-12-26/01-cleanup/04-strategy-and-position.md`](../../../review/2026-12-26/01-cleanup/04-strategy-and-position.md) | `cs-position` (`hedging/engine.rs`, `attribution/mod.rs`) |
| `DOM-06` (checked conversions only; newtypes deferred per `D1`) | [`work/review/2026-12-26/01-cleanup/02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md) | `cs-domain` (`value_objects.rs`, `strike_selection/mod.rs`), `cs-pricing`, `cs-strategy`, `cs-position`, `cs-data-ib` |

### Verified Dependency Graph

Every crate that references risk-free rate (`cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-cli`, `cs-studies`, `cs-python`) already depends on `cs-analytics` in its `Cargo.toml`. Zero new crate dependencies are needed.

### Exact Production Site Inventory

#### 1. Risk-Free Rate (`DEFAULT_RISK_FREE_RATE = 0.05` → canonical owner: `cs-analytics`)

- **New canonical constant:** `pub const DEFAULT_RISK_FREE_RATE: f64 = 0.05;` in `cs-analytics/src/black_scholes.rs`, re-exported at `cs_analytics::DEFAULT_RISK_FREE_RATE` (`cs-analytics/src/lib.rs`).
- **Duplicate named constants to delete (2):**
  - `cs-strategy/src/surface_features.rs:8` (`pub const DEFAULT_RISK_FREE_RATE: f64 = 0.05;`) + remove re-export in `cs-strategy/src/lib.rs:20` (confirmed zero external callers across workspace) + update `cs-strategy/src/vehicle.rs:22` to import `cs_analytics::DEFAULT_RISK_FREE_RATE`.
  - `cs-cli/src/output/structured_df.rs:17` (`pub const DEFAULT_RISK_FREE_RATE: f64 = 0.05;`) + update `cs-cli/src/commands/investment.rs:28` to import `cs_analytics::DEFAULT_RISK_FREE_RATE`.
- **Production `0.05` rate literals to replace (15 sites across 8 files):**
  - `cs-analytics/src/black_scholes.rs:28` (`BSConfig::default`)
  - `cs-analytics/src/iv_model.rs:255` (`StickyDeltaPricing::default`)
  - `cs-strategy/src/selection/atm.rs:27, 37` (`ATMStrategy::default`, `ATMStrategy::new`)
  - `cs-strategy/src/selection/delta.rs:54, 68, 84` (`DeltaStrategy::default`, `fixed`, `scanning`)
  - `cs-position/src/hedging/engine.rs:120, 143, 161, 171, 182` (all 5 `DeltaComputation` providers)
  - `cs-position/src/attribution/mod.rs:84` (`compute_position_attribution`)
  - `cs-backtest/src/investment/portfolio_allocator.rs:85` (`PortfolioAllocatorConfig::default`)
  - `cs-python/src/analytics.rs:17, 84` (`py_bs_price`, `py_bs_greeks` — per `D-S02-3`)
- **Already canonical / untouched non-rate `0.05` literals:**
  - `cs-studies/src/pricing_study.rs:191` already reads `BSConfig::default().risk_free_rate`.
  - Non-rate `0.05` values (wing pct `0.05`, ATM tolerance `0.05`, IV slope `0.05`, CVaR `0.05`, `MIN_SCENARIO_IV = 0.05`, half-spread `0.05`, backwardation threshold `0.05`, quantile `0.05`, slippage `0.05`) are NOT risk-free rates and stay untouched.

#### 2. Market Close (`16:00 ET` → canonical owner: `cs_domain::MarketTime::MARKET_CLOSE`)

- **Existing canonical owner:** `cs-domain/src/datetime.rs:216` (`MarketTime::MARKET_CLOSE`). Already used by `TradingTimestamp::years_to_market_close_expiry` (`:161`) and `TradingCalendar` (`timing/trading_calendar.rs:72`).
- **Inline `MarketTime::new(16, 0)` production sites to replace (6 sites across 5 files):**
  - `cs-pricing/src/spread_pricer.rs:115` (`SpreadPricer::new`)
  - `cs-pricing/src/iv_surface_builder.rs:27` (`build_iv_surface`)
  - `cs-pricing/src/iv_surface_builder.rs:138` (`build_iv_surface_with_spots`)
  - `cs-studies/src/atm_iv_use_case.rs:73, 85` (`with_bs_config`, `from_shared`)
  - `cs-studies/src/minute_aligned_iv_use_case.rs:402` (`get_representative_spot`)
  - `cs-studies/src/pricing_study.rs:192` (`evaluate_sample`)

#### 3. IV Solver Bounds (`BSConfig`) vs. Surface Acceptance Bounds (`IVValidator`)

- **Solver bounds (`0.0001..5.0`):** owned solely by `BSConfig` in `cs-analytics/src/black_scholes.rs:29-30`. Add associated constants `BSConfig::DEFAULT_MIN_IV = 0.0001` and `BSConfig::DEFAULT_MAX_IV = 5.0` and use them in `BSConfig::default()`. Verified zero other production occurrences (`atm_iv_computer.rs` already reads `self.bs_config.min_iv`/`max_iv`).
- **Surface acceptance bounds (`0.01..5.0`):** owned solely by `IVValidator` in `cs-pricing/src/iv_validation.rs:24-29` (the inline copy in `SpreadPricer::build_iv_surface` was already deleted in S01 `e52f7a9`). Add `IVValidator::DEFAULT_MIN_IV = 0.01` and `IVValidator::DEFAULT_MAX_IV = 5.0`, use them in `IVValidator::default()`, and update the hardcoded log literal in `cs-pricing/src/iv_surface_builder.rs:232` to interpolate `IVValidator::DEFAULT_MIN_IV` / `IVValidator::DEFAULT_MAX_IV`.

#### 4. Silent Numeric Conversion Fallbacks (Surface, Model, and Strike Paths)

- **Honest Phase 0 Proof on `Strike` (`Decimal -> f64`):**
  - `Strike` wraps a positive `rust_decimal::Decimal` (`1.39.0`), whose 96-bit mantissa + scale `0..=28` restricts every constructible value to `[1e-28, 7.9228162514264337593543950335e28]` with no `NaN` or `Inf`. Every value lies deep inside IEEE 754 `f64`'s finite range `[2.225e-308, 1.797e308]`, so `Decimal -> f64` conversion on a validated `Strike` cannot fail for any constructible value.
  - **Action:** Document this honestly in `STATUS.md` instead of inventing a contrived failing test for `Strike::to_f64`. Still remove `unwrap_or(0.0)` so no strike path fabricates `0.0` structurally.
- **Reproducible silent-fallback sites (surface & model — CAN be pinned with genuine red-phase tests):**
  1. `cs-analytics/src/iv_surface.rs:21-32` (`IVPoint::moneyness` / `is_atm`): currently returns `1.0` when `underlying_price.is_zero()` or conversion/division fails (and panics on `Decimal` division overflow!).
     - Callers verified across entire workspace:
       - `cs-analytics/src/iv_model.rs:138` (`interpolate_moneyness_at_expiry`)
       - `cs-pricing/src/condition_pricer.rs:88, 114` (`reference_otm_atm_iv`)
       - `cs-strategy/src/rules/evaluator.rs:289, 299-300` (`get_atm_iv_for_expiration`)
       - `cs-analytics/src/iv_surface.rs:338, 353` (unit tests)
  2. `cs-analytics/src/iv_surface.rs:140` (`IVSurface::get_iv_by_moneyness_ttm`): `self.spot_price.try_into().unwrap_or(0.0)` + accepts zero/negative `spot_price` by silently querying `strike = 0.0`.
  3. `cs-analytics/src/iv_surface.rs:198-204` (`IVSurface::interpolate_strike`): `(u.strike - l.strike).try_into().unwrap_or(1.0)` and `((target_strike - l.strike) / (u.strike - l.strike)).try_into().unwrap_or(0.5)` — unchecked `Decimal` subtraction/division overflows/panics on extreme strikes instead of returning `None`.
  4. `cs-analytics/src/delta_surface.rs:45, 56` (`DeltaVolSurface::from_iv_surface`): `surface.spot_price().try_into().unwrap_or(0.0)` and `point.strike.try_into().unwrap_or(0.0)` — when `spot_price <= 0`, silently substitutes `0.0` and misclassifies OTM quotes before slice construction.
  5. `cs-analytics/src/iv_model.rs:272` (`StickyDeltaPricing::build_delta_smile`): `surface.spot_price().try_into().unwrap_or(0.0)`.
- **Strike conversion fallback sites (per `D-S02-2` Option A):**
  6. `cs-domain/src/value_objects.rs:50-54`: `impl From<Strike> for f64` (`s.0.try_into().unwrap_or(0.0)`) → replace with `Strike::to_f64(&self) -> Option<f64>`.
  7. `cs-domain/src/strike_selection/mod.rs:271-272` (`find_closest_strike`): use `Strike::to_f64()` via `filter_map`.
  8. `cs-pricing/src/spread_pricer.rs:223` (`(*strike).into()`) and `:319` (`p.strike.try_into().unwrap_or(0.0)` in diagnostic log → log `Vec<Decimal>` directly without lossy conversion).
  9. `cs-pricing/src/condition_pricer.rs:405` (`short_meta.strike.into()`): checked `to_f64()`.
  10. `cs-strategy/src/selection/atm.rs:73` (`spot.value.try_into().unwrap_or(0.0)`), `:82` (`short_atm_strike.into()`), `:113-114` (`f64::from(**a)` → reuse `find_closest_strike` or `to_f64()`).
  11. `cs-position/src/hedging/delta_providers/common.rs:93, 141` (`leg.strike.value().to_f64().unwrap_or(0.0)`): change `compute_position_delta_uniform_vol`, `compute_position_delta_with_vol_lookup`, and `compute_position_delta_from_leg_vols` to return `Result<f64, String>` (all 4 callers — `entry_volatility.rs`, `current_hv.rs`, `current_market_iv.rs`, `historical_average_iv.rs` — already return `Result<f64, String>`).
  12. `cs-data-ib/src/ib_options_repo.rs:170` (`s.strike.to_f64().unwrap_or(0.0)`): `filter_map` skipping non-finite / non-positive strikes.

---

## Implementation Plan (Logical Steps)

> Do **not** commit between steps. Execute red-phase tests/guards before fixes.

### Step 1 — Add Production-Only Architecture Guards (`scripts/check_arch.sh`) [Red Phase First]

Add a `prod_code_check` helper in `scripts/check_arch.sh` that strips `//` comments, skips test-only files (`tests.rs`, `*_tests.rs`, `**/tests/**/*.rs`, `testing.rs`), and skips `#[cfg(test)]` blocks by tracking brace depth (supporting an optional list of allowed owner file paths).

Add S02 guards (verify they **FAIL** before Steps 2–4 and **PASS** after):
1. **Single risk-free rate definition:**
   - `const\s+DEFAULT_RISK_FREE_RATE\b` allowed ONLY in `cs-analytics/src/black_scholes.rs`.
   - `risk_free_rate\s*[:=]\s*0\.05\b` banned across ALL production `cs-*/src/` (including `cs-python/src/analytics.rs`, per `D-S02-3 = A`).
   - Positional `, 0\.05\b` or standalone `^\s*0\.05\s*,?$` banned in production code of `cs-position/src/hedging/engine.rs` and `cs-position/src/attribution/mod.rs`.
2. **Single market close definition:**
   - `MarketTime::new\(\s*16\s*,\s*0\s*\)` banned across all production `cs-*/src/` (canonical owner `cs-domain/src/datetime.rs` uses struct literal `MarketTime { hour: 16, minute: 0 }`).
3. **Single solver & surface IV bounds definitions:**
   - `min_iv\s*:\s*0\.0001\b` banned in production `cs-*/src/` outside `cs-analytics/src/black_scholes.rs`.
   - `(min_iv\s*:\s*0\.01\b|0\.01\s*\.\.=?\s*5\.0)` banned in production `cs-*/src/` outside `cs-pricing/src/iv_validation.rs`.
4. **No silent `0.0`/`0.5`/`1.0` numeric fallbacks in surface, model, and strike paths:**
   - `unwrap_or\(\s*(0\.0|0\.5|1\.0)\s*\)` banned in production code of:
     - `cs-analytics/src/iv_surface.rs`
     - `cs-analytics/src/delta_surface.rs`
     - `cs-analytics/src/iv_model.rs`
     - `cs-pricing/src/spread_pricer.rs`
     - `cs-position/src/hedging/delta_providers/common.rs`
     - `cs-data-ib/src/ib_options_repo.rs`
   - `impl\s+From<Strike>\s+for\s+f64` banned in `cs-domain/src/` (under `D-S02-2` Option A).
   - Verify with a quick synthetic check (or existing `#[cfg(test)]` literals like `0.05` and `MarketTime::new(16, 0)` in `cs-pricing/src/spread_pricer/tests.rs` and `cs-analytics/src/black_scholes.rs`) that `prod_code_check` does NOT reject test literals.

### Step 2 — Consolidate Pricing Constants (`PRC-13`, `STR-08` rate)

1. **`cs-analytics`:**
   - In `cs-analytics/src/black_scholes.rs`: add `pub const DEFAULT_RISK_FREE_RATE: f64 = 0.05;`, plus `BSConfig::DEFAULT_MIN_IV = 0.0001` and `BSConfig::DEFAULT_MAX_IV = 5.0`. Use all three in `BSConfig::default()`.
   - In `cs-analytics/src/lib.rs`: re-export `DEFAULT_RISK_FREE_RATE`.
   - In `cs-analytics/src/iv_model.rs:255`: use `crate::DEFAULT_RISK_FREE_RATE`.
2. **`cs-pricing`:**
   - In `cs-pricing/src/iv_validation.rs`: add `pub const DEFAULT_MIN_IV: f64 = 0.01;` and `pub const DEFAULT_MAX_IV: f64 = 5.0;` on `IVValidator`, use in `IVValidator::default()`.
   - In `cs-pricing/src/spread_pricer.rs:115`: replace `MarketTime::new(16, 0)` with `MarketTime::MARKET_CLOSE`.
   - In `cs-pricing/src/iv_surface_builder.rs:27, 138`: replace `MarketTime::new(16, 0)` with `MarketTime::MARKET_CLOSE`; update debug log at `:232` to format `IVValidator::DEFAULT_MIN_IV` / `IVValidator::DEFAULT_MAX_IV`.
3. **`cs-strategy`:**
   - Delete `pub const DEFAULT_RISK_FREE_RATE` from `cs-strategy/src/surface_features.rs:8` and its re-export from `cs-strategy/src/lib.rs:20`.
   - Import `cs_analytics::DEFAULT_RISK_FREE_RATE` in `surface_features.rs`, `vehicle.rs`, `selection/atm.rs` (`:27, 37`), and `selection/delta.rs` (`:54, 68, 84`).
4. **`cs-position` (`STR-08` rate / R6 rate):**
   - Import `cs_analytics::DEFAULT_RISK_FREE_RATE` in `cs-position/src/hedging/engine.rs` (5 provider sites: `:120, 143, 161, 171, 182`) and `cs-position/src/attribution/mod.rs:84`.
5. **`cs-backtest`, `cs-cli`, `cs-studies`, `cs-python`:**
   - `cs-backtest/src/investment/portfolio_allocator.rs:85`: use `cs_analytics::DEFAULT_RISK_FREE_RATE`.
   - `cs-cli/src/output/structured_df.rs:17`: delete duplicate `DEFAULT_RISK_FREE_RATE`; import `cs_analytics::DEFAULT_RISK_FREE_RATE` in `structured_df.rs` and `cs-cli/src/commands/investment.rs`.
   - `cs-studies/src/{atm_iv_use_case.rs:73,85, minute_aligned_iv_use_case.rs:402, pricing_study.rs:192}`: replace `MarketTime::new(16, 0)` with `MarketTime::MARKET_CLOSE`.
   - `cs-python/src/analytics.rs:17, 84`: per `D-S02-3 = A`, replace `risk_free_rate=0.05` with `risk_free_rate=DEFAULT_RISK_FREE_RATE` (importing `cs_analytics::DEFAULT_RISK_FREE_RATE`); if PyO3 0.22 rejects a Rust `const` path inside `#[pyo3(signature = ...)]`, change to `risk_free_rate = None` (`Option<f64>`) with `let risk_free_rate = risk_free_rate.unwrap_or(DEFAULT_RISK_FREE_RATE);` in the body (verify via `cargo check --locked -p cs-python` with `PYO3_PYTHON` set).

### Step 3 — Remove Silent Numeric Conversion Fallbacks in Surface & Model Paths (`PRC-13`)

**Red-phase tests (write & run BEFORE fix in `cs-analytics`):**
- `iv_surface.rs`:
  1. `IVPoint` with `underlying_price == Decimal::ZERO` (and negative `underlying_price`) returns `None` from `moneyness()` and `false` from `is_atm(0.05)` (currently returns `1.0` and `true`!).
  2. `IVPoint` with `strike = Decimal::MAX`, `underlying_price = Decimal::new(1, 28)` returns `None` from `moneyness()` instead of panicking on overflow.
  3. `IVSurface::get_iv_by_moneyness_ttm` with `spot_price == Decimal::ZERO` returns `None` (currently substitutes `0.0` and can match/extrapolate a strike).
  4. `IVSurface::interpolate_strike` with extreme bracketing strikes whose difference overflows `Decimal` (`l.strike = Decimal::MIN`, `u.strike = Decimal::MAX`) returns `None` instead of panicking or substituting `weight = 0.5`.
- `delta_surface.rs`:
  5. `DeltaVolSurface::from_iv_surface` with `spot_price <= Decimal::ZERO` produces an empty surface (zero slices, zero fabricated `0.0` spot classification).
- `iv_model.rs`:
  6. `StickyMoneynessPricing::get_iv` ignores a surface point with `underlying_price == Decimal::ZERO` instead of treating it as ATM (`moneyness = 1.0`).
  7. `StickyDeltaPricing::get_iv` with `spot_price == Decimal::ZERO` returns `None`.

**Green-phase fixes:**
- `cs-analytics/src/iv_surface.rs`:
  - `IVPoint::moneyness(&self) -> Option<f64>`: return `None` if `self.underlying_price <= Decimal::ZERO`; compute `self.strike.checked_div(self.underlying_price)` → `f64::try_from(...).ok().filter(|v| v.is_finite())`.
  - `IVPoint::is_atm(&self, tolerance: f64) -> bool`: `self.moneyness().is_some_and(|m| (m - 1.0).abs() <= tolerance)`.
  - `IVSurface::get_iv_by_moneyness_ttm`: `let spot_f64 = f64::try_from(self.spot_price).ok().filter(|&s| s.is_finite() && s > 0.0)?;` then compute `strike = Decimal::try_from(spot_f64 * moneyness).ok()?`.
  - `IVSurface::interpolate_strike`: use `checked_sub` and `checked_div` + `try_into().ok()?` + `weight.is_finite()`, returning `None` on overflow/invalid conversion.
  - Update `cs-analytics/src/iv_model.rs:138`, `cs-pricing/src/condition_pricer.rs:88, 114`, and `cs-strategy/src/rules/evaluator.rs:299-300` to handle `Option<f64>` from `p.moneyness()`.
- `cs-analytics/src/delta_surface.rs:45, 56`:
  - Guard `spot` via `f64::try_from(surface.spot_price()).ok().filter(|&s| s.is_finite() && s > 0.0)` (early return empty `DeltaVolSurface` if `None`).
  - Guard `point.strike` via `let Some(strike) = f64::try_from(point.strike).ok().filter(|&s| s.is_finite() && s > 0.0) else { continue; };`.
- `cs-analytics/src/iv_model.rs:272`:
  - Guard `spot` in `build_delta_smile` via `let Some(spot) = f64::try_from(surface.spot_price()).ok().filter(|&s| s.is_finite() && s > 0.0) else { return DeltaSmile { points: Vec::new() }; };`.

### Step 4 — Replace `From<Strike> for f64` & Remaining Strike Fallbacks (`DOM-06`, per `D-S02-2`)

*(Applies under `D-S02-2 = A`)*
- `cs-domain/src/value_objects.rs:50-54`: delete `impl From<Strike> for f64`; add `pub fn to_f64(&self) -> Option<f64>` returning `f64::try_from(self.0).ok().filter(|v| v.is_finite() && *v > 0.0)`. Update unit test `test_strike_to_f64` (`:938`).
- `cs-domain/src/strike_selection/mod.rs:271-272` (`find_closest_strike`): filter/map with `s.to_f64()`, compare with `total_cmp`.
- `cs-pricing/src/spread_pricer.rs:223`: `let strike_f64 = strike.to_f64().ok_or_else(|| PricingError::InvalidPrice(format!("unrepresentable strike: {}", strike.value())))?;`. At `:319` diagnostic log: collect `Vec<Decimal>` (`p.strike`) instead of lossy `unwrap_or(0.0)`.
- `cs-pricing/src/condition_pricer.rs:405`: `let Some(strike) = short_meta.strike.to_f64() else { continue; };` (or return `Err(PricingError::InvalidPrice(...))`).
- `cs-strategy/src/selection/atm.rs:73, 82, 113-114`: checked `spot_f64` (`f64::try_from(spot.value).ok().filter(|&s| s.is_finite() && s > 0.0).ok_or(SelectionError::NoStrikes)?`), checked `short_atm_strike.to_f64().ok_or(SelectionError::NoStrikes)?`, and `find_closest_strike(&strikes, theoretical_long_strike)?` (replacing inline `f64::from(**a)`).
- `cs-strategy/src/selection/delta.rs:330, 331`: update test assertions to `.to_f64().unwrap()`.
- `cs-position/src/hedging/delta_providers/common.rs:43, 73, 121` (`:93, 141`): return `Result<f64, String>` from `compute_position_delta_*`, propagating `leg.strike.to_f64().ok_or_else(...)` instead of `.unwrap_or(0.0)`, and update the 4 provider call sites (`entry_volatility.rs:56`, `current_hv.rs:96`, `current_market_iv.rs:111`, `historical_average_iv.rs:194`) + unit tests in `common.rs` if any.
- `cs-data-ib/src/ib_options_repo.rs:170`: change `.map(...)` to `.filter_map(...)` using `let strike = s.strike.to_f64().filter(|v| v.is_finite() && *v > 0.0)?;`.

### Step 5 — Update Initiative Docs (Uncommitted)

Update the following docs as `Implemented (uncommitted, awaiting validation)`:
- `work/active/one-definition/sessions/S02-pricing-constants-and-checked-conversions.md`
- `work/active/one-definition/STATUS.md` (record `D1`, `D-S02-1..3`, red-phase outputs, honest `Strike` `Decimal -> f64` infeasibility note, gate outputs, parity outputs)
- `work/active/one-definition/audits/AUDIT-one-definition.md` (`PRC-13`, `STR-08` rate portion, `DOM-06`)
- `work/active/one-definition/README.md`
- Fill `## Implementation Report` below in this file and set `- **State:** Implemented (uncommitted, awaiting validation)`.

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT** introduce money/unit newtypes (`PerShare`, `PerContract`, etc. — `D1` / Initiative #6).
- **Do NOT** introduce an injected `PricingConfig` struct (constants suffice per `SPEC-one-definition.md`).
- **Do NOT** merge solver bounds (`0.0001..5.0` in `BSConfig`) with surface acceptance bounds (`0.01..5.0` in `IVValidator`).
- **Do NOT** unify the two `iv_surface_builder.rs` loops or change time/interpolation rules (that is `S03`).
- **Do NOT** change attribution's `StickyMoneyness` pricing model (that is `S06`).
- **Do NOT** refactor `SpotPrice::to_f64()`, `OptionLeg::occ_ticker()` (dead — zero production callers), or unrelated `unwrap_or(0.0)` in portfolio/CLI reporting (`cs-backtest/src/investment/*`, `cs-cli/src/output/*`, `cs-domain/src/pnl/*`) — these are already cataloged for Initiative #6 in [`s02-deferred-conversions-and-newtypes.md`](../../../review/2026-12-28/s02-deferred-conversions-and-newtypes.md). If you spot any *additional* out-of-scope items, list them in `## Implementation Report`.
- **Do NOT** touch `cs-strategy/src/selection/delta.rs:152` (`min_iv_ratio.unwrap_or(1.0)` — config default, not a numeric conversion fallback).
- **Do NOT** commit (`git add` / `git commit` forbidden in `implement`).

---

## Verification & Parity Checklist

1. **Targeted red-phase & green-phase tests:**
   - `bash scripts/check_arch.sh` (fails before code changes on new S02 guards; passes after).
   - `cargo test --locked -p cs-analytics -p cs-domain -p cs-pricing -p cs-strategy -p cs-position -p cs-data-ib`
2. **Full quality gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`
   - Must exit `0` with zero new compiler warnings, zero new `#[ignore]` (ceiling 15), zero new `#[allow(..)]`, zero stubs, and `guard: ok`.
   - `cargo check --locked --workspace --all-targets --all-features` (zero warnings).
3. **Demo golden parity (`fixtures/demo_golden.txt`):**
   - `shasum -a 256 fixtures/demo_golden.txt` must remain:
     `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`
   - `demo_smoke` passes inside `scripts/check.sh full`.
4. **Reference run parity (`configs/reference.toml`):**
   - Run `configs/reference.toml` (`2025-07-21..2025-07-25`, symbols `GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM`, `--no-parallel`) and verify exact match against [`../STATUS.md`](../STATUS.md) anchor:
     - `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Daily-Normalized Sharpe `-1.86`, Profit Factor `0.85`, `premium`/`capital-required` `$2131.37` (`8/8`).

---

## Implementation Report

- **Implementer Model / Session:** Agent Session 2, 2026-12-28.
- **Git State:** `HEAD == 06553b6`; all changes uncommitted.
- **Red-Phase Evidence:**
  - Guards added with no source change: 6 of the 8 new `check_arch.sh` guards failed, listing exactly the planned sites and no test literals. The solver-bounds and surface-bounds guards passed, as each already had one home.
  - `cargo test -p cs-analytics --lib`: 152 passed, 6 failed. `non_positive_underlying_is_never_atm`; `overflowing_moneyness_is_not_atm_and_does_not_panic` (panic in `rust_decimal` division); `moneyness_lookup_without_a_spot_is_none` (`Some(0.3)`); `overflowing_strike_bracket_is_none` (panic in subtraction); `surface_without_a_positive_spot_has_no_slices`; `point_without_underlying_is_not_treated_as_atm` (`Some(0.9)`, expected `Some(0.3)`).
  - **Did not reproduce:** `sticky_delta_without_a_spot_is_none` passed before the fix, because `build_delta_smile` already filtered `spot <= 0.0`. The test is kept.
  - **No red test for `Strike::to_f64`:** a positive `Decimal` always converts to a finite positive `f64`, so no constructible input fails.
- **Files Modified:**
  - `PRC-13` / `STR-08` rate and constants: `cs-analytics/{black_scholes,lib,iv_model}.rs`, `cs-pricing/{iv_validation,iv_surface_builder,spread_pricer}.rs`, `cs-strategy/{lib,surface_features,vehicle}.rs`, `cs-strategy/selection/{atm,delta}.rs`, `cs-position/{hedging/engine,attribution/mod}.rs`, `cs-backtest/investment/portfolio_allocator.rs`, `cs-cli/{output/structured_df,commands/investment}.rs`, `cs-studies/{atm_iv_use_case,minute_aligned_iv_use_case,pricing_study}.rs`, `cs-python/analytics.rs`.
  - Checked conversions: `cs-analytics/{iv_surface,delta_surface,iv_model}.rs`, `cs-pricing/condition_pricer.rs`, `cs-strategy/rules/evaluator.rs`.
  - `DOM-06`: `cs-domain/{value_objects,strike_selection/mod}.rs`, `cs-position/hedging/delta_providers/{common,entry_volatility,current_hv,current_market_iv,historical_average_iv}.rs`, `cs-data-ib/ib_options_repo.rs`.
  - Guards: `scripts/check_arch.sh`.
- **Verification & Parity Results:**
  - `cargo check --locked --workspace --all-targets --all-features`: no warnings.
  - `PYO3_PYTHON=python3.13 CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`: exit 0; 49 suites, 987 passed, 0 failed, 14 ignored; `guard: ok`. The test build prints macOS linker `__eh_frame` size warnings.
  - `fixtures/demo_golden.txt` SHA-256 unchanged (`2697015c...0a6c`).
  - Reference run: 9 opportunities, 8 entered, 1 dropped (`SELECTION_FAILED`), Win Rate 50.00%, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return -13.77%, Std Dev 91.69%, Sharpe -0.15, Daily-Normalized Sharpe -1.86, Profit Factor 0.85, `$2131.37` (8/8). Exact match.
- **Deviations / Out-of-Scope Observations:**
  - One `Strike` conversion missing from the plan: `cs-strategy/src/vehicle.rs` (`resolve_offset_target`, `center.into()`), found by the compiler and converted.
  - The delta helpers return `Result<f64, String>` as planned; the providers return `HedgeError`, so they map the error to `HedgeError::Unavailable`.
  - PyO3 0.22 accepted the constant in `signature`, so the `Option<f64>` fallback was not needed.
  - `scripts/check_arch.sh` needs `PYO3_PYTHON` set on this machine (default `python3` is 3.15).

---

## Validation Report

- **Validator Model / Session:** Gemini Neon (Agent Session 3), 2026-12-28.
- **Verdict:** `PASS`
- **Git State Verified:** Branch `refactor/one-definition`, `HEAD == 06553b6` (matches `Base Commit`), all changes uncommitted (`41` tracked files modified + `.claude/`, `S02-plan.md`, `work/review/2026-12-28/`).
- **Audit Checklist:**
  - **Owner Decisions (`D1`, `D-S02-1..3`):** All 4 implemented faithfully. `D1 = A` respected (zero money/unit newtypes added); `D-S02-1 = A` (`cs_domain::MarketTime::MARKET_CLOSE` sole owner, all 6 production `MarketTime::new(16, 0)` sites replaced); `D-S02-2 = A` (`From<Strike> for f64` removed, `Strike::to_f64` added, all production + test callers updated including `cs-strategy/src/vehicle.rs:1176`, `delta_providers/common.rs` returns `Result<f64, String>` mapped to `HedgeError::Unavailable`); `D-S02-3 = A` (`cs-python/src/analytics.rs:17,84` use `DEFAULT_RISK_FREE_RATE` in `#[pyo3(signature = ...)]`).
  - **Spec Rules (`R2`, `R6` rate, `R8`) & Acceptance Invariants:** Single canonical home each for risk-free rate (`cs-analytics/src/black_scholes.rs`), market close (`cs-domain/src/datetime.rs`), solver IV bounds (`BSConfig`), and surface IV bounds (`IVValidator`). Zero silent `0.0`/`0.5`/`1.0` fallbacks in surface, model, or strike paths.
  - **`check_arch.sh` Prod-Only Guards:** All 8 planned guards added via `prod_code_check`; skips test files and `#[cfg(test)]` blocks without false-positiving on test literals.
  - **Red/Green Tests:** 7 new unit tests in `cs-analytics` (`iv_surface.rs` ×4, `delta_surface.rs` ×1, `iv_model.rs` ×2) covering non-positive spot/underlying and `Decimal` overflow paths; honest non-reproducibility documented for `Strike::to_f64` and `sticky_delta_without_a_spot_is_none`.
  - **Scope & Hygiene:** Zero new `#[ignore]`, `#[allow(..)]`, stubs, or weakened baselines (`guard: ok`). Zero scope creep.
  - **Docs & Relative Links:** `STATUS.md`, `README.md`, `AUDIT-one-definition.md`, `S02-pricing-constants-and-checked-conversions.md`, `S02-plan.md`, `SPEC-one-definition.md`, `PROGRAM-review-remediation.md`, and `work/review/2026-12-28/s02-deferred-conversions-and-newtypes.md` checked — zero broken relative links.
- **Independent Verification Results:**
  - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`: **exit 0** (`fmt` clean, `test_check_dependencies.py` 17 OK, `api-purity` 5 passed / 75 files clean, `check_arch.sh` all passed including all 8 S02 guards, 0 warnings across all 14 crates, workspace test totals `40 suites, 873 passed, 0 failed, 14 ignored (ceiling 15)`, `experimental-cli` `106 passed`, `demo_smoke` `3 passed`, `cs-domain` clippy `-D warnings` clean, `guard: ok`).
  - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked --workspace --all-targets --all-features`: **exit 0**, 0 warnings.
  - `shasum -a 256 fixtures/demo_golden.txt`: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (exact match).
  - `configs/reference.toml` (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): **exact match** on every anchor metric (`9` opportunities, `8` entered, `1` dropped `SELECTION_FAILED`, Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe `-0.15`, Daily-Normalized Sharpe `-1.86`, Profit Factor `0.85`, `premium`/`capital-required` `$2131.37` `8/8`).
- **Blocking Issues:** None.
- **Minor Non-Blocking Note:** `cs-strategy/src/surface_features.rs:7` retains an orphaned `/// Default risk-free rate for delta-space volatility surface construction.` doc comment above `fn finite_positive` after deleting line 8's constant. Safe to clean up in a 1-line tweak before commit if desired, or leave as-is.
- **Provisional Review Notes Logged:** None new (deferred conversions and newtypes are already tracked in [`work/review/2026-12-28/s02-deferred-conversions-and-newtypes.md`](../../../review/2026-12-28/s02-deferred-conversions-and-newtypes.md)).
