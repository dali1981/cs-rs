# Recommended initiative breakdown and decision gates

**State:** Open recommendation; existing program/README files have not been rewritten

## 1. Why the current `01 → 02 → 03` order should change

The current order is based on avoiding throwaway implementation work, which is sensible, but it creates three larger problems:

1. **The first initiative cannot remain `cs-analytics` + `cs-strategy` only.** Adding evaluation state and precomputed models affects pricing, position, backtest, studies, configuration, and composition at the same time.
2. **The second initiative conflicts with the no-inversion requirement.** Its optional print-implied IV/Greeks enrichment preserves the behavior the owner wants removed.
3. **Correctness comes last.** Invalid numeric kernels, empty slices, unclear calendar checks, and uncovered model paths should be characterized before a structural migration, not after it.

The best unit of work is a property that becomes true, not a crate boundary. The recommended program therefore has four initiatives.

## 2. Recommended four-initiative program

| Order | Initiative                                             | True afterwards                                                                                                                                                                                                                       | Main crates                                                                                                                            | Depends on                          |
| ----- | ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------- |
| 1     | **Volatility correctness and characterization**        | Current model/fill behaviors are pinned; invalid numeric inputs fail closed; shared rate/dividend/forward/time conventions exist; calendar/butterfly semantics are correctly specified; behavior changes are measured before redesign | `cs-analytics`, `cs-pricing`, `cs-domain`, `cs-cli`, targeted consumers                                                                | None                                |
| 2     | **Precomputed pluggable volatility models**            | Execution loads/evaluates immutable model artifacts with current spot/time; every volatility consumer uses the same contract; runtime price-to-IV inversion is gone                                                                   | `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-app`, `cs-cli`, approved artifact adapter | 1                                   |
| 3     | **Coherent market data, fills, and valuation**         | Validated evaluation data, ordered fill-source policies, and explicit-vol BS valuation are separate; pricing/hedging/attribution share rate/dividend/time conventions and complete Greeks                                             | `cs-pricing`, `cs-position`, `cs-domain`, `cs-backtest`, `cs-cli`                                                                      | 2                                   |
| 4     | **Measured volatility model quality and alternatives** | Raw SVI and any nonparametric/SSVI alternatives are calibrated offline, arbitrage-checked, benchmarked, and selected by measured quality/cost rather than architectural novelty                                                       | `cs-analytics`, offline calibration/studies, reference configs                                                                         | 2; 3 for full end-to-end comparison |

### Why this is modular without becoming abstract

- Initiative 1 establishes mathematical contracts and regression evidence.
- Initiative 2 introduces only the outer model port and the first real implementations.
- Initiative 3 simplifies pricing after volatility is already a solved input.
- Initiative 4 adds models behind a stable, production-used interface; it cannot fragment consumers because they already depend only on the port.

If four initiatives are considered too many, fold Initiative 1 into the first sessions of Initiative 2 and defer Initiative 4 to a later program. Do **not** retain the current order merely to keep three folders.

## 3. Scope of Initiative 1: correctness and characterization

First establish the shared `ValuationConventions` owner needed by the calendar coordinate and all later model implementations. A parity-preserving `q = 0` step can introduce the type; any actual dividend/rate behavior change is measured separately. Do not change calendar rejection semantics before the forward convention exists.

Then move these existing Initiative 3 items here:

- checked `bs_delta` behavior and non-finite/non-positive inputs;
- removal of `SVIParams::iv`'s zero-on-invalid behavior;
- open `(0,1)` target-delta validation;
- empty exact-expiry slice behavior;
- negative forward variance and sparse/distant support diagnostics, after correcting the calendar coordinate;
- tests that distinguish invalid input, no data, no convergence, and arbitrage violation.

Prefer typed errors where callers must act differently; merely changing every `Option<f64>` to another `Option<f64>` still hides why a value is absent. If public parity requires `Option`, keep richer errors at calibration/service boundaries.

Add characterization coverage for:

- sticky strike, sticky moneyness, and sticky delta;
- linear and SVI selection, including target-delta wings and surface features;
- fixed-window and density source order;
- current-market IV and historical-average IV hedge modes;
- print, stale print, parity, surface, and same-day fallback fills;
- mixed surface spot/time versus evaluation spot/time;
- duplicate quotes and input-order independence.

Do not characterize obviously invalid behavior as something to preserve forever. Pin the existing result, mark the defect, fix it in a measured step, and record significant results.

## 4. Scope of Initiative 2: precomputed pluggable models

### Required outcome

