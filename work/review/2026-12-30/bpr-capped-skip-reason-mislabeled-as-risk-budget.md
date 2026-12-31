# `BprCapped` labels buying-power shortfalls as `MinLotExceedsRiskBudget`

**State:** Planned in [01-triage-silent-bugs-and-hygiene](../2026-12-31/01-triage-silent-bugs-and-hygiene/REVIEW-POINTS.md) (`TRG2-01`)

**Source:** Observed during `S02` of [`sizing-and-allocation-architecture`](../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S02-plan.md) (2026-12-30); also the root cause recorded in [`2026-12-30-bpr-capped-leftover-buying-power-unused.md`](../../significant-results/2026-12-30-bpr-capped-leftover-buying-power-unused.md).

In [`cs-position/src/sizing/position_sizer.rs`](../../../cs-position/src/sizing/position_sizer.rs#L190-L202), `PositionSizer::decide` sets `q_risk = q_bpr` for `RiskTargetPolicy::BprCapped` (line 190) and checks `if q_risk == 0` before `else if q_bpr == 0` (lines 196–198). As a result:

- Every buying-power shortfall under `BprCapped` is reported as `SkipReason::MinLotExceedsRiskBudget` instead of `SkipReason::InsufficientBpr`.
- Downstream reporting in [`cs-backtest/src/investment/risk_target.rs`](../../../cs-backtest/src/investment/risk_target.rs#L494-L532) counts these skips under `skip_rate_min_lot_pct` and can classify the point as `BindingRegime::MinLotQuantized` even though the binding constraint is buying power, not a risk budget.
- Under `EqualSharePreAllocate`, Pass 2 water-filling in [`cs-backtest/src/investment/batch_sizing.rs`](../../../cs-backtest/src/investment/batch_sizing.rs#L254-L265) never retries `BprCapped` skips because `available_risk_budget` is `None`.

Out of scope for S02 (`cs-position` is untouched). Fixing `BprCapped` in `PositionSizer::decide` to report `SkipReason::InsufficientBpr` when `q_bpr == 0` will also restore Pass 2 buying-power water-filling under `BprCapped` (and will require a matching significant-result entry if/when changed).
