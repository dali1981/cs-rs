# S03 Execution Plan: surface builder and total-variance time rule

- **Session Card:** [`S03-surface-builder-and-total-variance-time-rule.md`](S03-surface-builder-and-total-variance-time-rule.md)
- **Implements Spec:** [`SPEC-one-definition.md`](../../../specs/SPEC-one-definition.md) (R3, R8)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-definition.md`](../audits/AUDIT-one-definition.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **State:** Committed
- **Target Branch:** `refactor/one-definition` · **Base Commit:** `aeef7cb` (`CHECK_BASE=0917d9c`)
- **Numbers Move:** Yes (`D2` — strike/moneyness/sticky-delta/delta surface IVs & expiry-day lookups)
- **Planner:** Gemini Neon (Agent Session 1) · **Implementer:** Claude Sonnet 5.6 (Agent Session 2) · **Validator:** Gemini Neon (Agent Session 3)

---

## Owner Decisions

> Recorded by the Implementer from the owner's message of 2026-12-28: "I validated recommended options in S03-plan.md".

| ID | Question | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D2` | One time rule moves strike- and moneyness-surface IVs (today linear IV in $\sqrt{T}$) and sticky-delta cross-expiry lookups (today nearest-expiry snap). Accept linear total variance across all surfaces, and also count time to market close (16:00 ET) instead of whole calendar days in `DeltaVolSurface` and `StickyDeltaPricing`? | **A:** Accept both (linear total variance everywhere + market-close 16:00 ET time rule everywhere), with one deliberate re-baseline in S03 recorded in `STATUS.md`.<br>**B:** Only switch `IVSurface` / `StickyMoneynessPricing` to total variance and keep whole-day TTE in `DeltaVolSurface` / `StickyDeltaPricing` (leaves two time rules and expiry-day `StickyDelta` returning `None`). | **A** (matches `SPEC-one-definition.md` `D2` & R3) | **A** (owner, 2026-12-28) |
| `D-S03-1` | How should `cs-analytics` compute 16:00 ET market-close time? `cs-analytics` and `cs-domain` are independent foundation crates (`ALLOWED_INTERNAL_DEPS["cs-analytics"] = frozenset()`), so `cs-analytics` cannot import `cs_domain::TradingTimestamp::years_to_market_close_expiry`. `chrono-tz = "0.10"` is already in `[workspace.dependencies]` and `Cargo.lock` and is permitted by `scripts/check_dependencies.py`. | **A:** Add `chrono-tz = { workspace = true }` to `cs-analytics/Cargo.toml`, define canonical `years_to_market_close(as_of: DateTime<Utc>, expiration: NaiveDate) -> Option<f64>` in `cs-analytics/src/math_utils.rs` (matching `cs-domain`'s 16:00 ET `America/New_York` + `YEAR_DAYS` nanosecond math), and pin bit-for-bit parity against `cs-domain` in `cs-pricing/src/lib.rs` (beside `analytics_and_domain_use_the_same_year`).<br>**B:** Keep `chrono-tz` out of `cs-analytics` by changing `IVSurface`/`DeltaVolSurface` APIs to accept precomputed expiry instants or a clock callback (widens public API churn across 5+ crates). | **A** (zero lockfile change, minimal API surface, pinned clock parity) | **A** (owner, 2026-12-28) |
| `D-S03-2` | `SpreadPricer::price_leg` currently takes 9 positional arguments (including `pricing_provider: &dyn PricingIVProvider`) and delegates to `price_leg_with_same_day` (10 args). Every production caller (`composite_pricer.rs`) builds `pricing_provider` from `self.pricing_model().to_provider_with_rate(self.risk_free_rate())`, and `price_leg` has zero callers outside `cs-pricing`. | **A:** Introduce `pub struct LegPriceRequest<'a>` (holding `symbol`, `strike`, `expiration`, `option_type`, `chain`, `spot_price`, `pricing_time`, `iv_surface`, `same_day_surface`), change `SpreadPricer::price_leg(&self, request: &LegPriceRequest<'_>) -> Result<LegPricing, PricingError>`, delete `price_leg_with_same_day`, and derive `pricing_provider` internally from `self.pricing_model` and `self.bs_config.risk_free_rate` (updating `spread_pricer/tests.rs` to configure `.with_pricing_model(PricingModel::StickyStrike)` on the pricer).<br>**B:** Include `pricing_provider: &'a dyn PricingIVProvider` on `LegPriceRequest<'a>` (still allows callers to pass a provider that contradicts `SpreadPricer::pricing_model`). | **A** (matches R3: "`SpreadPricer` prices legs from a named request and nothing else" and PRC-11) | **A** (owner, 2026-12-28) |

---

## Finding Provenance & Phase 0 Discovery

### Provenance

| Finding | Source Review Report | Crates / Layers in S03 |
|---|---|---|
| `PRC-08` (builder loop consolidation; `SpreadPricer::build_iv_surface` already deleted in S01 `e52f7a9`) | [`work/review/2026-12-26/01-cleanup/03-analytics-and-pricing.md`](../../../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md) | `cs-pricing` (`iv_surface_builder.rs`) |
| `PRC-11` (`price_leg` request parameter; unused `PricingError` variants already deleted in S01 `e52f7a9`) | [`work/review/2026-12-26/01-cleanup/03-analytics-and-pricing.md`](../../../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md) | `cs-pricing` (`spread_pricer.rs`, `composite_pricer.rs`, `lib.rs`, `condition_pricer.rs` tests, `spread_pricer/tests.rs`) |
| `PRC-09` (cross-expiry total variance + market-close time rule) | [`work/review/2026-12-26/01-cleanup/03-analytics-and-pricing.md`](../../../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md) | `cs-analytics` (`Cargo.toml`, `math_utils.rs`, `iv_surface.rs`, `iv_model.rs`, `delta_surface.rs`, `lib.rs`), `cs-pricing` (`lib.rs` parity pin) |

### Exact Production Site & Caller Inventory

#### 1. Surface Builder Loops (`PRC-08`)

- **`cs-pricing/src/iv_surface_builder.rs`:**
  - `build_iv_surface` (`:20–88`): loop over `chain` with single `spot_price` and `pricing_time`, calling `calculate_ttm`, `bs_implied_volatility`, `validate_iv_for_surface`, `Decimal::try_from(bar.strike)`, and constructing `IVPoint`.
  - `build_iv_surface_with_spots` (`:132–314`): near-duplicate loop over `chain` with per-bar `bar.timestamp` and `spot_at(opt_timestamp)`, tracking `latest_timestamp`/`latest_spot` and skip-reason counters, then calling the exact same `calculate_ttm`, `bs_implied_volatility`, `validate_iv_for_surface`, `Decimal::try_from(bar.strike)`, and `IVPoint` construction.
  - `build_iv_surface_minute_aligned` (`:100–127`): already delegates to `build_iv_surface_with_spots`.
- **Verified callers across workspace (signatures MUST remain unchanged):**
  - `build_iv_surface`: `cs-position/src/hedging/delta_providers/current_market_iv.rs:91`, `cs-position/src/hedging/delta_providers/historical_average_iv.rs:99`, plus 2 unit tests in `iv_surface_builder.rs`.
  - `build_iv_surface_with_spots`: `cs-studies/src/pricing_study.rs:210, 233`, `cs-pricing/src/spread_pricer/tests.rs:192`, plus `build_iv_surface_minute_aligned` (`iv_surface_builder.rs:122`).
  - `build_iv_surface_minute_aligned`: 7 production callers across `cs-backtest`, `cs-position`, `cs-pricing` (untouched).

#### 2. `SpreadPricer::price_leg` (`PRC-11`)

- **Definitions in `cs-pricing/src/spread_pricer.rs`:**
  - `pub fn price_leg` (`:179–203`): 9 positional arguments, 1-line forwarding wrapper to `price_leg_with_same_day(..., None, pricing_provider)`.
  - `pub(crate) fn price_leg_with_same_day` (`:207–367`): 10 positional arguments.
- **Verified callers across entire workspace (zero callers outside `cs-pricing`):**
  - Production (1 site): `cs-pricing/src/composite_pricer.rs:308` (`self.inner.price_leg_with_same_day(...)`), which constructs `pricing_provider` from `self.inner.pricing_model().to_provider_with_rate(self.inner.risk_free_rate())` at `:302–305`.
  - Tests (15 sites): `cs-pricing/src/condition_pricer.rs:605, 641, 851, 875` (4 sites — all build provider from `pricer`), `cs-pricing/src/spread_pricer/tests.rs:195, 258, 373, 440, 487, 501, 521, 539, 569, 600, 631` (11 sites — currently construct `SpreadPricer::new()` and pass `PricingModel::StickyStrike.to_provider()`).

#### 3. Cross-Expiry Interpolation & Time-to-Expiry (`PRC-09` / `D2`)

- **Strike surface (`cs-analytics/src/iv_surface.rs`):**
  - `IVSurface::get_iv` (`:92–118`): does not guard `tte <= 0` on exact-expiry matches or flat extrapolation.
  - `IVSurface::interpolate_expiration` (`:213–270`): uses `((exp - as_of).num_days().max(1) as f64 / YEAR_DAYS).sqrt()` (linear IV in $\sqrt{T}$, whole days clamped to `>= 1`).
  - `IVSurface::get_iv_by_moneyness_ttm` (`:135–147`): delegates to `self.get_iv(...)`.
- **Moneyness surface (`cs-analytics/src/iv_model.rs`):**
  - `interpolate_by_moneyness` (`:95–123`): does not guard `tte <= 0`.
  - `interpolate_expiration_by_moneyness` (`:172–233`): exact copy of `IVSurface::interpolate_expiration`'s whole-day $\sqrt{T}$ interpolation.
- **Sticky Delta (`cs-analytics/src/iv_model.rs`):**
  - `StickyDeltaPricing::build_delta_smile` (`:271–304`): computes `ttm = (p.expiration - as_of.date_naive()).num_days() as f64 / YEAR_DAYS` (whole calendar days — drops expiry-day quotes even before 16:00 ET).
  - `StickyDeltaPricing::get_iv` (`:310–360`): computes `ttm = (expiration - surface.as_of_time().date_naive()).num_days() as f64 / YEAR_DAYS` (whole calendar days — returns `None` on expiry day even before 16:00 ET).
  - `DeltaSmile::interpolate_by_delta` / `interpolate_nearest_expiry` (`:384–470`): snaps to the **nearest expiry** instead of interpolating across expiries in total variance!
- **Delta surface (`cs-analytics/src/delta_surface.rs`):**
  - `DeltaVolSurface::from_iv_surface` (`:101–108`): computes `tte = (exp - as_of.date_naive()).num_days() as f64 / YEAR_DAYS` (whole calendar days — drops expiry-day slices before 16:00 ET).
  - `DeltaVolSurface::tte` (`:160–167`): returns whole calendar days `(expiration - self.as_of.date_naive()).num_days() as f64 / YEAR_DAYS` (returns `None` on expiry day even before 16:00 ET).
  - `DeltaVolSurface::get_iv` (`:173–220`): already uses linear total variance, EXCEPT (a) does not guard `tte <= 0` on exact-expiry or flat-extrapolation paths, and (b) if one bracketing slice has a missing wing (`get_total_variance(delta)` is `None`), returns `None` instead of flat-extrapolating from the available expiry.
- **Test-hygiene findings uncovered in Phase 0 (must fix honestly alongside Stage 2):**
  - `cs-analytics/src/delta_surface.rs:285–318` (`create_test_surface`): uses `Utc::now()` with `tte1 = 30.0 / 365.0`, and `test_delta_surface_tte` (`:483`) asserts `surface.tte(exp1) == 30.0 / 365.0` within `1e-6`. Under market-close TTE, `Utc::now()` will fail at any wall-clock time other than 16:00 ET. Pin `create_test_surface`'s `now` to a deterministic 16:00 EDT timestamp (`2025-06-15T20:00:00Z`) where `+30d` and `+60d` are also in EDT, so `tte1 == 30.0 / 365.0` and `tte2 == 60.0 / 365.0` hold exactly and deterministically.
  - `cs-analytics/src/iv_surface.rs:488–532` (`overflowing_strike_bracket_is_none`): creates points with `expiration = 2025-06-20` and `as_of_time = Utc::now()` (which is already past `2025-06-20`!). Under the `tte <= 0 => None` guard, that test would short-circuit on expiry before exercising strike-bracket overflow. Pin `as_of` in `overflowing_strike_bracket_is_none` to `2025-05-20T15:00:00Z` so the test continues to exercise the actual strike-bracket overflow path.

---

## Implementation Plan (Logical Steps)

> Execute in **two distinct logical stages** (Stage 1 behavior-preserving extraction verified at parity; Stage 2 `D2` math shift), all uncommitted. Do **not** commit between steps.

### Stage 1 — Behavior-Preserving Extraction (`PRC-08`, `PRC-11`)

#### Step 1 — Stage-1 Architecture Guards (`scripts/check_arch.sh`) [Red Phase First]

Add production-only guards in `scripts/check_arch.sh` (verify they **FAIL** before Steps 2–3 and **PASS** after):
1. **Single bar-to-point conversion path in `cs-pricing/src/iv_surface_builder.rs`:**
   - Add a `prod_count_le` (or inline Python) check asserting that `bs_implied_volatility\(` and `IVPoint\s*\{` each occur **at most once** in production code of `cs-pricing/src/iv_surface_builder.rs` (currently 2 each → fails red phase).
2. **Single-request `price_leg` on `SpreadPricer`:**
   - `prod_code_check`: ban `\bprice_leg_with_same_day\b` in `cs-pricing/src/` (under `D-S03-2 = A`, currently fails red phase).

#### Step 2 — Unify `iv_surface_builder.rs` Bar-to-Point Conversion (`PRC-08`)

In `cs-pricing/src/iv_surface_builder.rs`:
1. Keep public signatures of `build_iv_surface`, `build_iv_surface_with_spots`, `build_iv_surface_minute_aligned`, and `calculate_ttm` **unchanged**.
2. Extract a single private `enum BarSkipReason` (`InvalidPrice`, `MissingTimestamp`, `NoSpot`, `DecimalConversion`, `Expired`, `IvCalcFailed`, `IvValidation`) and a single private helper `bar_to_iv_point` that executes the exact shared bar-to-`IVPoint` pipeline once:
   - Validate `bar.close` (`> 0.0`) and `bar.strike > 0.0` (before calling the observation resolver, preserving exact `build_iv_surface_with_spots` check order and `latest_timestamp` semantics).
   - Resolve `(timestamp, spot_f64, spot_decimal)` via a caller-supplied closure (`Ok((pricing_time, spot_price, spot_decimal))` in `build_iv_surface`; timestamp/spot lookup + `latest_timestamp`/`latest_spot` update in `build_iv_surface_with_spots`).
   - Compute `ttm = calculate_ttm(timestamp, bar.expiration, market_close)` and reject `ttm <= 0.0`.
   - Call `bs_implied_volatility(close, spot_f64, bar.strike, ttm, is_call, bs_config)` (single call site in file).
   - Validate via `validate_iv_for_surface(iv)` (single call site in file).
   - Convert `bar.strike` via `Decimal::try_from(bar.strike)`.
   - Construct and return `Ok(IVPoint { ... })` (single `IVPoint` literal in file).
3. Both `build_iv_surface` and `build_iv_surface_with_spots` loop over `chain`, call `bar_to_iv_point`, and collect points (with `build_iv_surface_with_spots` maintaining its skip-reason counters and debug/warn summaries).
4. Add a unit test in `iv_surface_builder.rs` verifying that `build_iv_surface` and `build_iv_surface_with_spots` (with a constant spot closure and matching bar timestamps) produce identical `IVPoint`s for the same chain.

#### Step 3 — `LegPriceRequest<'a>` & Unified `SpreadPricer::price_leg` (`PRC-11`)

Under `D-S03-2 = A`:
1. In `cs-pricing/src/spread_pricer.rs`:
   - Define and export `pub struct LegPriceRequest<'a>`:
     ```rust
     #[derive(Clone, Copy)]
     pub struct LegPriceRequest<'a> {
         pub symbol: &'a str,
         pub strike: &'a Strike,
         pub expiration: NaiveDate,
         pub option_type: CallPut,
         pub chain: &'a [OptionBar],
         pub spot_price: f64,
         pub pricing_time: DateTime<Utc>,
         pub iv_surface: Option<&'a IVSurface>,
         pub same_day_surface: Option<&'a IVSurface>,
     }
     ```
   - Change `pub fn price_leg(&self, request: &LegPriceRequest<'_>) -> Result<LegPricing, PricingError>` to be the single leg-pricing entry point; derive `let pricing_provider = self.pricing_model.to_provider_with_rate(self.bs_config.risk_free_rate);` internally.
   - Delete `price_leg_with_same_day` (zero thin forwarding wrappers).
2. Re-export `LegPriceRequest` from `cs-pricing/src/lib.rs`.
3. Update `cs-pricing/src/composite_pricer.rs:302–322`: remove the external `pricing_provider` construction and call `self.inner.price_leg(&LegPriceRequest { ... })`.
4. Update the 4 test calls in `cs-pricing/src/condition_pricer.rs` and 11 test calls in `cs-pricing/src/spread_pricer/tests.rs` to pass `&LegPriceRequest { ... }` (configuring `.with_pricing_model(PricingModel::StickyStrike)` on the `SpreadPricer` where tests previously passed `PricingModel::StickyStrike.to_provider()`).

#### Step 4 — Stage-1 Parity Checkpoint (Before Any Math Changes)

Run and record before starting Stage 2:
- `cargo test -p cs-pricing` (all pass).
- `cargo test -p cs-cli --test demo_smoke` (`fixtures/demo_golden.txt` byte-identical, SHA-256 `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`).
- `configs/reference.toml` run (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): confirm exact match on every anchor metric in `STATUS.md`.
- Stage-1 `scripts/check_arch.sh` guards turn green.

---

### Stage 2 — Total-Variance Interpolation & Market-Close Time Rule (`PRC-09` / `D2`)

#### Step 5 — Stage-2 Architecture Guards & Red-Phase Tests [Red Phase First]

1. **Add Stage-2 production-only guards in `scripts/check_arch.sh`** (verify they **FAIL** before Steps 6–7 and **PASS** after):
   - Ban `\.num_days\(\)\.max\(1\)|sqrt_time` in production `cs-analytics/src/iv_surface.rs` and `cs-analytics/src/iv_model.rs`.
   - Ban `\.num_days\(\)\s+as\s+f64\s*/\s*YEAR_DAYS|as_of\.date_naive\(\)\)\.num_days\(\)` in production `cs-analytics/src/iv_surface.rs`, `cs-analytics/src/iv_model.rs`, and `cs-analytics/src/delta_surface.rs`.
   - Ban `\binterpolate_nearest_expiry\b` in production `cs-analytics/src/iv_model.rs`.
2. **Write red-phase behavior tests in `cs-analytics`** (verify they **FAIL** before Steps 6–7 and **PASS** after):
   - **Agreement across all surfaces under linear total variance:** construct a surface with two flat expiries (e.g., $T_1 = 30\text{d}$ at $\sigma_1 = 0.20$, $T_2 = 60\text{d}$ at $\sigma_2 = 0.40$, deterministic `as_of` at 16:00 EDT) and query an intermediate expiry ($T = 45\text{d}$). Assert that `IVSurface::get_iv` (sticky strike), `StickyMoneynessPricing::get_iv`, `StickyDeltaPricing::get_iv`, and `DeltaVolSurface::get_iv` ALL agree with the exact total-variance formula $\sqrt{\frac{w_1 + (w_2 - w_1)\frac{T - T_1}{T_2 - T_1}}{T}}$ within `1e-9` (note: linear-in-$\sqrt{T}$ gives a materially different IV, ~0.3086 vs total-variance ~0.3266, and old `StickyDelta` snapped to 0.20 or 0.40).
   - **Pre-close expiry-day lookups return `Some`:** `as_of = 2025-07-18T14:00:00Z` (10:00 EDT on expiry day `2025-07-18`, 6 hours before 16:00 EDT close). Assert `IVSurface::get_iv`, `StickyMoneynessPricing::get_iv`, `StickyDeltaPricing::get_iv`, `DeltaVolSurface::from_iv_surface` + `DeltaVolSurface::tte` + `DeltaVolSurface::get_iv` all return `Some(...)` (today `DeltaVolSurface` and `StickyDeltaPricing` fail by returning `None` / empty slices).
   - **`tte <= 0` returns `None` (no divide-by-zero):** at exact close (`2025-07-18T20:00:00Z` = 16:00 EDT), post-close (`2025-07-18T20:01:00Z`), and past expiry (`2025-07-17`), assert all four surfaces return `None` — both when an exact-expiry point exists on the surface AND when only a later future expiry exists (flat-extrapolation guard).
   - **Single-expiry and missing-wing flat extrapolation preserved:** for a single-expiry surface (at $T_1 = 30\text{d}$) and for a two-expiry surface where one expiry is missing the requested wing, querying another positive-TTE expiry returns `Some` equal to the available expiry's IV.

#### Step 6 — Canonical `years_to_market_close` & `interpolate_term_total_variance` (`cs-analytics` + `cs-pricing` parity pin)

Under `D-S03-1 = A`:
1. Add `chrono-tz = { workspace = true }` to `cs-analytics/Cargo.toml`.
2. In `cs-analytics/src/math_utils.rs` (and re-export from `cs-analytics/src/lib.rs`):
   - Implement `pub fn years_to_market_close(as_of: DateTime<Utc>, expiration: NaiveDate) -> Option<f64>`:
     - Converts `(expiration, 16:00:00)` in `chrono_tz::America::New_York` to `DateTime<Utc>` using `.earliest()` with `+1h` DST-gap fallback (identical to `cs-domain/src/datetime.rs:eastern_to_utc`).
     - Computes `diff_nanos = (close_utc - as_of).num_nanoseconds()?`; returns `None` if `diff_nanos <= 0`.
     - Returns `Some((diff_nanos as f64 / 1_000_000_000.0) / (YEAR_DAYS * 86_400.0))` filtered by `is_finite() && > 0.0`.
   - Implement `pub fn interpolate_term_total_variance(as_of: DateTime<Utc>, expiry_ivs: &[(NaiveDate, f64)], target_expiration: NaiveDate) -> Option<f64>`:
     - Guards `let t_target = years_to_market_close(as_of, target_expiration)?;` (never divides by zero; `tte <= 0` always returns `None`).
     - Filters `expiry_ivs` to finite `iv >= 0.0` with `years_to_market_close(as_of, exp) == Some(t)`, sorts by `exp`.
     - Exact match returns `Some(iv)`.
     - Bracketing `(t1, iv1)` and `(t2, iv2)`: linear interpolation of `w1 = iv1*iv1*t1` and `w2 = iv2*iv2*t2` in `t`, backing out `(var_target / t_target).sqrt()` (guarding `denom <= 1e-12`, `var_target >= 0.0`, `is_finite()`).
     - Single-sided `(Some((_, iv)), None)` / `(None, Some((_, iv)))` extrapolates flat (`Some(iv)`).
3. In `cs-pricing/src/lib.rs` (inside `year_days_tests`, or renamed `foundation_clock_tests`):
   - Add a parity test asserting `cs_analytics::years_to_market_close(at, exp)` equals `Some(cs_domain::TradingTimestamp::years_to_market_close_expiry(at, exp))` (within `1e-15`) across EST, EDT, DST spring-forward/fall-back boundary dates, and pre-close expiry day, and returns `None` whenever `years_to_market_close_expiry(at, exp) <= 0.0`.

#### Step 7 — Wire All Surfaces onto the Single Time & Total-Variance Rule (`PRC-09`)

1. **`cs-analytics/src/iv_surface.rs`:**
   - Guard `years_to_market_close(self.as_of_time, expiration)?;` at the start of `IVSurface::get_iv`.
   - Replace `IVSurface::interpolate_expiration`'s $\sqrt{T}$ block with a direct call to `crate::interpolate_term_total_variance(self.as_of_time, &expiry_ivs, target_expiration)`.
   - Fix `overflowing_strike_bracket_is_none` test to use a deterministic `as_of` before `2025-06-20` so it still exercises strike-bracket overflow rather than short-circuiting on `tte <= 0`.
2. **`cs-analytics/src/iv_model.rs`:**
   - **`StickyMoneynessPricing`:** guard `years_to_market_close(surface.as_of_time(), expiration)?;` in `interpolate_by_moneyness`, and replace `interpolate_expiration_by_moneyness`'s $\sqrt{T}$ block with `crate::interpolate_term_total_variance(surface.as_of_time(), &expiry_ivs, target_expiration)`.
   - **`StickyDeltaPricing`:**
     - Replace whole-day `ttm` in `build_delta_smile` and `StickyDeltaPricing::get_iv` with `years_to_market_close(as_of, ...)`.
     - Store `as_of: DateTime<Utc>` on `DeltaSmile`.
     - Update `DeltaSmile::interpolate_by_delta` to guard `years_to_market_close(self.as_of, expiration)?`, use exact-expiry delta interpolation when the expiry exists, and otherwise compute per-expiry delta-interpolated IVs and call `crate::interpolate_term_total_variance(self.as_of, &expiry_ivs, expiration)`.
     - Delete `DeltaSmile::interpolate_nearest_expiry`.
3. **`cs-analytics/src/delta_surface.rs`:**
   - Replace whole-day `tte` in `DeltaVolSurface::from_iv_surface` (`:103`) and `DeltaVolSurface::tte` (`:161–167`) with `crate::years_to_market_close(...)`.
   - In `DeltaVolSurface::get_iv`: guard `self.tte(expiration)?;` at entry; on exact slice match return `slice.get_iv(delta)`; otherwise collect `(exp, iv)` for every slice where `slice.get_iv(delta)` is `Some(iv)` and delegate to `crate::interpolate_term_total_variance(self.as_of, &expiry_ivs, expiration)` (preserving flat extrapolation on single-expiry and missing-wing surfaces).
   - Fix `create_test_surface()` (`:285`) to use deterministic `2025-06-15T20:00:00Z` (16:00 EDT) so `test_delta_surface_tte` and `prc01_delta_surface_put_delta_resolves_and_reads_put_wing` remain deterministic and exact.

#### Step 8 — Full Verification, Delta Measurement & Docs Update

1. Run full verification gates (see Checklist below).
2. Run `scripts/demo_command.sh` and compare against `fixtures/demo_golden.txt`:
   - If moved by `D2`, record exact before/after diff + root cause in `STATUS.md` and update `fixtures/demo_golden.txt` (per `PLAN.md` and `CONSTRAINTS.md`).
   - If unchanged, record that `fixtures/demo_golden.txt` SHA-256 is unchanged.
3. Run `configs/reference.toml` (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`) and record exact before/after metrics and root cause (`D2`) in `STATUS.md`.
4. Update `S03-surface-builder-and-total-variance-time-rule.md`, `STATUS.md`, `AUDIT-one-definition.md`, and `README.md` with status `Implemented (uncommitted, awaiting validation)` and fill `## Implementation Report`.

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Agent Session 2).
- **HEAD / Working Tree Check:** `HEAD` is `aeef7cb` (the base commit). All changes are uncommitted; nothing was staged.
- **Stage-1 Red-Phase Outputs & Parity Checkpoint:**
  - Red: `one IV solve in the surface builder` (2 hits, `iv_surface_builder.rs:48, 214`), `one IVPoint in the surface builder` (2 hits, `:62, :254`), `one SpreadPricer leg entry point` (3 hits, `composite_pricer.rs:308`, `spread_pricer.rs:191, 207`).
  - Green: `cargo test -p cs-pricing` 56 passed; `demo_smoke` 3 passed, golden hash unchanged; reference run identical to the anchor on every metric (only timestamps and the order of "Sample Trades" differ); all `check_arch.sh` guards pass.
- **Stage-2 Red-Phase Outputs:** 3 new guards failed (`sqrt_time` in `iv_surface.rs` and `iv_model.rs`; whole-day time in `iv_model.rs:288, 319` and `delta_surface.rs:103, 161`; `interpolate_nearest_expiry`). All 4 tests in `cs-analytics/tests/term_time_rule.rs` failed:
  - across expiries: `lookup 0: 0.3085164233174743 vs 0.3464101615137755`;
  - expiry day before the close: `lookup 2 is None` (sticky delta);
  - at the close: `left: [Some(0.3), Some(0.3), None, None]`;
  - flat extrapolation: `unwrap()` on `None` (delta surface with an empty later slice).
- **Files Modified (Grouped by Finding / Step):**
  - `PRC-08`: `cs-pricing/src/iv_surface_builder.rs` (`bar_to_iv_point`, `BarSkipReason`, builder parity test).
  - `PRC-11`: `cs-pricing/src/{spread_pricer.rs, composite_pricer.rs, lib.rs, condition_pricer.rs, spread_pricer/tests.rs}`.
  - `PRC-09`: `cs-analytics/{Cargo.toml, src/math_utils.rs, src/lib.rs, src/iv_surface.rs, src/iv_model.rs, src/delta_surface.rs, tests/term_time_rule.rs}`, `cs-pricing/src/lib.rs` (clock parity test), `Cargo.lock`.
  - Guards: `scripts/check_arch.sh` (6 new; `prod_code_check` gained `PROD_MAX` to allow one hit).
  - Docs: `STATUS.md`, `README.md`, the S03 card, the audit, this plan.
- **Verification & Reference-Run Delta Outputs:**
  - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`: exit 0; 50 suites, 993 passed, 0 failed, 14 ignored; warning budget 0 in every crate; `guard: ok`.
  - `python3 scripts/check_dependencies.py`: 4 passed, 0 failed.
  - Demo and reference-run results: see [`STATUS.md`](../STATUS.md#s03-notes).
- **Deviations / Out-of-Scope Observations:**
  - The Owner Decisions table still said `OPEN` and the state `Draft` when this session started. The Implementer recorded `A/A/A` from the owner's message of 2026-12-28.
  - The plan's example IV of about 0.3266 is wrong. Its own formula gives 0.3464, which the test computes and asserts.
  - The plan said "zero lockfile change". No package or version was added, but `Cargo.lock` gains one line listing `chrono-tz` under `cs-analytics`.
  - Split of the reference move, recomputed from the surface points: the interpolation change does almost all of it (TXN 0.3846 → 0.3687, NOW 0.5212 → 0.5050); the 16:00 ET time rule adds +0.0005 and +0.0004.
  - TXN's later bracket (2025-08-15) is one print at strike 240, extrapolated flat to 217.5. Total variance falls from 2025-08-01 to 2025-08-15 there (negative forward variance), and neither the old nor the new rule rejects it.
  - `DeltaVolSurface::get_iv` still returns `None` when the queried expiry has its own slice with an empty wing, as the plan specifies. The strike and moneyness surfaces interpolate from other expiries in that case.
  - Added at the owner's request after implementation: an addendum on volatility models in [`pricing-data-calibration-decoupling.md`](../../../review/2026-12-27/pricing-data-calibration-decoupling.md).
  - Added at the owner's request: model documentation in [`docs/models/`](../../../../docs/models/README.md), describing the tree with S03 applied.
  - Pre-existing: the order of "Sample Trades" in the CLI output changes between runs, even with `--no-parallel`.

---

## Validation Report

- **Validator:** Gemini Neon (Agent Session 3, 2026-12-28)
- **Verdict:** **PASS**
- **Audit Checklist:**
  - **Owner Decisions (`D2`, `D-S03-1`, `D-S03-2`):** PASS. All three approved options (`A/A/A`) are implemented faithfully: linear total variance and 16:00 ET market-close time across all four surface lookups (`IVSurface`, `StickyMoneynessPricing`, `StickyDeltaPricing`, `DeltaVolSurface`); `chrono-tz = { workspace = true }` in `cs-analytics/Cargo.toml` with canonical `years_to_market_close` and `interpolate_term_total_variance` in `cs-analytics/src/math_utils.rs` and clock parity pinned in `cs-pricing/src/lib.rs`; `LegPriceRequest<'a>` exported from `cs-pricing`, `SpreadPricer::price_leg(&self, request: &LegPriceRequest<'_>)` deriving `pricing_provider` internally, and `price_leg_with_same_day` deleted.
  - **Spec Rules (`R3`, `R8`) & Acceptance Invariants:** PASS. `iv_surface_builder.rs` routes both `build_iv_surface` and `build_iv_surface_with_spots` through one `bar_to_iv_point` helper with stable public signatures, preserved check/metadata order, and a builder-parity unit test. All four surfaces agree within `1e-9` between two flat expiries under total variance, return `Some` pre-close on expiry day, return `None` at/after close or past expiry (including flat-extrapolation paths), and extrapolate flat on single-expiry and missing-wing surfaces (`cs-analytics/tests/term_time_rule.rs`). `create_test_surface` (`delta_surface.rs`) and `overflowing_strike_bracket_is_none` (`iv_surface.rs`) are pinned deterministically to exercise their real paths.
  - **Guards & Tests (Red/Green + No False Positives):** PASS. All 6 new production-only guards in `scripts/check_arch.sh` pass cleanly with zero false positives on test literals; verified in bash that `PROD_MAX=1` on `prod_code_check` is scoped per invocation and does not leak to subsequent checks.
  - **Scope & Hygiene (Zero Suppressions / Skips / Scope Creep):** PASS. `HEAD` remains `aeef7cb` (base commit); all changes remain uncommitted; `guard: ok` confirms zero new `#[ignore]`, `#[allow(..)]`, `todo!()`, `unimplemented!()`, or raised warning baselines. Zero code scope creep (`work/review/2026-12-27/pricing-data-calibration-decoupling.md` addendum was added at the owner's request as a Provisional note).
  - **Parity / Delta Record (`STATUS.md`, `demo_golden.txt`, `configs/reference.toml`):** PASS. `fixtures/demo_golden.txt` is unchanged (SHA-256 `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`). Independent re-run of `configs/reference.toml` reproduces every "After" metric in `STATUS.md` verbatim (`9/8/1`, Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe `-0.12`, Daily-Normalized Sharpe `-1.37`, Mean/Std Daily Return `-4.1027% / 47.4371%`, Avg Winner `$165.88 (62.67%)`, Avg Loser `$-149.24 (-84.68%)`, Profit Factor `1.11`, Return on basis `3.38%`, `premium`/`capital-required` `$1969.85` `8/8`). Root cause (`D2`, TXN `217.5C` and NOW `965C` interpolated back legs) is clearly documented.
  - **Initiative Docs & Links:** PASS. `README.md`, `STATUS.md`, `AUDIT-one-definition.md`, `S03-surface-builder-and-total-variance-time-rule.md`, `S03-plan.md`, and `pricing-data-calibration-decoupling.md` are consistent with `0` broken relative links across 8 checked docs. (Minor formatting fix applied during validation: restored the missing closing backtick and `## Implementation Report` H2 heading in `S03-plan.md`.)
