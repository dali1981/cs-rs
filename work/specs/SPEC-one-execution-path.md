# SPEC: one execution path (one trade engine)

- **Status:** Implemented (`S01`–`S04`, `743a982`), archived in [`work/archived/2026-12-26-01-cleanup-03-one-execution-path/`](../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md)
- **Initiative:** [`work/archived/2026-12-26-01-cleanup-03-one-execution-path/`](../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md)
- **Program:** [`PROGRAM-review-remediation.md`](PROGRAM-review-remediation.md), initiative 3
- **Source reviews (2026-12-26):** [`02-domain-model.md`](../review/2026-12-26/01-cleanup/02-domain-model.md), [`03-analytics-and-pricing.md`](../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md), [`04-strategy-and-position.md`](../review/2026-12-26/01-cleanup/04-strategy-and-position.md), [`05-application-layer-usecases-and-data-adapters.md`](../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md)
- **Follow-up inputs (2026-12-27):** [`REVIEW-2026-12-27-trustworthy-results.md`](../review/2026-12-27/trustworthy-results-closing-review.md) (`F4`), [`campaign-read-failure-followups.md`](../review/2026-12-27/campaign-read-failure-followups.md), [`s05-architecture-review.md`](../review/2026-12-27/s05-architecture-review.md), [`s06-accounting-and-result-followups.md`](../review/2026-12-27/s06-accounting-and-result-followups.md)
- **Date:** 2026-12-27

Exactly one trade execution engine, one trade and result model, one composite pricer contract, and one backtest configuration boundary exist in `cs-rs`. Legacy campaign and per-structure stacks are retired, and real 4-strike `Condor` and `IronCondor` structures live on the canonical `StructureKind` / `VehicleBuilder` path.

## Rules

1. **R1 — Single trade execution engine (`APP-01`, `APP-02`, `APP-03`, `DOM-01`, `DOM-10`, `DOM-15`, `PRC-05`, `STR-03`, campaign R6).**
   - `BacktestUseCase` / `execute_vehicle_matrix` → `runner.rs::execute_priced_trade` is the sole trade execution pipeline.
   - `cs campaign` and all campaign-only execution surfaces are deleted: `cs-cli` campaign command/args/builder/output, `cs-app::UseCaseFactory::create_campaign`, `cs-backtest/src/campaign/*`, `TradeSimulator::{run, failed_output}`, `RawSimulationOutput`, `runner.rs::execute_trade_lifecycle` (with its R6 test coverage migrated to `execute_priced_trade` / `BacktestUseCase`), and `ExecutionConfig::for_strategy`.
   - Campaign-only `cs-domain` modules are deleted: `campaign/`, `roll/`, `expiration/`, `ports/trade_factory.rs`, `trade/rollable.rs` (`RollableTrade`), `entities/rollable_impls.rs`, `OptionStrategy`, and `TradingCampaignBuilder`.
   - `TradeSimulator::prepare` (snapshot preparation), `TradingPeriodSpec`, and `ExpirySchedule` remain intact.

2. **R2 — Single trade and result model (`STR-05`, `DOM-03`, `F4`, S05/S06 legacy cleanup).**
   - `StructuredTrade` and flat `StructuredTradeResult` (Model A) are the sole trade and completed-trade result types.
   - All 10 legacy trade structs in `cs-domain/src/entities.rs` (plus coupled `TradeOpportunity`, `StraddleDirection`, `StraddleTrade`, `IronButterflyDirection`, `IronButterflyTrade`, and `PricingSource`) are deleted. `StrikeSelector::select_calendar_spread_for_expiries` takes `(vehicle_id, direction, ...)` and returns `Result<StructuredTrade, SelectionError>` directly (preserving symbol, option-type, and strict `short_exp < long_exp` validation). The 7 unused legacy `StrikeSelector` methods, `select_calendar_spread`, `select_multi_leg`, and `SymmetricMultiLegSelector` (`cs-strategy/src/selection/multi_leg.rs`) are deleted.
   - All 8 legacy `cs-position/src/settlement/*_impl.rs` files are deleted (eliminating `F4`, the `LongIronButterfly` breakeven formula bug, and all positional leg indexing).
   - All 8 legacy `*Result` structs in `cs-domain/src/entities/results.rs`, legacy `cost_impls`/`accounting_impls`/`ToPnlRecord` impls, `HasBprTimeline`/`HasDailyMarks`, and `cs-position/src/hedging/analytics.rs` `StraddleResult` coupling (migrated to `StructuredTradeResult`) are deleted.
   - `ExecutableTrade::to_failed_result` and `StructuredTradeResult::failure_reason` are deleted (`FailureReason` enum remains for `ExecutionError`/`FailedTrade`). `StructuredTradeResult::success` stays (Model A) because it is emitted as the Parquet `"success"` column in `cs-cli/src/output/structured_df.rs` and read by 5 research notebooks.

