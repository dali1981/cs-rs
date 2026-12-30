# S04: wire causal Portfolio directly into the trading engine

- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) (R4)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-sizing-and-allocation-architecture.md`](../audits/AUDIT-sizing-and-allocation-architecture.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings / Follow-ups:** Owner Decision `D1` (Path 2 — unified engine; backtest = historical feed, live = live feed)
- **Depends on:** [`S03`](S03-rename-and-split-portfolio-and-evaluation.md)
- **Status:** Not started

## Goal

Wire the step-driven `Portfolio` directly into `cs-backtest/src/engine/` so the engine can execute chronologically with live equity, BPR, and integer contract sizing on market data (ready for both historical backtests and future live feeds), while keeping 1-contract unit execution unchanged.

## Scope

- **Decouple entry preparation from position lifecycle in `cs-backtest/src/engine/`:**
  - Refactor `EventExecutionContext` (`cs-backtest/src/engine/matrix/event_execution.rs`) so entry preparation + market-rule checks + strike selection + entry pricing + entry-only validation (`prepare_entry_candidates`) is cleanly separable from position lifecycle simulation (`simulate_and_finalize_trade`).
  - Keep existing 1-contract parallel `execute()` and `execute_vehicle_matrix()` calling those exact same two phases with zero behavior change.
- **Add chronological portfolio execution mode (`BacktestUseCase::execute_portfolio`):**
  - Group discovered events chronologically by `entry_time` and advance an explicit event-time clock together with active open-position `exit_time`s and trading days:
    1. Settle all open positions exiting at `<= ts` via `Portfolio::settle_exits`.
    2. Prepare & price all entry candidates firing at `ts` (strictly entry-observable margin/risk).
    3. Ask `Portfolio::size_entries` for integer contracts `q_i` and `SizingDecision`s.
    4. For `q_i > 0`, simulate lifecycle/hedging and register the open position in `Portfolio` (and document/handle causal closed-return tracking cleanly when `UnitRiskMeasure::CausalRollingVol` is used vs. `BsStressLoss` / `MaxLossOrMargin`).
    5. Book daily MTM marks and EOD equity (`Portfolio::book_daily_marks`, `Portfolio::record_eod`).
  - Support both single-strategy and multi-strategy inputs through the same chronological loop so future live/paper drivers can feed live market snapshots into the exact same step contract.
- **Engine-vs-Replay Parity Test:**
  - Add an integration test on in-memory multi-day / simultaneous-entry / zero-duration market fixtures proving that `BacktestUseCase::execute_portfolio(...)` produces **identical** `SizingDecision`s, `SizedTradeRecord`s, and `EquityCurvePoint`s to running 1-contract `execute_vehicle_matrix(...)` and replaying the resulting `TradeUnitSnapshot`s through `Portfolio`.

## Out of Scope

- Exposing new CLI flags or wiring `cs-app` user-facing commands for portfolio mode (S05).
- Live broker order routing or live feed ingestion adapters (`SPEC-live-paper-trading-and-historical-replay.md`).
- Changing default 1-contract `cs backtest` / `cs matrix` output, `fixtures/demo_golden.txt`, or any reference run.

## How It Is Checked

- Red-phase test: Engine-vs-Replay Parity Test and chronological causality tests (exits-before-entries, simultaneous-entry BPR sharing, zero-duration settlement, skipped trade `q == 0` never mutates equity/BPR).
- Full gate: `CARGO_LOCKED=1 CHECK_BASE=<base> bash scripts/check.sh full`.
- Reference runs: all 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md); zero number movement expected.
