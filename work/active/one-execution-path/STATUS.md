# Status: one execution path (one trade engine)

- **Implements Spec:** [`SPEC-one-execution-path.md`](../../specs/SPEC-one-execution-path.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-one-execution-path.md`](audits/AUDIT-one-execution-path.md)
- **Branch:** `refactor/one-execution-path` (cut from `chore/believable-gates` @ `6e93e12`)

## Sessions

| Session | Scope | Dev | Pro Validator | Commit | Status |
|---|---|---|---|---|---|
| [S01](sessions/S01-delete-campaign-and-dead-execution-paths.md) | Delete `cs campaign`, `TradeSimulator::run`, `execute_trade_lifecycle`, campaign-only `cs-domain` | Done | PASS | `7a308d6` | Done |
| [S02](sessions/S02-unify-trade-model-settlement-and-pricer.md) | Single trade/result/settlement model + `CompositePricer` directly (no `TradePricer`) | Done | PASS | *(uncommitted)* | Done (uncommitted, awaiting review) |
| [S03](sessions/S03-port-four-strike-condor-and-iron-condor.md) | Port real 4-strike `Condor` & `IronCondor` onto `StructureKind` / `VehicleBuilder` | — | — | — | Staged (not started) |
| [S04](sessions/S04-single-backtest-config-boundary.md) | Delete `RunInput`/`RunOutput`/`RunBacktestCommand`/`command_to_config`; `BacktestConfig` sole boundary | — | — | — | Staged (not started) |

## Baseline Parity Anchors (Before `S01`)

- **`fixtures/demo_golden.txt`:** Byte-identical anchor pinned by `demo_smoke` (default and `--no-default-features`). Last recorded values in [`CONSTRAINTS.md`](../../../CONSTRAINTS.md): `Total P&L $-99.00`, `Mean Return -6.45%`, `premium`/`capital-required`/`max-loss` `$1536.00`, `bpr-peak`/`bpr-avg` `0/1` `n/a`.
- **`configs/reference.toml` (`2025-07-21..2025-07-25`, `GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM`, `--no-parallel`):** Last recorded baseline from `trustworthy-results` S06 ([`STATUS.md`](../../archived/trustworthy-results/STATUS.md)): `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`, Profit Factor `0.85`, `premium`/`capital-required` `$2131.37` (`8/8`), `max-loss`/`bpr-peak`/`bpr-avg` `0/8` `n/a`.
- **Gate baseline (`believable-gates` S03 @ `8ee867c`):** `40` suites, `888` passed, `0` failed, `15` ignored (ceiling `15`), `experimental-cli` `110` passed, `demo_smoke` `3` passed, `0` warnings across all `14` crates. *(Re-confirm exact counts at `S01` Phase 0 before editing.)*

## S01 Notes (`7a308d6`)

- **Branch & Base:** `refactor/one-execution-path` cut from `chore/believable-gates` @ `6e93e12` (staging commit). Activation and S01 edits were committed at `7a308d6` (`62` tracked files changed plus `cs-domain/src/trade/result.rs` and `work/active/one-execution-path/`).
- **Owner decisions honored (2026-12-27):**
  1. Committed staged docs (`6e93e12`) on `chore/believable-gates`, then branched `refactor/one-execution-path`.
  2. Moved 4 legacy `impl TradeResult` blocks + `dom14_tests` from `rollable_impls.rs` → `cs-domain/src/entities/results.rs`; moved `TradeResult` from `trade/rollable.rs` → `cs-domain/src/trade/result.rs`; deleted `rollable_impls.rs` and `rollable.rs`. Expanded rolling-in-backtest quant preservation notes in [`AUDIT-one-execution-path.md`](audits/AUDIT-one-execution-path.md) covering all 6 `RollPolicy` modes and `ExpirationCycle`/`ExpirationPolicy`.
  3. Deleted empty `cs-domain/src/ports/` and `pub mod ports;` from `cs-domain/src/lib.rs`.
  4. Deleted `safe_file_stem` and its unit test from `cs-cli/src/output/mod.rs`.
  5. Added 22 retired-symbol negative checks in `scripts/check_arch.sh` Section 3 and updated `CONSTRAINTS.md` line 20 wording to "experimental CLI tests" (floor command unchanged).
- **Baseline / R6 migration proof (`cs-backtest/tests/read_failures_stay_loud.rs`):**
  - Pre-edit baseline: `7 passed; 0 failed`.
  - Migrated direct checks off `execute_trade_lifecycle` onto `TradeSimulator::prepare` (entry-chain `Storage`, surface-spot `Storage`, entry `NotFound`) and `execute_priced_trade` (`Density` entry `Storage`, `FixedWindow` exit `Storage`, exit `NotFound`, healthy happy path). Verified `7 passed; 0 failed` before deleting `execute_trade_lifecycle`.
- **Verification Gates (all exit `0`):**
  - `rg` retired-symbol sweep across `cs-*/`: `RG_CLEAN` (0 hits across all 24 retired symbols).
  - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked --workspace --all-features`: exit `0` (all 14 crates, 0 compiler warnings).
  - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo test --locked --no-default-features -p cs-cli --test demo_smoke`: `3 passed; 0 failed; 0 ignored`.
  - `CARGO_LOCKED=1 CHECK_BASE=6e93e12 bash scripts/check.sh full`: exit `0` — `fmt` clean, `test_check_dependencies.py` `17` OK, `api-purity` `5` passed (`78` files outside `infrastructure/` clean), `check_arch.sh` all passed (incl. 22 new retired-symbol guards, `0` warnings across all `14` crates), workspace tests **`40` suites, `867` passed, `0` failed, `14` ignored** (ceiling `15`; dropped from `15` after deleting `rollable.rs` doc-test), `experimental-cli` **`104` passed (`91+1+5+3+4`), `0` failed, `0` ignored**, `demo_smoke` **`3` passed**, `cs-domain` clippy `-D warnings` clean, `guard: ok`.
  - `fixtures/demo_golden.txt` SHA-256: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (byte-identical).
  - `configs/reference.toml` (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): exact match on every metric — `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Hedge P&L `$0.00`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Avg Winner `$132.94 (57.14%)`, Avg Loser `$-156.69 (-84.69%)`, Profit Factor `0.85`, `premium`/`capital-required` `$2131.37` (`8/8`, `-4.46%` RoB), `max-loss`/`bpr-peak`/`bpr-avg` `0/8` `n/a`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`, Avg Trade Duration `2.0 days`, Lost More Than Capital `1`.
- **Follow-ups:**
  - `work/review/2026-12-27/campaign-read-failure-followups.md` (dated historical review note) retains 3 links pointing to the deleted `cs-backtest/src/campaign/*.rs` paths as point-in-time evidence; left untouched to preserve the historical record.
  - Note: `cs-backtest/src/engine/runner.rs` module doc still reads `for pure OptionsStrategy implementations` (minor comment wording; no code/symbol impact).

## S02 Notes (Uncommitted, Awaiting Review)

- **Branch & Base:** `refactor/one-execution-path` @ `893d619` (`S01` committed at `7a308d6`, docs SHA recorded at `893d619`). All S02 edits remain uncommitted (`61` tracked files changed, incl. `11` deleted files; `result.rs` stale S02 comment cleaned in Step R1).
- **Owner decisions honored (2026-12-27):**
  - `D-S02-1 = B`: `StrikeSelector::select_calendar_spread_for_expiries` takes `(vehicle_id, direction, spot, surface, option_type, short_exp, long_exp)` and returns `Result<StructuredTrade, SelectionError>` directly via `build_calendar_structured_trade` (preserving symbol, option-type, and strict `short_exp < long_exp` checks plus `Long`/`Short` leg sign flip). Deleted 7 legacy selector methods, `select_calendar_spread`, `select_multi_leg`, and `cs-strategy/src/selection/multi_leg.rs` (`SymmetricMultiLegSelector`).
  - `D-S02-2 = 2A + remove TradePricer`: Deleted `cs-pricing/src/multi_leg_pricer.rs`, all 6 `CompositePricer` newtypes, `SpreadPricing`, `SpreadPricer::{price_spread, price_spread_with_surface, price_spread_internal}`, `impl TradePricer for SpreadPricer`, `pub trait TradePricer`, and `pub trait ToTradingContext`. All callers take `&CompositePricer` directly (`pricer.price(...)`, `pricer.price_with_same_day(...)`, `pricer.inner().fill_policy()`, `pricer.inner().condition_pricing()`) with zero 1-line forwarding wrappers. Rewrote `daily_marks.rs` test stubs onto real `&CompositePricer::default()` with per-date/per-strike `OptionBar` rows.
  - `D-S02-3 = A`: Deleted `ExecutableTrade::to_failed_result` and `StructuredTradeResult::failure_reason` (`FailureReason` enum kept for `ExecutionError`/`FailedTrade`; `StructuredTradeResult::success: bool` kept flat — Model A — for Parquet `"success"` column in `structured_df.rs` and 5 research notebooks).
  - `D-S02-4`: Deleted `cs-domain/src/entities/results.rs` (8 legacy `*Result` structs + `PricingSource`), all 10 legacy trade structs + coupled types (`TradeOpportunity`, `StraddleDirection`, `StraddleTrade`, `IronButterflyDirection`, `IronButterflyTrade`), legacy `cost_impls`/`accounting_impls`/`ToPnlRecord` impls, `HasDailyMarks` (+ 5 impls), and `HasBprTimeline` (+ 5 impls); specialized `build_portfolio_bpr_timeline(&[StructuredTradeResult])` and `BacktestOutputHandler` to `StructuredTradeResult`; migrated `cs-position/src/hedging/analytics.rs` (`HedgingComparison`, `HedgingStats`) to `StructuredTradeResult`.
  - `D-S02-5`: Added 11 S02 retired-symbol checks in `scripts/check_arch.sh` Section 3.
- **Baseline / Red-phase proofs (recorded before editing):**
  - `settlement::structured_trade_impl`: `6 passed; 0 failed; 0 ignored` (incl. `dom02_short_straddle_capital_and_roc_match_across_structured_and_legacy`).
  - `entities::results::dom14_tests`: `1 passed; 0 failed; 0 ignored`.
  - `PRC-10`: `cs-pricing/src/multi_leg_pricer.rs:540-602` (`StranglePricer`, `ButterflyPricer`, `CondorPricer`, `IronCondorPricer`) inherited `TradePricer` default methods (silently returning `FixedWindow` even when wrapping a `Density` `SpreadPricer`), and `composite_pricer.rs:376-693` carried 6 newtypes solely for `TradePricer::Trade`. Removing `TradePricer`, `multi_leg_pricer.rs`, and all 6 newtypes eliminates the defect class at compile time.
- **Verification Gates (all exit `0`):**
  - Retired-symbol `rg` sweep across `cs-*/`: `RG_CLEAN` (0 hits across all retired symbols; `failure_reason` only in `trade_view.rs` comment and `FailureReason` enum tests).
  - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked --workspace --all-features`: exit `0` (all 14 crates, 0 compiler warnings).
  - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo test --locked --no-default-features -p cs-cli --test demo_smoke`: `3 passed; 0 failed; 0 ignored`.
  - `CARGO_LOCKED=1 CHECK_BASE=893d619 bash scripts/check.sh full`: exit `0` — `test_check_dependencies.py` `17` OK, `api-purity` `5` passed (`77` files outside `infrastructure/` clean), `check_arch.sh` all passed (incl. 11 new S02 retired-symbol guards, `0` warnings across all `14` crates), workspace tests **`40` suites, `851` passed, `0` failed, `14` ignored** (ceiling `15`), `experimental-cli` **`104` passed (`91+1+5+3+4`), `0` failed, `0` ignored**, `demo_smoke` **`3` passed**, `cs-domain` clippy `-D warnings` clean, `guard: ok`.
  - `fixtures/demo_golden.txt` SHA-256: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (byte-identical).
  - `configs/reference.toml` (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): exact match on every metric — `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Hedge P&L `$0.00`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Avg Winner `$132.94 (57.14%)`, Avg Loser `$-156.69 (-84.69%)`, Profit Factor `0.85`, `premium`/`capital-required` `$2131.37` (`8/8`, `-4.46%` RoB), `max-loss`/`bpr-peak`/`bpr-avg` `0/8` `n/a`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`, Avg Trade Duration `2.0 days`, Lost More Than Capital `1`.
- **Pro Validator (2026-12-27):** **PASS** (read-only `Model: "pro"` audit covering `SPEC-one-execution-path.md` R2/R3/R6, D-S02-1..5, quant/accounting edge cases, `daily_marks.rs` real-pricer P&L conservation, zero retired symbols, zero broken links in S02 docs, `fixtures/demo_golden.txt` SHA-256). Note: validator noted sandbox blocked `run_command` on external scratch patch/`.git`, so it read the patch header and audited all modified/target workspace files directly.
- **Follow-ups:**
  - Unreferenced config VOs (`IronButterflyConfig`, `WingSelectionMode`, `MultiLegStrategyConfig`, `MultiLegStrikeSelection` in `cs-domain/src/value_objects.rs` and `cs-domain/src/strike_selection/mod.rs`) left intentionally for Initiative #6 (`nothing-stale`).
  - Minor non-blocking validator notes: `cs-domain/src/entities/cost_impls.rs:31` pre-existing `if costs.total > Decimal::ZERO` guard skips clearing `cost_summary` if `TradingCost::zero()` is applied after non-zero costs; `scripts/check_arch.sh` omits optional defense-in-depth patterns for `StraddleDirection`/`StraddleTrade`/`IronButterflyDirection`/`IronButterflyTrade`/`PricingSource`, `select_multi_leg`/`select_calendar_spread`, `price_spread*`, `to_failed_result`, and `cs-cli/src/` retired pricers (all 0 hits today); `notebooks/01_pre_earnings_calendar_audit.py` and `notebooks/audit_lib.py` retain legacy `*Result` doc comments; `cs-backtest/src/engine/trade_view.rs:79` doc comment mentions `failure_reason`. (`runner.rs:1` cites live `cs_strategy::OptionsStrategy`, not retired `cs_domain::OptionStrategy`.)

## Deferred Cross-Initiative Tracker

- **`APP-17` (`sizing-and-allocation-architecture`):** Split out of `one-execution-path` into Initiative #7 in [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) on 2026-12-27. Open question: whether equity/BPR sizing & multi-sleeve allocation (`risk_target.rs`, `portfolio_allocator.rs`) belong inside the backtest engine vs. as one shared offline Parquet replay ledger/report.
