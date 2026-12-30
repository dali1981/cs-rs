# SPEC: Clean Architectural Axes, Pure Strategy Abstraction, and Library vs. Program Separation

- **Spec ID:** `SPEC-AXES-001`
- **Status:** Implemented (P6–P10)
- **Date:** 2026-11-28
- **Target Branch Base:** `refactor/cs-backtest` (post-P5, commit `3c7ac21`)
- **Executable Initiative:** [`work/archived/2026-11-28-01-axes-and-strategy-refactor/`](../archived/2026-11-28-01-axes-and-strategy-refactor/README.md) ([HTML Dashboard](../archived/2026-11-28-01-axes-and-strategy-refactor/index.html))
- **Diagnostic Evidence:** [`AUDIT-2026-11-28-axes-and-defects.md`](../archived/2026-11-28-01-axes-and-strategy-refactor/audits/AUDIT-2026-11-28-axes-and-defects.md)

---

## 1. Problem Statement

Phases P0–P5 established clean foundations at the bottom of the workspace (`cs-domain` purity, `cs-data` adapters, `cs-studies` extraction, `cs-pricing` extraction). However, reviewing the resulting middle and upper layers reveals five structural flaws:

1. **No pure Strategy axis:** Strategy logic is fragmented across `cs-domain` (unused `strategy::TradeStrategy`, `PositionSpec`, flat `entities.rs`), `cs-pricing` (`StrikeSelector`, `RuleEvaluator`), and `cs-backtest` (`TradeStrategy` trait + `strategies.rs` + `execution/*_impl.rs`). It is impossible to read "what are our options strategies?" without wading through `BacktestConfig`, `PricingModel`, `FillPolicy`, hedging, BPR, and simulation loops.
2. **PnL, hedging, costs, and attribution are trapped inside `cs-backtest`:** Computing PnL, running delta hedges, computing BPR timelines, and attributing Greeks are position/portfolio operations usable in *any* program (backtest, campaign, live monitor, notebook), not backtest-specific mechanics.
3. **Script-style `*helpers*` modules and dead code persist:** `greeks_helpers.rs` (6 of 7 functions unused; re-exported through `cs-backtest`), dead `hedging_executor.rs`, misnamed `backtest_use_case_helpers.rs` (which is `TradeSimulator`), `execution/helpers.rs`, `execution/cost_helpers.rs`, and an unused `polars` dependency in `cs-analytics`.
4. **Two competing execution engines in `cs-backtest`:** `engine/` (`BacktestUseCase` + `TradeStrategy`) and `campaign/` (`CampaignUseCase` + `SessionExecutor` + `TradeExecutor`) duplicate trade execution, hedging wiring, and attribution.
5. **Blurred Library vs. Program boundary:** `cs-backtest` behaves half like a library and half like a composition root (constructing strategies, pricers, selectors, and evaluators from a monolithic `BacktestConfig`), re-exports `cs-pricing` wholesale, and `cs-studies` mixes research computation with Parquet file output.

---

## 2. Design Principles (Normative Invariants)

1. **No "Helpers":** Every behavior belongs on a domain type, trait, or cohesive service class (`OptionLeg`, `CompositePricing`, `TradeSimulator`, `TradingCostCalculator`, `FailureReason`). Modules named `*_helpers.rs` or `helpers.rs` are forbidden.
2. **Pure Strategy Isolation:** A Strategy defines *only* trading intent (what structure to build, when to enter/exit, and what market/event signals qualify). It **must not** know about `PricingModel`, `FillPolicy`, `HedgeConfig`, `MarginConfig`, `TradingCostConfig`, `BacktestConfig`, or data repositories.
3. **Composable Position Mechanics:** Hedging, PnL settlement, trading costs, BPR, and Greek attribution are standalone library components that operate on positions/trades + market data ports—independent of the backtest runner loop.
4. **Thin Backtest Runner:** `cs-backtest` owns *only* the simulation harness: iterating sessions/events, preparing snapshots, asking an injected Strategy for a trade, valuing it via an injected Pricer, passing it through optional injected Position/Hedge/Accounting services, and aggregating run results.
5. **Explicit Library vs. Program Separation:**
   - **Libraries** expose composable types, traits, and stateless/injected engines with zero CLI/TOML/filesystem wiring.
   - **Programs** (`cs-cli` binary `cs`, research runners, `cs-python` bindings) act as composition roots: they parse config/args, pick concrete `cs-data` repos, instantiate and wire library components, execute, and format/persist output.
