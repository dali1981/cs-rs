# S04 Plan: Split `cs-backtest/src/engine/` god files, real `parallel` execution, and hedging port decoupling

- **Session Card:** [`S04-engine-split-parallel-and-hedging-ports.md`](S04-engine-split-parallel-and-hedging-ports.md)
- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R4)
- **State:** Committed
- **Target Branch:** `refactor/nothing-stale`
- **Base Commit:** `756623e`
- **Numbers Move:** None expected (zero formula, pricing, hedging, or fill-rule changes; deterministic event ordering may normalize `Sample Trades` symbol order across runs, which `CONSTRAINTS.md` explicitly excludes from counted numbers; flag any metric/number shift as a significant result)
- **Planner:** Gemini Neon (Medium) — 2026-12-29
- **Implementer:** Claude Sonnet 5.6 — 2026-12-29
- **Validator:** Gemini Neon (Medium) — 2026-12-29

---

## Owner Decisions

### Locked Initiative Decisions Applying to S04

| ID | Topic | Decision |
|---|---|---|
| **D2** | `APP-18` god-file split vs. Initiative 07 | **A (Locked 2026-12-29):** Split `cs-domain` (done in S03) and `cs-backtest/src/engine/` (`matrix.rs`, `runner.rs`, `backtest_use_case.rs`) in S04; defer `cs-backtest/src/investment/` (`portfolio_allocator.rs`, `risk_target.rs`, `pure_signal.rs`) to Initiative 07 (`07-sizing-and-allocation-architecture`). |
| **D4** | `APP-15` `parallel` execution | **A (Locked 2026-12-29):** Implement real bounded concurrency (`spawn_blocking` / `buffer_unordered`) in `BatchRunner` while preserving deterministic sorted output order. |
| **D6** | `s01` hedging port decoupling | **A (Locked 2026-12-29):** Include in S04 — decouple the hedging engine from requiring the combined `OptionsDataRepository` supertrait when only chain snapshots are needed. |

### Locked Session Decisions (`D-S04-1` – `D-S04-2`) — Approved (Owner, 2026-12-29)

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| **D-S04-1** | Option port representation & `IbOptionsRepository` `OptionBarRepository` stub (`s01`, `D6 = A`, `clean-design` R2/R7/R11) | **A:** Add `OptionDataPorts { pub chain: Arc<dyn OptionChainRepository>, pub bars: Option<Arc<dyn OptionBarRepository>> }` (`chain_only`, `from_combined`, `new`) in `cs-domain/src/repositories.rs`; thread it through `HedgingEngine::simulate_hedge_path`, `simulate_with_hedging*`, `simulate_and_finalize_trade`, `execute_priced_trade`, and `BacktestUseCase::new` (deleting redundant `from_shared`); fail fast with `BacktestError::Config` at startup when `HistoricalAverageIV` is requested with `bars: None`; **and** delete the `Unsupported` stub `impl OptionBarRepository for IbOptionsRepository` in `cs-data-ib/src/ib_options_repo.rs` (plus its 2 obsolete `Unsupported` assertions in `cs-data-ib/tests/ib_error_and_contract.rs`), returning `bars: None` from `RepositoryFactory::create_option_ports` for `DataSourceConfig::Ib` and rejecting `Ib` at startup in `RepositoryFactory::create_option_bars_repo` (so `atm-iv`, `minute-aligned-iv`, and `pricing-study` also fail fast on IB).<br>**B:** Same `OptionDataPorts` + startup rejection in `BacktestUseCase` + `bars: None` in `RepositoryFactory` for `Ib`, but leave the `Unsupported` `impl OptionBarRepository for IbOptionsRepository` untouched in `cs-data-ib`. | **A** | **A (Approved — owner: `"agreed to both. go ahead"`)** |
| **D-S04-2** | `BatchRunner` concurrency, `s06` obs. 3 deterministic event sorting, and engine structural guards (`APP-15`, `APP-18`, `s06` obs. 3, `clean-design` R11/R12) | **A:** (1) Add `tokio = { workspace = true }` to `cs-backtest/Cargo.toml`; replace `BatchRunner::try_run` with bounded concurrency (`default_concurrency = available_parallelism().unwrap_or(4)`): inside a Tokio runtime (`Handle::try_current()`), dispatch via `tokio::task::spawn_blocking(move \|\| handle.block_on(f(item)))` driven by `futures::stream::iter(...).buffer_unordered(concurrency)` and restore exact input order by index; outside Tokio (e.g., `tokio_test::block_on`), run bounded `buffer_unordered(concurrency)` on the current executor. Delete unused `BatchRunner::run` (R11). Change `BacktestDependencies::selector` from `Box<dyn StrikeSelector>` to `Arc<dyn StrikeSelector>` (zero callers outside `cs-backtest`). (2) Sort `filtered_events` deterministically in `BacktestUseCase::load_and_filter_events` by `(entry_datetime, symbol, earnings_date, earnings_time)` so both `parallel: true` and `parallel: false` produce identical, reproducible order across runs (closing `s06` obs. 3). (3) Keep all newly created engine submodules private (`mod`) inside `backtest_use_case/mod.rs`, `runner/mod.rs`, and `matrix/mod.rs` with explicit re-exports, and add `scripts/check_arch.sh` guards: no `join_all`/`try_join_all` in `batch.rs`, no `OptionsDataRepository` in `cs-position/src/hedging/engine.rs` or `cs-backtest/src/engine/`, and `<= 600` lines per `*.rs` file in `cs-backtest/src/engine/{backtest_use_case,runner,matrix}` (failing if monolithic files reappear).<br>**B:** Keep unused `BatchRunner::run`, skip deterministic sorting of `filtered_events` (leaving `s06` obs. 3 open), and/or skip adding the `scripts/check_arch.sh` engine guards. | **A** | **A (Approved — owner: `"agreed to both. go ahead"`)** |