3. **R3 — Single composite pricer, no `TradePricer` trait (`PRC-10`).**
   - `CompositePricer` is the sole trade pricer used directly across `cs-pricing`, `cs-position`, and `cs-backtest`.
   - `cs-pricing/src/multi_leg_pricer.rs` (4 LSP-breaking multi-leg pricers), all 6 `CompositePricer` newtype wrappers in `cs-pricing/src/composite_pricer.rs`, `SpreadPricing`, `SpreadPricer::{price_spread, price_spread_with_surface, price_spread_internal}`, `impl TradePricer for SpreadPricer`, `pub trait TradePricer`, and `pub trait ToTradingContext` are all deleted (per owner decision 2026-12-27: remove `TradePricer` altogether rather than tightening trait defaults).

4. **R4 — 4-strike `Condor` and `IronCondor` on `StructureKind` & `VehicleBuilder`.**
   - Both real 4-strike single-right **`Condor`** (`K1 < K2 < K3 < K4`, all calls or all puts — replacing the misnamed legacy `struct Condor` that enforced `near_call == near_put`) and **`IronCondor`** (`K1 P < K2 P < K3 C < K4 C`) are added to `StructureKind`, `StructuredTrade`, `VehicleSpec`/`VehicleBuilder`, `structured_trade_impl.rs` (`capital_required_per_contract`, `has_static_arb_violation`, exact piecewise-linear max loss), `RegTOptionEngine`, and `cs-cli` (`MatrixArgs` + `investment_io.rs`).
   - Canonical vehicle IDs exposed in `cs matrix` only (not `cs backtest --spread`): `condor-call-long`, `condor-call-short`, `condor-put-long`, `condor-put-short`, `iron-condor-short`, `iron-condor-long`.
   - 4-strike geometry lives in **one localized resolver** so conventions can be inspected and changed with minimal blast radius:
     - Requires explicit inner offset (`body_width: Option<WingWidthSpec>`) plus outer offset (`wing_width: WingWidthSpec`). Requesting a 4-strike vehicle without `body_width` fails loudly — zero hidden `2x` multiplier.
     - Default convention: incremental wings for `Absolute`/`PctOfSpot` (`inner = ATM ± body_width`, `outer = inner ± wing_width`), and direct delta targets for `TargetDelta` (`inner_delta > outer_delta`).
     - Collapsed or inverted strikes (`K1 >= K2`, `K2 >= K3`, `K3 >= K4`, or wrong side of ATM) fail loudly.
   - No `_ => None` fallthrough or naked-leg over-margining for `Condor` or `IronCondor` in `capital_required_per_contract` or `RegTOptionEngine`.

5. **R5 — Single `BacktestConfig` entry boundary (`APP-04`).**
   - Unused `RunInput`, `RunOutput`, `RunSummary`, `StrategyFamily`, `RunBacktestCommand` (`cs-backtest/src/engine/commands.rs`, `cs-backtest/src/engine/run_contract.rs`), `cs-cli`'s command mapper, and `UseCaseFactory::command_to_config` are deleted.
   - `BacktestConfig` (with zero infrastructure fields) is the sole application boundary; `RecordedRunConfig` stays in `cs-app` solely for serialized run-output metadata (`data_source`, `earnings_source`, flattened `BacktestConfig`).
   - `docs/run_contract.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `cs-cli/tests/command_mapper.rs`, and `cs-backtest/tests/run_contract_spec.rs` are updated to match the single boundary.

6. **R6 — Behavioral parity & clean gates.**
   - `fixtures/demo_golden.txt` remains byte-identical.
   - `configs/reference.toml` baseline output matches exactly on every metric.
   - `scripts/check.sh full`, `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`, and `cargo check --locked --workspace --all-features` pass with zero new warnings, `#[ignore]`, `#[allow(..)]`, stubs, or raised warning baselines.

## Out of scope

- **Equity/BPR sizing & multi-sleeve allocation ledger unification (`APP-17`):** split into Initiative #7 (`sizing-and-allocation-architecture`) in [`PROGRAM-review-remediation.md`](PROGRAM-review-remediation.md) to decide whether sizing/allocation belongs inside the backtest engine vs. as one shared offline replay ledger/report.
- **`StructuredTradeResult` field decomposition (Models B/C):** kept flat (Model A) to avoid CLI/Python/Parquet schema churn.
- **Surface builder / interpolation / `SpreadPricer` SRP / `PricingConfig` cleanup (`PRC-08`, `PRC-09`, `PRC-11`, `PRC-13`):** Initiative #4 (`one-definition`).
- **Layer/facade cleanup (`PRG-01`, `PRG-02`, `PRG-07`):** Initiative #5 (`layers-hold`).
- **Dead-code sweep, god-file splits, and unrelated doc cleanup (`APP-05`, `APP-18`, `DOM-08`, `PRC-14`):** Initiative #6 (`nothing-stale`).
- **4-strike exposure on `cs backtest --spread`:** deferred; `Condor`/`IronCondor` are exposed in `cs matrix` (`VehicleSpec`) only.