6. **Zero Re-Export Smuggling:** Crates must not re-export another sibling crate's entire API (no `pub use cs_pricing::{...}` facade in `cs-backtest/src/lib.rs`). Callers import each axis from its owning crate.
7. **Mechanically Enforced Boundaries:** Every crate dependency rule and banned-module/banned-import invariant is enforced in `scripts/check_dependencies.py` and `scripts/check_arch.sh`.

---

## 3. Target Workspace Architecture (Clean Axes)

```text
                       PROGRAMS (Composition Roots)
  ┌─────────────────────────────────────────────────────────────────────┐
  │  cs-cli (bin `cs`: args, TOML config, DI wiring, output/persistence)│
  │  cs-python (PyO3 bindings)   │   cs-studies (research pipelines)    │
  └──────────────┬───────────────┴──────────────────┬───────────────────┘
                 │ composes & injects               │
                 ▼                                  ▼
  ┌───────────────────────────┐        ┌────────────────────────────────┐
  │  cs-backtest (Runner)     │        │  cs-data (Storage Adapters)    │
  │  Event/session loop,      │        │  Finq, IB, Demo repos          │
  │  TradeSimulator,          │        │  implementing cs-domain ports  │
  │  RunContract aggregation  │        └───────────────┬────────────────┘
  └─┬─────────┬──────────┬────┘                        │
    │         │          │                             │
    ▼         ▼          ▼                             │
┌──────────┐ ┌──────────┐ ┌──────────────────────┐    │
│cs-strategy│ │cs-pricing│ │cs-position           │    │
│          │ │          │ │(Hedging & Post-Trade)│    │
│Pure      │ │Valuation │ │                      │    │
│strategies│ │only:     │ │Delta hedging engine, │    │
│timing,   │ │IV surface│ │delta providers,      │    │
│strike    │ │builder,  │ │PnL settlement,       │    │
│selection,│ │pricers,  │ │cost application,     │    │
│entry     │ │snapshots │ │BPR timeline,         │    │
│rules     │ │          │ │Greek attribution     │    │
└─────┬────┘ └────┬─────┘ └──────────┬───────────┘    │
      │           │                  │                │
      └───────────┼──────────┬───────┘                │
                  ▼          ▼                        ▼
           ┌─────────────┐  ┌─────────────────────────────┐
           │cs-analytics │  │cs-domain                    │
           │Pure math    │  │Pure vocabulary, structures, │
           │(NO polars!) │  │ports (traits), policies     │
           └─────────────┘  └─────────────────────────────┘
```

### Dependency Matrix (Normative)

| Crate | Allowed Internal Dependencies | Forbidden |
|---|---|---|
| `cs-domain` | *(none)* | All workspace crates, `polars`, `clap`, I/O |
| `cs-analytics` | *(none)* | All workspace crates, `polars`, `clap`, I/O |
| `cs-data` | `cs-domain` | `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-studies`, `cs-cli` |
| `cs-pricing` | `cs-domain`, `cs-analytics` | `cs-data`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-studies`, `cs-cli`, `polars` |
| `cs-strategy` | `cs-domain`, `cs-analytics`, `cs-pricing` *(snapshot/surface types only)* | `cs-data`, `cs-position`, `cs-backtest`, `cs-studies`, `cs-cli`, `polars` |
| `cs-position` | `cs-domain`, `cs-analytics`, `cs-pricing` | `cs-data`, `cs-strategy`, `cs-backtest`, `cs-studies`, `cs-cli`, `polars` |
| `cs-backtest` | `cs-domain`, `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position` | `cs-data`, `cs-studies`, `cs-cli`, `cs-python`, `polars` |
| `cs-studies` | `cs-domain`, `cs-analytics`, `cs-pricing` | `cs-data`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-cli` |
| `cs-cli` | All library crates (composition root) | — |
| `cs-python` | Library crates needed by Python API | `cs-cli` |

