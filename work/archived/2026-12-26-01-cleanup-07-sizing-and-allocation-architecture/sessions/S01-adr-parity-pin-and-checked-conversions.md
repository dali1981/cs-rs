# S01: ADR-0014, hygiene contract, and checked numeric conversions

- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) (R1)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Session Plan:** [`S01-plan.md`](S01-plan.md) · **Audit:** [`../audits/AUDIT-sizing-and-allocation-architecture.md`](../audits/AUDIT-sizing-and-allocation-architecture.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings / Follow-ups:** Triaged 2026-12-29 [`portfolio-allocator-f64-to-decimal-zero-fallback.md`](../../../review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md) and [`pure_signal.rs` hygiene contract](../../../review/2026-12-26/01-cleanup/04-strategy-and-position.md#causality-and-look-ahead); ADR-0014 prerequisite for `APP-17`
- **Depends on:** None
- **Status:** Done

## Goal

Record ADR-0014 on the unified engine and causal `Portfolio` boundary, confirm the `pure_signal.rs` ex-post vs. entry-only hygiene contract, and replace all silent `f64 -> Decimal` and cost-stress fallbacks with checked error propagation (including checked equity-weight multiplication).

## Scope

- **ADR-0014:** Add `docs/adr/0014-unified-engine-and-portfolio-boundary.md` documenting:
  - one trading engine (backtest = historical feed, live/paper = live feed),
  - allocation as one unified concern (risk targeting, fixed dollar allocation, equal weights, ERC, MV, CVaR are allocation policies driving one step-driven, strictly causal `Portfolio` — not two separate sibling simulators),
  - plain trading terminology (`Portfolio`, `portfolio/`, `evaluation/`, `cs-portfolio-math`, and `strategy` replacing both `"investment"` and `"sleeve"`),
  - ex-post vs. entry-only hygiene separation (D3),
  - checked `f64 -> Decimal` conversions and single cost-stress scaling (D4).
- **Checked `f64 -> Decimal` conversions & checked multiplication:** Add `decimal_from_f64(value: f64, context: &'static str) -> Result<Decimal, InvestmentError>` in `cs-backtest/src/investment/error.rs`, use `checked_mul` for the 3 `equity * weight` calculations, and replace all 6 silent `.unwrap_or(...)` sites:
  - `portfolio_allocator.rs:1049`, `:1224`, `:1314`, `:1318`,
  - `risk_target.rs:310-311` (`total_avail_bpr`),
  - `risk_target.rs:672` (replace `MAX_BISECTION_EQUITY` float-to-Decimal fallback with an exact `Decimal` constant).
- **Checked cost-stress history scaling:** Fix `risk_target.rs:914-922` (`scale_unit_pnl_for_history`) to propagate `InvestmentError::CostModel` instead of silently falling back via `.map_or`.
- **`pure_signal.rs` hygiene contract (D3):** Document on `PureSignalEvaluator::evaluate_snapshots` why ex-post `hygiene_flags_for_snapshot` is intentional for Stage 1 quality auditing while Stages 2–3 strictly use `entry_hygiene_flags_for_snapshot`, and add a unit test pinning that an exit-side hygiene flag is caught by `PureSignalEvaluator` without leaking into causal sizing entry eligibility.

## Out of Scope

- Single-strategy vs. allocator parity spec (dropped per owner decision 2026-12-30: risk targeting is an allocation policy, not a parallel sibling simulator).
- Merging the two ledgers or deleting duplicate `can_use_marks` / `scale_trade_pnl` / batch-sizing functions (S02).
- Splitting god files or renaming `"investment"` and `"sleeve"` across crates (S03).
- Wiring `Portfolio` into `cs-backtest/src/engine/` (S04).
- Adding CLI flags or `scripts/check_arch.sh` guards (S05).

## How It Is Checked

- Red-phase tests: non-finite / overflowing `f64` conversion tests (including end-to-end `Decimal::MAX` BPR overflow tests) and `scale_unit_pnl_for_history` error-propagation test that fail before the fix and pass after; hygiene-contract unit test and exact `MAX_BISECTION_EQUITY` constant test.
- Full gate: `CARGO_LOCKED=1 CHECK_BASE=<base> bash scripts/check.sh full`.
- Reference runs: all 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md); zero number movement expected.
