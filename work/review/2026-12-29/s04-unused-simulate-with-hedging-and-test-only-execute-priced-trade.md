# Provisional: unused `simulate_with_hedging` and test-only `execute_priced_trade`

**State:** Done in [session S01](../../archived/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/sessions/S01-plan.md).

- **Date:** 2026-12-29
- **Origin:** [`nothing-stale/sessions/S04-plan.md`](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S04-plan.md) implementation & validation (pre-existing, out of scope for S04)
- **Related Rule:** `clean-design` R11 (*Nothing without a caller*)

## Observation

While threading `OptionDataPorts` through the hedging and runner entry points in S04, two pre-existing public functions were found to have no production callers:

1. `cs_position::hedging::engine::simulate_with_hedging` (`cs-position/src/hedging/engine.rs:285`, re-exported from `cs-position` and `cs-backtest`): **0 callers** anywhere in the workspace (production uses `simulate_with_hedging_prepriced`).
2. `cs_backtest::runner::execute_priced_trade` (`cs-backtest/src/engine/runner/mod.rs:228`, re-exported from `cs-backtest`): called only by tests (`cs-backtest/tests/read_failures_stay_loud.rs` and `cs-backtest/src/engine/runner/lifecycle_tests.rs`); production runs exclusively through `EventExecutionContext::execute_event_across_vehicles` → `simulate_and_finalize_trade`.

## Suggested Follow-Up

During a future cleanup or triage pass, delete `simulate_with_hedging` (and its re-exports) and either delete `execute_priced_trade` (updating its tests to call the production pipeline) or restrict its visibility if it is only a test entry point.