> **Note on `cs-strategy` → `cs-pricing`:** `cs-strategy` only reads `MarketSnapshot` (formerly `PreparedData`: spot + `IVSurface` + chain). If `MarketSnapshot` is lifted into `cs-analytics` or a thin shared snapshot type, `cs-strategy` can have **zero dependency on `cs-pricing`** as well (strictly `cs-domain` + `cs-analytics`). Phase P7 will evaluate lifting `MarketSnapshot` so `cs-strategy` depends *only* on `cs-domain` and `cs-analytics`—making Strategy completely blind to Pricing!

---

## 4. The Pure Strategy Abstraction (`cs-strategy`)

### 4.1 What a Strategy Owns (and Nothing Else)

A strategy answers exactly **three pure questions**:

1. **When** (`TimingSchedule`): Given an event/calendar, compute `(entry_time, exit_time)` and event lookahead window.
2. **Whether** (`EntrySignal` / `RuleEvaluator`): Given an event and a market snapshot (spot + `IVSurface`), decide whether to enter (`Pass` / `Reject(reason)`).
3. **What** (`OptionsStrategy::select_trade` + `validate_structure` + `check_entry_signal`): Given a market snapshot and expiration criteria, select the option legs (`CompositeTrade`) and check structural invariants (DTE range, wing width, traded-leg IV ratio).

### 4.2 Pure Trait Sketch

```rust
/// Context passed to a strategy to decide WHAT to trade.
/// Contains ONLY market facts and event metadata — no pricing model,
/// no fill policy, no hedge config, no backtest config, no repositories.
pub struct StrategyContext<'a> {
    pub event: &'a EarningsEvent,
    pub entry_time: DateTime<Utc>,
    pub spot: &'a SpotPrice,
    pub surface: &'a IVSurface,
    pub criteria: &'a ExpirationCriteria,
}

/// Pure options strategy definition.
/// Completely independent of pricing assumptions, fill policies, hedging,
/// transaction costs, margin/BPR, and backtest execution loops.
pub trait OptionsStrategy: Send + Sync {
    /// The concrete option structure produced (e.g., CalendarSpread, LongStraddle).
    type Trade: CompositeTrade + Clone + Send + Sync;

    /// Strategy identity (e.g. "calendar_spread", "long_straddle").
    fn name(&self) -> &'static str;

    /// WHEN: entry/exit schedule relative to events.
    fn timing(&self) -> &TimingStrategy;

    /// WHETHER: pre-trade event and market rules.
    fn rules(&self) -> &RuleEvaluator;

    /// WHAT: select strikes/expirations from spot + IV surface.
    fn select_trade(
        &self,
        ctx: &StrategyContext<'_>,
        selector: &dyn StrikeSelector,
    ) -> Result<Self::Trade, SelectionError>;

    /// Structural validation on the selected legs (e.g., max DTE for straddles).
    fn validate_structure(
        &self,
        _trade: &Self::Trade,
        _ctx: &StrategyContext<'_>,
    ) -> Result<(), StrategyRejection> {
        Ok(())
    }

    /// Optional post-pricing trade-level signal check (e.g., calendar traded-leg min_iv_ratio).
    fn check_entry_metrics(
        &self,
        _trade: &Self::Trade,
        _entry_metrics: &EntryMetrics,
    ) -> Result<(), StrategyRejection> {
        Ok(())
    }
}
```

### 4.3 All 7 Active Strategies Side-by-Side (Pure Form)