At runtime, strategy, pricing, studies, hedging, margin, and attribution receive an immutable model artifact and evaluation state. They never receive raw points from which to calibrate their own surface. This includes consumers that currently read points without fitting: `max_entry_iv` and deep-ITM reference-delta calculation must use explicit model queries or named calibration-time aggregates.

### Included

- analytics-local typed option right and delta/query units;
- `VolObservation` provenance and pure calibration input types;
- versioned calibrated artifact and calibration report;
- object-safe outer `VolatilityModel` port plus shared conformance suite;
- flat vol and ports of every currently offered choice: linear sticky strike, current-default sticky moneyness, sticky delta, and existing SVI selection;
- offline SVI fitting with current behavior preserved; robust fit improvements remain in Initiative 4;
- offline adapter for BS-derived observations, or direct loading of up-to-date IV data;
- an approved artifact-storage owner and dependency edge (or focused adapter crate), plus `cs-studies` migration;
- model cache keyed by symbol/time/window/model/conventions;
- migration of every volatility consumer, including raw ATM/deep-ITM reference policies;
- model-based IV/Greeks for print and parity fills;
- ADR-0009 amendment for precomputed historical IV/model artifacts;
- architecture guards proving no runtime inversion or surface rebuilding.

### Explicitly excluded

- Reordering fixed-window/density fill sources (Initiative 3).
- A broad `PricingMarketData` refactor beyond what model injection needs (Initiative 3).
- Making SVI the pricing default or adding SSVI/SABR/local vol (Initiative 4).
- A plugin registry, scripting system, or traits for every internal modeling choice.

### Suggested session slices after `to-sessions`

These are scope suggestions, not session cards:

1. **Artifact and contract:** define queries, errors, artifact schema, flat/legacy models, the shared conventions from Initiative 1, and one migrated production caller. Valuation uses the model's conventions rather than an independent second set.
2. **Offline producer and cache:** move inversion to the separate calibration path, load/version artifacts, and enforce as-of correctness.
3. **Strategy migration:** selection, wings, scans, features, and entry rules consume the same model; remove ad-hoc fitting.
4. **Pricing migration:** surface valuation and print/parity enrichment consume the model; remove runtime inversion from fill paths.
5. **Position/backtest migration:** hedging, historical IV, attribution, margin, and marks consume prebuilt models; enable the final no-runtime-inversion guard.

Each session must leave a working production path and remove the old path it replaces. If the owner requires the no-inversion invariant after every session rather than at initiative completion, reorder pricing migration before exposing the new model broadly.

## 5. Scope of Initiative 3: coherent market data, fills, and valuation

### Included

- Checked evaluation market data with finite positive spot, explicit time, associated chain, and injected model reference.
- Reuse Initiative 1's `ValuationConventions` owner for rate, dividend yield, day count, expiry clock, exercise style, and delta convention; validate run configuration against each artifact.
- Forward-form BS valuation/Greeks and matching parity formulas, reading the same conventions as the injected model.
- Ordered typed price-source policies preserving ADR-0010.
- `LegPricing` provenance that separates `PriceSource::{Print, Parity, Model, ...}` from `VolSource::CalibratedModel`.
- Shared explicit-vol price/Greeks functions for pricing, hedging, and attribution.
- Full analytical gamma from the same state/vol/conventions as delta.
- End-to-end configured rate/model propagation with no hidden 5% defaults.

### Design correction to the existing D3

The recommended print behavior is:

```text
observed print -> fill price (unchanged)
prebuilt model + current spot/time -> annualized IV and Greeks
```

The resulting leg is **not** labeled “print-implied IV.” Its observed price and model Greeks are deliberately different sources. This is coherent with the owner's current-spot requirement, but it can move `max_leg_iv`, hedge triggers, and attribution; measure it independently.

Using the calibration-time IV stored for that exact print is a viable alternative only if the owner explicitly prefers print-implied enrichment over current-state Greeks. Do not keep both silently.

### `PricingMarketData` correction

Do not make it a bag containing chain, two surfaces, model, config, and repository access. A cleaner separation is:

- `EvaluationMarketData`: validated chain association, spot, and time;
- `&dyn VolatilityModel`: injected calibrated dependency, also exposing the immutable valuation conventions;
- run configuration: validated against the model/artifact before execution, not passed as an independent second convention set.

Same-day fallback models/chains are explicit alternative inputs selected by policy, not lazily calibrated after a failure.

## 6. Scope of Initiative 4: model quality and alternatives

Start by improving the raw SVI implementation ported in Initiative 2, not SSVI:

- robust offline calibration with meaningful sample/quality gates;
- analytic derivatives or variable projection;
- full butterfly and cross-expiry checks;
- convergence, residual, support, and parameter diagnostics;
- out-of-sample and runtime comparison against linear and flat vol.

