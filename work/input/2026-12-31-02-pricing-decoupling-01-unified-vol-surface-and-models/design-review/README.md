# Design review: precomputed, pluggable volatility models

**Status:** Review complete; recommendations are open owner decisions, not an approved spec  
**Date:** 2026-12-31  
**Audited code:** `3beab0a`, plus the uncommitted pricing-decoupling initiative documents  
**Scope:** IT architecture, quantitative model design, performance, and initiative sequencing

## Verdict

**Do not run `to-sessions` on the current program yet.** The proposed separation is directionally good, but it does not yet satisfy the owner's central requirement:

> Execution receives an up-to-date, fully specified volatility model and the current spot. It evaluates that model directly; it never turns an option price back into IV.

The current proposal still permits runtime inversion during surface construction, print enrichment, parity enrichment, and historical-IV construction. It also treats three modeling axes as freely composable when their coordinates and arbitrage conditions are coupled.

## Highest-priority findings

| Priority | Finding                                                                                                                                                | Required change                                                                                                                                                                    |
| -------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| P0       | `IVPoint` is derived BS output, not model-free observed data (`iv_surface_builder.rs:51`).                                                             | Distinguish option quotes, derived/direct IV observations, and calibrated model parameters.                                                                                        |
| P0       | Initiative 2 D3 relocates print/parity inversion instead of removing it.                                                                               | For every print-filled leg, obtain IV/Greeks from the prebuilt model at the evaluation state; keep the observed print as the fill price.                                           |
| P0       | `PricingIVProvider::get_iv(surface, ...)` makes the model depend on the data container on every call.                                                  | A runtime model owns calibrated parameters/knots and exposes `evaluate(query)`; raw observations never enter the hot-path signature.                                               |
| P0       | The plan has no offline model artifact or runtime rule for choosing an artifact without look-ahead.                                                    | Persist/load a versioned model plus calibration report, keyed by symbol, information cutoff, conventions, and model version. Select only information available at evaluation time. |
| P0       | The current dependency allow-list gives no existing crate a clean artifact-storage role.                                                               | Approve explicit adapter/composition edges (for example `cs-data -> cs-analytics`) or a focused volatility-artifact adapter; do not hide file formats in the CLI or analytics.     |
| P0       | `w2 < w1` at fixed strike is not the general calendar-arbitrage test.                                                                                  | Check total variance at fixed **forward log-moneyness**, and check butterfly arbitrage separately.                                                                                 |
| P1       | Dynamics, smile, and term structure are not orthogonal plug-ins. Sticky delta changes the coordinate; SVI is already defined in forward log-moneyness. | Use one outer model plug-in contract. Keep implementation-internal policies closed and only introduce an axis abstraction when two real implementations share a caller.            |
| P1       | Forward/dividend conventions are absent from BS, parity, SVI, and delta calculations.                                                                  | Introduce one shared convention owner; use \(F=Se^{(r-q)T}\), \(D=e^{-rT}\), and matching delta/parity formulas. Record American-exercise approximation explicitly.                |
| P1       | Numeric correctness and characterization are scheduled after the redesign.                                                                             | Pin behavior and fix fail-closed kernels before migration; do not use the redesign to hide number changes.                                                                         |
| P1       | D1's proposed cross-crate `From` implementations violate Rust's orphan rule.                                                                           | Use explicit boundary conversion functions, or approve a shared leaf type/crate; do not specify orphan impls.                                                                      |
| P2       | Repeated grouping, sorting, surface reconstruction, SVI fitting, and sticky-delta solving dominate the design by inspection.                           | Calibrate/index once, use binary search, share immutable models, and benchmark before adding further optimizations.                                                                |

## Recommended runtime shape

```text
OFFLINE / SEPARATE CALIBRATION JOB
option quotes or direct IV observations
        -> validation and (only here) optional price-to-IV inversion
        -> model calibration and arbitrage/coverage checks
        -> versioned CalibratedVolModel + CalibrationReport

BACKTEST / LIVE EXECUTION
load and validate model artifact before the run
        -> at each event choose an artifact valid at that event
        -> construct EvaluationState { spot_per_share, at }
        -> strategy, fill valuation, hedging, attribution query the same model
        -> option prints remain fill prices only; no bs_implied_volatility call
```

The model is independent of its calibration data: a flat-vol model, a legacy interpolated model, and an SVI model all satisfy the same query contract and shared conformance suite. A direct vendor IV feed and offline BS-derived observations can produce the same artifact without changing the runtime model.

## Recommended model sequence

1. **Parity baseline:** port all currently offered behavior—linear sticky strike/moneyness/delta and existing SVI selection—to precomputed artifacts with explicit legacy semantics.
2. **Fast general default:** benchmark sticky moneyness/forward-log-moneyness with direct closed-form lookup. Keep sticky delta available but opt-in because it is implicitly vol-dependent and slower.
3. **Quant upgrade:** robust offline raw-SVI calibration with real butterfly/calendar validation, fit-quality reports, and enough high-quality points per slice.
4. **Later research:** SSVI/eSVI, shape-preserving splines, or SABR only after quote quality and comparative benchmarks justify them. Do not make SSVI the first production default on sparse last-trade data.

## Documents

- [Architecture, interfaces, performance, and clean-design review](01-architecture.md)
- [Quantitative model review and alternatives](02-volatility-models.md)
- [Recommended initiative breakdown and decision gates](03-initiative-breakdown.md)

## Decisions the owner should close before a normative spec

1. For print-filled legs, use **model IV/Greeks at current spot/time** (recommended), not print-implied IV. The output must say that price and model Greeks have different sources.
2. Define artifact `as_of` as the information cutoff, separate from the latest print timestamp. Require `as_of <= evaluation.at` plus an explicit freshness/time-dynamics policy; do not silently float time or reject normal minute-aligned snapshots by demanding print time equality.
3. Benchmark a canonical OTM call/put smile as the quant target; retain separate call/put smiles as a named legacy model if needed. American exercise and asynchronous last trades make merging a modeling choice, not an identity.
4. Add dividend/forward conventions now, with `q = 0` as an explicit legacy setting rather than a hidden assumption.
5. Use an object-safe outer `VolatilityModel` trait for pluggability and closed enums for configuration; avoid traits for every internal axis.
6. Prohibit runtime inversion by architecture guard, with explicit exceptions only for offline calibration commands, research studies, and the user-invoked Python inversion utility.
7. Preserve `FixedWindow` and `Density` as different ordered fill-source policies; do not force them through a single linear quote-then-model pipeline.
8. Approve the artifact-storage dependency owner before session planning, and include `cs-studies` in the API migration.
9. Replace raw-point ATM/deep-ITM reads (`max_entry_iv` and deep-ITM reference delta) with explicit model queries or calibration-time aggregates, and measure the behavior change.
10. Keep the existing fixed-strike composite `CalendarArbPolicy` separate from forward-coordinate surface validation; decide explicitly whether that legacy execution policy remains.

## Validation performed

This was a static code and literature review, not an implementation. No production code or tests were changed and no Rust test suite was run. All inversion call sites were searched workspace-wide. Quantitative citations in the model review were checked against the converted book vault; the unavailable/weak SSVI source is explicitly flagged there rather than used to support a no-arbitrage claim.
