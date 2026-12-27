# cs-domain: domain model design review

> **Review author (model): claude-sonnet-5-6 (Anthropic), via Hermes Agent** · 2026-12-26 · commit 3486ffb · full-codebase review

## Contents

1. [Two-minute summary](#two-minute-summary)
2. [Where to find X](#where-to-find-x)
3. [Module map](#module-map)
4. [Model diagrams](#model-diagrams)
5. [Flows and states](#flows-and-states)
6. [Intent vs code](#intent-vs-code)
7. [Findings](#findings)
8. [Strengths](#strengths)
9. [Suggested order of work](#suggested-order-of-work)
10. [Scope and method](#scope-and-method)

## Two-minute summary

> **Verdict.** The crate has good local rules (age-bounded market data, explicit capital bases, validated wing specs, pluggable delta and cost models). Its core model is weak: completed trades are nine parallel flat records, and the older per-strategy family lives beside a newer generic `StructuredTrade`.
>
> *Current state (2026-12-27):* Vendor-boundary S01 replaced `finq_core::OptionType` with `cs_domain::value_objects::CallPut`, and S05 + follow-up removed both `config/data_source.rs` and `config/earnings_source.rs` from `cs-domain` (see `DOM-11`). All other findings remain as audited.
>
> **Fix first**
> 1. Campaign and rolling trades are built from hard-coded parameters. A calendar can choose a short leg that expires before the planned exit (DOM-01).
> 2. Three different capital rules for short premium give three returns on capital (DOM-02).
> 3. Nine result structs with copied trait impls; four lack `HasAccounting` and `ToPnlRecord` (DOM-03).
> 4. Invariants are bypassable: public fields, and `Deserialize` on `Strike` (DOM-04).
> 5. `TradeStatistics` has no production caller, the CLI recomputes the same numbers, and two of its fields are wrong (DOM-05).
>
> **Size.** About 24.8k lines including tests. Findings: 3 High, 6 Medium, 7 Low.

## Where to find X

| Looking for | Location (under `cs-domain/src/`) |
|---|---|
| `EarningsEvent`, `OptionLeg`, legacy trade entities | `entities.rs:57`, `:91`, `:146`–`:1124` |
| Per-strategy result records | `entities/results.rs` |
| Generic trade and result | `entities/structured_trade.rs:212`, `entities/structured_result.rs:40` |
| Rolling result and summaries | `entities/rolling_result.rs` |
| `Strike`, `TimingConfig`, configs, market bars | `value_objects.rs` |
| Fill policy, price sources, pricing conditions | `value_objects/fill.rs`, `value_objects/pricing_conditions.rs` |
| `WingWidthSpec`, `StructureKind` | `value_objects/structure_spec.rs` |
| Trade traits | `trade/composite.rs:38`, `trade/rollable.rs:29`, `:67` |
| Trade factory port | `ports/trade_factory.rs:16` |
| Repository ports and as-of rules | `repositories.rs` |
| Accounting, capital, margin, BPR | `accounting/` |
| PnL record and statistics | `pnl/` |
| Trading costs | `trading_costs/` |
| Delta hedging | `hedging.rs` (a single file, not a module) |
| Calendar, earnings timing | `timing/`, `trading_period/` |
| Campaigns and sessions | `campaign/` |
| Expiration, roll, rules | `expiration/`, `roll/`, `rules/` |
| Sizing and portfolio research contracts | `investment/` |
| Test builders | `testing.rs` |

There is one `entities` module: `entities.rs` with submodules under `entities/`. It is not a duplicate module. There is no `infrastructure` module; adapters live in `cs-data`.

## Module map

```mermaid
flowchart TB
  subgraph kernel["Shared kernel"]
    VO[value_objects]
    DT[datetime]
    CAL[timing::TradingCalendar]
  end
  subgraph model["Trade model"]
    ENT[entities]
    TR[trade traits]
    SS[strike_selection]
    STR[strategy]
  end
  subgraph sched["Scheduling"]
    CAMP[campaign]
    TP[trading_period]
    TIM[timing]
    EXP[expiration]
    ROLL[roll]
    RUL[rules]
  end
  subgraph money["Money"]
    ACC[accounting]
    PNL[pnl]
    COST[trading_costs]
    POS[position]
    HED[hedging]
    INV[investment]
  end
  subgraph edge["Ports and config"]
    REPO[repositories]
    PORT[ports]
    CFG["config (paths, env vars)"]
  end
  ENT --> VO
  ENT --> TR
  ENT --> ACC
  ENT --> HED
  ENT --> POS
  ENT --> COST
  TR --> ENT
  TR --> PORT
  TR --> HED
  PORT --> ENT
  CAMP --> TP
  CAMP --> ROLL
  CAMP --> EXP
  CAMP --> SS
  ACC --> HED
  ACC --> PNL
  PNL --> ACC
  PNL --> ENT
  COST --> ENT
  REPO --> ENT
  REPO --> CAL
```

Cycles inside the crate: `entities ↔ trade`, `trade ↔ ports ↔ entities`, `accounting ↔ pnl`, `entities ↔ trading_costs`. Rust allows them, but none of these modules can be split out alone.

## Model diagrams

### Legs and trade entities

```mermaid
classDiagram
  class EarningsEvent {
    +String symbol
    +NaiveDate earnings_date
    +EarningsTime earnings_time
    +Option~String~ company_name
    +Option~Decimal~ eps_forecast
    +Option~u64~ market_cap
  }
  class OptionLeg {
    +String symbol
    +Strike strike
    +NaiveDate expiration
    +OptionType option_type
    +occ_ticker() String
  }
  class CompositeTrade {
    <<trait>>
    +legs() Vec
    +symbol() str
    +leg_count() usize
  }
  class CalendarSpread {
    +OptionLeg short_leg
    +OptionLeg long_leg
  }
  class LongStraddle {
    +OptionLeg call_leg
    +OptionLeg put_leg
  }
  class ShortStraddle {
    +OptionLeg call_leg
    +OptionLeg put_leg
  }
  class IronButterfly {
    +OptionLeg short_call
    +OptionLeg short_put
    +OptionLeg long_call
    +OptionLeg long_put
  }
  class LongIronButterfly {
    +OptionLeg center_call
    +OptionLeg center_put
    +OptionLeg upper_call
    +OptionLeg lower_put
  }
  class Butterfly {
    +OptionLeg short_call
    +OptionLeg short_put
    +OptionLeg long_upper_call
    +OptionLeg long_lower_put
  }
  class StructuredTrade {
    +String vehicle_id
    +StructureKind structure_kind
    +TradeDirection direction
    +OptionType option_type
    +Vec legs
    +Option~Decimal~ wing_width_abs
    +bool is_asymmetric_wings
  }
  CompositeTrade <|.. CalendarSpread
  CompositeTrade <|.. LongStraddle
  CompositeTrade <|.. ShortStraddle
  CompositeTrade <|.. IronButterfly
  CompositeTrade <|.. LongIronButterfly
  CompositeTrade <|.. Butterfly
  CompositeTrade <|.. StructuredTrade
  CalendarSpread *-- "2" OptionLeg
  StructuredTrade *-- "1..*" OptionLeg
```

Also implemented: `CalendarStraddle`, `Strangle`, `Condor`, `IronCondor` (`entities.rs:678`–`:1122`), `VerticalSpread` and `StandardButterfly` (`entities/structured_trade.rs:17`, `:86`).

### Results and result traits

```mermaid
classDiagram
  class TradeResult {
    <<trait>>
    +pnl() Decimal
    +entry_cost() Decimal
    +exit_value() Decimal
    +spot_at_entry() f64
    +net_delta() Option
    +entry_iv() Option~CompositeIV~
    +hedge_position() Option
    +apply_hedge_results()
  }
  class HasAccounting {
    <<trait>>
    +capital_required() CapitalRequirement
    +try_capital_required() Option
    +realized_pnl() Decimal
    +to_accounting() TradeAccounting
  }
  class ToPnlRecord {
    <<trait>>
    +to_pnl_record(basis, margin_rate) Result
  }
  class ApplyCosts {
    <<trait>>
    +apply_costs(TradingCost)
  }
  class StraddleResult {
    +Decimal entry_debit
    +Decimal exit_credit
    +Decimal pnl
    +f64 spot_at_entry
    +Option~HedgePosition~ hedge_position
    +Option~CostSummary~ cost_summary
  }
  class CalendarSpreadResult {
    +Decimal entry_cost
    +Decimal exit_value
    +Decimal pnl
    +Decimal pnl_per_contract
  }
  class IronButterflyResult {
    +Decimal entry_credit
    +Decimal exit_cost
    +Decimal max_loss
    +IronButterflyDirection direction
  }
  class StrangleResult {
    +Decimal entry_debit
    +Decimal exit_credit
  }
  class StructuredTradeResult {
    +StructureKind structure_kind
    +TradeDirection direction
    +Decimal entry_net_cost
    +Decimal exit_net_cost
    +Decimal gross_pnl
    +Decimal pnl
    +Vec~LegExecutionRecord~ legs
  }
  TradeResult <|.. StraddleResult
  TradeResult <|.. CalendarSpreadResult
  TradeResult <|.. IronButterflyResult
  TradeResult <|.. StrangleResult
  TradeResult <|.. StructuredTradeResult
  HasAccounting <|.. StraddleResult
  HasAccounting <|.. CalendarSpreadResult
  HasAccounting <|.. IronButterflyResult
  HasAccounting <|.. StructuredTradeResult
  ToPnlRecord <|.. StraddleResult
  ToPnlRecord <|.. CalendarSpreadResult
  ToPnlRecord <|.. IronButterflyResult
  ToPnlRecord <|.. StructuredTradeResult
  ApplyCosts <|.. StraddleResult
  ApplyCosts <|.. CalendarSpreadResult
  ApplyCosts <|.. IronButterflyResult
  ApplyCosts <|.. StrangleResult
  ApplyCosts <|.. StructuredTradeResult
```

`CalendarStraddleResult` implements all four. `ButterflyResult`, `CondorResult` and `IronCondorResult` match `StrangleResult`: `TradeResult`, `HasTradingCost`, `ApplyCosts` only.

### Value objects and configuration

```mermaid
classDiagram
  class Strike {
    -Decimal 0
    +new(Decimal) Result
    +value() Decimal
  }
  class SpotPrice {
    +Decimal value
    +DateTime timestamp
  }
  class OptionBar {
    +f64 strike
    +NaiveDate expiration
    +CallPut option_type
    +Option~f64~ close
    +Option~DateTime~ timestamp
  }
  class EquityBar {
    +f64 close
    +DateTime timestamp
  }
  class TimingConfig {
    +u32 entry_hour
    +u32 entry_minute
    +u32 exit_hour
    +u32 exit_minute
  }
  class MultiLegStrategyConfig {
    +MultiLegStrategyType strategy_type
    +CenterConfig center
    +SymmetricWingConfig wings
    +TradeDirection direction
  }
  class WingWidthSpec {
    <<enum>>
    Absolute
    PctOfSpot
    TargetDelta
  }
  class TradingPeriodSpec {
    <<enum>>
    PreEarnings
    PostEarnings
    CrossEarnings
    FixedDates
    HoldingPeriod
  }
  class RollPolicy {
    <<enum>>
    None
    Weekly
    Monthly
    TradingDays
    OnExpiration
    DteThreshold
    TimeInterval
  }
  class ExpirationPolicy {
    <<enum>>
    FirstAfter
    PreferWeekly
    PreferMonthly
    TargetDte
    Calendar
  }
  RollPolicy --> ExpirationPolicy
```

### Money model

```mermaid
classDiagram
  class TradeAccounting {
    +CapitalRequirement capital_required
    +Decimal entry_cash_flow
    +Decimal exit_cash_flow
    +Decimal transaction_costs
    +Option~Decimal~ hedge_pnl
    +Decimal realized_pnl
    +f64 return_on_capital
    +Option~Decimal~ max_loss
  }
  class CapitalRequirement {
    +Decimal initial_requirement
    +Decimal maintenance_requirement
    +CapitalCalculationMethod calculation_method
    +CapitalBreakdown breakdown
  }
  class TradePnlRecord {
    +Decimal option_premium
    +Decimal option_pnl
    +Decimal hedge_pnl
    +Decimal hedge_costs
    +Decimal peak_capital
    +i64 duration_days
  }
  class CapitalSummary {
    +Decimal long_option_premium
    +Decimal short_option_margin
    +Decimal total_capital_required
    +f64 return_on_capital
  }
  class MarginEngine {
    <<trait>>
    +compute_snapshot(BprInputs, MarginConfig) BprSnapshot
  }
  class OptionMarginEngine {
    <<trait>>
  }
  class StockMarginEngine {
    <<trait>>
  }
  class TradingCostCalculator {
    <<trait>>
    +entry_cost(TradingContext) TradingCost
    +exit_cost(TradingContext) TradingCost
  }
  class DeltaProvider {
    <<trait>>
    +compute_delta(spot, timestamp) Result
    +compute_gamma(spot, timestamp) Option
  }
  class HedgePosition {
    +i32 cumulative_shares
    +Vec~HedgeAction~ hedges
    +Decimal total_cost
    +i32 peak_long_shares
    +f64 peak_long_spot
    +i32 peak_short_shares
    +f64 peak_short_spot
  }
  TradeAccounting *-- CapitalRequirement
  MarginEngine <|.. CompositeMarginEngine
  CompositeMarginEngine o-- OptionMarginEngine
  CompositeMarginEngine o-- StockMarginEngine
  GenericHedgeState o-- DeltaProvider
  GenericHedgeState *-- HedgePosition
```

### Ports and campaign

```mermaid
classDiagram
  class RollableTrade {
    <<trait>>
    +create(factory, symbol, dt, min_expiration) Result
    +expiration() NaiveDate
    +strike() Decimal
  }
  class TradeFactory {
    <<trait>>
    +create_atm_straddle()
    +create_calendar_spread()
    +create_iron_butterfly()
    +create_iron_butterfly_advanced()
    +create_strangle()
    +create_butterfly()
    +create_condor()
    +create_iron_condor()
    +available_expirations()
  }
  class OptionsDataRepository {
    <<trait>>
    +get_option_bars()
    +get_option_minute_bars()
    +get_option_bars_at_time()
    +get_option_bars_at_time_within()
    +get_option_bars_at_or_after_time()
    +get_available_expirations()
    +get_available_strikes()
  }
  class EquityDataRepository {
    <<trait>>
    +get_spot_price()
    +get_bars()
    +get_daily_closes()
  }
  class EarningsRepository {
    <<trait>>
    +load_earnings()
  }
  class TradingCampaign {
    +String symbol
    +OptionStrategy strategy
    +NaiveDate start_date
    +NaiveDate end_date
    +PeriodPolicy period_policy
    +ExpirationPolicy expiration_policy
    +Option iron_butterfly_config
    +Option multi_leg_strategy_config
    +TradeDirection trade_direction
    +TimingConfig timing
  }
  class TradingSession {
    +String symbol
    +OptionStrategy strategy
    +DateTime entry_datetime
    +DateTime exit_datetime
    +SessionAction action
    +SessionContext context
  }
  RollableTrade ..> TradeFactory
  TradingCampaign ..> TradingSession : generates
```

## Flows and states

### Campaign session

```mermaid
sequenceDiagram
  participant U as CampaignUseCase (cs-backtest)
  participant C as TradingCampaign
  participant X as SessionExecutor
  participant T as RollableTrade::create
  participant F as TradeFactory
  participant R as Result
  U->>C: generate_sessions(earnings)
  C-->>U: TradingSession list
  U->>X: execute(session)
  X->>T: create(factory, symbol, entry, exit_date)
  Note over T: calendar ignores exit_date, DTE 0..45 and Call are fixed
  T->>F: create_calendar_spread(...)
  F-->>T: CalendarSpread
  X->>R: settle, then apply_costs
  X->>R: apply_hedge_results (hedged runs)
```

### Result record mutation order

This order is a convention between crates. The types do not enforce it.

```mermaid
stateDiagram-v2
  [*] --> Gross: settlement builds the result
  Gross --> Net: apply_costs
  Net --> Hedged: apply_hedge_results
  Gross --> Hedged: hedge first (only StructuredTradeResult recomputes the total)
  Hedged --> Accounted: try_to_accounting / to_pnl_record
  Net --> Accounted
  Accounted --> [*]
```

## Intent vs code

| Document | Says | Code | Status |
|---|---|---|---|
| ADR-0001 | Contexts with enforced boundaries; `pub use *` across contexts removed | `lib.rs:46-71` still globs `entities`, `value_objects`, `hedging`, `repositories`, `timing`; module cycles above | Partial |
| ADR-0001 | Adapters leave `cs-domain` | No `infrastructure/`; `scripts/check_public_api.sh:4` still mentions it | Done, stale comment |
| ADR-0003 | CLI parsing stays out | `value_objects.rs:848-861` `from_cli_arg`, no caller outside the crate | Not met |
| ADR-0004 | No `Polars` variant, domain-named methods, no forward-minutes parameter | `repositories.rs:18-19`, `:115-167` unchanged | Not met |
| ADR-0005 | Builders for tests | `testing.rs` has both builders | Done; vocabulary doc and checklist still say "does not exist" |
| ADR-0008 | Selectable hedge capital basis | `HedgeCapitalBasis`, `pnl/convert.rs:33-44` | Done for hedge; rolling path differs (DOM-02) |
| ADR-0011 | No default for `within` | `repositories.rs:148-153` | Done |
| Vocabulary | `TradingCampaign` in `campaign/campaign.rs`, nine fields | `campaign/trading_campaign.rs:33`, ten fields (`timing`) | Stale |

## Findings

Effort: S = under a day, M = a few days, L = more than a week.

### High

#### DOM-01: Campaign and rolling construction drops intent and uses hard-coded parameters
- **Evidence:** `RollableTrade::create` takes only factory, symbol, time and `min_expiration` (`trade/rollable.rs:40-45`). The calendar impl ignores `_min_expiration` and fixes short DTE 0–45, long ≥45 and Call (`entities/rollable_impls.rs:133-150`). `select_expirations` takes the first expiry in range (`strike_selection/mod.rs:262-268`), so an expiry today qualifies. Iron butterfly fixes a $10 wing (`rollable_impls.rs:280-286`); strangle and butterfly fix 25-delta short (`:493`, `:529`). Sessions pass `session.exit_date()` (`cs-backtest/src/campaign/session_executor.rs:412-416`) and the calendar impl discards it. The rolling loop uses the same `create` (`trade_executor.rs:208-215`), so `trade_direction` and wing config never reach it.
- **Impact:** a campaign calendar can hold a short leg that expires before the planned exit. I found no later guard in `session_executor.rs` or `settlement/entry_checks.rs`. I did not reproduce it with a run.
- **Principle:** explicit dependencies; an entity should not invent policy; LSP (one signature, different meaning of `min_expiration` per type).
- **Recommendation:** pass a `TradeSpec` (selection criteria, wing spec, direction, planned exit) to a builder service and remove `create` from the entity trait. Reject any leg expiring before exit. Add a test with a same-day expiry in the chain.
- **Effort:** M

#### DOM-02: Three capital rules for short premium
- **Evidence:** `HasAccounting` uses margin formulas (`entities/accounting_impls.rs:111-127`, `:30-43`). `CapitalRequirement::for_premium_basis` uses the premium (`accounting/capital.rs:146-168`; no caller found). `RollingResult` uses 3× the credit (`entities/rolling_result.rs:219-227`), adds `max(long hedge, short margin)` across rolls (`:250`), and reports return in percent (`:258`) while `TradeAccounting::return_on_capital` is a fraction (`accounting/trade_accounting.rs:88`).
- **Impact:** the same short straddle gets a different return in a campaign than in a backtest.
- **Principle:** one source of truth.
- **Recommendation:** have `RollPeriod` carry the `CapitalRequirement` from `HasAccounting`, delete the 3× rule and `for_premium_basis`, and use one `Ratio` type for returns. Record before/after numbers, as ADR-0008 did.
- **Effort:** M

#### DOM-03: Nine parallel result records with copied behaviour
- **Evidence:** eight structs in `entities/results.rs` plus `StructuredTradeResult` (`structured_result.rs:40-145`, about 80 public fields). Hedge, cost and IV blocks repeat (`results.rs:559-572` and others). `apply_hedge_results` is copied per type (`rollable_impls.rs:111-122`, `:250-261`, `:374-385`, `:464-475`; `results.rs:626-637`). `cost_impls.rs:15-220` repeats the same bodies. `HasAccounting` and `ToPnlRecord` exist for five of nine; Strangle, Butterfly, Condor and IronCondor have neither. `ApplyCosts` for `StructuredTradeResult` recomputes `total_pnl_with_hedge` and is idempotent (`cost_impls.rs:227-250`); the other eight are not.
- **Principle:** OCP, DRY, LSP; anemic model.
- **Recommendation:** make `StructuredTradeResult` the only record, split into `Identity`, `Execution`, `Greeks`, `Costs`, `Hedge`, `Marks` value objects with methods. Turn legacy results into output DTOs or delete them as campaign executors move to `StructuredTrade`.
- **Effort:** L

### Medium

#### DOM-04: Invariants can be bypassed
- **Evidence:** `Strike` derives `Deserialize` over a private `Decimal` (`value_objects.rs:32-33`), so zero or negative strikes load. All trade entities have public fields next to validating `new` (`entities.rs:146-149`, `:196-201`, `:285-295`). `TimingConfig` has public fields and `entry_time()` unwraps unless the caller remembered `validate()` (`value_objects.rs:88-109`). `StructuredTrade::new` reports "no legs" as `InvalidOptionType` and checks symbols only (`structured_trade.rs:232-244`).
- **Principle:** make illegal states unrepresentable.
- **Recommendation:** `#[serde(try_from = "Decimal")]` for `Strike`; `TimingConfig` holding two `NaiveTime`; private fields with getters; per-`StructureKind` leg validation.
- **Effort:** M

#### DOM-05: `TradeStatistics` is unused in production and partly wrong
- **Evidence:** the only callers of `BacktestResult::accounting_statistics` are tests (`cs-backtest/src/engine/matrix.rs:780`); it is defined at `backtest_use_case.rs:347`. The CLI computes its own basis statistics (`cs-cli/src/output/backtest.rs:720-760`). `total_option_pnl = realized - hedge_pnl` (`accounting/statistics.rs:116-119`), but hedged `realized_pnl` is net of hedge costs (`cs-backtest/src/engine/runner.rs:535`), so option P&L absorbs them. `total_transaction_costs` is always zero on this path: `from_cashflows` sets zero (`trade_accounting.rs:212`) and only a test calls `with_transaction_costs`. For BPR bases, `return_basis_value` returns `None` (`trade_accounting.rs:278`), so those statistics would be empty.
- **Principle:** single source of truth; YAGNI.
- **Recommendation:** delete `TradeStatistics` and its builder, or make it the only implementation the CLI uses and carry option, hedge and cost amounts separately.
- **Effort:** M

#### DOM-06: Money and quantity types are mixed; units live in comments
- **Evidence:** bars use `f64` strike and price (`value_objects.rs:1160-1183`), legs use `Strike(Decimal)`, hedges use `f64` spot with `Decimal` cost (`hedging.rs:37-44`), margin rate is `f64` (`hedging.rs:438`) while stock margin rates are `Decimal` (`accounting/bpr/mod.rs:145-151`). Failed conversions become 0: `From<Strike> for f64` (`value_objects.rs:48-52`), `occ_ticker` (`entities.rs:122-128`), return computations (`trade_accounting.rs:113`, `:151`, `:173`). Per-share and ×100 amounts are both `Decimal`: results store ×100 (`cs-position/src/settlement/iron_butterfly_impl.rs:178`), legs and `OptionLegInput.mark_premium` are per share (`bpr/mod.rs:24`), and accounting divides back (`accounting_impls.rs:119`).
- **Principle:** avoid primitive obsession.
- **Recommendation:** `PerShare` and `PerContract` newtypes first (cheap, catches ×100 errors), then `Shares`, `Ratio`, `Symbol`. Keep `f64` for Greeks and IV. Return `None` rather than 0.
- **Effort:** L (incremental)

#### DOM-07: Traits are wide or misplaced
- **Evidence:** `TradeFactory` has one method per structure, nine in all (`ports/trade_factory.rs:16-198`), so a new structure edits the port and every implementation (OCP, ISP). `TradeResult` mixes read accessors with mutation (`trade/rollable.rs:67-149`). `RollableTrade` makes entities depend on a port and on async (`rollable_impls.rs:15-29`). `CompositeTrade: Sized` (`composite.rs:38`) rules out `dyn`. `OptionsDataRepository` has seven methods mixing chain snapshots and discovery (`repositories.rs:113-181`). `TradeTiming` is implemented three times, but `cs-strategy` dispatches through an enum (`cs-strategy/src/timing.rs:13`, `:74-78`) and no code outside `cs-domain` names the trait.
- **Recommendation:** `build(&TradeSpec) -> StructuredTrade` replaces the per-structure methods; split `OptionChainSource` from `ContractDiscovery`; drop `TradeTiming` or use it.
- **Effort:** M

#### DOM-08: `hedging.rs`, `entities.rs` and `value_objects.rs` are god files
- **Evidence:** `entities.rs` (1763 lines): ten-plus trade types with repeated validation and accessors. `value_objects.rs` (1477): market bars, ATM IV study config, earnings analysis statistics (`:643-718`), wing and strategy configs, CLI parsing. `hedging.rs` (1463): state machine, P&L, RV maths, snapshot and attribution config. `HedgeState` (`hedging.rs:547-683`) is superseded by `GenericHedgeState` (`:702`) and nothing constructs it.
- **Principle:** SRP.
- **Recommendation:** delete `HedgeState`; split into `hedging/{config,position,state,metrics}.rs`, `entities/{legs,calendar,straddle,butterfly,condor}.rs`, `value_objects/{price,market_data,earnings,wings}.rs`. Re-exports keep callers unchanged.
- **Effort:** M

#### DOM-09: One concept, several types
- **Evidence:** strategy identity: `OptionStrategy` (`strike_selection/mod.rs:231`), `StructureKind` (`structure_spec.rs:76`), `TradeStructure` (`strategy/types.rs:15`), `MultiLegStrategyType` (`value_objects.rs:995`), `SpreadType` (`:931`), `TradeType` (`trading_costs/context.rs:52`). Direction: `TradeDirection`, `StraddleDirection` (`entities.rs:207`), `IronButterflyDirection` (`:301`), `LegPosition`, `TradeSide`; plus type-encoded `LongStraddle`/`ShortStraddle`. `Butterfly` (`entities.rs:856-861`) has the same legs as `IronButterfly` (`:196-201`).
- **Principle:** ubiquitous language.
- **Recommendation:** keep `StructureKind` + `TradeDirection` + `LegPosition`; map the rest at edges; merge `Butterfly` into `IronButterfly`.
- **Effort:** M–L

### Low

#### DOM-10: Optional config fields make invalid campaigns representable
- **Evidence:** `multi_leg_strategy_config: Option` beside `strategy` (`campaign/trading_campaign.rs:38`, `:54`); the CLI campaign builder sets it to `None` (`cs-cli/src/config/campaign_builder.rs:101-102`) while accepting `strangle` (`:222`); the executor fails each session (`session_executor.rs:728-736`).
- **Recommendation:** put the config in the `OptionStrategy` variant, or validate when building the campaign.
- **Effort:** S

#### DOM-11: Infrastructure concerns in the domain
- **Status (2026-12-27):** **Partially resolved (S05 + follow-up).** Both `config/data_source.rs` (`DataSourceConfig`) and `config/earnings_source.rs` (`EarningsProvider`, `EarningsSourceConfig` — initially missed in `VEN-03` and caught after S05) have been moved out of `cs-domain` (and `cs-backtest`) into `cs-app`, guarded by `scripts/check_arch.sh`. `cs-domain/src/config/` now holds only `FilterCriteria`. `RepositoryError::{Io, Polars}` and `tracing` in `value_objects.rs` remain open.
- **Evidence:** env vars and home-directory paths (`config/data_source.rs:4-14`, `config/earnings_source.rs:46-56`); `std::io::Error` and `Polars` in `RepositoryError` (`repositories.rs:14-19`); `tracing` in a value object parser (`value_objects.rs:145`).
- **Recommendation:** move path defaults to `cs-cli`/`cs-data`; `RepositoryError::Storage(String)`.
- **Effort:** S

#### DOM-12: Unused or test-only code
- **Evidence (searched whole workspace):** `TradeOpportunity` (`entities.rs:1124`) has no user; `TradeStructure`/`FailedTrade`, `StraddleTrade`, `ClonableCostCalculator`, `EarningsSummaryStats` and `from_cli_arg` have none outside their definitions or re-exports; `SessionSchedule` is used only by tests inside the crate; `capital_from_debit` carries `#[allow(dead_code)]` (`has_accounting.rs:196-201`).
- **Recommendation:** delete; update the vocabulary doc, which names `TradeOpportunity` as current.
- **Effort:** S

#### DOM-13: Serde couples the model to output formats
- **Evidence:** results derive `Serialize`/`Deserialize` with per-field skip rules, so field renames change output files; `DeltaComputation` carries `_marker: ()` variants for serde (`hedging.rs:929-969`); `HedgeStrategy` has no `rename_all`, unlike neighbouring enums (`hedging.rs:375-394`).
- **Recommendation:** once DOM-03 lands, serialize output DTOs at the CLI boundary (ADR-0003). Turn `_marker` variants into unit variants.
- **Effort:** M

#### DOM-14: `TradeResult` sign convention is undocumented
- **Evidence:** the trait says "debit paid" and "credit received" (`rollable.rs:74-78`), while values are signed: iron butterfly returns `-entry_credit` and `-exit_cost` (`rollable_impls.rs:313-320`). The arithmetic is consistent (`exit - entry` = gross P&L) and `runner.rs:211-213` relies on it.
- **Recommendation:** document it on the trait as `StructuredTradeResult` does (`structured_result.rs:36-38`), and add a property test across implementations.
- **Effort:** S

#### DOM-15: `TradingCampaign` mixes scheduling with strategy configuration
- **Evidence:** ten public fields (`trading_campaign.rs:33-62`), copied into every `TradingSession` (`session.rs:33-40`). `PeriodPolicy::Continuous` hard-codes 2 and 3 day offsets (`trading_campaign.rs:108-109`).
- **Recommendation:** `TradingSession { window, context, spec: Arc<TradeSpec> }`; move the offsets into the policy.
- **Effort:** S–M

#### DOM-16: Fail-silent defaults in the model
- **Evidence:** `shares_to_hedge` returns 0 on a non-finite delta (`hedging.rs:487-489`; a `try_` variant exists); `HasAccounting::return_on_capital` returns 0.0 for missing capital (`has_accounting.rs:64-73`); `StructuredTradeResult::capital_required` returns a zero requirement (`accounting_impls.rs:197-200`); `CompositeTrade::symbol` returns `""` (`composite.rs:47`).
- **Recommendation:** keep only the fallible forms.
- **Effort:** S

**Panics.** A scan of non-test code found `unwrap`/`expect` mostly on constant dates and times. The one reachable from input I identified is `TimingConfig` (DOM-04). No `panic!`, `todo!` or `unimplemented!` showed up.

## Strengths

- Market-data rules are explicit, documented and tested: `session_spot_bar`, `last_prints_within` (`repositories.rs:53-223`).
- `get_option_bars_at_time_within` has no default, so a new adapter cannot silently inherit one (ADR-0011).
- `GenericHedgeState<P: DeltaProvider>` is a clean strategy pattern and rejects non-finite inputs (`hedging.rs:809-869`).
- `TradingCostCalculator` is small and open to new models; `CompositeCostCalculator` composes them.
- `OptionMarginEngine` / `StockMarginEngine` separation is good ISP (`accounting/bpr/mod.rs:199-238`).
- `WingWidthSpec` and `StructureKind` show the direction to follow: small, validated, documented.
- `StructuredTrade` / `StructuredTradeResult` is already the generic model DOM-03 needs.
- `try_capital_required` refuses to fall back to credit when capital is missing.
- `generate_sessions` returns an error instead of silently producing fewer sessions (`trading_campaign.rs:11-20`).
- Dependency direction between crates is checked by script (`scripts/check_dependencies.py`, per ADR-0012).

## Suggested order of work

1. DOM-01 (with a failing test first).
2. DOM-02 and DOM-05, which settle what "return" means.
3. S-effort deletions and fixes: DOM-12, `HedgeState`, DOM-10, DOM-14, DOM-16.
4. DOM-04.
5. `TradeSpec` (DOM-07, DOM-15), then collapse results (DOM-03, DOM-09).

## Scope and method

- Read the ADRs, both vocabulary documents and the main `cs-domain` sources. `investment/`, `rules/`, `timing/trading_calendar.rs`, `pnl/statistics.rs`, the individual cost models and most tests were only outlined, so findings do not cover their internals.
- Callers were checked with `rg` across the workspace, excluding `target/`.
- Static review only: nothing was built or run.
- Diagrams show selected fields and methods, not complete definitions.
