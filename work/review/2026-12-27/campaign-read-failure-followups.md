# Provisional follow-ups: legacy campaign read-failure handling

**State:** Done. Item 1 (`campaign/` deleted) is done in [one-execution-path](../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md); item 2 (`read_failures_stay_loud` `system.toml` isolation) is done in [session S01](../../archived/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/sessions/S01-plan.md).

- **Date:** 2026-12-27
- **Status:** Provisional (out of scope for `read-failures-stay-loud` S01; not a normative spec)
- **Context:** Observed during execution of [`S01-backtest-read-failures.md`](../../archived/2026-12-26-01-cleanup-01b-read-failures-stay-loud/sessions/S01-backtest-read-failures.md) under [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md) (R6).

## Observations & recommendations

1. **Legacy `cs campaign` still stringifies repository/read failures** (`trade_factory.rs`, `trade_executor.rs`, `session_executor.rs`; these files were later deleted in commit `7a308d6`).
   - `DefaultTradeFactory` maps both `get_option_bars_at_time` and `build_iv_surface_minute_aligned` errors into `TradeFactoryError::DataError(String)`.
   - `TradeExecutor::apply_hedging` maps `HedgingEngine::simulate_hedge_path` errors (`HedgeError::Repository(ReadFailure)` included) into `String` and `ExecutionError::HedgeFailed(String)`.
   - `SessionExecutor` turns those into `SessionResult::failure` strings rather than aborting the campaign with typed `ReadFailure`.
   - **Recommendation:** Do not duplicate typed read-failure plumbing into legacy `campaign/`; fold campaign read-failure semantics into initiative 3 (`one-execution-path`) when campaign moves onto the main runner.

2. **Pre-existing `cs-cli` test isolation gap (`system.toml`)**
   - `cs-cli/tests/read_failures_stay_loud.rs` logs `System config: /Users/mohamedali/.config/cs/system.toml` (already tracked as `PRG-10` in [`believable-gates`](../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md)). Passing `--data-dir` and `--earnings-file` overrides the paths used by the test, and the full test isolation belongs in `believable-gates` S02.
