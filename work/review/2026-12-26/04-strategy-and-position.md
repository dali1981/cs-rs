# Design review 04: `cs-strategy` and `cs-position`

> **Review author (model): claude-sonnet-5-6 (Anthropic), via Hermes Agent** · 2026-12-26 · commit 3486ffb · full-codebase review

## Contents

1. [2-minute summary](#2-minute-summary)
2. [Scope and method](#scope-and-method)
3. [Where to find X](#where-to-find-x)
4. [Class diagrams](#class-diagrams)
5. [Sequence diagrams](#sequence-diagrams)
6. [Intent vs code](#intent-vs-code)
7. [Is signal / vehicle / position decoupling real?](#is-signal--vehicle--position-decoupling-real)
8. [Cost of adding a structure (OCP)](#cost-of-adding-a-structure-ocp)
9. [Findings](#findings)
10. [Strengths](#strengths)
11. [How to add a new structure](#how-to-add-a-new-structure)
12. [Suggested order of work](#suggested-order-of-work)

## 2-minute summary

> **Verdict.** The crate boundaries are real and enforced. The structure-blind path (`SignalSpec` × `VehicleSpec` → `StructuredTrade`) is a good design and carries `cs backtest` and `cs matrix`. It sits beside an older per-structure stack that the campaign path still uses, and the two disagree on units and rules.
>
> **Fix first**
> 1. `GammaDrift`/`GammaDollar` with any non-gamma delta mode never hedges, and the trade still counts as hedged (STR-01).
> 2. `cs matrix` compares vehicles that can sit on different expiries: the 7-DTE floor applies to straddles only (STR-02).
> 3. The campaign hedger passes per-contract Greeks where per-share is expected, a 100× error. It is latent: the CLI cannot turn it on (STR-03).
> 4. `entry_iv` / `entry_hv` attribution can never succeed (STR-04).
> 5. Two parallel structure stacks: 10 per-structure settlement impls beside the generic one (STR-05).
>
> **Decoupling:** signal ⟂ vehicle is real in types and in the matrix runner. It is weaker in composition: `SignalSpec.timing` is not read by the runner, and one `ExecutionConfig` chosen by `SpreadType` applies to every vehicle.

Severity: **Critical** = wrong published numbers on a default path. **High** = wrong numbers on a reachable or latent path, or a confounded research result. **Medium** = design debt with a concrete defect risk. **Low** = cleanup. No Critical finding was established.

## Scope and method

- Read: `cs-strategy` (vehicle, signal, strategy, market snapshot, rules, timing, surface features, selection), `cs-position` (settlement, hedging, attribution, margin, sizing), the `cs-backtest` call sites needed to trace them, the relevant `cs-domain` types, ADR-0012 and `SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md`.
- There is no `SPEC-axes*` file in `work/specs/`. ADR-0012 cites SPEC-AXES-001; I used the ADR as the statement of intent.
- Large files were read in part, not line by line (`structured_trade_impl.rs` tests, the legacy condor/butterfly impls, `bpr/mod.rs`, `daily_marks.rs`).
- Ran `python3 scripts/check_dependencies.py`: 56 passed, 0 failed.
- **No code was compiled or executed.** Behavioural findings come from reading the code. STR-01, -02, -03 and -04 each deserve a failing test before the fix.

## Where to find X

| You want | Look at |
|---|---|
| Vehicle IDs and parsing | `cs-strategy/src/vehicle.rs:38`, `:74` |
| Strike, wing and expiry selection | `cs-strategy/src/vehicle.rs:226` (`build_trade`), `:652` |
| Calendar / straddle selectors | `cs-strategy/src/selection/{mod,atm,delta}.rs` |
| Entry rules | `cs-strategy/src/rules/evaluator.rs` |
| Entry-time surface features | `cs-strategy/src/surface_features.rs` |
| Where timing is actually decided | `cs-backtest/src/config/mod.rs:648` (`timing_spec`) |
| `BacktestConfig` → signal + vehicle | `cs-backtest/src/config/compose.rs` |
| The production pipeline | `cs-backtest/src/engine/matrix.rs` (`execute_structured_vehicles`) |
| Generic settlement | `cs-position/src/settlement/structured_trade_impl.rs` |
| Legacy settlement (campaign) | `cs-position/src/settlement/*_impl.rs` |
| Delta-mode dispatch | `cs-position/src/hedging/engine.rs:99` |
| Rehedge trigger and hedge state | `cs-domain/src/hedging.rs:472`, `:702` |
| Rehedge timestamps | `cs-position/src/hedging/schedule.rs` |
| Attribution | `cs-position/src/attribution/` |
| Margin / BPR | `cs-position/src/margin/bpr.rs`, `cs-domain/src/accounting/bpr/mod.rs` |
| Sizing and unit risk | `cs-position/src/sizing/` |

## Class diagrams

### Signal × vehicle (production path)

```mermaid
classDiagram
    class SignalSpec {
        +String name
        +TimingStrategy timing
        +RuleEvaluator rules
    }
    class VehicleSpec {
        +String id
        +StructureKind kind
        +TradeDirection direction
        +OptionType option_type
        %% Note (2026-12-27): replaced with cs_domain::CallPut in vendor-boundary S01
        +WingWidthSpec wing_width
        +i32 min_straddle_dte
    }
    class ComposedStrategy {
        -SignalSpec signal
        -VehicleSpec vehicle
        -Option min_iv_ratio
    }
    class OptionsStrategy {
        <<trait>>
        +select_trade(ctx, selector)
        +validate_structure(trade, ctx)
        +check_entry_metrics(metrics)
    }
    class VehicleBuilder {
        +build_trade(spec, ctx, selector) StructuredTrade
    }
    class StrikeSelector {
        <<trait>>
        +select_calendar_spread()
        +select_long_straddle()
        +select_iron_butterfly()
        +select_multi_leg()
    }
    class StructuredTrade {
        +StructureKind structure_kind
        +Vec legs
    }
    class CompositeTrade {
        <<trait>>
        +legs()
    }
    OptionsStrategy <|.. ComposedStrategy
    ComposedStrategy *-- SignalSpec
    ComposedStrategy *-- VehicleSpec
    VehicleBuilder ..> VehicleSpec
    VehicleBuilder ..> StrikeSelector
    VehicleBuilder ..> StructuredTrade
    CompositeTrade <|.. StructuredTrade
    StrikeSelector <|.. ATMStrategy
    StrikeSelector <|.. DeltaStrategy
    StrikeSelector <|.. SymmetricMultiLegSelector
```

### Settlement and hedging

```mermaid
classDiagram
    class ExecutableTrade {
        <<trait>>
        +trade_type() TradeType
        +instance_trade_type() TradeType
        +validate_entry(pricing, config)
        +to_result(entry, exit, output, event)
        +to_failed_result(output, event, error)
    }
    ExecutableTrade <|.. StructuredTrade
    ExecutableTrade <|.. CalendarSpread
    ExecutableTrade <|.. CalendarStraddle
    ExecutableTrade <|.. LongStraddle
    ExecutableTrade <|.. ShortStraddle
    ExecutableTrade <|.. IronButterfly
    ExecutableTrade <|.. LongIronButterfly
    ExecutableTrade <|.. Strangle
    ExecutableTrade <|.. Butterfly
    ExecutableTrade <|.. Condor
    ExecutableTrade <|.. IronCondor

    class HedgingEngine {
        +simulate_hedge_path(trade, input, config, options, equity)
    }
    class GenericHedgeState {
        +update(timestamp, spot)
        +finalize(exit_spot, entry_iv, exit_iv)
    }
    class DeltaProvider {
        <<trait>>
        +compute_delta(spot, timestamp)
        +compute_gamma(spot, timestamp)
    }
    HedgingEngine ..> GenericHedgeState
    GenericHedgeState o-- DeltaProvider
    DeltaProvider <|.. GammaApproximationProvider
    DeltaProvider <|.. EntryVolatilityProvider
    DeltaProvider <|.. CurrentHVProvider
    DeltaProvider <|.. CurrentMarketIVProvider
    DeltaProvider <|.. HistoricalAverageIVProvider
```

## Sequence diagrams

### `cs backtest` / `cs matrix`

```mermaid
sequenceDiagram
    participant C as CLI
    participant U as BacktestUseCase
    participant S as SignalSpec
    participant T as TradeSimulator
    participant V as VehicleBuilder
    participant P as StructuredTradePricer
    participant H as HedgingEngine
    participant X as StructuredTrade settlement
    participant A as Attribution and BPR
    C->>U: signal and vehicles
    U->>U: load events, apply event rules, timing from TradingPeriodSpec
    loop each event
        U->>T: prepare()
        T-->>U: PreparedData (spot, surface, chain)
        U->>S: market rules, once per event
        loop each vehicle
            U->>V: build_trade(spec, ctx, selector)
            V-->>U: StructuredTrade legs
            U->>P: price entry
            U->>X: validate_structured_entry
            U->>S: trade rules
            U->>H: simulate_hedge_path, entry to exit
            H-->>U: HedgePosition
            U->>P: price exit
            U->>X: to_result
            X-->>U: StructuredTradeResult with leg attribution
            U->>U: apply trading costs
            U->>A: BPR timeline, daily attribution, daily marks
        end
    end
    U-->>C: results and dropped events
```

### `cs campaign` (legacy path)

```mermaid
sequenceDiagram
    participant E as SessionExecutor
    participant F as TradeFactory
    participant TE as TradeExecutor
    participant L as Legacy impl
    participant H as HedgingEngine
    E->>E: match OptionStrategy
    E->>F: create concrete structure
    F-->>E: Strangle, Condor and others
    E->>TE: execute(trade, event, times)
    TE->>L: price, then to_result (Greeks stored per contract)
    opt hedging set through the library API
        TE->>H: entry_delta = result.net_delta()
        Note over TE,H: per contract value into a per share input (STR-03)
    end
    TE-->>E: per structure Result
```

## Intent vs code

| Intent (ADR-0012 / SPEC) | Code | Status |
|---|---|---|
| `cs-strategy` depends only on domain and analytics | `cs-strategy/Cargo.toml`; dependency script | Met |
| `cs-position` does not know strategy or backtest | `Cargo.toml`, `lib.rs:4-5` | Met |
| `cs-strategy` owns `strategies/` | No such module (`lib.rs:6-13`) | ADR stale |
| Signal completely structure-blind (SPEC §5) | `signal.rs:8-13` | Met in the type; see STR-07 |
| Vehicles share one snapshot and rules | `matrix.rs` loop | Met; expiry rules differ (STR-02) |
| Campaign and single session share hedging | `trade_executor.rs:278` calls `HedgingEngine` | Met for the loop; inputs differ (STR-03) |
| `StructuredTrade` costs use `instance_trade_type()` | `matrix.rs:313` | Met |
| Entry-only surface features | `surface_features.rs:64` takes entry-time inputs | Met |

## Is signal / vehicle / position decoupling real?

| Seam | Answer | Evidence |
|---|---|---|
| Strategy crate ↛ pricing, position | **Yes** | manifest and 56-rule check |
| Signal type ↛ structure | **Yes** | `signal.rs` has no structure field |
| Same signal, many vehicles | **Yes** | `matrix.rs:203` |
| Timing owned by the signal | **No** | runner uses `tradable.entry_datetime()` (`matrix.rs:118`); timing comes from `TradingPeriodSpec` (STR-07) |
| Execution rules per vehicle | **No** | one `ExecutionConfig` from `config.spread` (STR-07) |
| Position mechanics ↛ concrete structure | **Partly** | hedging is generic over `CompositeTrade`; settlement, capital, arb, BPR and sizing branch on kind |

## Cost of adding a structure (OCP)

Traced for a new single-expiry `StructureKind` (for example an iron condor vehicle) on the production path.

| # | File | Change | Compiler catches a miss? |
|---|---|---|---|
| 1 | `cs-domain/src/value_objects/structure_spec.rs:76-101` | variant, `as_str`, `is_multi_expiry` | yes, exhaustive matches |
| 2 | `cs-domain/src/entities/structured_trade.rs:223-320` | leg validation, `center_strike`, `trade_type` | yes for matches |
| 3 | `cs-domain/src/trading_costs/context.rs:52-157` | only if a new `TradeType`; then cost models | partly |
| 4 | `cs-strategy/src/vehicle.rs:38-59` | `CANONICAL_VEHICLE_IDS` | **no** |
| 5 | `cs-strategy/src/vehicle.rs:81-208` | `parse` string arms | **no** |
| 6 | `cs-strategy/src/vehicle.rs:243-519` | `build_trade` arm | yes |
| 7 | `cs-position/src/settlement/structured_trade_impl.rs:57-167` | capital; ends in `_ => None` | **no** |
| 8 | same file `:169-232` | static-arb rules, if not payoff-generic | **no** |
| 9 | `cs-domain/src/accounting/bpr/mod.rs:254-300` | RegT recogniser; otherwise per-leg naked/long margin | **no** |
| 10 | `cs-domain/src/entities/accounting_impls.rs:201-214` | unbounded-short list (`matches!`) | **no** |
| 11 | `cs-cli/src/output/investment_io.rs:20-35` | kind string parser | **no** |
| 12 | `cs-cli/src/args/matrix.rs:109` | default vehicle list, if wanted | **no** |

To expose it through `cs backtest` as well, add: `SpreadType` (`config/mod.rs:270`), CLI `args/spread_type.rs`, `compose.rs` (two matches), `entry_checks.rs`, `MinEntryCost` (`cs-position/src/settlement/entry_checks.rs`), `timing_spec` (`config/mod.rs:676`).

To expose it through campaign, the legacy stack needs: a domain entity, a result struct with its trait impls, a pricer, a `*_impl.rs`, `TradeFactory` and `DefaultTradeFactory`, a `SessionExecutor::execute_*` method, `OptionStrategy`.

**Total:** about 8-12 files for a vehicle, roughly double if it must also reach all three front ends. Eight of the 12 vehicle steps fail silently.

## Findings

### STR-01 · High · Gamma-triggered hedging is a no-op with five of six delta modes

- **Evidence:** only `GammaApproximationProvider` overrides `compute_gamma` (`cs-position/src/hedging/delta_providers/gamma_approximation.rs:53`); the trait default returns `None` (`cs-domain/src/hedging.rs:539`). The state does `let gamma = self.last_gamma.unwrap_or(0.0)` (`hedging.rs:841`). `GammaDrift` and `GammaDollar` test `gamma.abs() * ... > threshold` (`hedging.rs:477-482`).
- **Effect:** `--hedge-strategy gamma` with `entry-iv`, `entry-hv`, `current-hv`, `current-iv` or `historical-iv` never trades, not even the entry hedge. It returns an empty `HedgePosition` and no error, so the result reports hedge P&L of zero as if hedged. I found no validation rejecting the pair in `cs-cli/src/config/app.rs:640-690`.
- **Principle:** LSP (providers are not substitutable under every trigger); fail loudly.
- **Recommendation:** make `compute_gamma` required and compute Black-Scholes gamma in `common.rs`; or reject the combination until then. Treat "gamma unavailable" as an error, not `0.0`.
- **Effort:** S (reject), M (implement).

### STR-02 · High · Matrix vehicles do not share expiry rules

- **Evidence:** `Straddle` applies `straddle_min_expiration(.., min_straddle_dte)` (`vehicle.rs:294-299`). `Strangle`, `Vertical`, `Butterfly` and `IronButterfly` use `select_single_expiry_and_center` (`vehicle.rs:652-674`), which reads only `min_short_dte` (default 3, `cs-domain/src/strike_selection/mod.rs:106`). The CLI help says the floor covers "straddle/strangle" (`cs-cli/src/args/matrix.rs:124`); strangle ignores it. The default floor is 7.
- **Effect:** with a 4-day and an 11-day expiry listed, the straddle takes 11 days and the iron butterfly 4. The SPEC's paired test (short straddle − short iron butterfly = wing cost) then measures term structure as well.
- **Also:** these four kinds ignore the injected `StrikeSelector`, so `--selection delta` has no effect on them.
- **Principle:** the shared-snapshot invariant should be enforced by construction.
- **Recommendation:** choose the single-expiry date once per event, from one rule, and pass it to every vehicle. Record a paired-test guard that asserts equal `front_expiry`.
- **Effort:** S.

### STR-03 · High (latent) · Campaign hedging passes per-contract Greeks as per-share

- **Evidence:** legacy impls store `net_delta * CONTRACT_MULTIPLIER` (`iron_butterfly_impl.rs:117`, `straddle_impl.rs:78`, `:302`, `calendar_straddle_impl.rs:103`, `strangle_impl.rs:120`). `TradeExecutor::apply_hedging` sends `result.net_delta()` as `entry_delta` (`cs-backtest/src/campaign/trade_executor.rs:286-287`). The contract is per share, and `try_shares_to_hedge` multiplies by 100 again (`cs-domain/src/hedging.rs:498`). `CalendarSpreadResult` returns per-share values (`rollable_impls.rs:205-218`), so units also differ between types.
- **Reach:** affects `GammaApproximation`, the default mode. `cs campaign` never calls `with_hedging` (`campaign_use_case.rs:131-142`), so the CLI is unaffected. Library users of `SessionExecutor::with_hedging` or `TradeExecutorFactory::with_hedging` are exposed.
- **Principle:** make units part of the type.
- **Recommendation:** take entry Greeks from `CompositePricing`, as `engine.rs:347-349` does, or introduce `PerShare` / `PerContract` newtypes.
- **Effort:** S (fix), M (newtypes).

### STR-04 · High · Entry-volatility attribution can never produce a result

- **Evidence:** `compute_position_attribution` never calls `set_entry_vol` (`attribution/mod.rs:70`, a TODO); no other caller exists. `EntryIV` and `EntryHV` snapshots then error (`snapshot_collector.rs:187-198`). The mode is selectable through `--attribution-vol-source` (`cs-cli/src/config/app.rs:390`).
- **Effect:** every trade logs a warning and has `position_attribution = None`. `HistoricalAverageIV` is likewise refused (`snapshot_collector.rs:207`).
- **Principle:** do not advertise unsupported options.
- **Recommendation:** pass entry IV/HV into attribution, or reject these sources at config validation.
- **Effort:** S.

### STR-05 · Medium · Two structure stacks and heavy duplication across `settlement/*_impl.rs`

- **Evidence:** ten legacy `ExecutableTrade` impls plus `structured_trade_impl.rs`. Each legacy file hand-writes a full success struct and a zero-filled failure struct, the max-IV loop, the min-cost check and P&L percent (compare `strangle_impl.rs` with `calendar_spread_impl.rs`). Drift is already visible:
  - failure mapping: `FailureReason::PricingError(..)` (`strangle_impl.rs:93`) against `FailureReason::from(&error)` (calendar, iron butterfly);
  - Greek units (STR-03);
  - leg order is positional (`pricing.legs[0]`, `[1]`, ...), documented only in comments.
- I found no production caller for `ShortStraddle`, `LongIronButterfly` or `CalendarStraddle` settlement in the campaign code (`session_executor.rs:361-367` refuses calendar straddle).
- **Principle:** DRY; one reason to change.
- **Recommendation:** make `DefaultTradeFactory` return `StructuredTrade`, move campaign onto `structured_trade_impl`, delete the legacy impls and result types. `Condor` and `IronCondor` first need `StructureKind` variants.
- **Effort:** L.

### STR-06 · Medium · Enum dispatch scattered over crates instead of one structure definition

- **Evidence:** the table above; a `_ => None` capital fallback (`structured_trade_impl.rs:165`); RegT margin re-derives the structure from leg shapes (`bpr/mod.rs:254-300`); static-arb logic is written twice (`structured_trade_impl.rs:169` and `sizing/unit_risk.rs:338`); `vehicle.rs` repeats 20 parse arms beside a separate ID list.
- **Principle:** OCP. A closed enum is reasonable for this set; the problem is matches far from the definition and silent defaults.
- **Recommendation:** keep the enum, not `dyn Trait`. Put a single table `(id, kind, direction, option_type)` behind both parse and the ID list. Move per-kind policy (capital rule, bounded risk, arb check, expiry class) onto `StructureKind` or one `StructurePolicy` module with exhaustive matches and no `_`.
- **Effort:** M.

### STR-07 · Medium · Signal and vehicle are still coupled at composition

- **Evidence:**
  - `SignalSpec.timing` is built (`compose.rs:111-171`, `commands/matrix.rs:225`) but the runner schedules from `TradingPeriodSpec` (`matrix.rs:118`); I found no `signal.timing` read in `cs-backtest/src`. `cs matrix` always builds `TimingStrategy::for_earnings`, whatever the real schedule.
  - `timing_spec` defaults depend on `SpreadType` (`config/mod.rs:676-682`), so the vehicle decides when to trade.
  - `build_execution_config` picks `min_entry_cost` and IV cap by `config.spread` (`compose.rs:213-226`). Matrix sets `spread: None` (`args/matrix.rs:228`), so unless a config file sets it, calendar thresholds apply to every vehicle.
- **Principle:** SRP; a single source of truth.
- **Recommendation:** have `SignalSpec` own `TradingPeriodSpec` and drop `TimingStrategy`; resolve entry checks from `trade.structure_kind` for each trade.
- **Effort:** M.

### STR-08 · Medium · `HedgingEngine` is a closed switch with hard-wired constants

- **Evidence:** provider construction is a `match` on `DeltaComputation` (`engine.rs:99-173`); `0.05` is written five times there, again in `attribution/mod.rs:64`, while strategy has its own `DEFAULT_RISK_FREE_RATE`. `RehedgeSchedule` hard-codes hourly checks (`schedule.rs`). Errors are `String`.
- `DeltaProvider` itself is a sound abstraction. Note that it lives in `cs-domain` with `async` methods while implementations live here.
- **Principle:** DIP, OCP.
- **Recommendation:** one `DeltaProviderFactory`, a `MarketContext { rate, pricing_model }` injected once, typed hedge errors.
- **Effort:** M.

### STR-09 · Medium · Hedging and margin logic is split and partly dead in `cs-domain`

- **Evidence:** `HedgeState` (`cs-domain/src/hedging.rs:559-690`) duplicates `GenericHedgeState` (`:702` on) including unwind cost; I found no construction of `HedgeState` outside its definition. Capital is computed in four places: `structured_trade_impl.rs:57`, `RegTOptionEngine` (`bpr/mod.rs:254`), `accounting_impls.rs`, and `compute_min_capital_floor` (`unit_risk.rs:191`). The strangle formula is re-implemented inline (`structured_trade_impl.rs:117-135`) beside `MarginCalculator::short_straddle_margin`.
- **Principle:** DRY; domain holds rules once.
- **Recommendation:** delete `HedgeState`; add `short_strangle_margin` to `MarginCalculator`; document which capital figure is authoritative for which report, or derive entry capital from the BPR engine.
- **Effort:** S (delete), M (consolidate).

### STR-10 · Medium · Legacy iron butterfly max loss uses only the call wing

- **Evidence:** `iron_butterfly_impl.rs:112-114`: width is `long_call - short_call`. The generic path uses the wider wing (`vehicle.rs:875-879`).
- **Effect:** on snapped or asymmetric strikes where the put wing is wider, campaign max loss and margin are understated.
- **Recommendation:** use the wider wing; better, retire this impl (STR-05).
- **Effort:** S.

### STR-11 · Medium · Hedging can proceed on partial Greeks

- **Evidence:** `CompositePricing` adds Greeks only for legs that have them (`cs-pricing/src/composite_pricer.rs:67-72`). The hedger reads `net_delta` / `net_gamma` directly (`engine.rs:347-349`). The result layer blanks Greeks when any leg lacks them (`structured_trade_impl.rs`, `all_have_finite_greeks`), but hedging has already run.
- **Effect:** `GammaApproximation` may hedge a multi-leg trade on a partial sum.
- **Recommendation:** make net Greeks `Option<f64>`, `None` unless every leg has them, and fail the hedge.
- **Effort:** S-M.

### STR-12 · Low · Vestigial abstractions

- `OptionsStrategy` has one implementation; `select_trade` and `validate_structure` are reached from `execute_trade_lifecycle` (`runner.rs:252`), for which I found no production caller. The matrix runner calls `VehicleBuilder` directly. `validate_structure` is not on that path.
- `StrikeSelector` is a wide trait whose defaults return `UnsupportedStrategy` (`selection/mod.rs:27-129`): ISP. Split into calendar, straddle and multi-leg selectors.
- `StructuredTrade::trade_type()` returns `IronButterfly` as a placeholder (`structured_trade_impl.rs:297-299`), so the trait's static method lies. Make it `&self`.
- `MarketSnapshot` and `PreparedData` are two names for one struct (`market_snapshot.rs:14`).
- **Effort:** S-M.

### Causality and look-ahead

No look-ahead leak was found in selection, rules or features.

- `StrategyContext` tightens expiries against the known exit time (`strategy.rs:44-48`); the schedule is known before entry.
- `HistoricalAverageIV` ends at the previous trading day (`historical_average_iv.rs`); current HV uses closes before the date; `current-iv` reads the minute snapshot at the check time.
- Sizing has a separate entry-only hygiene function that excludes exit information (`unit_risk.rs`, `entry_hygiene_flags_for_snapshot`), used by risk targeting and the portfolio allocator. `pure_signal.rs:62` uses the full function, which includes exit-derived flags; confirm that is intended there.
- Assumptions to keep visible: the default `FixedWindow` fill takes exit prints up to 30 minutes **after** `exit_time` (`engine.rs`, `get_option_bars_at_or_after_time(.., 30)`; see ADR-0010), and rehedges fill at the same spot that triggered them.

## Strengths

- Dependency direction is real and machine-checked.
- `VehicleSpec` is a small, serializable description; `build_trade` fails loudly on collapsed wings instead of clamping, with tests for it (`vehicle.rs:1004`).
- `StructuredTrade` as a signed leg multiset lets one pricer, one settlement and one hedger serve seven kinds, both directions.
- The matrix runner shares snapshot, market rules and density window per event, which is the right experimental design.
- Exact piecewise-linear terminal payoff drives max loss and arbitrage flags.
- `DeltaProvider` is a clean strategy pattern; hedge failures drop the trade instead of reporting it unhedged.
- Missing surface data stays `None` and never drops a trade.
- Comments record why past defects were fixed (RS-* IDs).

## How to add a new structure

For a vehicle (`cs backtest` / `cs matrix`). Do **not** add a new `*_impl.rs` or result type.

1. **Domain:** add the `StructureKind` variant (`structure_spec.rs`). Fix every non-exhaustive-match error it raises.
2. **Domain:** check `StructuredTrade::new` validation, `center_strike`, `trade_type` (`structured_trade.rs`). Add a `TradeType` only if costs differ.
3. **Strategy:** add IDs to `CANONICAL_VEHICLE_IDS` **and** `parse`; add the `build_trade` arm. Reuse `select_single_expiry_and_center` and the wing resolvers, and decide the expiry floor explicitly (STR-02).
4. **Position:** add the capital rule in `capital_required_per_contract` (do not fall into `_`); check `has_static_arb_violation`.
5. **Margin:** add a RegT recogniser in `bpr/mod.rs`, or confirm that per-leg margin is acceptable.
6. **Accounting:** update the unbounded-short list (`accounting_impls.rs:205`) if the risk is unbounded.
7. **CLI:** update `investment_io.rs` kind parsing and, if wanted, `DEFAULT_MATRIX_VEHICLES`.
8. **Tests:** leg strikes and signs, collapsed strikes, min-exit DTE (these iterate `CANONICAL_VEHICLE_IDS`), capital and max loss, one matrix run.
9. **Optional `cs backtest --spread`:** `SpreadType`, `spread_type.rs`, `compose.rs`, `MinEntryCost`, `timing_spec`.

## Suggested order of work

| Order | Item | Effort |
|---|---|---|
| 1 | STR-01: reject the pair, then implement gamma | S then M |
| 2 | STR-02: one expiry rule per event | S |
| 3 | STR-03 and STR-04 | S each |
| 4 | STR-07: per-trade entry checks, one timing source | M |
| 5 | STR-06, STR-08, STR-09: centralise policy and constants | M |
| 6 | STR-05: migrate campaign, delete legacy stack (closes STR-03, STR-10) | L |
