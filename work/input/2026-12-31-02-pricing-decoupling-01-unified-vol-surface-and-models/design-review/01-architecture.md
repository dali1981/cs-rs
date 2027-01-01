# Architecture, interfaces, performance, and clean-design review

**State:** Open recommendations for the normative spec

## 1. What the code does today

### 1.1 The surface is derived data with interpolation embedded

[`IVPoint`](../../../../cs-analytics/src/iv_surface.rs#L9-L17) stores `iv`, strike, expiry, print time, underlying price, and a Boolean option side. [`bar_to_iv_point`](../../../../cs-pricing/src/iv_surface_builder.rs#L29-L74) calls `bs_implied_volatility` with `BSConfig::default()` and constructs that point. Consequently:

- The IV is not a model-free observation; it is output from European BS with zero dividends and a default 5% rate.
- Calling the container `ObservedVolSurface` without provenance would obscure that modeling choice.
- The current `IVSurface` is both a data store and a model: [`get_iv`](../../../../cs-analytics/src/iv_surface.rs#L91-L119) filters, groups, interpolates, and falls back across expiries.
- Sticky moneyness separately repeats grouping and interpolation over the same points in [`iv_model.rs`](../../../../cs-analytics/src/iv_model.rs#L99-L192).

Use three names that cannot be confused:

| Type                     | Meaning                                                           | May contain price inversion?                    |
| ------------------------ | ----------------------------------------------------------------- | ----------------------------------------------- |
| `OptionQuoteObservation` | Model-free option print/quote with its aligned spot and timestamp | No                                              |
| `VolObservation`         | Direct or derived annualized IV with provenance and conventions   | Only in an offline producer, never in this type |
| `CalibratedVolModel`     | Immutable knots/parameters ready for direct evaluation            | No                                              |

`VolObservation` should record whether it was vendor-supplied or BS-derived, the valuation conventions used, and its source timestamp. Do not put a repository, `OptionBar`, or storage DTO in `cs-analytics`.

### 1.2 Runtime inversion has four distinct roles

A workspace search found these non-test call sites:

| Call site                                                                                                                                                                                          | Role                                                                              | Required disposition                                                            |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| [`iv_surface_builder.rs:51`](../../../../cs-pricing/src/iv_surface_builder.rs#L51)                                                                                                                 | Builds IV surfaces during backtests, marks, margin, attribution, and hedge checks | Move to an offline calibration job, or replace with direct IV artifact loading. |
| [`spread_pricer.rs:522`](../../../../cs-pricing/src/spread_pricer.rs#L508-L563)                                                                                                                    | Enriches a print fill with print-implied IV/Greeks                                | Remove from execution; query the prebuilt model at the evaluation state.        |
| [`spread_pricer.rs:610`](../../../../cs-pricing/src/spread_pricer.rs#L566-L637)                                                                                                                    | Enriches a parity-derived fill with IV/Greeks                                     | Keep parity as a price source, but query the model for IV/Greeks.               |
| [`atm_iv_computer.rs:290,385`](../../../../cs-analytics/src/atm_iv_computer.rs#L289) and [`minute_aligned_iv_use_case.rs:245`](../../../../cs-studies/src/minute_aligned_iv_use_case.rs#L243-L248) | Research/study calculations                                                       | Explicit offline/research exceptions; not runtime pricing dependencies.         |
| [`cs-python/src/analytics.rs:63`](../../../../cs-python/src/analytics.rs#L56-L71)                                                                                                                  | User-invoked numerical utility                                                    | Keep as a clearly separate utility if required.                                 |

The architectural guard should forbid inversion in runtime backtest/strategy/position paths and in runtime pricing modules. An allow-list for offline commands and studies is more robust than merely moving the same calls into a service named `OptionValuator`.

### 1.3 The proposed three stages are not a linear pipeline

The fill policies interleave price and model sources in different orders:

- `FixedWindow`: print, parity, deep ITM, surface, configured fallback ([`spread_pricer.rs:241-354`](../../../../cs-pricing/src/spread_pricer.rs#L241-L354)).
- `Density`: fresh print, deep ITM, surface, stale print, parity, configured fallback ([`spread_pricer.rs:417-479`](../../../../cs-pricing/src/spread_pricer.rs#L417-L479)).

A single `ResolvedFill` produced before valuation cannot represent both policies without changing their economics. Preserve them as ordered policies over typed sources:

| Source family          | Examples                                       | Constraint                                                                              |
| ---------------------- | ---------------------------------------------- | --------------------------------------------------------------------------------------- |
| Observed price sources | Fresh print, stale print, parity-derived price | Quote handling has no BS inversion; parity uses the shared forward/discount convention. |
| Model price sources    | Surface/model BS price, deep-ITM policy price  | Use a prebuilt vol model and explicit valuation conventions.                            |
| Policy                 | Ordered choice and freshness rules             | Returns the winning typed proposal and its provenance; no hidden fallback.              |

Only the quote-only functions need a “zero BS calls” guard. The policy orchestrator may request a model-priced candidate. This preserves ADR-0010 rather than flattening its intentional differences.

## 2. Target design in the six clean-design answers

### 2.1 Modules: one job per module

| Module                               | One job                                                                           | Important exclusion                             |
| ------------------------------------ | --------------------------------------------------------------------------------- | ----------------------------------------------- |
| `cs_analytics::vol::query`           | Defines validated option/evaluation queries, estimates, support, and typed errors | No chain, repository, file, CLI, or calibration |
| `cs_analytics::vol::model`           | Defines the object-safe runtime model contract                                    | No `IVSurface` argument and no price inversion  |
| `cs_analytics::vol::models::*`       | Evaluates immutable calibrated models                                             | Each added only with a production caller        |
| `cs_analytics::vol::calibration`     | Pure observation-to-parameters/knots calibration and model validation             | No repository or artifact file I/O              |
| `cs-pricing::vol_calibration`        | Adapts option/spot observations to the offline calibrator                         | Never called by the execution engine            |
| `cs-pricing::valuation`              | Prices and computes Greeks from an explicit vol and shared conventions            | No surface building or inversion                |
| `cs-pricing::fill`                   | Applies ordered observed/model price-source policies                              | No model calibration                            |
| `cs-pricing::market`                 | Validates the evaluation spot/time and chain association                          | Does not own or rebuild the vol model           |
| `cs-app` / `cs-backtest` composition | Loads, selects, caches, and injects model artifacts before use                    | No formulas or fitting                          |

Do not create `TermStructurePolicy`, `SmileModel`, `DynamicsModel`, and artifact-repository traits simultaneously. The outer model and two real implementations are enough to begin. Add a narrower internal abstraction only when a second implementation needs the same caller.

### 2.2 Boundaries and dependency direction

```text
data/vendor adapters --> offline calibration adapter --> pure calibrator
                                      |                      |
                                      v                      v
                              artifact storage      calibrated parameters
                                      |                      |
                                      +---------- load -------+
                                                             v
strategy selection  ----> VolatilityModel::evaluate <---- composition root
pricing valuation   ----> VolatilityModel::evaluate <---- EvaluationState
hedging/attribution ----> VolatilityModel::evaluate <---- { spot, at }
```

- `cs-analytics` remains independent of `cs-domain` and all storage/vendor crates.
- `cs-strategy` consumes `cs-analytics` directly and keeps listed-strike data separate from model coverage.
- `cs-pricing` bridges domain contracts to analytics queries and owns valuation/fill policy.
- `cs-position` consumes pricing valuation and the injected model; it does not build surfaces.
- Artifact loading is an adapter/composition concern. Model evaluation stays synchronous, immutable, and I/O-free.

The current [`check_dependencies.py`](../../../../scripts/check_dependencies.py#L27-L60) does not permit `cs-data` or `cs-app` to depend directly on `cs-analytics`, so the proposed artifact has no legal storage/composition owner yet. The normative spec must approve explicit edges—such as `cs-data -> cs-analytics` plus the required composition edge—or a focused volatility-artifact adapter crate. Putting artifact formats in the CLI would violate R3; putting them in analytics would violate R4. `cs-studies` also consumes the APIs being replaced and must be migrated.

ADR-0001 currently says it does not define a dynamic plugin hierarchy. The spec should clarify that this is one narrow volatility port, not a general plugin framework, or amend that ADR explicitly.

### 2.3 Interfaces: one quant query, not a data-container API

Illustrative Rust shape, not final naming:

```rust
pub struct EvaluationState {
    spot_per_share: f64,
    at: DateTime<Utc>,
}

impl EvaluationState {
    pub fn try_new(spot_per_share: f64, at: DateTime<Utc>) -> Result<Self, VolError> {
        if !spot_per_share.is_finite() || spot_per_share <= 0.0 {
            return Err(VolError::InvalidSpot);
        }
        Ok(Self { spot_per_share, at })
    }
}

pub struct VolQuery {
    strike_per_share: Decimal,
    expiration: NaiveDate,
    right: OptionRight,
    evaluation: EvaluationState,
}

pub struct VolEstimate {
    annualized_vol: f64,
    support: VolSupport,
}

pub enum VolSupport {
    Observed,
    Interpolated,
    Extrapolated,
}

pub trait VolatilityModel: Send + Sync {
    fn conventions(&self) -> &ValuationConventions;

    fn evaluate(&self, query: &VolQuery) -> Result<VolEstimate, VolError>;

    fn strike_for_delta(
        &self,
        query: &DeltaStrikeQuery,
    ) -> Result<Decimal, VolError>;
}
```

Contract requirements:

- Fields stay private; checked constructors/getters reject non-finite/non-positive spot and strike, invalid deltas, expired queries, and invalid annualized vol. Public field bags would make that guarantee unenforceable.
- `annualized_vol` is a decimal (0.30 means 30%), spot/strike are per share, timestamps are UTC, and expiry uses the shared 16:00 New York/act-365 convention.
- `evaluate` takes current spot/time, not `&IVSurface`. The implementation already owns everything else it needs.
- Valuation reads `model.conventions()` (or receives the exact same validated conventions object at composition), preventing calibration under one rate/dividend/delta convention and pricing under another. Run configuration is validated against the artifact before use.
- `strike_for_delta` is present because production selection needs it. If some future model cannot support it, split that capability into a second interface rather than supplying a default that hides failure.
- `VolEstimate.support` is consumed in diagnostics/results; do not add fields nobody reads. If extrapolation is forbidden, the model returns an error instead of reporting it.
- Keep available listed strikes in an `OptionChainView`/selection context. A continuous model's interpolable strikes are not necessarily listed tradable contracts.

A `FlatVol` implementation is useful immediately for entry-vol/HV callers and shared trait tests. The migration must also port every currently offered production choice: legacy linear sticky strike, sticky moneyness (the current default), sticky delta, and existing SVI selection. SVI fitting moves offline in Initiative 2; improving that fit is a later initiative. These real consumers justify the trait under clean-design R11.

### 2.4 Error handling and model validity

Use typed distinctions for at least:

- invalid query or expired contract;
- no model artifact for symbol/time;
- stale artifact or evaluation before artifact `as_of`;
- unsupported option right/delta capability;
- outside calibrated support;
- slice calibration failure identified by expiry;
- negative forward variance/calendar-arbitrage violation;
- butterfly-arbitrage violation;
- numerical non-convergence in an iterative model.

A bad unused expiry need not invalidate every other slice, but the calibration report must retain that failure. Runtime must not silently replace a missing model with 30%, zero, a default SVI fit, or a newly inverted print.

Each artifact should include:

- schema and model implementation versions;
- symbol and information cutoff `as_of`, plus `latest_observation_at` as separate metadata;
- model kind and complete immutable parameters/knots;
- rate/dividend/day-count/expiry/delta conventions;
- source-data window and provenance;
- calibration coverage and per-slice diagnostics;
- optional input digest for reproducibility.

At each event, artifact selection must use only data available at that event: normally `as_of <= evaluation.at` together with a declared freshness/time-dynamics rule. `as_of` is the information cutoff, not necessarily the latest option print's minute; requiring those timestamps to be equal would reject normal backward-looking snapshots. Offline precomputation is compatible with a backtest only when each artifact's inputs obey its cutoff; precomputing the whole history must not introduce look-ahead. The existing explicit forward-exit policy needs a named exception or a precisely specified artifact rule.

### 2.5 Reuse and removal

The redesign should replace, not wrap indefinitely:

- `PricingIVProvider` and its per-call `IVSurface` argument;
- `DeltaVolSurface`/`VolSlice` duplication and private sticky-delta `DeltaSmile`;
- per-query grouping/sorting in `IVSurface` and `iv_model`;
- runtime `build_iv_surface*` calls in strategy, position, backtest, and pricing;
- print/parity inversion in `SpreadPricer`;
- ad-hoc SVI fitting in selectors and surface features.

If a legacy model remains for parity, it is one implementation of the new contract and must not leave a second public query path beside it.

Specific corrections to the current initiative text:

- **Option right:** cross-crate `From<cs_domain::CallPut> for cs_analytics::OptionRight` in `cs-pricing`/`cs-strategy` would violate the orphan rule. Explicit free conversion functions at each bounded-context boundary are valid; a shared leaf type/crate is an owner choice, not a necessity.
- **Configuration name:** `PricingConfig` already exists in CLI configuration. Use `ValuationConventions` or another precise library name.
- **Chain validation:** `OptionBar` has no symbol field, so `PricingMarketData` cannot prove every bar's symbol. It can validate the chain's externally associated symbol and attached model/artifact symbol.
- **Historical IV:** removing runtime inversion conflicts with ADR-0009's current per-trade option-premium history construction. Amend it to consume precomputed daily model/ATM-IV artifacts and retain a run-level immutable cache.
- **Gamma:** changing default `compute_gamma()` affects a `cs-domain` trait as well as pricing/position; include that file in scope.
- **Raw-point policies:** deep-ITM pricing computes a reference from raw near-ATM points ([`condition_pricer.rs:81-130`](../../../../cs-pricing/src/condition_pricer.rs#L81-L130)), and `max_entry_iv` averages raw ATM points ([`evaluator.rs:275-319`](../../../../cs-strategy/src/rules/evaluator.rs#L275-L319)). Replace both with explicit model ATM/reference queries, or preserve a named calibration-time aggregate in the artifact; either choice needs characterization and may move results.
- **Composite calendar policy:** [`condition_pricer.rs:265-278`](../../../../cs-pricing/src/condition_pricer.rs#L265-L278) applies a fixed-strike reject/clamp policy to modeled spreads. Keep that execution policy distinct from forward-log-moneyness surface validation and decide explicitly whether it remains as legacy behavior.

### 2.6 Tests and checks

#### Shared model conformance suite

Run the same suite for flat vol, legacy linear, sticky moneyness, sticky delta, and SVI when enabled:

1. Valid queries return finite positive annualized vol or a typed error.
2. Invalid spot/strike/time/delta can never produce a number.
3. At an observed calibration state, an exact supported observation round-trips within the model's declared fitting tolerance.
4. Sticky strike is invariant to spot changes away from expiry boundaries.
5. Sticky moneyness satisfies the chosen scaling identity in its stated coordinate.
6. Delta-to-strike and strike-to-delta round-trip on supported points.
7. Query results are independent of input observation order and duplicate resolution is deterministic.
8. Expiry and strike coverage rules are identical across pricing and selection for the same model.
9. Calendar/butterfly validation tests use known valid and known arbitrage-violating surfaces.
10. Every model artifact serialization round-trip preserves parameters, conventions, and diagnostics.

#### Runtime architecture checks

- Fail on `bs_implied_volatility` in runtime crates/modules, with only reviewed offline/research/Python exceptions.
- Fail on `build_iv_surface*` in runtime strategy, position, backtest, fill, hedging, or attribution paths.
- Fail on direct raw `bs_*` calls in hedging/attribution instead of shared valuation.
- Run characterization tests for sticky strike, sticky moneyness, sticky delta, linear, SVI, fixed-window, density, and each hedge IV mode. The current reference commands do not cover all of these.
- Add a microbenchmark for model construction and repeated evaluation before claiming a speedup.

## 3. Performance review

These are code-inspection findings, not measured profile results.

| Current behavior                                                      | Evidence                                                                     | Recommended change                                                                                       | Expected effect                                                             |
| --------------------------------------------------------------------- | ---------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| Every strike query filters, groups, and sorts points                  | `iv_surface.rs:94-190`; `iv_model.rs:105-192`                                | Pre-index by right/expiry and sorted native coordinate; binary search                                    | Removes per-query allocations and repeated \(O(n \log n)\) work             |
| Sticky delta rebuilds a smile and may solve up to 50 times per lookup | `iv_model.rs:267-424`                                                        | Precompute observation deltas; use direct models where acceptable; cache repeated contract/state queries | Largest likely query-time win; sticky delta remains intrinsically iterative |
| Selection and features rebuild delta surfaces and refit SVI           | `selection/delta.rs:134-144`; `vehicle.rs:741-746`; `surface_features.rs:74` | Inject one immutable pre-calibrated model                                                                | Removes duplicate calibration and ensures consistent answers                |
| Same-day fallback calibrates after an `InvalidIV` failure             | `condition_pricer.rs:434-484`                                                | Load/select fallback artifacts before pricing; policy chooses only among ready models                    | Removes hidden I/O/calibration and makes failure costs predictable          |
| Hedge and attribution builders repeat work                            | `current_market_iv.rs:90-107`; `valuation.rs:134`                            | Share the event's model and explicit-vol valuation                                                       | Consistency plus fewer repository reads and inversions                      |
| Spot lookups are sequential per distinct timestamp                    | `iv_surface_builder.rs:129-145`                                              | Offline bulk/batched loading if profiling shows I/O dominates                                            | Faster offline calibration without changing runtime math                    |
| SVI uses 500-step finite-difference gradient descent                  | `svi_fitter.rs:83-185`                                                       | Offline analytic Jacobian/variable projection and multi-start only as needed                             | Fewer function evaluations and more reliable fits                           |

Measure model constructions, queries, calibration time, evaluation time, allocations, and reference-run wall time. Trait dispatch is unlikely to be the first bottleneck; do not choose a complicated generic architecture before measuring.

### Trait versus enum

- Use a closed `VolModelKind` enum in TOML/artifact metadata.
- Construct one `Arc<dyn VolatilityModel>` at the composition root and share `&dyn VolatilityModel` downstream.
- Keep closed implementation variants private or use an enum internally if benchmarks prove dynamic dispatch material.
- Do not allocate a new `Box` per leg as the current pricer does for its provider.
- Do not introduce a trait for term structure with one variant, an `InvalidClosePolicy` duplicating `FillPolicy`, or a stateful `OptionValuator` where a pure function is sufficient.

## 4. Clean-design assessment of the proposal

| Rule                               | Assessment                          | Reason                                                                                                                                           |
| ---------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| R1 One owner per concept           | **No in current plan**              | Separate call/put pricing and merged OTM selection are proposed as parallel semantics; forward/rate/time conventions still have multiple owners. |
| R2 Replacing means removing        | **Needs explicit completion gate**  | The unified contract must remove old public query paths, not only wrap them.                                                                     |
| R3 Entry points parse/call/print   | **Yes with recommended split**      | Calibration and artifact loading live in libraries/adapters; CLI only orchestrates jobs.                                                         |
| R4 Dependencies point inward       | **Yes with recommended split**      | Pure models contain no vendor/storage/repository types; composition injects artifacts.                                                           |
| R5 Invalid values cannot be built  | **No in current code/plan**         | `IVSurface::new`, `SVIParams::new`, and proposed query bundles need checked constructors and explicit units.                                     |
| R6 Failures stay visible           | **No in current code/plan**         | `SVIParams::iv` returns zero, sparse extrapolation is silent, and `Option` collapses distinct failures.                                          |
| R7 Everything offered works        | **No until consumers migrate**      | SVI and model settings currently affect only subsets of consumers.                                                                               |
| R8 Implementations interchangeable | **Needs shared suite**              | Sticky dynamics and smile models need the same domain/error/support contract tests.                                                              |
| R9 New case cannot be half added   | **Needs closed config + guards**    | Exhaustive model-kind construction and shared consumer tests should catch a model that pricing supports but selection/hedging does not.          |
| R10 One reason to change           | **Yes with recommended modules**    | Data, calibration, model evaluation, fill policy, and valuation each have one job.                                                               |
| R11 Nothing without a caller       | **No in current plan**              | Several proposed diagnostics/axis abstractions have no named consumer; add them only with use.                                                   |
| R12 Machine-checked rules          | **Needs characterization + guards** | Current reference runs do not cover all affected paths, and no no-runtime-inversion guard exists.                                                |
