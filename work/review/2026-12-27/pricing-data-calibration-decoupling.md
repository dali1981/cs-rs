# Pricing, calibration, and data decoupling

- **Date:** 2026-12-27
- **Status:** Provisional — findings and recommendations only (not a normative spec; deferred until after [`trustworthy-results`](../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md)).
- **Context:** Surfaced during [`S02`](../../archived/2026-12-26-01-cleanup-01-trustworthy-results/sessions/S02-no-substitute-values.md) (`PRC-03`, `PRC-04`, `PRC-06`), [`S03`](../../archived/2026-12-26-01-cleanup-01-trustworthy-results/sessions/S03-selection-and-numerics.md) (`PRC-01`, `PRC-02`, `PRC-07`), and [`S04`](../../archived/2026-12-26-01-cleanup-01-trustworthy-results/sessions/S04-hedging-and-attribution.md) (`STR-01`, `STR-04`, `STR-10`) in [`STATUS.md`](../../archived/2026-12-26-01-cleanup-01-trustworthy-results/STATUS.md).

## Findings

`SpreadPricer` (`cs-pricing/src/spread_pricer.rs`) currently couples three separate concerns inside one type:

1. **Market data / quote fill resolution:** selecting an observed `OptionBar` print, applying freshness/density caps, falling back to stale prints, and deriving put-call parity prices.
2. **Volatility calibration / IV state:** inverting prints via `bs_implied_volatility` inside `leg_from_print`, building surfaces (`build_iv_surface`), querying `PricingIVProvider`, and resolving fallback surfaces.
3. **Model pricing & Greeks:** computing `bs_price`, `bs_greeks`, deep-ITM discounted intrinsic prices, and calendar static-arbitrage clamping.

In particular, `leg_from_print` invokes Black-Scholes IV inversion and Greeks on a traded print. That coupling is the structural root cause behind `PRC-04` (inventing a vol just to always return `Some(Greeks)`) and the fallback entanglement across `PRC-03` and `PRC-06`.

### S03 additions (`PRC-01`, `PRC-02`, `PRC-07`)

1. **Fragmented volatility calibration / smile representations (`PRC-01`, `PRC-02`, `PRC-07.5`):** Three separate calibration representations coexist with divergent delta and TTE conventions:
   - `IVSurface` (`cs-analytics/src/iv_surface.rs`): strike-indexed, used by `SpreadPricer`, `StickyStrikePricing`, and `StickyMoneynessPricing`.
   - `DeltaVolSurface` + `VolSlice` (`cs-analytics/src/delta_surface.rs`, `vol_slice.rs`): call-delta-indexed `(0, 1)`, linear vs SVI, whole-calendar-day TTE — the structural root cause behind `PRC-01`'s 3-way delta-convention collision and `PRC-02`'s strike/delta SVI bypass.
   - `StickyDeltaPricing::DeltaSmile` (`cs-analytics/src/iv_model.rs`): a third private delta-smile + fixed-point solver where `PRC-07.5` returned unconverged estimates when interpolation failed or `max_iterations` expired.
