# Provisional Review Notes: S05 Python Alignment & Domain Serde Observations

**State:** Planned. Item 1 (`FINQ_DATA_DIR`) is planned in [python-research-backtest-api.md](python-research-backtest-api.md) (Initiative 8); item 2 (`total_pnl` vs `win_rate`) is done in [session S02](../../archived/2026-12-29-01-triage-hardening-and-fixes-01-margin-and-pnl-correctness/sessions/S02-plan.md); item 3 (`DeltaComputation` serde tags) is dropped (pinned by tests; renaming breaks existing JSON).

- **Date:** 2026-12-29
- **Status:** Provisional (out-of-scope observations from `refactor/layers-hold` S05)
- **Source Session:** [`S05-plan.md`](../../archived/2026-12-26-01-cleanup-05-layers-hold/sessions/S05-plan.md)

These observations were noted during S05 implementation and validation and are intentionally left out of S05 scope:

1. **`cs-python` `data_dir=None` and `FINQ_DATA_DIR`:** When `BacktestConfig(data_dir=None, data_source="finq")` is used in `cs-python/src/backtest.rs:252-260`, `data_dir` falls back to `cs_app::default_data_dir_path()` (`~/polygon/data`) per `D-S05-2 = A`, which does not consult `FINQ_DATA_DIR`. If Python users expect `FINQ_DATA_DIR` parity with CLI system/env layering, `cs-app` can provide a shared env-aware Finq default resolver in a follow-up.
2. **`BacktestResult::total_pnl()` vs `win_rate()` hedge semantics:** In `cs-backtest/src/engine/backtest_use_case.rs:101-126`, `total_pnl()` (and thus `avg_pnl()`) sums option-leg P&L only (`total_pnl_with_hedge()` exists separately), whereas `win_rate()` counts trades with positive hedge-included P&L. `cs-python` currently never enables hedging, so the two cannot diverge in Python today; if hedging is exposed in `cs-python` later, `PyBacktestResult` should either expose both option and hedge-included totals or align them explicitly.
3. **`DeltaComputation` acronym `snake_case` tags:** Serde's `#[serde(rename_all = "snake_case")]` on `DeltaComputation` (`cs-domain/src/hedging/mod.rs:791-835`) serializes `EntryIV`, `CurrentMarketIV`, `EntryHV`, `CurrentHV`, and `HistoricalAverageIV` as `"entry_i_v"`, `"current_market_i_v"`, `"entry_h_v"`, `"current_h_v"`, and `"historical_average_i_v"`. S05 kept these pre-existing tags unchanged and pinned them in tests; renaming them to `"entry_iv"`, etc. would be a separate serde schema decision if desired.
