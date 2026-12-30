# Execution Plan: S01 — Domain ports, infrastructure cleanup, and earnings adapters

- **Session Card:** [`S01-domain-ports-and-infra-cleanup.md`](S01-domain-ports-and-infra-cleanup.md)
- **Implements Spec:** [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md) (`R1`, `R7`)
- **State:** `Committed`
- **Target Branch:** `refactor/layers-hold`
- **Base Commit:** `0c283bd` (`refactor/one-definition`)
- **Numbers Move:** No (`fixtures/demo_golden.txt` SHA-256 and `configs/reference.toml` baseline must remain identical)
- **Pre-existing Planning Doc Edits (Planner activation):** `work/input/05-layers-hold/` moved to `work/active/2026-12-26-01-cleanup-05-layers-hold/` with bidirectional links updated in `work/README.md`, `work/specs/SPEC-layers-hold.md`, `work/specs/PROGRAM-review-remediation.md`, `work/input/2026-12-26-01-cleanup-06-nothing-stale/{README,STATUS}.md`, and `work/active/2026-12-26-01-cleanup-05-layers-hold/{README,STATUS}.md` (uncommitted; to be included in the S01 commit or committed as activation prep before `implement` per owner preference).
- **Roles:**
  - **Planner:** Gemini Neon (2026-12-28)
  - **Implementer:** Claude Sonnet 5.6 (2026-12-28)
  - **Validator:** Gemini Neon (2026-12-28)

---

## Owner Decisions

All five initiative-level spec decisions (`D1`–`D5`) were already approved on 2026-12-28 (see [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md)). The three session-local design choices were approved by the owner on 2026-12-28 ("validated with plan recommendations"). The planning-doc moves go into the single S01 commit. The loud failure on malformed earnings rows was stated to the owner before approval.

