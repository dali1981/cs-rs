# PROGRAM: pricing, calibration, and data decoupling

- **Status:** Proposed (in `work/input/`, awaiting owner review)
- **Source:** [`work/review/2026-12-27/pricing-data-calibration-decoupling.md`](../review/2026-12-27/pricing-data-calibration-decoupling.md) (original S02/S03/S04 findings + 2026-12-28, 2026-12-29, and 2026-12-31 addenda, verified against the codebase on 2026-12-31)
- **Date:** 2026-12-31
- **Naming:** Program `2026-12-31-02-pricing-decoupling` (`02` on `2026-12-31`, as `01` is taken by [`01-triage-silent-bugs-and-hygiene`](../review/2026-12-31/01-triage-silent-bugs-and-hygiene/REVIEW-POINTS.md))

One initiative per property that must hold afterwards. Every still-live finding in [`pricing-data-calibration-decoupling.md`](../review/2026-12-27/pricing-data-calibration-decoupling.md) is assigned to one initiative below, or explicitly accounted for in the exclusions table.

## Initiatives (in order)

| # | Initiative | True afterwards | Primary crates | Depends on | State |
|---|---|---|---|---|---|
| 1 | [unified-vol-surface-and-models](../input/2026-12-31-02-pricing-decoupling-01-unified-vol-surface-and-models/README.md) | `cs-analytics` separates pure observed volatility data from composable, typed volatility models (dynamics, smile shape, named term-structure policy) with explicit evaluation-spot floating and structured fit diagnostics, consumed read-only by both pricing and selection | `cs-analytics`, `cs-strategy` (+ typed option-right callers workspace-wide) | None (requires normative `SPEC-*.md` before `to-sessions`) | Input (awaiting review) |
| 2 | [pricing-market-data-and-service-decoupling](../input/2026-12-31-02-pricing-decoupling-02-pricing-market-data-and-service-decoupling/README.md) | `cs-pricing` separates construction-validated `PricingMarketData`, pure quote/fill resolution (zero BS calls), and Black-Scholes valuation/Greeks into distinct stages, and `cs-position` hedging (including BS gamma) and attribution evaluate through that service with injected `PricingConfig` | `cs-pricing`, `cs-position`, `cs-backtest`, `cs-studies` | #1 | Input (awaiting review) |
| 3 | [vol-math-and-config-correctness](../input/2026-12-31-02-pricing-decoupling-03-vol-math-and-config-correctness/README.md) | Every BS/SVI kernel rejects invalid inputs explicitly, the unified surface/term-structure policy never silently drops empty slices or accepts negative forward variance, and every volatility consumer honors the run's configured risk-free rate and pricing model | `cs-analytics`, `cs-cli`, `cs-position`, `cs-strategy` | #2 | Input (awaiting review) |

## Why in this order (`01 → 02 → 03`)

