# S02: extract one step-driven causal Portfolio and shared sizing/P&L core

- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) (R2)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-sizing-and-allocation-architecture.md`](../audits/AUDIT-sizing-and-allocation-architecture.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings / Follow-ups:** `APP-17` (two parallel capital ledgers, duplicate batch sizing, duplicate `scale_trade_pnl`, triple `can_use_marks`)
- **Depends on:** [`S01`](S01-adr-parity-pin-and-checked-conversions.md)
- **Status:** Done

## Goal

Replace the two parallel capital ledgers (`RiskTargetSimulator::simulate` and `simulate_unified_ledger`), two batch sizers, two `scale_trade_pnl` implementations, and three `can_use_marks` copies with one step-driven, strictly causal `Portfolio` state machine plus shared batch-sizing and P&L helpers.

## Scope

- **Shared P&L & mark helpers:** Extract one shared module containing:
  - `can_use_marks(snap, include_hedge_pnl)` (retiring copies in `risk_target.rs:181`, `portfolio_allocator.rs:1088`, `pure_signal.rs:461`),
  - `unit_net_pnl(snap, include_hedge_pnl)` (retiring copies across all three files),
  - `scale_trade_pnl(...)` supporting both `Option<&CostStressSpec>` and `Option<&dyn TradingCostCalculator>` + `cost_contexts` (D4; retiring the drifted copy in `portfolio_allocator.rs:1114`).
- **Shared batch sizer:** Extract one `size_simultaneous_batch(...)` supporting `EqualSharePreAllocate` (with cheapest-`min_capital` deterministic water-filling), `Alphabetical`, and `EntryScoreDesc`, parameterized by `available_risk_budget: Option<f64>`, retiring the duplicate batch sizer (`portfolio_allocator.rs:1620-1730`).
- **Step-driven causal `Portfolio`:** Extract one `Portfolio` struct holding equity, peak/prev EOD equity, open positions (carrying both `strategy_id` and `risk_committed`), pending/closed causal unit-return history per strategy, per-strategy stats, sized trades, decisions, and equity curve, with explicit chronological step methods ready for S04's live/historical engine loop:
  - `settle_exits(ts, exiting_ids)` (exits-before-entries at identical timestamps),
  - `size_entries(ts, strategy_batches, budget_strategy)` (unified single- and multi-strategy BPR/risk pool budgeting),
  - `open_or_settle_position(...)` (permutation-symmetric deferred zero-duration settlement at `ts`),
  - `book_daily_marks(date)`,
  - `record_eod(date, force_record)`.
- **Rewire both simulators:** Drive both `RiskTargetSimulator::simulate` (risk-targeted allocation policy) and `PortfolioAllocator::allocate` (multi-strategy allocation policies) through the single `Portfolio` core, deleting `simulate_unified_ledger` and all duplicate loop code.

## Out of Scope

- Splitting the remaining non-ledger code in `portfolio_allocator.rs` / `risk_target.rs` / `pure_signal.rs` or renaming `"investment"` and `"sleeve"` workspace-wide (S03).
- Wiring `Portfolio` into `cs-backtest/src/engine/` (S04).
- CLI/app changes and `scripts/check_arch.sh` guard updates (S05).

## How It Is Checked

- New unit tests exercising `Portfolio` step-by-step directly (`settle_exits` → `size_entries` → `book_daily_marks` → `record_eod`), including simultaneous multi-strategy entries, zero-duration trades, and exits-before-entries.
- All existing `RiskTargetSimulator` and `PortfolioAllocator` test suites pass unchanged.
- `rg` confirms exactly one definition of `can_use_marks`, `scale_trade_pnl`, and simultaneous batch sizing in `cs-backtest`.
- Full gate: `CARGO_LOCKED=1 CHECK_BASE=<base> bash scripts/check.sh full`.
- Reference runs: all 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md); zero number movement expected. The 4 reference runs did not move. `risk-sweep --policy bpr-capped` did move, by an owner decision: see the [significant result](../../../significant-results/2026-12-30-bpr-capped-leftover-buying-power-unused.md).