2. **Ad-hoc calibration & hardcoded `r = 0.05` inside `cs-strategy`:** `DeltaStrategy`, `ATMStrategy`, and `vehicle.rs::resolve_target_delta_strike` each reconstruct `DeltaVolSurface::from_iv_surface(..., 0.05)` and invoke `fit_svi` ad hoc instead of consuming a single pre-calibrated surface/smile boundary.
3. **Boolean-blind `is_call: bool` propagation across the `cs-domain` ↔ `cs-analytics` seam:** `CallPut` lives in `cs-domain`, while `cs-analytics` has zero workspace dependencies and defines no `OptionRight` enum. Consequently, ~200 call sites across 7 crates translate `option_type == CallPut::Call` into raw `bool` for `bs_*`, `IVPoint`, `IVSurface`, `PricingIVProvider`, `OptionPoint`, and `StressLegInput`. In S03, `OptionDelta` removed `is_call: bool` from 4 delta-selection APIs (`delta_to_strike_with_iv`, `VolSlice::delta_to_strike`, `DeltaVolSurface::delta_to_strike`, `SelectionIVProvider::get_iv_pair`), while `OpportunityAnalyzer` still required `is_call: bool` because `OpportunityAnalyzerConfig.delta_targets` holds raw `Vec<f64>` magnitudes.
4. **Split quote-validation boundary (`PRC-07.1`):** `FixedWindow` let `<= 0.0` closes reach `leg_from_print`, while `Density` filtered them earlier in `latest_valid_print` — reflecting the lack of a single validated quote/fill layer ahead of calibration and Black-Scholes pricing.
5. **Cross-crate blast radius from bundled quote fills, model Greeks/IV, and raw BS calls (`PRC-07.3`, `PRC-07.4`):** Changing `bs_price`/`bs_greeks` and `CompositePricing::avg_iv` to `Option` rippled across 14 files in 6 crates (`cs-analytics`, `cs-pricing`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-python`) because settlement, attribution (`GreeksComputer`, which also still carries `.unwrap_or(0.30)` surface IV fallbacks deferred to S04), and pricing call raw BS kernels directly and bundle fills with model outputs. Remaining unchecked sibling kernels: `bs_delta`, `SVIParams::iv`; CLI `target_delta` validation (`cs-cli/src/config/validation.rs:106`) still uses closed `[0.0, 1.0]`.
6. **Calibration fit-quality diagnostics:** On the `2025-07-21..2025-07-25` real-data spot-check, `--vol-model svi` rejected 7 of 9 real smiles cleanly via generic `SELECTION_FAILED` / `NoIVSurface`; calibration failures should surface structured fit diagnostics rather than collapsing into a generic missing-surface error.

### S04 additions (`STR-01`, `STR-04`, `STR-10`)

1. **Hedging delta providers duplicate raw BS calls with hardcoded `r = 0.05` and omit gamma (`STR-01`, `STR-08`):** Only `GammaApproximationProvider` supplies gamma; the five BS-based delta providers (`EntryVolatilityProvider`, `CurrentHVProvider`, `CurrentMarketIVProvider`, `HistoricalAverageIVProvider`) call `cs_analytics::bs_delta` directly via `cs-position/src/hedging/delta_providers/common.rs` with hardcoded `0.05` risk-free rate (five sites in `cs-position/src/hedging/engine.rs`) and omit `compute_gamma`. S04 added `cs-domain::RehedgePolicy` to fail loudly whenever gamma is required and unavailable; implementing full BS gamma across providers belongs behind a unified pricing/Greeks service rather than duplicating `bs_gamma` alongside `bs_delta`.
2. **Attribution rebuilds IV surfaces ad hoc and hardcodes pricing model and rate (`STR-04`, deferred `GreeksComputer` `0.30` fallback):** S04 introduced `SnapshotValuator` (`cs-position/src/attribution/valuation.rs`) and single-pass fallback-free `GreeksComputer::evaluate_with_surface`, removing the mutable `set_entry_vol` flow and the `0.30` surface IV fallbacks. However, `SnapshotValuator::CurrentMarketIV` still calls `build_iv_surface_minute_aligned` directly, hardcodes `PricingModel::StickyMoneyness` (ignoring the run's configured pricing model), hardcodes `risk_free_rate = 0.05` (`cs-position/src/attribution/mod.rs`), and calls raw `bs_greeks` outside `cs-pricing`.
3. **Adjacent defect in legacy `LongIronButterfly::to_result` (`STR-10`, reinforcing `STR-05`):** In `cs-position/src/settlement/iron_butterfly_impl.rs:444-449`, breakevens are computed as `center ± (wing_width - debit)` instead of `center ± debit` (the formula for a *short* iron butterfly's max-loss side, inverted on the long debit side). Left untouched in S04 as out of scope; reinforces retiring the legacy per-structure stack (`STR-05`).

## Provisional Recommendations

For later design (after `trustworthy-results`, not yet scoped or scheduled):

- Separate pure quote/fill resolution (returns observed price, timestamp, and provenance source — zero Black-Scholes calls) from volatility calibration/surface state and from model pricing/Greeks evaluation.
- Unify smile/surface calibration into one calibration layer owning `IVSurface` / `Smile` (`Linear` vs `SVI`), typed coordinates (`OptionDelta`), structured fit diagnostics, and shared `PricingConfig` (`risk_free_rate`, TTE rule), consumed read-only by both pricing (`PricingIVProvider`) and selection (`cs-strategy`) — retiring `StickyDeltaPricing::DeltaSmile` and ad-hoc `DeltaVolSurface::from_iv_surface` rebuilds in `cs-strategy`.
- Replace `is_call: bool` across `cs-analytics` (and `OpportunityAnalyzer`) with a typed option-right enum / `CallPut` / typed pricing & selection requests so higher crates stop translating `CallPut` to `bool`.
- Enforce fill/quote validity (`finite && > 0.0`, freshness, timestamp bounds) once at the pure quote/fill resolution boundary so `FixedWindow` and `Density` share one validated fill contract before calibration or model pricing runs.
- Complete checked domain boundaries for remaining sibling kernels (`bs_delta`, `SVIParams::iv`) and align CLI `target_delta` validation to `(0.0, 1.0)` alongside `PRC-08`, `PRC-09`, `PRC-10`, `PRC-11`, and `PRC-13` after `trustworthy-results`.
- Route hedging delta/gamma evaluation and attribution `SnapshotValuator` through the unified pricing/calibration service with injected `PricingConfig` (`risk_free_rate`, configured `PricingModel`, TTE convention) so BS kernels, surface construction, and `0.05` rates are not duplicated across `cs-position/src/hedging/` and `cs-position/src/attribution/`.
- Retire the legacy per-structure settlement stack (`STR-05`), eliminating remaining legacy defects such as the `LongIronButterfly` breakeven formula bug (`iron_butterfly_impl.rs:444-449`).
- Evaluate together with the existing pricing findings (`PRC-08`, `PRC-09`, `PRC-10`, `PRC-12`) in [`2026-12-26/03-analytics-and-pricing.md`](../2026-12-26/01-cleanup/03-analytics-and-pricing.md) and [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md).

## Addendum 2026-12-28: volatility models, how they are used, and how they are coupled

- **Status:** Provisional, like the rest of this note. It describes the tree **with S03 of [`one-definition`](../../archived/2026-12-26-01-cleanup-04-one-definition/README.md) applied and validated** ([S03 plan](../../archived/2026-12-26-01-cleanup-04-one-definition/sessions/S03-plan.md)).
- **Supersedes:** where the S03 additions above say the delta surface counts whole calendar days, that is no longer true.

### 1. Where the volatility data comes from

The surfaces are built from **traded prices** (the last trade of one-minute option bars), not from bid/ask quotes and not from a fitted model. Each price is turned into an implied volatility with Black-Scholes, using the stock price at that minute. A contract that did not trade has no point, so its volatility has to be estimated from other strikes or expiries.

### 2. The representations

| Representation | What it holds | Who reads it |
|---|---|---|
| `IVSurface` (pricing surface) | Raw points by strike and expiry, calls and puts kept apart | The trade pricer, attribution, hedging delta providers, the entry IV rule |
| `DeltaVolSurface` with one `VolSlice` per expiry (delta surface) | One curve per expiry in call-delta, calls and puts merged (out-of-the-money quote preferred) | Delta and delta-scan strike selection, ATM selection with `same_delta` matching, target-delta wings, surface features |
| `DeltaSmile` (private to sticky delta) | A delta view of `IVSurface`, rebuilt on each lookup | `StickyDeltaPricing` only |

### 3. The three choices that make up a "model"

| Choice | Options | Owner | Configurable |
|---|---|---|---|
| How the curve moves when the stock moves | Sticky strike, sticky moneyness (default), sticky delta | `PricingModel` and the `PricingIVProvider` trait | Yes, `pricing.model` |
| Curve shape across strikes within one expiry | Linear (default) or SVI | `InterpolationMode` on `VolSlice` | Yes, `vol_model`, but only for delta and delta-scan selection |
| Rule across expiries | Linear in total variance | **No owner.** A free function, `interpolate_term_total_variance` in `cs-analytics/src/math_utils.rs` | **No** |

- **SVI is not used to price trades.** It applies only to the delta surface. SVI is written in total variance, but it describes one expiry's curve and says nothing about how to join two expiries.
- **The pricing model setting does not reach every consumer.** Attribution with current market IV hardcodes sticky moneyness (`cs-position/src/attribution/valuation.rs`). The hedging delta providers (`current_market_iv.rs`, `historical_average_iv.rs`) and the entry IV rule (`cs-strategy/src/rules/evaluator.rs`, through `get_iv_by_moneyness_ttm`) call `IVSurface::get_iv` directly, which is sticky strike.

### 4. The rule across expiries

S03 did not add this interpolation; it changed the formula. `σ` is volatility, `t` is time to expiry, 1 is the earlier expiry and 2 the later.

Before (linear volatility against square-root time, whole calendar days):

```
σ = σ1 + (σ2 − σ1) × (√t − √t1) / (√t2 − √t1)
```

Now (linear total variance against time, to 16:00 New York time):

```
w1 = σ1² × t1,  w2 = σ2² × t2
w  = w1 + (w2 − w1) × (t − t1) / (t2 − t1)
σ  = √(w / t)
```

The new rule assumes that each day between the two expiries adds the same variance. Outside the quoted expiries the volatility is held flat.

It is still a modelling assumption fixed in code. Before S03 it was also fixed, in several copies; now there is one function to change.

**Observed effect** (reference run, one week, 10 symbols): total profit and loss moved from −$94.96 to +$66.55, all from two calendar spreads (TXN, NOW) whose long 8 August call had not traded at entry. Details are in the [status file](../../archived/2026-12-26-01-cleanup-04-one-definition/STATUS.md). TXN's later input was a single trade at strike 240 applied to strike 217.5, which made total variance fall with time (negative forward variance). **Nothing rejects or reports that.**

### 5. Two surfaces, two behaviours

S03 gave both surfaces the same time and expiry rule, but not the same contract.

| Behaviour | Pricing surface (strike and moneyness lookups) | Delta surface |
|---|---|---|
| Wanted expiry exists but has no usable data | Estimates from other expiries | Returns nothing |
| Calls and puts | Kept apart | Merged into one curve |
| Curve across strikes | Linear | Linear or SVI |
| Lookup key | Strike | Delta (strike through `get_iv_at_strike` on one slice) |

Asking by delta instead of by strike is a reasonable difference. Different answers to missing data are not. A delta curve is empty when every point is discarded, for example when all strikes are so far from the stock price that delta rounds to 0 or 1.

### 6. Recommendations (not scheduled)

1. **Small fix, not done:** let `DeltaVolSurface::get_iv` fall through to other expiries when the wanted expiry's curve returns nothing.
2. **Name an owner for the rule across expiries**, so it can be chosen like the other two choices, and have it report negative forward variance and estimates that rest on a distant single point.
3. **Define one lookup contract for both surfaces** (missing data, calls and puts, extrapolation). This belongs with the single calibration layer recommended above. [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md) excludes that redesign, so it needs its own specification.
4. **Pass the configured pricing model to attribution, hedging and the entry IV rule**, or state for each why it must be fixed. Attribution is already in scope of S06 of `one-definition`.