---

## Finding Provenance & Phase 0 Discovery

Audited read-only across `cs-*`, `scripts/`, and `work/` at `756623e`.

### Provenance
- **`APP-15`** — [`05-application-layer-usecases-and-data-adapters.md`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L347-L350) (*"`parallel` is not real parallelism"*: `BatchRunner` uses unbounded single-task `join_all` / `try_join_all` while adapter reads and pricing are synchronous).
- **`APP-18` (engine scope)** — [`05-application-layer-usecases-and-data-adapters.md`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L365-L368) (*"God files"*: `matrix.rs`, `runner.rs`, `backtest_use_case.rs`; `investment/` files explicitly deferred to Initiative 07 per `D2 = A`).
- **`s01` handoff** — [`s01-hedging-engine-needs-both-option-ports.md`](../../../review/2026-12-28/s01-hedging-engine-needs-both-option-ports.md) (hedging engine & `BacktestUseCase` require combined `OptionsDataRepository` even when only `OptionChainRepository` snapshots are needed; `IbOptionsRepository` returns `Unsupported` for bars mid-run).
- **`s06` obs. 3** — [`s06-surface-spot-serde-and-sample-order.md`](../../../review/2026-12-28/s06-surface-spot-serde-and-sample-order.md#L20-L22) (non-deterministic `Sample Trades` ordering under `--no-parallel` because `load_and_filter_events` preserves arbitrary repository event order).

### Live Inventory of Target Files (at `756623e`)

1. **`cs-backtest/src/engine/batch.rs` — 52 lines (`APP-15`)**
   - `BatchRunner::run` (`:10-25`): **0 callers** anywhere in the workspace (`rg` verified).
   - `BatchRunner::try_run` (`:30-51`): **1 caller** (`cs-backtest/src/engine/matrix.rs:146`). Calls unbounded `futures::future::try_join_all(futures).await` on one task.
   - `cs-backtest/Cargo.toml`: currently has `futures = { workspace = true }` and dev-only `tokio-test`; `tokio` is declared in workspace `Cargo.toml:50` with `features = ["rt-multi-thread", "macros", "sync", "time"]` and is allowed in `cs-backtest` (`scripts/check_dependencies.py` only bans `clap` and `polars`).
   - `cs-backtest/src/config/execution.rs:6`: doc comment explicitly describes the old `join_all` behavior (update to match new bounded concurrency).
   - `cs-backtest/src/config/compose.rs:16,74,156`: `BacktestDependencies::selector: Box<dyn StrikeSelector>` (`StrikeSelector: Send + Sync` at `cs-strategy/src/selection/mod.rs:71`). Only constructed inside `cs-backtest` (9 sites total, 0 external callers). Changing to `Arc<dyn StrikeSelector>` allows `EventExecutionContext` to be `Arc`-shared into `'static` `spawn_blocking` futures.

2. **Hedging & Option Repository Ports (`s01`)**
   - `cs-domain/src/repositories.rs:209,254,271-273`: `OptionChainRepository`, `OptionBarRepository`, `OptionsDataRepository: OptionChainRepository + OptionBarRepository`.
   - `cs-position/src/hedging/engine.rs:82,283,340`: `HedgingEngine::simulate_hedge_path`, `simulate_with_hedging`, `simulate_with_hedging_prepriced` all take `options: Arc<dyn OptionsDataRepository>`. Only `DeltaComputation::HistoricalAverageIV` (`:182-192`) uses `OptionBarRepository`; `DeltaComputation::CurrentMarketIV` (`:172-180`) and entry/exit pricing only use `OptionChainRepository`; the other 4 delta modes use neither.
   - `cs-backtest/src/engine/runner.rs:242,388`: `simulate_and_finalize_trade` and `execute_priced_trade` take `options_repo: Arc<dyn OptionsDataRepository>` solely to forward to `simulate_with_hedging_prepriced` (all other calls — `prepare_density_entry_window`, `price_entry_with_fill_policy`, `enrichment::attach_post_trade_enrichments` — already take `OptionChainRepository`).
   - `cs-backtest/src/engine/backtest_use_case.rs:525,531-561`: `BacktestUseCase` stores `options_repo: Arc<dyn OptionsDataRepository>` with constructors `new` (only called in `runner.rs`/`matrix.rs` tests) and `from_shared` (only called in `cs-app/src/use_case_factory.rs:51` and `cs-backtest/tests/read_failures_stay_loud.rs:168`).
   - `cs-app/src/repository_factory.rs:30-104`, `cs-app/src/use_case_factory.rs:40-80`, `cs-app/src/run.rs:99`:
     - `UseCaseFactory::wire_backtest_use_case` needs `OptionDataPorts` (chain + optional bars).
     - `UseCaseFactory::create_atm_iv`, `UseCaseFactory::create_minute_aligned_iv`, and `cs_app::run::run_pricing_study` all require `OptionBarRepository` (`cs-studies` already takes `Arc<dyn OptionBarRepository>` / `&dyn OptionBarRepository`).
   - `cs-data-ib/src/ib_options_repo.rs:252-274`: `impl OptionBarRepository for IbOptionsRepository` only returns `RepositoryError::Unsupported`. Tested by 2 assertions in `cs-data-ib/tests/ib_error_and_contract.rs:167-171`.

3. **Engine God Files (`APP-18`, engine scope)**
   - **`cs-backtest/src/engine/backtest_use_case.rs` — 1,096 lines (782 prod + 314 tests)**
     - `:13-511` — `BacktestResult<R>`, `TradeResultMethods`, `impl TradeResultMethods for StructuredTradeResult`, `impl BacktestResult<R>` (win rate, P&L, Sharpe, accounting/capital-weighted/BPR stats, PnL records, trading costs).
     - `:513-521`, `:1074-1096` — `TradeGenerationError`, `symbols_without_events`, `BacktestError`.
     - `:523-757` — `BacktestUseCase` struct, constructors, `base_pricer`, `execute`, `load_and_filter_events`.
     - `:759-1072` — `mod statistics_tests`.
   - **`cs-backtest/src/engine/runner.rs` — 1,848 lines (463 prod + 1,385 tests)**
     - `:17-129` — `TradeExecutionOutcome`, `StepError`, `drop_error`, `passes_market_rules`, `passes_trade_rules`, `entry_price_per_contract`, `build_bpr_contexts`.
     - `:131-234` — `prepare_density_entry_window`, `price_entry_with_fill_policy`.
     - `:236-463` — `simulate_and_finalize_trade`, `execute_priced_trade`.
     - `:465-1848` — `mod tests` (composition/filters `:465-650`, `FixedMarket` + lifecycle/fill/validation `:651-1012`, hedging `:1013-1369`, enrichment/attribution `:1370-1848`).
   - **`cs-backtest/src/engine/matrix.rs` — 2,216 lines (444 prod + 1,772 tests)**
     - `:30-82` — `MatrixBacktestResult`, `entry_iv_ratio_from_pricing`.
     - `:84-444` — `BacktestUseCase::{execute_vehicle_matrix, execute_structured_vehicles}`.
     - `:446-2216` — `mod tests` (fixtures `:446-689`, core matrix `:690-1228`, entry-metrics/daily-marks/expiries `:1229-1671`, delta-selector/attribution/4-strike `:1672-2216`).

### Architectural Guard Compatibility
- `scripts/check_arch.sh` bans `*helpers*.rs` files → no new file uses `helpers` in its name.
- `scripts/check_arch.sh` `prod_code_check` skips `tests.rs`, `testing.rs`, `*_tests.rs`, and `#[cfg(test)]` blocks → test-only fixture files MUST be named `fixtures_tests.rs` (not `test_fixtures.rs`) so `.unwrap()` calls in test fixtures do not trip `PROD_MAX=27`.
- Production `.unwrap()` count in `cs-backtest/src/engine/` and `cs-position/src/hedging/engine.rs` is **0** today and remains **0**.
- Zero callers outside `cs-backtest` import internal submodules of `backtest_use_case`, `runner`, or `matrix`; converting `*.rs` → `<name>/mod.rs` preserves `cs_backtest::{backtest_use_case, runner, matrix}::*` and `cs_backtest::*` paths intact.

---

## Design (`clean-design` R1–R12)

1. **Modules (R3, R10 — one-sentence job per module):**
   - `cs-domain/src/repositories.rs` (modified): Adds `OptionDataPorts` pairing a required `OptionChainRepository` with an optional `OptionBarRepository`.
   - `cs-position/src/hedging/engine.rs` (modified): Runs delta-hedged trade simulation using `OptionDataPorts`, requiring `bars` only for `HistoricalAverageIV`.
   - `cs-app/src/{repository_factory.rs,use_case_factory.rs,run.rs}` (modified): Composition root wiring `OptionDataPorts` for backtests and `OptionBarRepository` for bar-requiring studies, rejecting IB at startup when bars are required.
   - `cs-data-ib/src/ib_options_repo.rs` (modified under `D-S04-1 = A`): Implements only `OptionChainRepository` (removes the `Unsupported` `OptionBarRepository` stub).
   - `cs-backtest/src/engine/batch.rs` (modified): Bounded concurrent or sequential fallible batch runner (`BatchRunner::try_run`) with deterministic input-order output.
   - **`cs-backtest/src/engine/backtest_use_case/`** (replaces 1,096L `backtest_use_case.rs`):
     - `mod.rs` (~280L): `BacktestUseCase` wiring, `execute`, deterministic `load_and_filter_events`, `TradeGenerationError`, `BacktestError`, `symbols_without_events`, and explicit re-export of `BacktestResult`/`TradeResultMethods`.
     - `results.rs` (~520L): `BacktestResult<R>`, `TradeResultMethods`, and trade/accounting/cost/PnL aggregation statistics.
     - `results_tests.rs` (~320L, `#[cfg(test)]`): Unit tests for `BacktestResult` statistics and `symbols_without_events`.
   - **`cs-backtest/src/engine/runner/`** (replaces 1,848L `runner.rs`):
     - `mod.rs` (~255L): `TradeExecutionOutcome`, `StepError`, `drop_error`, `simulate_and_finalize_trade`, `execute_priced_trade`, and `pub(crate) use` of submodule helpers.
     - `rules.rs` (~105L): Market-rule, trade-rule, and entry-price-per-contract evaluation helpers.
     - `entry_pricing.rs` (~115L): Density long-window preparation and fill-policy entry pricing.
     - `fixtures_tests.rs` (~180L, `#[cfg(test)]`): Shared `FixedMarket` and `SingleEvent` test doubles and runner helpers.
     - `lifecycle_tests.rs` (~390L, `#[cfg(test)]`): Composition, filter, drop, fill-policy, and entry-validation tests.
     - `hedging_tests.rs` (~410L, `#[cfg(test)]`): Hedging delta-mode, rehedge, and snapshot-only hedging tests.
     - `enrichment_tests.rs` (~480L, `#[cfg(test)]`): APP-13 enrichment degradation and pricing-model attribution tests.
   - **`cs-backtest/src/engine/matrix/`** (replaces 2,216L `matrix.rs`):
     - `mod.rs` (~220L): `MatrixBacktestResult`, preflight config/port validation, `BatchRunner::try_run` dispatch, and outcome aggregation.
     - `event_execution.rs` (~260L): `EventExecutionContext` and per-event shared-snapshot vehicle execution (`execute_event_across_vehicles`, `entry_iv_ratio_from_pricing`).
     - `fixtures_tests.rs` (~240L, `#[cfg(test)]`): Shared `SyntheticMarket`, `SingleEventEarnings`, and use-case builder test doubles.
     - `core_tests.rs` (~540L, `#[cfg(test)]`): Shared-snapshot, entry-floor, sign-inversion, density-fill, hedged-matrix, and straddle-symmetry tests.
     - `lifecycle_and_expiry_tests.rs` (~450L, `#[cfg(test)]`): Entry-metrics rejection, daily-marks conservation, and custom-expiry-slot tests.
     - `attribution_and_strike_tests.rs` (~550L, `#[cfg(test)]`): Delta-selector rejection, unhedged attribution, APP-13 degradation, and 4-strike tests.
2. **Boundaries and dependency direction (R3, R4):**
   - `cs-domain` gains only pure trait-object port pairing (`OptionDataPorts`, zero new deps).
   - `cs-backtest` adds `tokio = { workspace = true }` (allowed external async runtime; zero `polars`/`clap`/vendor deps).
   - `cs-app` remains the sole composition root mapping `DataSourceConfig` → `OptionDataPorts` / `OptionBarRepository`.
3. **Interfaces (R5, R7, R8, R11):**
   - `OptionDataPorts` (`cs-domain`): `chain_only(Arc<dyn OptionChainRepository>)`, `from_combined(Arc<dyn OptionsDataRepository>)`, `new(Arc<dyn OptionChainRepository>, Option<Arc<dyn OptionBarRepository>>)`. Production callers: `cs-app::RepositoryFactory`, `cs-backtest::BacktestUseCase`, `cs-position::HedgingEngine`.
   - `HedgingEngine::simulate_hedge_path`, `simulate_with_hedging`, `simulate_with_hedging_prepriced` (`cs-position`): take `options: &OptionDataPorts` (or `OptionDataPorts` by value). Production caller: `cs-backtest::runner::simulate_and_finalize_trade`.
   - `BacktestUseCase::new` (`cs-backtest`): takes `(Box<dyn EarningsRepository>, OptionDataPorts, Arc<dyn EquityDataRepository>, BacktestDependencies)` (replaces redundant `new` + `from_shared`). Production caller: `cs-app::UseCaseFactory::wire_backtest_use_case`.
   - `BacktestDependencies::selector`: `Arc<dyn StrikeSelector>` (was `Box<dyn StrikeSelector>`). Production caller: `cs-backtest::matrix::execute_structured_vehicles`.
   - `BatchRunner::try_run` (`cs-backtest`): owned `items: Vec<T>`, `parallel: bool`, `f: F` where `F: Fn(T) -> Fut + Send + Sync + Clone + 'static` (or `Arc<F>`), `Fut: Future<Output = Result<R, E>> + Send + 'static`. Production caller: `cs-backtest::matrix::execute_structured_vehicles`. Unused `BatchRunner::run` is deleted (R11).
   - `RepositoryFactory::create_option_ports` + `create_option_bars_repo` (`cs-app`): replaces `create_options_repo` / updates `create_market_data_repos` so backtests get `OptionDataPorts` and bar-only studies get `Arc<dyn OptionBarRepository>` (failing fast on IB).
4. **Error handling (R6):**
   - Missing `OptionBarRepository` with `DeltaComputation::HistoricalAverageIV`: rejected at start of `BacktestUseCase::execute_structured_vehicles` with `BacktestError::Config(...)` (and in `HedgingEngine::simulate_hedge_path` with `HedgeError::Unavailable(...)`).
   - IB source passed to `atm-iv`, `minute-aligned-iv`, or `pricing-study`: rejected at startup in `RepositoryFactory::create_option_bars_repo` with a clear error before loading data.
   - `BatchRunner::try_run`: propagates the first `Err(E)` cleanly and re-throws any worker panic via `std::panic::resume_unwind(join_err.into_panic())` — zero swallowed errors or silent fallbacks.
5. **Reuse and removal (R1, R2, R9):**
   - Deletes monolithic `backtest_use_case.rs`, `runner.rs`, `matrix.rs` (replaced by directory modules).
   - Deletes unused `BatchRunner::run`, redundant `BacktestUseCase::from_shared`, and (under `D-S04-1 = A`) the `Unsupported` `impl OptionBarRepository for IbOptionsRepository`.
   - Reuses existing `OptionChainRepository`, `OptionBarRepository`, `BacktestError::Config`, and `HedgeError::Unavailable`.
6. **Tests and checks (R12):**
   - Red-phase tests:
     1. `BatchRunner` multi-thread concurrency test using a `std::sync::Barrier` (or atomic peak in-flight counter + blocking `std::thread::sleep`) proving `parallel: true` genuinely overlaps blocking work (fails on current `try_join_all`!) and returns results in exact input order even when later items finish first, plus error propagation and `parallel: false` equivalence.
     2. Snapshot-only `OptionChainRepository` (no `OptionBarRepository` impl!) end-to-end `BacktestUseCase` test proving unhedged and non-`HistoricalAverageIV` hedged backtests succeed, while `DeltaComputation::HistoricalAverageIV` fails fast with `BacktestError::Config` before loading/simulating trades.
     3. Deterministic event-ordering test proving unsorted earnings events produce identical result order under both `parallel: false` and `parallel: true`.
   - Red-phase architecture guards in `scripts/check_arch.sh` (all 3 fail before S04 and pass after):
     1. `no join_all/try_join_all in cs-backtest/src/engine/batch.rs`
     2. `no OptionsDataRepository in cs-position/src/hedging/engine.rs or cs-backtest/src/engine/`
     3. `no engine god files` (`<= 600` lines per `*.rs` file in `cs-backtest/src/engine/{backtest_use_case,runner,matrix}` and monolithic `backtest_use_case.rs`/`runner.rs`/`matrix.rs` absent).

---

## Implementation Plan (Logical Steps)

### Step 1 — Hedging & Backtest Option Port Decoupling (`s01`, `D6 = A`, `D-S04-1`)
- **Red phase:**
  - Add the `no OptionsDataRepository` check in `scripts/check_arch.sh` targeting `cs-position/src/hedging/engine.rs` and `cs-backtest/src/engine/` — verify it fails on current `HEAD`.
  - Write a snapshot-only test double implementing ONLY `OptionChainRepository` (NOT `OptionBarRepository`) in `cs-backtest` verifying: (a) unhedged and `CurrentMarketIV` hedged backtests succeed, and (b) `HistoricalAverageIV` fails fast with `BacktestError::Config` — verify it fails to compile/run before port decoupling.
- **Green phase:**
  - `cs-domain/src/repositories.rs` & `cs-domain/src/lib.rs`: add `OptionDataPorts { pub chain: Arc<dyn OptionChainRepository>, pub bars: Option<Arc<dyn OptionBarRepository>> }` with `chain_only`, `from_combined`, and `new`, and re-export from `cs_domain`.
  - `cs-position/src/hedging/engine.rs` & `cs-position/tests/position_mechanics.rs`: update `HedgingEngine::simulate_hedge_path`, `simulate_with_hedging`, `simulate_with_hedging_prepriced` to accept `OptionDataPorts` (using `options.chain` for chain pricing & `CurrentMarketIV`, and `options.bars.as_ref()` for `HistoricalAverageIV`, returning `HedgeError::Unavailable` if `None`).
  - `cs-backtest/src/engine/{runner,backtest_use_case,matrix}` & `cs-backtest/tests/read_failures_stay_loud.rs`: replace `Arc<dyn OptionsDataRepository>` with `OptionDataPorts` in `BacktestUseCase`, `simulate_and_finalize_trade`, and `execute_priced_trade`; unify `BacktestUseCase::new` to take `OptionDataPorts` (removing `from_shared`); add startup validation in `execute_structured_vehicles` rejecting `HistoricalAverageIV` with `BacktestError::Config` when `self.options.bars.is_none()`.
  - `cs-app/src/{repository_factory.rs,use_case_factory.rs,run.rs}`: add `create_option_ports` (returning `bars: None` for `DataSourceConfig::Ib`, `Some(...)` for `Demo`/`Finq`) and `create_option_bars_repo` (rejecting `Ib` at startup with clear error); wire `UseCaseFactory::wire_backtest_use_case` via `create_option_ports` and `create_atm_iv` / `create_minute_aligned_iv` / `run_pricing_study` via `create_option_bars_repo`.
  - `cs-data-ib/src/ib_options_repo.rs` & `cs-data-ib/tests/ib_error_and_contract.rs`: delete `impl OptionBarRepository for IbOptionsRepository` and its 2 obsolete `Unsupported` test assertions (`D-S04-1 = A`).

### Step 2 — Real Bounded Concurrency in `BatchRunner` & Deterministic Ordering (`APP-15`, `D4 = A`, `s06` obs. 3, `D-S04-2`)
- **Red phase:**
  - Add the `no join_all/try_join_all in cs-backtest/src/engine/batch.rs` check in `scripts/check_arch.sh` — verify it fails on current `HEAD`.
  - Add `#[tokio::test(flavor = "multi_thread", worker_threads = 2)]` test in `cs-backtest/src/engine/batch.rs` using a 2-thread `std::sync::Barrier` (with timeout or atomic overlap check) inside blocking work — verify it deadlocks/fails on `try_join_all` before the change.
  - Add a test in `cs-backtest` feeding reverse-ordered earnings events to `BacktestUseCase::execute` under both `parallel: false` and `parallel: true` and asserting identical sorted output order — verify it fails before deterministic sorting.
- **Green phase:**
  - `cs-backtest/Cargo.toml`: add `tokio = { workspace = true }` to `[dependencies]`.
  - `cs-backtest/src/engine/batch.rs`:
    - Delete unused `BatchRunner::run`.
    - Implement `BatchRunner::default_concurrency() -> usize` (`std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).max(1)`).
    - Implement `BatchRunner::try_run<T, F, Fut, R, E>(items: Vec<T>, parallel: bool, f: F) -> Result<Vec<R>, E>` (plus `try_run_with_concurrency` if needed by tests, or `pub(crate)`):
      - `parallel == false`: sequential `for item in items { results.push(f(item).await?); }`.
      - `parallel == true` with `Ok(handle) = tokio::runtime::Handle::try_current()`: `futures::stream::iter(items.into_iter().enumerate()).map(|(idx, item)| ... tokio::task::spawn_blocking(move || handle.block_on(fut)) ...).buffer_unordered(concurrency).try_collect::<Vec<(usize, R)>>().await?`, then `indexed.sort_by_key(|(idx, _)| *idx)` and strip indices. On `JoinError`, resume panic via `std::panic::resume_unwind` if panicked.
      - `parallel == true` outside a Tokio runtime (`Err(_)`): `futures::stream::iter(...).buffer_unordered(concurrency)` with index restoration so `tokio_test::block_on` callers never panic.
  - `cs-backtest/src/config/compose.rs`: change `BacktestDependencies::selector` and `build_strike_selector` from `Box<dyn StrikeSelector>` to `Arc<dyn StrikeSelector>`. Update test constructors in `cs-backtest`.
  - `cs-backtest/src/config/execution.rs`: update the doc comment on `ExecutionConfig::parallel`.
  - `cs-backtest/src/engine/backtest_use_case`: sort `filtered_events` deterministically by `(entry_datetime, symbol, earnings_date, earnings_time_rank)` at the end of `load_and_filter_events`.
  - `cs-backtest/src/engine/matrix`: build `Arc<EventExecutionContext>` and pass owned `filtered_events` into `BatchRunner::try_run`.

### Step 3 — Split `cs-backtest/src/engine/` God Files (`APP-18` engine scope, `D2 = A`, `D-S04-2`)
- **Red phase:**
  - Add the `no engine god files` check in `scripts/check_arch.sh` (`<= 600` lines per `*.rs` in `cs-backtest/src/engine/{backtest_use_case,runner,matrix}`, failing if monolithic `backtest_use_case.rs`, `runner.rs`, or `matrix.rs` exist) — verify it fails on current `HEAD`.
- **Green phase:**
  - Replace `cs-backtest/src/engine/backtest_use_case.rs` with `cs-backtest/src/engine/backtest_use_case/{mod.rs,results.rs,results_tests.rs}`.
  - Replace `cs-backtest/src/engine/runner.rs` with `cs-backtest/src/engine/runner/{mod.rs,rules.rs,entry_pricing.rs,fixtures_tests.rs,lifecycle_tests.rs,hedging_tests.rs,enrichment_tests.rs}`.
  - Replace `cs-backtest/src/engine/matrix.rs` with `cs-backtest/src/engine/matrix/{mod.rs,event_execution.rs,fixtures_tests.rs,core_tests.rs,lifecycle_and_expiry_tests.rs,attribution_and_strike_tests.rs}`.
  - Keep all new submodules private (`mod`), with explicit re-exports in each `mod.rs` (zero `pub use *`, zero new public paths).
  - Verify `scripts/check_arch.sh` passes with every new engine file `<= 600` lines and `PROD_MAX=27` unchanged.

### Step 4 — Initiative Doc Updates (Uncommitted)
- Update `STATUS.md`, `README.md`, `audits/AUDIT-nothing-stale.md`, `sessions/S04-engine-split-parallel-and-hedging-ports.md`, and `sessions/S04-plan.md` (`## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Claude Code), 2026-12-29.
- **HEAD == Base Commit (`756623e`), all changes uncommitted:** yes. Nothing was staged or committed.

### Red-Phase Failure Outputs

All three new guards failed on the unchanged code:

```text
FAIL no join_all/try_join_all in engine/batch.rs
FAIL no OptionsDataRepository in the hedging or backtest engine
FAIL no engine god files (<= 600 lines per file)
```

- Ordering (`results_are_ordered_by_entry_then_symbol_in_both_modes`): `parallel: false`, `left: ["CCC", "BBB", "AAA"]`, `right: ["AAA", "BBB", "CCC"]`.
- Concurrency (a first version of the batch test, written against the old signature): `work never overlapped`, `left: 1`, `right: 2`.
- Snapshot-only source (`snapshot_only_source_runs_all_but_historical_average_iv`): did not compile (`cannot find trait OptionChainRepository`, `cannot find type OptionDataPorts`, `cannot find function make_use_case_with_ports`).

### Files Modified (Grouped by Step)

1. **Option ports (`s01`):** `cs-domain/src/{repositories.rs,lib.rs}` (`OptionDataPorts`); `cs-position/src/hedging/engine.rs` and `tests/position_mechanics.rs`; `cs-backtest/src/engine/` callers and `tests/read_failures_stay_loud.rs`; `cs-app/src/{repository_factory.rs,use_case_factory.rs,run.rs}` (`create_option_ports`, `create_option_bars_repo`; `create_options_repo`, `create_market_data_repos` and `BacktestUseCase::from_shared` removed); `cs-data-ib/src/ib_options_repo.rs` (the `Unsupported` bar stub removed) and its test.
2. **Concurrency and order (`APP-15`, `s06` obs. 3):** `cs-backtest/{Cargo.toml,src/engine/batch.rs}`, `Cargo.lock`, `src/config/{compose.rs,execution.rs}`, the event sort in `load_and_filter_events`.
3. **Split (`APP-18`):** `backtest_use_case.rs`, `runner.rs` and `matrix.rs` became the directories named in `## Design`. The largest file is 568 lines. `scripts/check_arch.sh` section 6 holds the three guards.

Tests removed: `app08_ib_unsupported_bar_methods_are_not_not_found`, because the methods it checked no longer exist (`D-S04-1 = A`). In the three split files the test count (6, 22, 13) and the number of assertion lines (29, 63, 100) are the same before and after.

### Verification & Parity Outputs

- `CARGO_LOCKED=1 CHECK_BASE=756623e bash scripts/check.sh full`: exit 0; 53 suite results, 1005 passed, 0 failed, 14 ignored (baseline 15); all architecture checks passed, including section 6.
- Reference runs, taken before the first edit, after Step 2 and at the end. The counted tables are identical each time:
  - Demo: same (68 lines compared).
  - Reference config: same (80 lines compared).
  - Attribution, sticky strike: same (80 lines compared); the attribution totals are the same.
  - Matrix, all default vehicles: same (28 lines compared).
- Extra check on real data: `backtest` and `matrix` without `--no-parallel` print the same tables as the sequential "before", and `Sample Trades` is now in the same order in both modes.

### Significant Results

None. The only visible change is the order of `Sample Trades`, which `CONSTRAINTS.md` does not count.

### Checks Not Run

- No run against real Interactive Brokers (IB) data, because there is none on this machine. A unit test builds the IB source on an empty folder and checks that it has no bar port and that bar-only commands reject it.
- The speed gain from `parallel` was not measured. A test shows that two blocking items overlap.

### Deviations / Out-of-Scope Observations

- `BatchRunner` has a private `concurrency()` and no public `default_concurrency` or `try_run_with_concurrency`, because nothing outside needs them (R11).
- The per-event work is a method, `EventExecutionContext::execute_event_across_vehicles`, not an inline closure.
- The new port and order tests are in `tests/read_failures_stay_loud.rs`, to reuse its fixtures.
- In parallel mode, when one event returns a fatal read error, events already running on blocking threads finish before the runtime shuts down. Their results are discarded.
- Observed, not changed: `simulate_with_hedging` (the variant that prices the entry itself) has no caller, and `execute_priced_trade` is called only by tests. Both predate this session.

---

## Validation Report

- **Validator:** Gemini Neon (Medium) — 2026-12-29
- **Verdict:** **PASS** (awaiting owner commit approval)

### Audit Checklist

- **Git & Preflight:** Confirmed `HEAD == 756623e91289162b2d4dda9f12553c6280ae4386` (`756623e`, branch `refactor/nothing-stale`) and all changes are uncommitted.
- **Owner Decisions (`D2`, `D4`, `D6`, `D-S04-1`, `D-S04-2`):** All implemented faithfully.
  - `D2 = A`: `cs-backtest/src/engine/{backtest_use_case,runner,matrix}.rs` split into focused directory modules (max file length 567 lines, `<= 600` guard); `cs-backtest/src/investment/` untouched.
  - `D4 = A` & `D-S04-2 = A`: `tokio = { workspace = true }` added to `cs-backtest/Cargo.toml`; `BatchRunner::try_run` uses bounded `spawn_blocking` + `buffer_unordered(concurrency)` inside Tokio and restores exact input order by index; unused `BatchRunner::run` deleted; `BacktestDependencies::selector` changed to `Arc<dyn StrikeSelector>`; `load_and_filter_events` sorts deterministically by `(entry_datetime, symbol, earnings_date, earnings_time as u8)` (closing `s06` obs. 3); all new engine submodules private (`mod`) with explicit re-exports; 3 fail-closed engine guards added in `scripts/check_arch.sh` section 6.
  - `D6 = A` & `D-S04-1 = A`: `OptionDataPorts { chain, bars }` added in `cs-domain/src/repositories.rs` and threaded through `HedgingEngine`, `runner`, and `BacktestUseCase::new` (`from_shared` removed); `HistoricalAverageIV` with `bars: None` rejected at startup with `BacktestError::Config` (`matrix/mod.rs:64-82`) and in `HedgingEngine` with `HedgeError::Unavailable` (`cs-position/src/hedging/engine.rs:183-187`); `Unsupported` `impl OptionBarRepository for IbOptionsRepository` and its 2 obsolete assertions deleted; `RepositoryFactory::create_option_ports` returns `bars: None` for IB and `create_option_bars_repo` rejects IB at startup (`cs-app/src/repository_factory.rs:50-75`).
- **Spec Rules (`SPEC-nothing-stale.md` R4):** All three R4 requirements verified against the diff and live checks.
- **Guards & Tests:** `scripts/check_arch.sh` section 6 uses `set -euo pipefail` with `absent()` checking `$rc -eq 1`, failing closed on both matches (`rc=0`) and unreadable paths (`rc=2`). Zero new `#[ignore]`, `#[allow(..)]`, `todo!()`, or `unimplemented!()`; `PROD_MAX=27` unchanged. Only intentionally removed test is `app08_ib_unsupported_bar_methods_are_not_not_found` (testing deleted methods per `D-S04-1 = A`).
- **Scope:** Strictly held to S04; zero scope creep.
- **Parity & Significant Results:** Zero number movement across all 4 reference runs; sequential and parallel modes produce byte-identical tables and `Sample Trades` order. No significant-result entry required.
- **Docs & Links:** Zero broken relative links across `work/active/2026-12-26-01-cleanup-06-nothing-stale/` (`BROKEN_LINKS: []`). Minor non-blocking note for `commit`: update `audits/AUDIT-nothing-stale.md` section 2 rows for `s01` and `s06` obs. 3 alongside finalizing S04 status to `Done`.

### `clean-design` Checklist (R1–R12)

| Rule | Answer | Evidence (`file:line`) |
|---|---|---|
| R1 | **yes** | Searched `OptionDataPorts\|OptionsDataRepository\|create_options_repo\|create_market_data_repos\|BatchRunner::run\|join_all\|try_join_all\|BacktestUseCase::from_shared` across `cs-*/src`, `cs-*/tests`, `scripts/`. Single owner for `OptionDataPorts` (`cs-domain/src/repositories.rs:279`), option port wiring (`cs-app/src/repository_factory.rs:31,64`), and batch execution (`cs-backtest/src/engine/batch.rs:19`). |
| R2 | **yes** | Monolithic `backtest_use_case.rs`, `runner.rs`, `matrix.rs` deleted; `BatchRunner::run`, `BacktestUseCase::from_shared`, `RepositoryFactory::{create_options_repo,create_market_data_repos}`, and `impl OptionBarRepository for IbOptionsRepository` deleted. |
| R3 | **yes** | No CLI/Python/notebook logic added; `cs-app/src/run.rs:98-99` only wires `RepositoryFactory::create_option_bars_repo` and `create_equity_repo`. |
| R4 | **yes** | `scripts/check_dependencies.py` (4/4 OK) and `scripts/check_public_api.sh` (87 files clean); `cs-domain` adds only pure trait-object pairing; vendor wiring stays in `cs-app/src/repository_factory.rs:31-75`. |
| R5 | **yes** | `OptionDataPorts` encodes optional day bars explicitly in the type (`cs-domain/src/repositories.rs:279-282`), eliminating IB's runtime `Unsupported` stub; invalid bar-requiring configs fail fast (`cs-backtest/src/engine/matrix/mod.rs:64-82`, `cs-app/src/repository_factory.rs:64-75`). |
| R6 | **yes** | Missing bars return `BacktestError::Config` at startup (`matrix/mod.rs:77-81`) and `HedgeError::Unavailable` in `HedgingEngine` (`cs-position/src/hedging/engine.rs:183-187`); `BatchRunner::try_run` propagates first `Err(E)` and unwinds worker panics (`cs-backtest/src/engine/batch.rs:47`). |
| R7 | **yes** | `ExecutionConfig::parallel: true` genuinely overlaps blocking work on worker threads (2.47× faster on matrix reference run); `IbOptionsRepository` no longer advertises `OptionBarRepository`. |
| R8 | **yes** | Snapshot-only and combined option repositories work identically through `OptionDataPorts` (`cs-backtest/tests/read_failures_stay_loud.rs:882-918`); `BatchRunner::try_run` yields identical ordered output in sequential and parallel modes, inside and outside Tokio (`cs-backtest/src/engine/batch.rs:70-106`). |
| R9 | **yes** | Exhaustive matches on `DataSourceConfig` (`cs-app/src/repository_factory.rs:35-59`) and `DeltaComputation` (`cs-position/src/hedging/engine.rs:172-196`). |
| R10 | **yes** | Every new/modified module has a single one-sentence job and `<= 567` lines: `batch.rs` (bounded concurrent/sequential fallible batch runner), `backtest_use_case/mod.rs` (use-case wiring & deterministic event loading), `backtest_use_case/results.rs` (`BacktestResult` aggregation stats), `runner/mod.rs` (trade simulation/finalization orchestration), `runner/rules.rs` (market/trade rule evaluation), `runner/entry_pricing.rs` (density window & fill-policy entry pricing), `matrix/mod.rs` (matrix validation, dispatch & aggregation), `matrix/event_execution.rs` (per-event shared-snapshot vehicle execution). |
| R11 | **yes** | Every new public item (`OptionDataPorts::{new,chain_only,from_combined}`, `RepositoryFactory::{create_option_ports,create_option_bars_repo}`) has production callers (`cs-app/src/repository_factory.rs:40,43,53`, `cs-app/src/use_case_factory.rs:47,62,75`, `cs-app/src/run.rs:98`); `BatchRunner::concurrency()` kept private. |
| R12 | **yes** | All 3 `scripts/check_arch.sh` section 6 guards (`:408-436`) and behavior tests failed before S04 and pass after; `absent()` fails closed on both matches and missing/unreadable paths. |

### Independent Verification Outputs

- **`CARGO_LOCKED=1 CHECK_BASE=756623e bash scripts/check.sh full`:** exit 0 (35s); `workspace test totals: 43 suites, 887 passed, 0 failed, 14 ignored (ceiling 15)`; experimental-cli tests passed (113 passed, 0 failed); `library_examples: ok`; `guard: ok`; all 6 sections of `scripts/check_arch.sh` passed.
- **Reference runs (independent re-run):**
  - Demo: `diff -u fixtures/demo_golden.txt` clean (`DEMO_MATCHES_GOLDEN=OK`).
  - Reference config (`--no-parallel` vs default parallel): `Total Opportunities 9`, `Trades Entered 8`, `Total P&L $66.55`, `Mean Return -11.00%`; `REF_SEQ_EQ_PAR=OK` (byte-identical tables and `Sample Trades` order); wall time `5.27s` sequential → `4.04s` parallel.
  - Attribution, sticky strike: `total_gamma_pnl: -25.5`, `total_gross_delta_pnl: 103.8`, `total_hedge_delta_pnl: 0`, `total_net_delta_pnl: 103.8`, `total_theta_pnl: 2597.98`, `total_unexplained: -1571.79`, `total_vega_pnl: -1043.66` (identical).
  - Matrix, all default vehicles (`--no-parallel` vs default parallel): `Opportunities: 99 | Executed: 91 | Dropped: 8`, all 11 vehicle rows identical; `MATRIX_SEQ_EQ_PAR=OK`; wall time `18.05s` sequential → `7.32s` parallel (~2.47× speedup).

### Blocking Issues

None.

### Checks Still Not Run

- **Real Interactive Brokers (IB) data run:** No IB dataset is present on this machine. Covered instead by unit tests (`ib_source_has_no_day_bars_and_bar_commands_reject_it` in `cs-app/src/repository_factory.rs` and `snapshot_only_source_runs_all_but_historical_average_iv` in `cs-backtest/tests/read_failures_stay_loud.rs`). *(Note: the Implementer's second unrun check — parallel speedup measurement — was run during validation above: `matrix` sped up from `18.05s` to `7.32s` and `backtest` from `5.27s` to `4.04s`.)*

### Provisional Review Notes Logged

- [`s04-unused-simulate-with-hedging-and-test-only-execute-priced-trade.md`](../../../review/2026-12-29/s04-unused-simulate-with-hedging-and-test-only-execute-priced-trade.md) — pre-existing unused `simulate_with_hedging` and test-only `execute_priced_trade` (`clean-design` R11).