- **Independent Verification Outputs:**
  - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`: exit `0` — `fmt` clean, `test_check_dependencies.py` `17` OK, `api-purity` `5` passed (`75` files clean), `check_arch.sh` all OK (incl. all 6 new S03 guards and `0` warnings across all `14` crates), workspace tests **`41` suites, `879` passed, `0` failed, `14` ignored** (ceiling `15`), `experimental-cli` **`106` passed** (`94+4+1+3+4`), `demo_smoke` **`3` passed**, `cs-domain` clippy `-D warnings` clean, `guard: ok`. *(Note: the Implementer's `50 suites / 993 passed` summed `api-purity` + workspace + `experimental-cli` + `demo_smoke` together; `879` is the `cargo test --workspace` total.)*
  - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked --workspace --all-targets --all-features`: exit `0` (0 warnings).
  - `shasum -a 256 fixtures/demo_golden.txt`: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (unchanged).
  - `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`: exit `0`, exact match with every "After" row in `STATUS.md`.
- **Blocking Issues (if `NEEDS FIXES`):** None.
- **Non-Blocking Notes:**
  - `STATUS.md` lists TXN's P&L as `$-172.51` (exact JSON value summing to `+$161.51` total delta), while CLI `Sample Trades` formats `$-172.50` due to 2-decimal display formatting.
  - `SPEC-one-definition.md` `D2` row can optionally be annotated `Approved (A, 2026-12-28)` in the follow-up docs commit (already recorded in `STATUS.md` and `S03-plan.md`).
  - Pre-existing: `Sample Trades` order in CLI output varies across runs even with `--no-parallel` (preserves event-discovery order).
- **Provisional Review Notes Logged:**
  - Volatility-model coupling, negative forward variance on sparse wings, and `DeltaVolSurface::get_iv` exact-slice empty-wing fallthrough are already captured as a Provisional addendum (2026-12-28) in [`work/review/2026-12-27/pricing-data-calibration-decoupling.md`](../../../review/2026-12-27/pricing-data-calibration-decoupling.md).
