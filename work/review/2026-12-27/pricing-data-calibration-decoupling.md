# Pricing, calibration, and data decoupling

- **Date:** 2026-12-27
- **Status:** Provisional — findings and recommendations only (not a normative spec; deferred until after [`trustworthy-results`](../../active/trustworthy-results/README.md)).
- **Context:** Surfaced during [`S02`](../../active/trustworthy-results/sessions/S02-no-substitute-values.md) (`PRC-03`, `PRC-04`, `PRC-06`) and [`S03`](../../active/trustworthy-results/sessions/S03-selection-and-numerics.md) (`PRC-01`, `PRC-02`, `PRC-07`) in [`STATUS.md`](../../active/trustworthy-results/STATUS.md).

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

## Provisional Recommendations

For later design (after `trustworthy-results`, not yet scoped or scheduled):

- Separate pure quote/fill resolution (returns observed price, timestamp, and provenance source — zero Black-Scholes calls) from volatility calibration/surface state and from model pricing/Greeks evaluation.
- Unify smile/surface calibration into one calibration layer owning `IVSurface` / `Smile` (`Linear` vs `SVI`), typed coordinates (`OptionDelta`), structured fit diagnostics, and shared `PricingConfig` (`risk_free_rate`, TTE rule), consumed read-only by both pricing (`PricingIVProvider`) and selection (`cs-strategy`) — retiring `StickyDeltaPricing::DeltaSmile` and ad-hoc `DeltaVolSurface::from_iv_surface` rebuilds in `cs-strategy`.
- Replace `is_call: bool` across `cs-analytics` (and `OpportunityAnalyzer`) with a typed option-right enum / `CallPut` / typed pricing & selection requests so higher crates stop translating `CallPut` to `bool`.
- Enforce fill/quote validity (`finite && > 0.0`, freshness, timestamp bounds) once at the pure quote/fill resolution boundary so `FixedWindow` and `Density` share one validated fill contract before calibration or model pricing runs.
- Complete checked domain boundaries for remaining sibling kernels (`bs_delta`, `SVIParams::iv`) and align CLI `target_delta` validation to `(0.0, 1.0)` alongside `PRC-08`, `PRC-09`, `PRC-10`, `PRC-11`, and `PRC-13` after `trustworthy-results`.
- Evaluate together with the existing pricing findings (`PRC-08`, `PRC-09`, `PRC-10`, `PRC-12`) in [`2026-12-26/03-analytics-and-pricing.md`](../2026-12-26/03-analytics-and-pricing.md) and [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md).