1. **Pure `cs-analytics` surface and model contract first (#1):**
   `IVSurface`, `DeltaVolSurface`/`VolSlice`, and private `StickyDeltaPricing::DeltaSmile` currently fragment the volatility layer across three incompatible representations with `is_call: bool` leaking across 40 workspace sites. Establishing the observation-only surface, typed option right, unified smile/term-structure model contract, and explicit evaluation-spot query seam first avoids patching the three legacy representations only to rewrite them immediately afterward.
2. **Validated market data, quote/valuation separation, and `cs-position` service consumption second (#2):**
   Once `cs-analytics` exposes one clean surface/model boundary, `cs-pricing` can construct a validated `PricingMarketData`, split `SpreadPricer` into pure quote/fill resolution vs. calibration vs. model valuation/Greeks, and expose one valuation/Greeks service with injected `PricingConfig`. Routing `cs-position` hedging (adding full BS `compute_gamma`) and attribution onto that service avoids threading `risk_free_rate` and `PricingModel` through legacy call sites that are about to be replaced.
3. **Numeric bounds, lookup-policy tightening, and end-to-end config verification last (#3):**
   With the unified term-structure owner (#1) and injected `PricingConfig` / service seams (#2) in place, tightening unchecked kernels (`bs_delta`, `SVIParams::iv`, CLI `target_delta` open `(0.0, 1.0)`), enabling empty-slice fallthrough and negative-forward-variance (`w2 < w1`) rejection/diagnostics, and closing any remaining hardcoded-rate or sticky-strike leaks becomes a clean, behavior-focused pass with zero throwaway churn and cleanly isolated reference-run attribution in `work/significant-results/`.

## Crate Dependency Invariants (ADR-0001, ADR-0012, `scripts/check_dependencies.py`)

This program MUST preserve the enforced 15-crate allow-list in [`scripts/check_dependencies.py`](../../scripts/check_dependencies.py#L27-L60) and [ADR-0012](../../docs/adr/0012-pure-strategy-and-position-axes.md):

- `cs-domain` and `cs-analytics` remain parallel pure foundation crates with **zero dependency between them**. Translation between `cs-domain::CallPut` and `cs-analytics`'s typed option-right enum lives at the explicit boundary in `cs-pricing` and `cs-strategy` (per [ADR-0001](../../docs/adr/0001-bounded-contexts.md): translation types at bounded-context boundaries are intentional).
- `cs-strategy` depends **only** on `cs-domain` and `cs-analytics` — **never** on `cs-pricing`. Therefore, the unified volatility surface/model calibration boundary MUST live in `cs-analytics` so both `cs-pricing` and `cs-strategy` consume it read-only without adding an edge from `cs-strategy` to `cs-pricing`.
- `cs-position` depends on `cs-domain`, `cs-analytics`, and `cs-pricing`, so hedging and attribution can consume `cs-pricing`'s unified valuation/Greeks service directly.
- [ADR-0009](../../docs/adr/0009-volatility-history-from-option-premium.md) (`HistoricalAverageIVProvider` per-trade `day_surfaces` caching) and [ADR-0010](../../docs/adr/0010-fill-policy-default-stays-legacy-until-measured.md) (`FixedWindow` default fill policy; `Density` opt-in) remain in force unless explicitly amended by an owner decision in Initiative #2.

## Finding Traceability Matrix (Audited 2026-12-31)

| Finding / Observation in [`pricing-data-calibration-decoupling.md`](../review/2026-12-27/pricing-data-calibration-decoupling.md) | Live status (2026-12-31) | Assigned initiative |
|---|---|---|
| `is_call: bool` across `cs-analytics` (24 sites; 40 workspace-wide) & `OpportunityAnalyzer` raw `Vec<f64>` targets | Still true | #1 (`unified-vol-surface-and-models`) |
| `IVSurface` mixing raw `IVPoint` storage with linear strike/expiry interpolation | Still true | #1 (`unified-vol-surface-and-models`) |
| Three separate surface/smile types (`IVSurface`, `DeltaVolSurface`/`VolSlice`, private `StickyDeltaPricing::DeltaSmile`); SVI unusable for trade pricing; divergent lookup contracts | Still true | #1 (`unified-vol-surface-and-models`) |
| `PricingIVProvider::get_iv` omitting evaluation `(query_spot, pricing_time)` (`StickyMoneyness` / `StickyDelta` reading `surface.spot_price()`) | Still true | #1 (`unified-vol-surface-and-models`) |
| `interpolate_term_total_variance` free function with no named/configurable owner; SVI fit failures collapsing to stringly `SelectionError::VolFit` | Still true | #1 (`unified-vol-surface-and-models`) |
| Ad-hoc `DeltaVolSurface::from_iv_surface` / `fit_svi` rebuilds in `cs-strategy` (`delta.rs`, `atm.rs`, `vehicle.rs`, `surface_features.rs`) | Still true | #1 (`unified-vol-surface-and-models`) |
| Loose unvalidated args on `CompositePricer::price` / `price_with_same_day` & `LegPriceRequest`; minute-aligned vs. evaluation spot coherence | Still true | #2 (`pricing-market-data-and-service-decoupling`) |
| `SpreadPricer` coupling quote fill resolution, IV inversion (`leg_from_print`), surface queries, and BS pricing/Greeks; split quote validation (`FixedWindow` vs. `Density`) | Still true | #2 (`pricing-market-data-and-service-decoupling`) |
| `cs-position` hedging (`common.rs`, `current_market_iv.rs`, `historical_average_iv.rs`, `engine.rs`) & attribution (`valuation.rs`, `greeks_computer.rs`) duplicating raw BS calls/surface rebuilds and omitting BS `compute_gamma` in 5/6 delta providers | Still true | #2 (`pricing-market-data-and-service-decoupling`) |
| Unchecked raw `f64` returns on `bs_delta` & `SVIParams::iv`; closed `[0.0, 1.0]` CLI `target_delta` validation | Still true | #3 (`vol-math-and-config-correctness`) |
| `DeltaVolSurface::get_iv` not falling through to term-structure interpolation when exact-expiry slice is empty | Still true | #3 (`vol-math-and-config-correctness`) |
| `interpolate_term_total_variance` accepting negative forward variance (`w2 < w1`, TXN) and distant single-point extrapolation without rejection/diagnostics | Still true | #3 (`vol-math-and-config-correctness`) |
| Hardcoded `DEFAULT_RISK_FREE_RATE` / `to_provider()` in attribution/hedging/selection and sticky-strike direct `IVSurface::get_iv` reads in hedging & entry IV rules (`rules/evaluator.rs`) | Still true | #3 (`vol-math-and-config-correctness`) |

## Items Excluded from This Program (and why)

| Item | Reason excluded |
|---|---|
| Legacy `LongIronButterfly::to_result` breakeven bug (`iron_butterfly_impl.rs:444-449`) | Already fixed — file deleted in [`one-execution-path`](../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md). |
| `SnapshotValuator::CurrentMarketIV` hardcoding `PricingModel::StickyMoneyness` | Already fixed in [`one-definition`](../archived/2026-12-26-01-cleanup-04-one-definition/README.md) S06. |
| `DeltaVolSurface` whole-calendar-day TTE; `StickyDeltaPricing::DeltaSmile` unconverged returns (`PRC-07.5`); `bs_price`/`bs_greeks` `Option` returns & `GreeksComputer` `0.30` fallback | Already fixed in [`trustworthy-results`](../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) S03/S04 and [`one-definition`](../archived/2026-12-26-01-cleanup-04-one-definition/README.md) S03. |
| Non-finite `sim.exit_spot` forwarded to post-simulation consumers ([`non-finite-exit-spot-downstream-consumers.md`](../review/2026-12-30/non-finite-exit-spot-downstream-consumers.md)) | Already planned as `TRG2-03` in [`01-triage-silent-bugs-and-hygiene/REVIEW-POINTS.md`](../review/2026-12-31/01-triage-silent-bugs-and-hygiene/REVIEW-POINTS.md). (Initiative #2's `PricingMarketData` covers the `cs-pricing` spot boundary independently.) |
| Hedging delta-method factory and configurable rehedge check frequency (`part of STR-08` in [`REVIEW-POINTS.md`](../review/2026-12-26/01-cleanup/REVIEW-POINTS.md#L16)) | Hedging-engine configuration/extensibility rather than pricing/calibration decoupling; left open in `REVIEW-POINTS.md`. |

## Spec & Verification Discipline

- **Normative spec before `to-sessions`:** Because Initiatives #1 and #2 redesign core abstractions across `cs-analytics`, `cs-pricing`, `cs-strategy`, and `cs-position`, write a normative `work/specs/SPEC-*.md` (either one shared spec for the decoupling architecture or one spec per initiative — settled in Initiative #1 `D6`) before breaking #1 or #2 into sessions.
- **Reference runs & significant results:** Every session runs all four reference runs defined in [`CONSTRAINTS.md`](../../CONSTRAINTS.md#reference-runs) (`Demo`, `Reference config`, `Attribution, sticky strike`, `Matrix, all default vehicles`) plus `scripts/check.sh full`. Any behavior change that moves counted numbers (e.g., floating-smile query spot in #1, BS gamma in #2, empty-slice fallthrough / negative forward variance / pricing-model propagation in #3) must be recorded in [`work/significant-results/`](../significant-results/README.md).