| ID | Question | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D-S01-1` | How should `OptionsDataRepository` (`cs-domain/src/repositories.rs:213-274`) be split (`DOM-07`, `APP-09`)? | **A:** Split into two cohesive sub-traits — `OptionChainRepository` (3 snapshot methods: `get_option_bars_at_time`, `get_option_bars_at_time_within`, `get_option_bars_at_or_after_time`) and `OptionBarRepository` (2 bar methods: `get_option_bars`, `get_option_minute_bars`) — with blanket supertrait `pub trait OptionsDataRepository: OptionChainRepository + OptionBarRepository {}`, and move `get_available_expirations` / `get_available_strikes` (0 prod callers) to pure helpers `available_expirations(&[OptionBar], NaiveDate)` / `available_strikes(&[OptionBar], NaiveDate)`. Narrow consumers & test doubles to `OptionChainRepository` or `OptionBarRepository`; keep `BacktestUseCase` and `RepositoryFactory` on `OptionsDataRepository` (which upcasts natively on `rustc 1.97.1`).<br>**B:** Drop the `OptionsDataRepository` supertrait completely and split `RepositoryFactory` / `BacktestUseCase` to carry `Arc<dyn OptionChainRepository>` + `Option<Arc<dyn OptionBarRepository>>` now (removing `Unsupported` stubs from `IbOptionsRepository`, overlapping with S04 `cs-app` work). | **A** (clean ISP split without overlapping S04's `cs-app` facade refactor; narrows 12+ test doubles and all `cs-pricing`/`cs-position`/`cs-studies` consumers immediately) | **A** (owner, 2026-12-28) |
| `D-S01-2` | How far should `TradeResult` / `TradeResultMethods` simplification go (`DOM-07`)? | **A:** Remove `&mut self apply_hedge_results(...)` from `TradeResult` (`cs-domain/src/trade/result.rs:94-100`) and make it an inherent method on `StructuredTradeResult` (making `TradeResult` a pure read-only view trait), remove `+ Sized` from `CompositeTrade` (`cs-domain/src/trade/composite.rs:38`), and keep `BacktestResult<R: TradeResultMethods>` for the 3 tiny test structs (`PctResult`, `Hedged`, `DummyTrade`).<br>**B:** Everything in A, plus delete `TradeResultMethods` and specialize `BacktestResult` directly to `StructuredTradeResult` (rewriting the 3 test structs in `backtest_use_case.rs` and `run_contract_spec.rs` to use `StructuredTradeResult`). | **A** (directly resolves `DOM-07` mutation-on-read-trait and `CompositeTrade: Sized` with zero test churn; keeps `BacktestResult<R>` unit tests lightweight) | **A** (owner, 2026-12-28) |
| `D-S01-3` | Should `tracing` be removed completely from `cs-domain/Cargo.toml` once `tracing::warn!` is removed from `EarningsTime::parse` (`cs-domain/src/value_objects.rs:184`) (`DOM-11`, `LAY-12`)? | **A:** Remove `tracing::warn!` from `EarningsTime::parse`, drop `tracing` from `cs-domain/Cargo.toml`, and log unrecognised non-empty earnings-time strings at the adapter boundary in `cs-data/src/mappers/earnings.rs::parse_earnings_time`. Guard `cs-domain` against `tracing` in `scripts/check_arch.sh`.<br>**B:** Remove `tracing::warn!` from `EarningsTime::parse` and drop `tracing` from `cs-domain/Cargo.toml`, with no adapter-boundary warning log. | **A** (`cs-domain` becomes 100% free of `tracing` while preserving operator visibility when an adapter encounters an unrecognised timing string) | **A** (owner, 2026-12-28) |

---

## Finding Provenance & Phase 0 Discovery

### Finding Provenance

| Finding | Source Report | Layer / Crate | Live Status (2026-12-28) |
|---|---|---|---|
| `LAY-12` | [`01-workspace-layout-and-crate-architecture.md`](../../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md#L343) | `cs-domain` | `RepositoryError::{Io, Polars}` (`repositories.rs:14-19`) and unconditional `pub mod testing;` (`lib.rs:20`) still present |
| `DOM-11` | [`02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md#L613) | `cs-domain` | `RepositoryError::{Io, Polars}` and `tracing::warn!` in `EarningsTime::parse` (`value_objects.rs:184`) still present; `tracing` is in `cs-domain/Cargo.toml:17` |
| `DOM-07` | [`02-domain-model.md`](../../../review/2026-12-26/01-cleanup/02-domain-model.md#L589), [`s05-deferred-dom07-interface-hygiene.md`](../../../review/2026-12-28/s05-deferred-dom07-interface-hygiene.md) | `cs-domain`, `cs-backtest` | `OptionsDataRepository` mixes 7 read shapes; `TradeResult::apply_hedge_results` mixes mutation onto read trait (`result.rs:94-100`); `CompositeTrade: Sized` (`composite.rs:38`) |
| `APP-09` | [`05-application-layer-usecases-and-data-adapters.md`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L308) | `cs-domain`, `cs-data*` | `RepositoryError::Polars` still used; `get_available_expirations`/`get_available_strikes` duplicated in 3 adapters with 0 prod callers; snapshot vs. bar ports unsplit |
| `APP-10` | [`05-application-layer-usecases-and-data-adapters.md`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L314) | `cs-data`, `cs-data-earnings` | Case-sensitive `contains(&symbol)` in `earnings_repo.rs:115`, `custom_file_earnings.rs:104,176`, `demo_repos.rs:439`; duplicated Polars row-mapping in `earnings_repo.rs` & `custom_file_earnings.rs`; `.filter_map(|e| normalize_earnings_event(e).ok())` in `earnings_reader_adapter.rs:104` |

### Verified `file:line` Inventory

#### 1. `RepositoryError::{Polars, Io}` (21 `Polars` hits across 8 files; 8 `Io` hits across 6 files; 0 domain/engine prod callers)
- **Definition:** `cs-domain/src/repositories.rs:11-23` (`Io(#[from] std::io::Error)` at `:14-15`, `Polars(String)` at `:18-19`).
- **`RepositoryError::Polars` sites:**
  - `cs-data-finq/src/finq_error.rs:25` (`FlatfileError::Parquet`), `:185` (test)
  - `cs-data-finq/src/finq_options_repo.rs:173, 234, 265`
  - `cs-data-finq/tests/finq_error_contract.rs:43`
  - `cs-data/src/custom_file_earnings.rs:50, 64`
  - `cs-data/src/demo_repos.rs:55, 57, 115, 257, 259, 314, 353, 355`
  - `cs-data/src/earnings_repo.rs:62, 69`
  - `cs-studies/src/minute_aligned_iv_use_case.rs:776` (`#[cfg(test)]`)
  - `cs-studies/src/atm_iv_use_case.rs:432, 437` (`#[cfg(test)]`)
- **`RepositoryError::Io` sites:**
  - `cs-data-earnings/src/earnings_reader_adapter.rs:26` (`earnings_rs::Error::Io`)
  - `cs-data-finq/src/finq_error.rs:20` (`FlatfileError::Io`), `:183` (test)
  - `cs-data-finq/tests/finq_error_contract.rs:43`
  - `cs-data-ib/src/ib_error.rs:9` (`IbError::Io`)
  - `cs-data-ib/tests/ib_error_and_contract.rs:139, 144`
  - `cs-data/src/custom_file_earnings.rs:156` (`std::fs::read_to_string`)

#### 2. `cs-domain::testing` & `tracing` in `cs-domain`
- `cs-domain/src/lib.rs:20`: unconditional `pub mod testing;` (`cs-domain/src/testing.rs`, 713 lines).
- **Production `src/` usage of `cs_domain::testing`:** `0`.
- **Test-only consumer crates (5 downstream crates + `cs-domain` self-test):**
  - `cs-domain/src/rules/event.rs:50` (covered by `#[cfg(test)]`)
  - `cs-strategy/src/rules/evaluator.rs:328`
  - `cs-pricing/src/{condition_pricer.rs:884,967, historical_volatility.rs:200, iv_surface_builder.rs:336}`
  - `cs-position/src/hedging/{engine.rs:1037, delta_providers/historical_average_iv.rs:398}`
  - `cs-studies/src/{atm_iv_use_case.rs:401, minute_aligned_iv_use_case.rs:753, pricing_study.rs:726}`
  - `cs-backtest/src/engine/{runner.rs:1349,1591, matrix.rs:1885}`, `cs-backtest/tests/{read_failures_stay_loud.rs:5,19, deterministic_core_calculations_spec.rs:3}`
- **`tracing` in `cs-domain`:** `cs-domain/Cargo.toml:17` and `cs-domain/src/value_objects.rs:184` (the **only** `tracing::` call in the entire crate).

#### 3. `OptionsDataRepository`, `TradeResult`, `CompositeTrade`
- **`OptionsDataRepository` (`cs-domain/src/repositories.rs:213-274`):**
  - Snapshot-chain methods (`get_option_bars_at_time`: 6 prod callers; `get_option_bars_at_time_within`: 3 prod callers; `get_option_bars_at_or_after_time`: 1 prod caller).
  - Day/minute-bar methods (`get_option_bars`: 2 prod callers — `cs-studies/src/atm_iv_use_case.rs:160`, `cs-position/src/hedging/delta_providers/historical_average_iv.rs:88`; `get_option_minute_bars`: 3 callers — `within_from_minute_bars`, `cs-studies/src/minute_aligned_iv_use_case.rs:175`, `cs-studies/src/pricing_study.rs:402`).
  - Discovery methods (`get_available_expirations`, `get_available_strikes`): **0** production callers outside adapters/tests; only tested in `cs-data-finq/src/finq_options_repo.rs:357`, `cs-backtest/src/engine/matrix.rs:2023`, `cs-data-ib/tests/ib_error_and_contract.rs`, and `cs-data-finq/tests/{finq_error_contract,within_adapter_contract}.rs`.
  - Production impls: `DemoOptionsRepository`, `FinqOptionsRepository`, `IbOptionsRepository` (+ `StubOptionsRepo`, `FaultInjectingOptionsRepo` in `cs-domain/src/testing.rs`).
  - Test-only impls (12): `MinuteRepo` (`cs-domain`), `NoData`/`BarCloseMockRepo`/`StubRepo`/`DummyOptions`/`EmptyOptions`/`Snapshot`/`DayBars`/`MockOptionsRepo` (`cs-position`), `FixedMarket`/`SyntheticMarket`/`ExitCountingMarket`/`SharedMarket`/`CustomStrikeMarket` (`cs-backtest`).
- **`TradeResult` (`cs-domain/src/trade/result.rs:13, 94-100`):**
  - Sole implementor: `StructuredTradeResult` (`cs-domain/src/entities/structured_result.rs:231`).
  - `apply_hedge_results` callers: 1 prod (`cs-backtest/src/engine/runner.rs:329`), 4 test (`cs-position/tests/position_mechanics.rs:265`, `cs-domain/src/entities/structured_result.rs:575,617`, `cs-domain/src/entities/cost_impls.rs:94`) — all on concrete `StructuredTradeResult`.
- **`CompositeTrade` (`cs-domain/src/trade/composite.rs:38`):**
  - Currently `pub trait CompositeTrade: Sized + Send + Sync`; none of its 3 methods require `Sized`.

#### 4. Earnings Adapters (`APP-10`)
- `cs-data/src/earnings_repo.rs:75-145` & `cs-data/src/custom_file_earnings.rs:68-137`: verbatim duplicated Polars column extraction and row-to-`EarningsEvent` loop; case-sensitive `filter_symbols.contains(&symbol)` at `:115` and `:104`.
- `cs-data/src/custom_file_earnings.rs:175-179` (JSON) & `cs-data/src/demo_repos.rs:439` (CSV): case-sensitive symbol filtering; `demo_repos.rs:398` calls `EarningsTime::parse` directly instead of `crate::mappers::earnings::parse_earnings_time`.
- `cs-data-earnings/src/mapper.rs:21-43`: `normalize_earnings_event` returns `Result<EarningsEvent, RepositoryError>` but currently never returns `Err(...)` (silently drops negative/overflow `market_cap_millions` via `.and_then(...to_u64())` and accepts empty symbols).
- `cs-data-earnings/src/earnings_reader_adapter.rs:103-106`: `.filter_map(|e| normalize_earnings_event(e).ok()).collect()` silently drops any `Err`.

---

## Implementation Plan (Logical Steps)

### Step 1 — Red-Phase Architecture Guards & Failing Unit Tests
1. Add guards to `scripts/check_arch.sh` (under Section 3):
   - `strip_comments_check "no RepositoryError::Polars in cs-domain" '\bPolars\(' cs-domain/src/repositories.rs`
   - `strip_comments_check "no RepositoryError::Io in cs-domain" '\bIo\(' cs-domain/src/repositories.rs`
   - `strip_comments_check "no tracing in cs-domain" '\btracing::|use tracing\b' cs-domain/src/` (confirming `D-S01-3`)
   - `strip_comments_check "no unconditional pub mod testing in cs-domain" '^pub mod testing;' cs-domain/src/lib.rs` (or a Python check verifying `pub mod testing;` is preceded by `#[cfg(any(test, feature = "test-support"))]`)
   - `prod_code_check "no filter_map ok on normalize_earnings_event" 'normalize_earnings_event\(.*\)\.ok\(\)' cs-data-earnings/src/`
   - Run `bash scripts/check_arch.sh` and record exact red-phase failures.
2. Add failing unit tests first:
   - In `cs-data/src/custom_file_earnings.rs` & `cs-data/src/earnings_repo.rs`: case-insensitive symbol filtering (e.g. querying `Some(&["aapl".to_string()])` matches `"AAPL"` in both Parquet and JSON).
   - In `cs-data-earnings/src/mapper.rs` & `cs-data-earnings/src/earnings_reader_adapter.rs`: malformed event (empty/whitespace symbol or negative `market_cap_millions`) returns `Err(RepositoryError::Parse(_))` and is propagated (not dropped) by `EarningsReaderAdapter`.
   - Run targeted `cargo test -p cs-data -p cs-data-earnings` and record exact red-phase failures.

### Step 2 — Remove `RepositoryError::{Polars, Io}` (`LAY-12`, `DOM-11`, `APP-09`)
1. Edit `cs-domain/src/repositories.rs`: delete `Io(#[from] std::io::Error)` and `Polars(String)` from `RepositoryError`. Keep `NotFound(String)`, `Parse(String)`, `Storage(String)`, `Unsupported(String)`.
2. Update all 21 `RepositoryError::Polars(...)` and 8 `RepositoryError::Io(...)` sites to `RepositoryError::Storage(...)`:
   - `cs-data/src/{demo_repos.rs, earnings_repo.rs, custom_file_earnings.rs}` (for `std::fs::read_to_string`: `.map_err(|e| RepositoryError::Storage(format!("IO error: {e}")))`)
   - `cs-data-finq/src/{finq_error.rs, finq_options_repo.rs}` and `cs-data-finq/tests/finq_error_contract.rs`
   - `cs-data-ib/src/ib_error.rs` and `cs-data-ib/tests/ib_error_and_contract.rs`
   - `cs-data-earnings/src/earnings_reader_adapter.rs`
   - `cs-studies/src/{atm_iv_use_case.rs, minute_aligned_iv_use_case.rs}` (`#[cfg(test)]` stubs & assertions)
3. Update `cs-data-finq/src/finq_error.rs` unit tests so `FlatfileError::Io` and `FlatfileError::Parquet` assert `RepositoryError::Storage(_)` while still preserving context and message detail (e.g. `"denied"` / `"corrupt"`).

### Step 3 — Feature-Gate `cs-domain::testing` & Remove `tracing` from `cs-domain` (`LAY-12`, `DOM-11`)
1. Edit `cs-domain/Cargo.toml`:
   - Add `[features]` with `test-support = []`.
   - Remove `tracing = { workspace = true }` (per `D-S01-3`).
2. Edit `cs-domain/src/lib.rs:20`: gate `pub mod testing;` with `#[cfg(any(test, feature = "test-support"))]`.
3. Add `cs-domain = { workspace = true, features = ["test-support"] }` under `[dev-dependencies]` in the 5 downstream crates that use `cs_domain::testing` in tests:
   - `cs-strategy/Cargo.toml`
   - `cs-pricing/Cargo.toml`
   - `cs-position/Cargo.toml`
   - `cs-studies/Cargo.toml`
   - `cs-backtest/Cargo.toml`
4. Edit `cs-domain/src/value_objects.rs:184`: remove `tracing::warn!` from `EarningsTime::parse` (and update doc comment accordingly).
5. Per `D-S01-3 = A`: in `cs-data/src/mappers/earnings.rs::parse_earnings_time`, log `tracing::warn!(text = s, "unrecognised earnings time, treated as Unknown")` when `!s.trim().is_empty() && parsed == EarningsTime::Unknown`.

### Step 4 — Split `OptionsDataRepository` & Simplify `TradeResult` / `CompositeTrade` (`DOM-07`, `APP-09`)
*(Exact shape finalized once `D-S01-1` and `D-S01-2` are locked; written for recommended `A` / `A`)*
1. In `cs-domain/src/repositories.rs`:
   - Add pure chain-discovery helpers:
     - `pub fn available_expirations(bars: &[OptionBar], as_of_date: NaiveDate) -> Vec<NaiveDate>`
     - `pub fn available_strikes(bars: &[OptionBar], expiration: NaiveDate) -> Vec<Strike>`
     - Add unit tests for both helpers (sorted, deduplicated, `exp > as_of_date`, invalid/non-positive strikes filtered).
   - Split `OptionsDataRepository` into:
     - `pub trait OptionChainRepository: Send + Sync` (`get_option_bars_at_time`, `get_option_bars_at_time_within`, `get_option_bars_at_or_after_time`)
     - `pub trait OptionBarRepository: Send + Sync` (`get_option_bars`, `get_option_minute_bars`)
     - `pub trait OptionsDataRepository: OptionChainRepository + OptionBarRepository {}` + blanket `impl<T: OptionChainRepository + OptionBarRepository> OptionsDataRepository for T {}`.
   - Narrow `within_from_minute_bars<R: OptionBarRepository + ?Sized>`.
2. Update production adapters (`DemoOptionsRepository`, `FinqOptionsRepository`, `IbOptionsRepository`) and `cs-domain/src/testing.rs` (`StubOptionsRepo`, `FaultInjectingOptionsRepo`) to implement `OptionChainRepository` and `OptionBarRepository`, removing duplicated `get_available_expirations` / `get_available_strikes` impls.
3. Narrow consumer bounds and test doubles:
   - `OptionChainRepository`: `cs-pricing/src/condition_pricer.rs`, `cs-position/src/margin/bpr.rs`, `cs-position/src/attribution/{valuation.rs, daily_marks.rs, mod.rs, snapshot_collector.rs}`, `cs-position/src/hedging/{engine.rs, delta_providers/current_market_iv.rs}`, `cs-backtest/src/engine/{trade_simulator.rs, runner.rs, enrichment.rs}`, and all snapshot-only test doubles (`NoData`, `BarCloseMockRepo`, `StubRepo`, `DummyOptions`, `EmptyOptions`, `Snapshot`, `MockOptionsRepo`, `FixedMarket`, `SyntheticMarket`, `ExitCountingMarket`, `SharedMarket`, `CustomStrikeMarket`).
   - `OptionBarRepository`: `cs-studies/src/{atm_iv_use_case.rs, minute_aligned_iv_use_case.rs, pricing_study.rs}`, `cs-position/src/hedging/delta_providers/historical_average_iv.rs`, and bar-only test doubles (`MinuteRepo`, `DayBars`).
   - Update contract tests (`cs-data-finq/tests/{finq_error_contract,within_adapter_contract}.rs`, `cs-data-ib/tests/ib_error_and_contract.rs`, `cs-backtest/src/engine/matrix.rs:2023`, `cs-data-finq/src/finq_options_repo.rs:357`) to call `available_expirations`/`available_strikes` on fetched chains instead of removed trait methods.
4. In `cs-domain/src/trade/result.rs` & `cs-domain/src/entities/structured_result.rs`:
   - Remove `apply_hedge_results` from `TradeResult`; move it to an inherent `pub fn apply_hedge_results(...)` on `StructuredTradeResult`.
   - Update callers (`cs-backtest/src/engine/runner.rs:329`, tests) — they already hold `&mut StructuredTradeResult`, so calls remain `result.apply_hedge_results(...)` without importing `TradeResult` for mutation.
   - Remove unused `TradeResult` imports if clippy flags them (`cs-position/src/margin/bpr.rs:11`, `cs-cli/src/output/backtest.rs:11`).
5. In `cs-domain/src/trade/composite.rs:38`: change `pub trait CompositeTrade: Sized + Send + Sync` → `pub trait CompositeTrade: Send + Sync` (and add a compile-time `fn _assert_dyn_compatible(_: &dyn CompositeTrade) {}` test).

### Step 5 — Unify & Tighten Earnings Adapters (`APP-10`)
1. In `cs-data/src/mappers/earnings.rs`:
   - Add `pub fn matches_symbol_filter(symbol: &str, filter: Option<&[String]>) -> bool` using `eq_ignore_ascii_case`.
   - Add `pub fn dataframe_to_earnings_events(df: &DataFrame, symbols: Option<&[String]>) -> Result<Vec<EarningsEvent>, RepositoryError>` sharing the Polars column extraction, row validation, `matches_symbol_filter`, `parse_earnings_time`, `market_cap_as_u64`, and `EarningsEvent` construction.
2. Refactor `cs-data/src/earnings_repo.rs` (`ParquetEarningsRepository`) and `cs-data/src/custom_file_earnings.rs` (`CustomFileEarningsReader::load_from_parquet`) to call `dataframe_to_earnings_events(&df, symbols)?`.
3. Update `CustomFileEarningsReader::load_from_json` (`cs-data/src/custom_file_earnings.rs:175-179`) and `DemoEarningsRepository` (`cs-data/src/demo_repos.rs:398, 439`) to use `matches_symbol_filter` and `parse_earnings_time`.
4. In `cs-data-earnings/src/mapper.rs`:
   - Validate malformed rows in `normalize_earnings_event`: reject empty/whitespace `ext.symbol` and negative/overflow `ext.market_cap_millions` with `RepositoryError::Parse(...)`.
5. In `cs-data-earnings/src/earnings_reader_adapter.rs:103-106`:
   - Replace `.filter_map(|e| normalize_earnings_event(e).ok()).collect()` with `.map(normalize_earnings_event).collect::<Result<Vec<_>, _>>()?`.

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT** move matrix/investment Parquet or JSON I/O out of `cs-cli` (`PRG-01` → S02).
- **Do NOT** add `InvestmentError` or change `cs-backtest/src/investment/` (`APP-19` → S02).
- **Do NOT** touch `cs-analytics/src/investment/` or `CONTRACT_MULTIPLIER` (`PRC-12` → S03).
- **Do NOT** modify `cs-app` run facade, `AppConfig`, `Demo*::default()` panics, or `cs-cli/src/lib.rs` (`PRG-02, 07, 13, 15, 16` → S04).
- **Do NOT** modify `cs-python` or `DeltaComputation`/`HedgeStrategy` serde (`PRG-12`, `DOM-13` → S05).
- **Do NOT** weaken `CONSTRAINTS.md`, add `#[allow(..)]`/`#[ignore]`, or commit any changes during `implement`.

---

## Verification & Parity Checklist

1. **Targeted unit & contract tests:**
   - `cargo test -p cs-domain -p cs-data -p cs-data-finq -p cs-data-ib -p cs-data-earnings -p cs-pricing -p cs-position -p cs-studies -p cs-backtest`
   - Verify `cargo check -p cs-domain` (without `test-support` feature) compiles cleanly with zero warnings and `cs_domain::testing` is not exported.
   - Verify `cargo clippy -p cs-domain -- -D warnings` passes with 0 warnings.
2. **Full repository gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full` exits `0`.
   - Note: `cs-data-finq` / `cs-data-ib` / `cs-studies` test assertions updated from `RepositoryError::{Polars, Io}` to `RepositoryError::Storage` must be explicitly documented in the final commit message per `CONSTRAINTS.md`.
3. **Baseline parity (numbers must NOT move):**
   - `fixtures/demo_golden.txt` SHA-256 = `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (`demo_smoke` passes).
   - `configs/reference.toml` (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe (per trade) `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, `premium`/`capital-required` `$1969.85` (`8/8`).

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (2026-12-28)
- **State of the tree:** `HEAD` is still `0c283bd` (the Base Commit). Everything is uncommitted; nothing was staged.
- **Findings:** all five (`LAY-12`, `DOM-07`, `DOM-11`, `APP-09`, `APP-10`) reproduced and were addressed.

### Red-phase failures (before the fix)

`bash scripts/check_arch.sh`:

- `no RepositoryError::Polars in cs-domain`: `repositories.rs:19`
- `no RepositoryError::Io in cs-domain`: `repositories.rs:15`
- `no tracing in cs-domain`: `value_objects.rs:184`
- `cs-domain::testing is feature-gated`: FAIL
- `no dropped malformed earnings events`: `earnings_reader_adapter.rs:39`

`cargo test -p cs-data -p cs-data-earnings` (5 failures):

- `demo_earnings_symbol_filter_ignores_case`
- `custom_file_earnings::tests::symbol_filter_ignores_case_in_json_and_parquet`
- `earnings_repo::tests::symbol_filter_ignores_case`
- `earnings_reader_adapter::tests::one_malformed_event_fails_the_load`
- `mapper::tests::malformed_event_is_a_parse_error`

For the adapter test, the mapping was first moved into `to_domain_events` with the old dropping behaviour, so the test could fail on behaviour.

### What changed, by step

1. **Guards** (`scripts/check_arch.sh`): the five above.
2. **Errors:** `RepositoryError::{Io, Polars}` removed; all sites now use `Storage`, with "IO error: ..." kept in the message.
3. **Test support and logging:** `test-support` feature on `cs-domain`, enabled in five crates' dev-dependencies; `tracing` removed from `cs-domain` (`Cargo.lock` loses that one line); the warning now comes from `cs-data/src/mappers/earnings.rs`.
4. **Ports:** `OptionChainRepository` + `OptionBarRepository`, with `OptionsDataRepository` as their blanket combination; `available_expirations` / `available_strikes` helpers with a unit test; `apply_hedge_results` is now an inherent method on `StructuredTradeResult`; `CompositeTrade` no longer requires `Sized`.
5. **Earnings:** one `dataframe_to_earnings_events` and `matches_symbol_filter`; a blank symbol or negative/overflowing market cap is a `Parse` error that fails the load.

### Verification

- `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full`: exit 0; 41 suites, 880 passed, 0 failed, 14 ignored (ceiling 15); guard ok.
- `shasum -a 256 fixtures/demo_golden.txt`: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (unchanged).
- Reference backtest (the command in the earlier initiatives' notes: 10 symbols, `--no-parallel`): 8 trades, Total P&L `$66.55`, Avg `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, basis `$1969.85` `8/8`, `SELECTION_FAILED (1)`. All match `STATUS.md`.

### Deviations and observations (for the Validator)

- **Ports that need both halves:** the hedging engine and the two `simulate_and_finalize` functions in `runner.rs` keep `OptionsDataRepository`, because hedging can build the historical-average-IV provider (day bars). The plan listed them as chain-only.
- **Test doubles:** only those passed to chain-only or bar-only consumers were narrowed; the others still implement both.
- **IB listing behaviour:** IB used to list expirations and strikes from its contract table. It has no day bars, so listing now works only over a fetched chain. The contract test uses a 60-minute chain holding all 21 contracts, with the same expected values. Its "unknown symbol" check now calls `get_option_bars_at_time`. No production caller existed.
- **Removed assertions** (the methods they called are gone; state this in the commit message): the `get_available_*` not-found and corrupt-file assertions in `finq_error_contract.rs` and `ib_error_and_contract.rs`, and the unused `expiration()` helper. `RepositoryError::{Polars, Io}` assertions became `Storage` assertions.
- **`StubOptionsRepo`:** `with_expirations` / `with_strikes` removed with the methods they served.
- **Outside the plan:** a one-line amendment note in `docs/adr/0004-repositories-speak-business-queries.md`.
- **Not checked:** whether real earnings data contains rows that now fail the load (stated to the owner before approval).

---

## Validation Report

- **Validator:** Gemini Neon (2026-12-28)
- **Verdict:** **PASS** (`Validated: PASS (awaiting owner commit approval)`)
- **Tree state:** `HEAD` is `0c283bd` (`refactor/layers-hold`), all changes remain uncommitted and unstaged.

### Audit Checklist

- **Owner Decisions (`D-S01-1 = A`, `D-S01-2 = A`, `D-S01-3 = A`):** PASS.
  - `D-S01-1`: `OptionsDataRepository` is cleanly split into `OptionChainRepository` (3 snapshot methods) and `OptionBarRepository` (2 bar methods) with blanket supertrait `OptionsDataRepository`; `available_expirations` and `available_strikes` are pure helpers in `cs-domain/src/repositories.rs` with unit tests; `within_from_minute_bars` is narrowed to `OptionBarRepository`; chain-only and bar-only consumers/test doubles are narrowed, while `HedgingEngine` and `runner.rs::simulate_and_finalize*` appropriately keep `OptionsDataRepository` because hedging can construct `HistoricalAverageIVProvider` (day bars).
  - `D-S01-2`: `apply_hedge_results` moved off `TradeResult` to an inherent method on `StructuredTradeResult`; `CompositeTrade` drops `+ Sized` with a compile-time `&dyn CompositeTrade` test; `BacktestResult<R: TradeResultMethods>` preserved.
  - `D-S01-3`: `tracing::warn!` removed from `EarningsTime::parse`, `tracing` removed from `cs-domain/Cargo.toml` and `Cargo.lock`, and unrecognised non-empty timing strings now warn at the adapter boundary in `cs-data/src/mappers/earnings.rs::parse_earnings_time`.
- **Spec Rules (`SPEC-layers-hold.md` R1, R7):** PASS.
  - `RepositoryError::{Polars, Io}` removed from `cs-domain/src/repositories.rs`; all 21 `Polars` and 8 `Io` sites mapped to `RepositoryError::Storage` preserving IO/error context.
  - `cs-domain::testing` gated behind `#[cfg(any(test, feature = "test-support"))]` and enabled only in `[dev-dependencies]` of the 5 test consumer crates (`cs-strategy`, `cs-pricing`, `cs-position`, `cs-studies`, `cs-backtest`); `cargo check -p cs-domain` succeeds without `test-support`.
  - Earnings adapters (`earnings_repo.rs`, `custom_file_earnings.rs`, `demo_repos.rs`) share `dataframe_to_earnings_events` and case-insensitive `matches_symbol_filter`; `cs-data-earnings` validates empty symbols and negative/overflow market caps into `RepositoryError::Parse` and propagates via `?` instead of `.filter_map(...ok())`.
- **Guards & Tests:** PASS.
  - All 5 new guards in `scripts/check_arch.sh` pass (`no RepositoryError::Polars`, `no RepositoryError::Io`, `no tracing in cs-domain`, `cs-domain::testing is feature-gated`, `no dropped malformed earnings events`) with zero false positives.
  - Zero new `#[allow(..)]`, `#[ignore]`, `todo!()`, or `unimplemented!()` across the diff.
  - Removed/updated assertions in `finq_error_contract.rs` and `ib_error_and_contract.rs` strictly correspond to deleted `get_available_*` trait methods and `RepositoryError::{Polars, Io}` removal (must be noted in the commit message per `CONSTRAINTS.md`).
- **Scope:** PASS. No leakage into S02–S06 targets (`cs-cli`, `cs-app`, `cs-analytics`, `cs-python`, `cs-backtest/src/investment/` untouched). One-line amendment note in `docs/adr/0004-repositories-speak-business-queries.md` is accurate and helpful.
- **Docs & Relative Links:** PASS. Automated link check across all 17 initiative, spec, program, and ADR markdown files reported `0` broken relative links.
- **Parity (`R7` — Numbers Move: No):** PASS. Both `fixtures/demo_golden.txt` and `configs/reference.toml` match `STATUS.md` identically.

### Independent Verification Results

- `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full`: exit `0` — dependency direction `4/4 OK`, public API purity `72 files clean`, `workspace test totals: 41 suites, 880 passed, 0 failed, 14 ignored (ceiling 15)`, `experimental-cli` tests pass, `guard: ok`.
- `cargo check -p cs-domain` (default features, no `test-support`): exit `0`, 0 warnings.
- `shasum -a 256 fixtures/demo_golden.txt`: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (exact match).
- `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`: exit `0` — `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, `premium`/`capital-required` `$1969.85` (`8/8`) — exact match with `STATUS.md`.

### Non-Blocking Notes (No Fixes Required)

- `cs-data-finq/tests/finq_error_contract.rs:40` and `cs-data-ib/tests/ib_error_and_contract.rs:131,136` retain legacy assertion failure text (`"expected Polars/Parse/Io error"`, `"expected Io"`), and `cs-data-ib/tests/ib_error_and_contract.rs:64-65` has unused `_date`/`_exp` locals. Cosmetic only.
- **Commit-time reminders:**
  - Explicitly note the removed `get_available_*` error-contract assertions and `RepositoryError::{Polars, Io}` → `Storage` assertion updates in the single S01 commit message (per `CONSTRAINTS.md`).
  - Verify `git ls-files work/active/2026-12-26-01-cleanup-05-layers-hold/` before committing (use `git add -f` if `.gitignore` ignores any new docs under `work/`).
- **Provisional review notes logged:** None (no new out-of-scope defects discovered).