| Strategy | Structure (`Trade`) | Legs | Timing (`When`) | Selection (`What`) | Structural / Entry Checks (`Whether`) |
|---|---|---|---|---|---|
| `CalendarSpreadStrategy` | `CalendarSpread` | Short near + Long far (`Call` or `Put`) | `Earnings` (pre→post earnings) | ATM or Delta (`StrikeSelector`) | Market rules + optional `min_iv_ratio` on traded legs |
| `CalendarStraddleStrategy` | `CalendarStraddle` | Short near ATM straddle + Long far ATM straddle (4 legs) | `Earnings` | ATM | Market rules |
| `ShortIronButterflyStrategy` *(was `IronButterflyStrategy`)* | `IronButterfly` | Short ATM call/put + Long OTM call/put (`wing_width`) | `Earnings` | ATM center + wings | Market rules |
| `LongIronButterflyStrategy` | `LongIronButterfly` | Long ATM call/put + Short OTM call/put (`wing_width`) | `Earnings` | ATM center + wings | Market rules |
| `LongStraddleStrategy` | `LongStraddle` | Long ATM call + Long ATM put | `PreEarningsStraddle` (`entry_days` → `exit_days`) | ATM (`min_expiration = max(min_short_dte, min_straddle_dte)`) | Market rules + `dte <= max_short_dte` |
| `ShortStraddleStrategy` | `ShortStraddle` | Short ATM call + Short ATM put | `PreEarningsStraddle` (`entry_days` → `exit_days`) | ATM (`min_expiration = max(min_short_dte, min_straddle_dte)`) | Market rules + `dte <= max_short_dte` |
| `PostEarningsStraddleStrategy` | `LongStraddle` | Long ATM call + Long ATM put | `PostEarnings` (`+1d` → `+holding_days`) | ATM (`min_expiration = max(min_short_dte, min_straddle_dte)`) | Market rules + `dte <= max_short_dte` |

*(Additionally, `Strangle`, `Butterfly`, `Condor`, and `IronCondor` exist in `cs-domain` and `cs-pricing` and can plug into the exact same `OptionsStrategy` catalog without touching `cs-backtest`.)*

### 4.4 Reconciling Duplicate Strategy Types in `cs-domain`

- Remove the dead/unused `cs_domain::strategy::TradeStrategy` struct (which collides in name with the active trait and is never called).
- Reconcile `TradeStructureConfig`, `TradeStructure`, `PositionSpec`/`PositionStructure`, and `SpreadType` into a single canonical strategy descriptor vocabulary in `cs-domain`.

---

## 5. Position Mechanics (`cs-position`) — Hedging, Settlement, Costs, BPR & Attribution

Everything that happens to an *opened position* between entry and exit—or after close—moves out of `cs-backtest` into `cs-position`:

- **Hedging Engine:** `HedgingSimulator` + `DeltaProvider` implementations (`CurrentMarketIV`, `CurrentHV`, `EntryVolatility`, `GammaApproximation`, `HistoricalAverageIV`). Note: decouple `HedgingEngine::simulate_hedges(...)` from entry/exit trade pricing so hedging operates cleanly on any open `CompositeTrade` over `[entry_time, exit_time]`.
- **Delete Dead Code:** Remove uncalled `hedging_executor.rs::apply_hedging`.
- **PnL & Cost Settlement:** Move `CompositePricing::pnl_attribution(...)` and `TradingCostCalculator::apply_to(...)` onto real types (eliminating `execution/helpers.rs` and `execution/cost_helpers.rs`).
- **Post-Trade Analytics:** `BprTimelineBuilder`, `PositionAttributionCalculator` (`GreeksComputer`, `SnapshotCollector`), and `HedgingAnalytics` (`HedgingComparison`, `HedgingStats`).

Any program (CLI backtest, campaign runner, live risk tool, Python notebook) can now compute hedged PnL, BPR, or attribution directly without importing `cs-backtest`.

---

## 6. Eliminating All `*helpers*` Modules

