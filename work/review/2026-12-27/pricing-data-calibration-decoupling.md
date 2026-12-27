# Pricing, calibration, and data decoupling

- **Date:** 2026-12-27
- **Status:** Provisional — findings and recommendations only (not a normative spec; deferred until after [`trustworthy-results`](../../active/trustworthy-results/README.md)).
- **Context:** Surfaced during [`S02`](../../active/trustworthy-results/sessions/S02-no-substitute-values.md) (`PRC-03`, `PRC-04`, `PRC-06` in [`STATUS.md`](../../active/trustworthy-results/STATUS.md)).

## Findings

`SpreadPricer` (`cs-pricing/src/spread_pricer.rs`) currently couples three separate concerns inside one type:

1. **Market data / quote fill resolution:** selecting an observed `OptionBar` print, applying freshness/density caps, falling back to stale prints, and deriving put-call parity prices.
2. **Volatility calibration / IV state:** inverting prints via `bs_implied_volatility` inside `leg_from_print`, building surfaces (`build_iv_surface`), querying `PricingIVProvider`, and resolving fallback surfaces.
3. **Model pricing & Greeks:** computing `bs_price`, `bs_greeks`, deep-ITM discounted intrinsic prices, and calendar static-arbitrage clamping.

In particular, `leg_from_print` invokes Black-Scholes IV inversion and Greeks on a traded print. That coupling is the structural root cause behind `PRC-04` (inventing a vol just to always return `Some(Greeks)`) and the fallback entanglement across `PRC-03` and `PRC-06`.

## Provisional Recommendations

For later design (after `trustworthy-results`, not yet scoped or scheduled):

- Separate pure quote/fill resolution (returns observed price, timestamp, and provenance source — zero Black-Scholes calls) from volatility calibration/surface state and from model pricing/Greeks evaluation.
- Evaluate together with the existing pricing findings (`PRC-08`, `PRC-09`, `PRC-10`, `PRC-12`) in [`2026-12-26/03-analytics-and-pricing.md`](../2026-12-26/03-analytics-and-pricing.md) and [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md).