Then benchmark one nonparametric shape-preserving method. SSVI/eSVI requires verified published constraints and a joint-surface calibration design. SABR requires an expiry/regime justification. Heston/local vol/local-stochastic vol are outside this program unless a separate dynamic-valuation use case justifies them.

A model is not “pluggable” merely because it implements a trait. It must pass the shared suite, expose artifact metadata, work in every consumer, and have a measured reason to exist.

## 7. Owner decision register for the normative spec

| ID  | Decision                            | Recommendation                                                                                                                                | Why it blocks planning                                                                                            |
| --- | ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| R1  | IV/Greeks on print and parity fills | Query the model at current spot/time; preserve print only as price                                                                            | Determines whether runtime inversion can actually be deleted                                                      |
| R2  | Model/evaluation time relation      | Define `as_of` as information cutoff, separate from latest print time; require `as_of <= evaluation.at` plus explicit freshness/time dynamics | Total variance and delta change with time; latest-print equality would reject normal snapshots                    |
| R3  | Call/put representation             | Benchmark canonical OTM for the quant target; separate call/put remains available as named legacy behavior                                    | American exercise and asynchronous last trades make merging a modeling choice, not an exact identity              |
| R4  | Forward/dividend model              | Add explicit `q`; use forward-form BS/parity/SVI; `q=0` legacy setting                                                                        | Current forward, parity, delta, and SVI conventions are inconsistent for dividend payers                          |
| R5  | Exercise style                      | Document European approximation; retain parity only as named legacy policy for American prints                                                | Prevents false exact-arbitrage claims                                                                             |
| R6  | Plugin mechanism                    | One object-safe outer model trait; closed config enums; no per-axis traits initially                                                          | Avoids both giant enums and abstraction sprawl                                                                    |
| R7  | Option-right ownership              | Analytics-local enum + explicit free conversion functions; shared leaf crate only if owner wants it                                           | Cross-crate `From` proposal is not implementable under orphan rules                                               |
| R8  | Default model                       | Legacy linear for migration parity, then measured forward-moneyness linear as fast candidate; sticky delta opt-in                             | Separates structural migration from model improvement                                                             |
| R9  | Extrapolation                       | Fail outside declared support by default; retain flat-IV/flat-wing behavior only as explicit legacy policy                                    | Current silent distant estimates can dominate trades                                                              |
| R10 | Artifact validity                   | Versioned model + report; strict as-of selection; named forward-exit exception if retained                                                    | Prevents offline precompute from introducing look-ahead                                                           |
| R11 | Calibration failures                | Per-slice typed report; no silent linear/zero/default fallback                                                                                | Keeps quality loss visible and consumable                                                                         |
| R12 | Historical IV                       | Precomputed daily artifacts with immutable run cache; amend ADR-0009                                                                          | Current provider is a runtime inversion caller                                                                    |
| R13 | Artifact storage owner              | Approve explicit `cs-data`/composition edges to `cs-analytics`, or a focused artifact adapter crate                                           | The current dependency allow-list has no legal storage owner; CLI/analytics file formats would break clean design |
| R14 | Raw ATM/deep-ITM policies           | Prefer explicit model ATM/reference queries; use calibration-time aggregates only to preserve named legacy behavior                           | `max_entry_iv` and deep-ITM currently bypass any unified model even without fitting                               |
| R15 | Composite calendar reject/clamp     | Keep separate from forward-coordinate surface validation; retain as named legacy policy or change after measurement                           | Existing fixed-strike spread policy is not the general surface calendar-arbitrage test                            |

## 8. Acceptance gates for the revised program

The program is not complete until all are true:

1. A runtime search finds no `bs_implied_volatility` call outside reviewed offline/research/utility entry points.
2. No runtime consumer constructs or fits a volatility surface/model.
3. Pricing, selection, hedging, and attribution can share one artifact and evaluation state with identical results.
4. Model artifacts are complete, versioned, serializable, validated, and selected without look-ahead.
5. Every model passes the shared contract suite and all configured model kinds work in every consumer or are rejected before the run.
6. Rate, dividend, time, exercise, and delta conventions are single-sourced and visible in artifact/output metadata.
7. Surface calendar checks use fixed forward log-moneyness; butterfly checks are separate; the fixed-strike composite `CalendarArbPolicy` has an explicit legacy/retirement decision; extrapolation is explicit.
8. Current reference runs and new targeted characterization configurations are compared, with every counted shift recorded.
9. Model construction/query benchmarks show the cost of each implementation; no performance claim rests only on code inspection.
10. Old surface/provider query paths are removed rather than retained as unguarded alternatives.