| Current Module | Defect | Target Disposition |
|---|---|---|
| `cs-pricing/src/greeks_helpers.rs` | 6/7 functions are dead code (only unit tests call them); `leg_time_to_expiry` is a 4-line wrapper; re-exported via `cs-backtest` | Delete 6 dead functions; move `time_to_expiry(at)` as a method on `OptionLeg` / `TradingDate` in `cs-domain`; delete `greeks_helpers.rs` and remove re-exports |
| `cs-backtest/src/engine/backtest_use_case_helpers.rs` | Misnamed; defines `TradeSimulator` & `PrepareError` | Rename to `trade_simulator.rs` (proper class module) |
| `cs-backtest/src/engine/execution/helpers.rs` | Grab-bag: `run_batch`, `error_to_failure_reason`, `calculate_pnl_attribution` | Implement `From<&ExecutionError> for FailureReason`; move attribution onto `CompositePricing::attribute_pnl(...)` / `cs-position`; put batch runner in `engine/batch.rs` (or `BatchRunner`); delete `helpers.rs` |
| `cs-backtest/src/engine/execution/cost_helpers.rs` | Procedural wrapper `apply_costs_to_result` + `ToTradingContext` | Move `ToTradingContext` into `cs-pricing` alongside pricing structs; put cost settlement method on `TradingCostCalculator` / `cs-position`; delete `cost_helpers.rs` |

---

## 7. Shrinking `cs-backtest` & Unifying Execution Paths

Once Strategy (`cs-strategy`) and Position Mechanics (`cs-position`) are extracted:
1. `cs-backtest` shrinks to:
   - `BacktestRunner` / `BacktestUseCase`: iterates sessions, loads events via `EarningsRepository`, prepares market snapshots via `TradeSimulator`, asks the injected `OptionsStrategy` to filter & select a trade, values entry/exit via the injected `TradePricer`, delegates optional hedging/costs/BPR/attribution to `cs-position`, and builds `BacktestResult` / `RunOutput`.
   - `RunContract` (`RunInput`, `RunOutput`, `RunSummary`).
2. `campaign/` (`CampaignUseCase`, `SessionExecutor`, `TradeExecutor`) is audited and unified onto the same `TradeSimulator` + `cs-position` hedging/attribution pipeline (removing the duplicate private `apply_hedging` in `campaign/trade_executor.rs` and stopping campaign from bypassing `cs-strategy`).

---

## 8. Library vs. Program Contract

- **Pure Libraries** (`cs-domain`, `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-data`):
  - No `clap`, no env var reads, no TOML file loading, no stdout printing, no hardcoded output file writes.
  - Accept explicit, injected collaborators (no internal construction of strategies/pricers from a mega-config bag).
- **Research Pipelines** (`cs-studies`):
  - Explicitly documented as **offline empirical study pipelines** (depends on `cs-domain`, `cs-analytics`, `cs-pricing`; zero dependency on `cs-strategy`, `cs-position`, `cs-backtest`).
  - Separate pure study computation (returning typed rows/observations) from Parquet persistence (`save_to_parquet` lives in an explicit I/O writer or `cs-cli` command layer).
- **Programs** (`cs-cli`, `cs-python`):
  - `cs-cli` is the sole composition root for the `cs` executable: loads config, validates CLI DTOs, instantiates `cs-data` repos, builds the `OptionsStrategy`, `TradePricer`, `HedgingEngine`, and `BacktestRunner`, executes, and writes formatted/JSON/Parquet output.

---

## 9. Non-Regression & Verification Invariants

Every phase MUST satisfy `CONSTRAINTS.md`:
1. `scripts/check.sh fast` passes (including `cs-python` with Python 3.13 and `cargo fmt --check`).
2. `scripts/check.sh task` passes (unit tests + `cs-cli --features experimental-cli` + `demo_smoke` golden match against `fixtures/demo_golden.txt`).
3. `python3 scripts/check_dependencies.py` passes with **0 violations** (updated at each phase to lock the new crate boundaries).
4. `bash scripts/check_public_api.sh` passes with **0 violations**.
5. `bash scripts/check_arch.sh` passes with **0 violations** (extended to ban `*_helpers.rs` / `helpers.rs` modules and forbid `cs-pricing` re-exports in `cs-backtest`).
6. `python3 scripts/check_warning_budget.py` stays at **0 warnings** across all crates.
7. Frozen demo golden output (`Total P&L $-99.00`, `Mean Return (simple) -6.45%`) remains **byte-for-byte identical** across all phases.
