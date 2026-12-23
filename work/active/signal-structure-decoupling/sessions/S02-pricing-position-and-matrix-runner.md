# S02 — `cs-pricing`, `cs-position`, & `cs-backtest` Matrix Runner

- **Implements Spec:** [`SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md`](../../../specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md) (§6, §7)
- **Status Tracker:** [`../STATUS.md`](../STATUS.md)
- **Status:** Done

## Scope
1. `cs-pricing/src/composite_pricer.rs`: `StructuredTradePricer(CompositePricer)` + put-call parity test (`Long StandardButterfly(Call)` vs `Short IronButterfly`).
2. `cs-position/src/settlement/structured_trade_impl.rs`: `ExecutableTrade for StructuredTrade -> StructuredTradeResult` with honest static-arb detection, normalized Greeks, front/back/weighted vega, daily attribution, and `HasBprTimeline`.
3. `cs-backtest/src/engine/matrix.rs`: `MatrixBacktestResult` + `BacktestUseCase::execute_vehicle_matrix` sharing one `PreparedData` snapshot per event.
4. `TradeResultMethods for StructuredTradeResult` and `UnifiedBacktestResult::Structured`.

## Verification
- `cargo test -p cs-pricing -p cs-position -p cs-backtest --no-fail-fast`
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check.sh task`
