# 05: Application layer, use cases and data adapters

> **Review author (model): claude-sonnet-5-6 (Anthropic), via Hermes Agent** · 2026-12-26 · commit 3486ffb · full-codebase review

Scope: `cs-backtest`, `cs-studies`, `cs-data`, the `cs-domain` ports they implement, and the composition roots that call them. This is a static read; nothing was built or run. Large files (`session_executor.rs`, `portfolio_allocator.rs`, `risk_target.rs`, `pure_signal.rs`, the studies) were read in sections, so absence claims about them rest on those sections plus `grep`.

## Contents

1. [Two-minute summary](#two-minute-summary)
2. [Where to find X](#where-to-find-x)
3. [Use-case catalog](#use-case-catalog)
4. [Structure diagrams](#structure-diagrams)
5. [Sequence diagrams](#sequence-diagrams)
6. [Findings](#findings)
7. [Strengths](#strengths)
8. [Suggested order of work](#suggested-order-of-work)

## Two-minute summary

> - **The main path is sound.** `BacktestUseCase::execute` is a one-vehicle matrix run, so `backtest` and `matrix` share one engine. Ports are injected, and `cs-backtest` does not depend on `cs-data`.
> - **A second trade pipeline still exists.** Campaign goes `SessionExecutor → TradeExecutor → TradeSimulator::run`, which has its own pricing, hedging and failure rules.
> - **Adapters do not agree.** Demo spot and chain rules differ from finq; finq and IB options report read failures as "not found".
> - **The investment stages hold two copies of the capital ledger** (risk target and allocator), in files of 1,500 to 2,300 lines.
> - **Some contracts exist only on paper:** `RunOutput`, `RunBacktestCommand` as the use-case input, `execution_paths.md`, and parts of ADR-0004.
> - **`parallel = true` gives little or no parallelism:** the finq reads are synchronous inside `join_all`.

## Where to find X

| X | Location |
|---|---|
| Main use case and result statistics | `cs-backtest/src/engine/backtest_use_case.rs:500-726` |
| Shared event/vehicle engine | `cs-backtest/src/engine/matrix.rs:90-417` |
| Price, hedge, finalize one trade | `cs-backtest/src/engine/runner.rs:378-668` |
| Legacy simulator (campaign only) | `cs-backtest/src/engine/trade_simulator.rs:124-228` |
| Campaign | `cs-backtest/src/campaign/{campaign_use_case,session_executor,trade_executor}.rs` |
| Investment stages 1, 2, 3 | `cs-backtest/src/investment/{pure_signal,risk_target,portfolio_allocator}.rs` |
| Config, validation, dependency composition | `cs-backtest/src/config/{mod,compose}.rs` |
| Ports | `cs-domain/src/repositories.rs`, `cs-domain/src/ports/trade_factory.rs` |
| Adapters | `cs-data/src/` |
| Studies | `cs-studies/src/` |
| Composition roots | `cs-cli/src/factory/`, `cs-python/src/backtest.rs:220-333` |

## Use-case catalog

| Use case | Inputs → outputs | Ports | Callers | Status |
|---|---|---|---|---|
| `BacktestUseCase::execute` | `BacktestDependencies` → `UnifiedBacktestResult` | Earnings, Options, Equity | CLI `backtest`, Python | canonical |
| `execute_vehicle_matrix` | `SignalSpec`, `[VehicleSpec]` → `MatrixBacktestResult` | same | CLI `matrix` | production |
| `CampaignUseCase::execute` | `CampaignConfig` → `BatchResult` | same, plus `TradeFactory` built internally | CLI `campaign` (`experimental-cli`) | experimental |
| `PureSignalEvaluator` | `[TradeUnitSnapshot]`, `PureSignalConfig` → `PureSignalReport` | none | CLI `evaluate`, allocator | production |
| `compute_cost_stress_report` | `[UnitCostInput]`, ladder → `CostStressReport` | none | `cs-python/src/investment.rs:803` | library |
| `RiskTargetSimulator::{simulate, simulate_curve}` | snapshots, equity, `RiskTargetConfig` → curve | optional `TradingCostCalculator` | CLI `risk-sweep` | production |
| `PortfolioAllocator::allocate` | `[SleeveInput]`, equity, config → `PortfolioAllocationResult` | none | CLI `allocate` | production |
| `GenerateIvTimeSeriesUseCase` | symbol, range, `AtmIvConfig` → observations | Options, Equity | CLI `atm-iv --eod-pricing` | experimental |
| `MinuteAlignedIvUseCase` | same plus `HvConfig` → observations | Options, Equity | CLI `atm-iv` | experimental |
| `pricing_study::run` | `StudyConfig` → rows, counts | Options, Equity | CLI `pricing-study` | experimental |
| `TradeExecutor::execute_rolling`, `TradeExecutorFactory`, `execute_trade_lifecycle` | rolling or generic lifecycle | Options, Equity | no caller found by `grep` | dead |

```mermaid
flowchart LR
    User((CLI user))
    Py((Python user))
    User --> BT[backtest]
    User --> MX[matrix]
    User --> EV[evaluate]
    User --> RS[risk-sweep]
    User --> AL[allocate]
    User -.experimental.-> CP[campaign]
    User -.experimental.-> IV[atm-iv]
    User -.experimental.-> PS[pricing-study]
    Py --> BT
    Py --> CS[cost stress]
    BT --> ENG[matrix engine]
    MX --> ENG
    ENG --> RUN[runner pipeline]
    CP --> SIM[TradeExecutor and TradeSimulator.run]
    MX -- parquet --> EV
    MX -- parquet --> RS
    MX -- parquet --> AL
    AL --> EV
```

## Structure diagrams

### Ports and adapters

```mermaid
classDiagram
    class EarningsRepository {
        <<trait>>
        load_earnings()
    }
    class OptionsDataRepository {
        <<trait>>
        get_option_bars()
        get_option_minute_bars()
        get_option_bars_at_time()
        get_option_bars_at_time_within()
        get_option_bars_at_or_after_time()
        get_available_expirations()
        get_available_strikes()
    }
    class EquityDataRepository {
        <<trait>>
        get_spot_price()
        get_bars()
        get_daily_closes()
    }
    OptionsDataRepository <|.. FinqOptionsRepository
    OptionsDataRepository <|.. IbOptionsRepository
    OptionsDataRepository <|.. DemoOptionsRepository
    EquityDataRepository <|.. FinqEquityRepository
    EquityDataRepository <|.. IbEquityRepository
    EquityDataRepository <|.. DemoEquityRepository
    EarningsRepository <|.. ParquetEarningsRepository
    EarningsRepository <|.. CustomFileEarningsReader
    EarningsRepository <|.. EarningsReaderAdapter
    EarningsRepository <|.. DemoEarningsRepository
```

### Use cases

```mermaid
classDiagram
    class BacktestUseCase {
        execute()
        execute_vehicle_matrix()
    }
    class CampaignUseCase {
        execute()
    }
    class SessionExecutor
    class TradeExecutor
    class TradeSimulator {
        prepare()
        run()
    }
    class UseCaseFactory
    UseCaseFactory ..> BacktestUseCase : builds
    UseCaseFactory ..> CampaignUseCase : builds
    BacktestUseCase o-- BacktestDependencies
    BacktestUseCase ..> TradeSimulator : prepare
    CampaignUseCase ..> SessionExecutor : builds
    CampaignUseCase ..> DefaultTradeFactory : builds
    SessionExecutor ..> TradeExecutor
    TradeExecutor ..> TradeSimulator : run
    PortfolioAllocator ..> PureSignalEvaluator
```

## Sequence diagrams

### Backtest and matrix

```mermaid
sequenceDiagram
    participant CLI
    participant F as UseCaseFactory
    participant UC as BacktestUseCase
    participant E as EarningsRepository
    participant S as TradeSimulator
    participant R as runner
    CLI->>F: command, data source, earnings source
    F->>F: command_to_config, compose dependencies
    F-->>CLI: use case with adapters
    CLI->>UC: execute or execute_vehicle_matrix
    UC->>E: load_earnings(search range)
    UC->>UC: symbol, market cap, event rules
    loop each event
        UC->>S: prepare chain, surface, spot
        UC->>UC: market rules, density window
        loop each vehicle
            UC->>R: price entry, validate, trade rules
            UC->>R: simulate_and_finalize_trade
            R-->>UC: Executed or Dropped with reason
        end
    end
    UC-->>CLI: results and dropped events
```

### Campaign

```mermaid
sequenceDiagram
    participant C as CampaignUseCase
    participant E as EarningsRepository
    participant X as SessionExecutor
    participant T as TradeExecutor
    participant S as TradeSimulator
    C->>E: load_earnings(start, end)
    C->>C: campaigns, sessions
    C->>X: execute_batch
    loop each session
        X->>X: match strategy, create trade
        X->>T: execute
        T->>S: run
        T->>T: hedge
        T-->>X: result with success flag
        X-->>C: P&L or "X execution failed"
    end
```

### Investment stages

```mermaid
sequenceDiagram
    participant H as CLI handler
    participant IO as investment_io
    participant P as PureSignalEvaluator
    participant R as RiskTargetSimulator
    participant A as PortfolioAllocator
    H->>IO: read_matrix_snapshots
    alt evaluate
        H->>P: evaluate_group_with_dsr
    else risk-sweep
        H->>R: simulate_curve per signal and vehicle
    else allocate
        H->>A: allocate(sleeves)
        A->>P: screen at each rebalance, prior exits only
        A->>A: unified ledger
    end
```

### ATM IV study

```mermaid
sequenceDiagram
    participant H as CLI
    participant U as MinuteAlignedIvUseCase
    participant O as OptionsDataRepository
    participant Q as EquityDataRepository
    H->>U: execute(symbol, range)
    loop each calendar day
        U->>O: get_option_minute_bars
        Note over U,O: any error becomes "no data"
        U->>Q: get_spot_price per contract
    end
    opt HV requested
        U->>Q: get_bars for each lookback day
    end
```

## Findings

Severity: **High** = can silently produce wrong or missing results. **Medium** = design debt that raises change cost or the risk of divergence. **Low** = hygiene. Effort: S (under a day), M (days), L (a week or more).

### Parallel paths and use-case choices

**APP-01 · High · Two trade-execution pipelines.**
Evidence: the canonical path is `runner.rs:378-668` via `matrix.rs:314`. Campaign uses `trade_executor.rs:126` → `trade_simulator.rs:124-228`. `run()` has no market or trade rules, density fill, same-day fallback, BPR timeline or daily marks. It hard-codes a 30-minute exit look-forward (`:149`) and builds a dummy failure output (`:233-242`). Hedging goes through a different entry point (`trade_executor.rs:160-176`).
Principle: DRY, single source of business rules.
Recommendation: have `SessionExecutor` call the runner pipeline, then delete `TradeSimulator::run`.
Effort: M-L.

**APP-02 · Medium · Campaign is half-wired.**
Evidence:
- Seven near-identical per-strategy methods (`session_executor.rs:404-1162`). Each builds a default pricer (`:430`, `:528`, `:651`, `:763`, `:872`, `:981`, `:1090`), so no pricing model can be chosen.
- The cause of a failure is replaced by "… execution failed" (`:496`, `:593`, `:717`), and `hedge_count` is always `None` (`:476`).
- `CampaignUseCase` builds its own factory and execution config (`campaign_use_case.rs:121-142`).
- `CampaignConfig.data_dir`, `earnings_source` and `parallel` are not read by the use case. The factory is finq-only (`use_case_factory.rs:270-286`). *(2026-12-27: `earnings_source` was removed from `CampaignConfig` and moved to `cs-app/src/earnings_source.rs`, and the factory moved to `cs-app` supporting both Finq and IB; the rest of `APP-02` remains open.)*
- Earnings are loaded for exactly `[start, end]` (`campaign_use_case.rs:96-107`). The backtest widens the range with `event_search_range` (`backtest_use_case.rs:583`), so events just outside the window can be missed here.

Principle: OCP, DIP, one use case per real need.
Recommendation: decide whether campaign stays. If it does, express it as a session source feeding the shared engine. If not, delete it.
Effort: M (delete) or L (merge).

**APP-03 · Low · Dead execution surfaces.**
Evidence: `execute_rolling` (`trade_executor.rs:185`), `TradeExecutorFactory` (`trade_executor_factory.rs:19-105`) and `execute_trade_lifecycle` (`runner.rs:252`) have no callers in the workspace; they are exported in `lib.rs:45-47`.
Principle: YAGNI.
Recommendation: remove. Effort: S.

**APP-04 · Medium · The command and run contract are not the real boundary.**
*Current state (2026-12-27):* `RunInput`, `RunOutput`, and `RecordedRunConfig` moved to `cs-app/src/run_contract.rs` in S05 (with `data_source` and, in the S05 follow-up, `earnings_source` flattened beside `BacktestConfig`). The `command_to_config` shim and unused `RunInput`/`RunOutput` execution surface remain open.
Evidence: `BacktestUseCase` takes composed dependencies, not `RunBacktestCommand`. The factory rebuilds a `BacktestConfig` through a field-by-field "temporary shim" (`use_case_factory.rs:143-212`). `matrix` goes config → command → config (`commands/matrix.rs`, then `create_matrix_backtest`). `RunInput`/`RunOutput` (`run_contract.rs:20-154`) have no caller outside `cs-backtest` exports and tests, although `docs/run_contract.md` calls them the canonical completion payload.
Principle: one explicit application boundary.
Recommendation: either make `execute(RunInput) -> RunOutput` real, or delete the command/contract layer and let `BacktestConfig` be the input.
Effort: M.

**APP-05 · Medium · The docs describe code that is not there.**
Evidence: `docs/execution_paths.md` names `trade_strategy.rs`, `execution/*`, `rules/evaluator.rs` and `cs-domain/src/infrastructure/*`; `cs-backtest/src` holds only `campaign/`, `config/`, `engine/`, `investment/`. It omits `matrix`, `evaluate`, `risk-sweep` and `allocate`. ADR-0002 also places demo repos in `cs-domain`. ADR-0011 puts the contract test in `cs-domain/tests/`; it is in `cs-data/tests/`. The guard test only checks for keywords (`cs-backtest/tests/execution_paths_spec.rs`).
Principle: documentation as contract.
Recommendation: rewrite the path table and have the guard test check that listed files exist.
Effort: S.

**APP-06 · Low · Result metadata is misleading.**
Evidence: `sessions_processed = 1` is a constant (`matrix.rs:394`). In `execute`, `total_entries` is the number of executed results (`backtest_use_case.rs:546`). `UnifiedBacktestResult` has one variant.
Recommendation: remove or define these fields. Effort: S.

### Data adapters

**APP-07 · High · Demo adapters apply different time rules.**
Evidence:
- Demo spot takes `timestamp <= target`, so it includes the bar still open at the target. It has no session filter and no age bound (`demo_repos.rs:279-300`). Finq and IB use `session_spot_bar` (`repositories.rs`), which forbids all three.
- Demo `get_option_bars_at_time` applies no age bound (`demo_repos.rs:120-158`).
- Demo forward lookup starts at `ts > target` (`:181`); finq starts at `ts > target - 1 min`.
- The adapter contract test covers only the `_within` method (`cs-data/tests/within_adapter_contract.rs:30`).

Principle: LSP; ADR-0002 (demo is first-class).
Recommendation: implement demo through `session_spot_bar` and `last_prints_within`. Extend the contract suite to every port method and every adapter.
Effort: M. Fixture results may change.

**APP-08 · High · Options read failures are reported as "not found".**
*Current state (2026-12-27):* **Partially resolved (S03–S04).** `cs-data-finq` now uses `finq-sdk` and preserves distinct `NotFound` vs `Polars`/`Parse`/`Io` errors (`finq_error.rs`, pinned by `finq_error_contract.rs`). `cs-data-ib` remains open.
Evidence: every finq loader error maps to `NotFound` (`finq_options_repo.rs:95`, `:113`, and the two as-of methods). IB does the same for database open, contract list and bar reads (`ib_options_repo.rs:62-70`). The IB forward loop discards any error with `if let Ok` (`:232`, `:245`). The finq equity adapter already does this correctly and has a test for it (`finq_equity_repo.rs`, "corrupt file is not reported as not found").
Principle: errors carry meaning; fail loud on corruption.
Recommendation: map only missing-file and no-data errors to `NotFound`; add a `Storage` variant for the rest.
Effort: S.

**APP-09 · Medium · ADR-0004 is not implemented.**
Evidence: `RepositoryError::Polars` remains and is used for non-Polars failures. `get_option_bars`, `get_option_minute_bars` and `max_forward_minutes` are still on the trait (`repositories.rs`). IB returns `NotFound` for two required methods (`ib_options_repo.rs:187-205`), so the atm-iv use cases and pricing study cannot work on IB. `get_available_strikes` and `get_available_expirations` make each adapter repeat the same filtering.
Principle: ISP, LSP.
Recommendation: split a snapshot-chain port (used by the engine) from a day-bars port (used by studies).
Effort: M.

**APP-10 · Low · Earnings adapters.**
*Current state (2026-12-27):* `earnings_reader_adapter.rs` now lives in `cs-data-earnings/src/` (split from `cs-data` in S05) and uses an adapter-local `EarningsRsProvider` enum (S05 follow-up) rather than `cs-domain::EarningsProvider`. Case-sensitivity, duplicate mapping, and `filter_map` remain open.
Evidence: symbol matching is case-sensitive (`earnings_repo.rs:115`, `custom_file_earnings.rs:104`, `:176`), while the missing-symbol warning ignores case (`backtest_use_case.rs:862`). The parquet and custom-file readers duplicate the row mapping. `.filter_map(|e| e.into_normalized().ok())` would drop events silently if the mapper ever failed (`earnings_reader_adapter.rs:81`; it cannot today).
Recommendation: one shared DataFrame mapper, normalized symbols, and `collect::<Result<_,_>>()`.
Effort: S.

### Use-case error handling

**APP-11 · High · The IV studies swallow failures.**
Evidence: any repository error becomes `Ok(None)` (`atm_iv_use_case.rs:133`, `:139`; `minute_aligned_iv_use_case.rs:154`). Spot failures skip contracts uncounted (`:175`). Remaining errors go to `eprintln!` (`atm_iv:97`, `minute_aligned:115`). A wrong data directory looks like an empty market. `pricing_study::read_day` does it correctly: only `NotFound` is skipped, and it is counted.
Recommendation: follow the pricing-study pattern and return skip counts by reason.
Effort: S.

**APP-12 · High · HV lookback uses calendar days for trading-day windows.**
Evidence: `collect_daily_closes` is called with `max_window + 10` (`minute_aligned_iv_use_case.rs:677`) and subtracts that as calendar days (`:640`). A 60-day window gets about 70 calendar days, roughly 48 trading days, below the `window + 1` prices required. Early observations silently lack long-window HV. The port already provides `get_daily_closes(count)`, which counts trading days (`repositories.rs`).
Principle: reuse the port; no silent omission.
Recommendation: call `get_daily_closes` and add a test with a 60-day window.
Effort: S.

**APP-13 · Medium · Optional enrichments degrade without appearing in results.**
Evidence: BPR timeline failure is logged at `debug` only (`runner.rs:166`); attribution and daily-mark failures only warn (`runner.rs:241-247`, `:557`). Downstream, `risk_target` and `pure_signal` then switch series mode to `Mixed` or `CohortRealized`, and capital floors may use a different basis.
Recommendation: record per-trade degradation flags on `StructuredTradeResult` and count them in the summary.
Effort: M.

### Composition, concurrency, determinism

**APP-14 · Medium · Composition roots are duplicated and feature-switched.**
*Current state (2026-12-27):* **Largely resolved (S05 + follow-up).** `cs-app` is now the single shared composition root for `cs-cli` and `cs-python`, owning `DataSourceConfig`, `EarningsProvider`, `EarningsSourceConfig`, `RepositoryFactory`, and `UseCaseFactory`. Use cases hold `Arc<dyn ...>` trait objects with identical signatures across `full`/`demo`, `BacktestUseCaseEnum` is gone, the IB factory is fallible (no `.expect()`), and `PricingStudyCommand` calls `RepositoryFactory`. Remaining open items: Python's inline `HOME` earnings-dir default, panicking `Demo*::default()`, and the literal 15-minute age in `PricingStudyCommand`.
Evidence: Python builds its own config and finq adapters, with a hard-coded default earnings directory (`cs-python/src/backtest.rs:275-332`). `UseCaseFactory` returns different types under `full` and `demo`, forcing `#[cfg]` in command code (`commands/matrix.rs`). Demo ignores the data source. The IB factory panics with `expect` although `create_backtest` returns `Result` (`ib_repository_factory.rs:47`, `:52`); demo repos panic through `default()` (`demo_repos.rs:57`, `:273`, `:422`). `PricingStudyCommand` wires adapters itself with a literal 15 minutes.
Principle: DIP, a single composition root.
Recommendation: make factory methods fallible and return `Arc<dyn …>` ports. That removes the generics, `BacktestUseCaseEnum` and the duplicated `cfg` blocks. Python should call the same factory.
Effort: M.

**APP-15 · Medium · `parallel` is not real parallelism.**
Evidence: `BatchRunner` uses `join_all` on one task (`batch.rs:12-27`). finq `get_bars` collects Polars frames synchronously inside `async fn` (`../finq-rs/crates/finq-flatfiles/src/readers/option_bar.rs:87-140`), and IB reads are synchronous. Futures therefore mostly run one after another. It is also unbounded if an adapter ever becomes truly async. The same day file is re-read by each lookup.
Recommendation: put reads behind `spawn_blocking` in adapters, use `buffered(n)`, and add a per-(symbol, day) cache decorator. Measure first.
Effort: M.

**APP-16 · Low · Chain order is random per process.**
Evidence: `last_prints_within`, demo `get_option_bars_at_time` and IB `group_contracts` return `HashMap` iteration order. I did not trace whether any selector tie-break depends on it, so this is a risk, not a demonstrated defect.
Recommendation: sort by (expiration, strike, type) before returning.
Effort: S.

### SRP and duplication

**APP-17 · High (maintainability and divergence risk) · Two capital ledgers.**
Evidence: `RiskTargetSimulator::simulate` (`risk_target.rs:124-460`) and `simulate_unified_ledger` (`portfolio_allocator.rs:1149-1620`) each implement exits-before-entries, zero-duration settlement, causal history, MTM booking and the equity curve. Batch sizing is written twice (`risk_target.rs:656`, `portfolio_allocator.rs:1630`). `scale_trade_pnl` exists twice with different features (`risk_target.rs:888` supports cost stress and a cost calculator; `portfolio_allocator.rs:1125` does not, and the allocator stresses snapshots beforehand at `:551`). `can_use_marks` exists three times (`risk_target.rs:148`, `pure_signal.rs:453`, `portfolio_allocator.rs:1099`).
Principle: DRY, SRP.
Recommendation: extract one `LotLedger` with a sizing-budget strategy, so that risk target is the one-sleeve case. First pin parity with a single-sleeve test across both.
Effort: L.

**APP-18 · Medium · God files.**
Evidence: `portfolio_allocator.rs` (2,314 lines: config, validation, screening, alignment, dependence, optimization, ledger, sizing, metrics, tests), `risk_target.rs` (1,940), `pure_signal.rs` (1,498), `matrix.rs` (1,490, mostly tests; the engine is one ~300-line method), `session_executor.rs` (1,184), `backtest_use_case.rs` (statistics, errors and use case together).
Recommendation: split `investment/` into `screening`, `dependence`, `weights`, `ledger`, `sizing`, `metrics`; move `BacktestResult` statistics to `engine/results.rs`.
Effort: M (mechanical once APP-17 is decided).

**APP-19 · Medium · Investment use cases lack typed errors and an input port.**
Evidence: they return `Result<_, String>`. The snapshot reader lives under `cs-cli/src/output/investment_io.rs:274`. Policy defaults such as `min_capital_floor: 50` and `PeakMargin` are set in the handler (`commands/investment.rs:297-307`).
Principle: clean architecture; policy belongs inward.
Recommendation: a `thiserror` enum, defaults on the config types, and the reader moved to an input adapter shared with Python.
Effort: M.

**APP-20 · Low · Unknown strings default silently.**
Evidence: `SpreadType::from_string` returns `Calendar` and `SelectionType::from_string` returns `ATM` for unknown input (`config/mod.rs:306`, `:330`). I found no caller.
Recommendation: delete, or implement `FromStr` returning an error.
Effort: S.

## Strengths

- **One engine for backtest and matrix** (`backtest_use_case.rs:538-545`), with a shared snapshot per event and a test counting fetches (`matrix.rs:730-732`).
- **Drops are explicit.** Every event reaching execution is `Executed` or `Dropped` with reason and phase (`runner.rs:23-44`), and a failed hedge drops the trade instead of reporting unhedged P&L (`:471-473`).
- **Config is validated before data loads** (`config/mod.rs:424-440`, `compose.rs:49-60`).
- **Good test seams.** Traits let tests run the whole use case on in-memory markets (`runner.rs:849-1012`, `matrix.rs:449-658`).
- **Shared data rules as pure functions:** `session_spot_bar`, `last_prints_within`, `latest_mid`, DataFrame converters that reject unknown types and units.
- **ADR-0011 holds:** every adapter must implement the `_within` method.
- **Causal, deterministic investment stages:** `BTreeMap`/`BTreeSet`, explicit tie-breaks, walk-forward on `exit_date < rebalance_date` only, and in-sample runs flagged.
- **Dependency direction is right:** `cs-backtest` and `cs-studies` depend on ports, not on `cs-data`.

## Suggested order of work

1. **Small and correctness-related:** APP-08, APP-11, APP-12, then APP-07.
2. **Decide and delete:** APP-02, APP-03, APP-04, then fix APP-05.
3. **Unify:** APP-01, then APP-17 and APP-18.
4. **Boundaries and speed:** APP-14, APP-09, APP-15.
