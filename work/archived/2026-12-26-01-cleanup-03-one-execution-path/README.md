# Initiative: one execution path (one trade engine)

**Where it came from:** The [codebase review of 2026-12-26](../../review/2026-12-26/01-cleanup/00-INDEX.md). See [what the review found and who handles it](../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md).

- **State:** `archived`, completed (`743a982`) — branch `refactor/one-execution-path` (cut from `chore/believable-gates` @ `6e93e12`)
- **Implements Spec:** [`SPEC-one-execution-path.md`](../../specs/SPEC-one-execution-path.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md), initiative 3
- **Starts after:** [`believable-gates`](../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) (`S01`–`S03` @ `8ee867c` on `chore/believable-gates`)
- **Audit:** [`audits/AUDIT-one-execution-path.md`](audits/AUDIT-one-execution-path.md)
- **Plan:** [`PLAN.md`](PLAN.md) · **Status:** [`STATUS.md`](STATUS.md)

## Goal

Retire the legacy campaign pipeline, per-structure trade/settlement/result/pricer stacks, and unused run-contract shim so `cs-rs` has exactly **one** trade execution engine (`StructuredTrade` + `CompositePricer` + main runner + `BacktestConfig`), while porting real 4-strike `Condor` and `IronCondor` structures onto the canonical `StructureKind` / `VehicleBuilder` path with localized geometry.

## Locked Decisions (Owner, 2026-12-27)

| ID | Topic | Decision |
|---|---|---|
| D1 | Campaign fate (`1B` + `A4`) | Full clean cut: delete `cs campaign` (`cs-cli`, `cs-app::UseCaseFactory::create_campaign`, `cs-backtest/src/campaign/*`, `TradeSimulator::{run, failed_output}`, `RawSimulationOutput`), dead `execute_trade_lifecycle` (`APP-03`), `ExecutionConfig::for_strategy`, and campaign-only `cs-domain` modules (`campaign/`, `roll/`, `expiration/`, `ports/trade_factory.rs`, `trade/rollable.rs`, `entities/rollable_impls.rs`, `OptionStrategy`, `TradingCampaignBuilder`). Preserve useful quant scheduling concepts as documented future notes in [`AUDIT-one-execution-path.md`](audits/AUDIT-one-execution-path.md). |
| D2 | 4-strike structures (`2B` + R1-A2) | Port **both** real 4-strike single-right `Condor` (`K1 < K2 < K3 < K4`) and `IronCondor` (`K1 P < K2 P < K3 C < K4 C`) onto `StructureKind`, `StructuredTrade`, `VehicleSpec`/`VehicleBuilder`, `structured_trade_impl.rs`, `RegTOptionEngine`, and `cs-cli` (`MatrixArgs` + `investment_io.rs`), replacing the misnamed legacy `struct Condor` (which enforced `near_call == near_put`). |
| D3 | 4-strike geometry (R1-A3 + R2-A1) | Localize 4-strike strike-offset resolution in one helper so conventions can be inspected and changed with minimal blast radius. Require explicit inner `body_width` + outer `wing_width` (fail loudly if omitted; zero hidden `2x` multiplier). Default convention: incremental wings for `Absolute`/`PctOfSpot` (`inner = ATM ± body_width`, `outer = inner ± wing_width`) and direct delta targets for `TargetDelta` (`inner_delta > outer_delta`). Expose in `cs matrix` (`VehicleSpec`) only. |
| D4 | Run contract boundary (`3A` + R1-A4) | Delete unused `RunInput`, `RunOutput`, `RunSummary`, `StrategyFamily`, `RunBacktestCommand`, `cs-cli` command mapper, and `UseCaseFactory::command_to_config`. `BacktestConfig` (+ `RecordedRunConfig` in `cs-app` for serialized run output) is the sole boundary. |
| D5 | `APP-17` disposition (R1-A1) | Defer `APP-17` (duplicate equity/BPR integer-lot ledgers in `risk_target.rs` and `portfolio_allocator.rs`) out of `one-execution-path` into Initiative #7 (`sizing-and-allocation-architecture`) in [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md), framing the owner's open question: *whether equity/BPR sizing & multi-sleeve allocation belong inside the backtest engine vs. as one shared offline replay ledger/report*. |
| D6 | `StructuredTradeResult` (`5A`) | Keep `StructuredTradeResult` flat (Model A) as the sole result type; defer Models B/C field decomposition to avoid CLI/Python/Parquet schema churn. |
| D7 | Trade-model cleanup & quant preservation (R2-A2 + S02 owner choices 2026-12-27) | Delete all 10 legacy trade structs (with `StrikeSelector::select_calendar_spread_for_expiries` returning `StructuredTrade` directly — `D-S02-1 = B`), 7 dead `StrikeSelector` methods + `select_calendar_spread` + `select_multi_leg`, `multi_leg.rs`, all 8 legacy `settlement/*_impl.rs` (eliminating `F4`), all 8 legacy `*Result` structs, legacy `cost_impls`/`accounting_impls`/`ToPnlRecord` impls, `HasBprTimeline`/`HasDailyMarks`, `to_failed_result` and `StructuredTradeResult::failure_reason` (keeping `success` for Parquet/notebooks — `D-S02-3 = A`), `multi_leg_pricer.rs`, all 6 `CompositePricer` newtypes, `SpreadPricing`/`price_spread*`, `ToTradingContext`, and the `TradePricer` trait altogether (`D-S02-2 = 2A + remove TradePricer`). Migrate `analytics.rs` to `StructuredTradeResult`; delete coupled legacy-only domain types (`D-S02-4`); add S02 retired-symbol guards (`D-S02-5`). Audit every legacy module for quant ideas worth preserving. |
| D8 | Staging location (R2-A3) | Stage `SPEC-one-execution-path.md` in `work/specs/` and the initiative package in `work/input/one-execution-path/`, update `PROGRAM-review-remediation.md` and `work/README.md`, and leave everything uncommitted for owner review before moving to `work/active/`. |

## Sessions

| Session | Scope | Findings | Spec Rules | Status |
|---|---|---|---|---|
| [S01](sessions/S01-delete-campaign-and-dead-execution-paths.md) | Delete `cs campaign`, `TradeSimulator::run`, `execute_trade_lifecycle`, and campaign-only `cs-domain` modules | `APP-01, 02, 03` · `DOM-01, 10, 15` · `PRC-05` · `STR-03` · campaign R6 | R1, R6 | Done (`7a308d6`) |
| [S02](sessions/S02-unify-trade-model-settlement-and-pricer.md) | Retire all 10 legacy trade structs, 8 settlement impls, 8 result structs, `multi_leg_pricer`, 6 `CompositePricer` newtypes, `TradePricer`/`ToTradingContext`, `HasBprTimeline`/`HasDailyMarks`, `to_failed_result`, `failure_reason` | `STR-05` · `DOM-03` · `PRC-10` · `F4` · S05/S06 legacy cleanup | R2, R3, R6 | Done (`c0286c6`) |
| [S03](sessions/S03-port-four-strike-condor-and-iron-condor.md) | Port real 4-strike `Condor` and `IronCondor` onto `StructureKind` / `VehicleBuilder` with localized geometry & defined-risk margin | Owner Decision `D2`, `D3` | R4, R6 | Done (`1e21503`) |
| [S04](sessions/S04-single-backtest-config-boundary.md) | Delete unused run-contract shim & `RunBacktestCommand`; make `BacktestConfig` the sole boundary | `APP-04` | R5, R6 | Done (`743a982`) |
