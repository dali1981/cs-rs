# Initiative: Signal × Payoff Structure Decoupling & Organic Hypothesis Diagnostics

**Where it came from:** Feature work started on 2026-12-23: [separating signals from option structures](../../specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md).

- **State:** `archived` (2027-01-01); all sessions done
- **Implements Spec:** [`SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md`](../../specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md)
- **Diagnostic Audit:** [`audits/AUDIT-current-strategy-vehicle-coupling.md`](audits/AUDIT-current-strategy-vehicle-coupling.md) · [`audits/AUDIT-2026-12-23-strategy-recap-and-organic-hypothesis-diagnostics.md`](audits/AUDIT-2026-12-23-strategy-recap-and-organic-hypothesis-diagnostics.md)
- **Actionable Plan:** [`PLAN.md`](PLAN.md)
- **Status Tracker:** [`STATUS.md`](STATUS.md)

## Goal

Decouple structure-blind trading signals (`SignalSpec`) from signal-blind payoff vehicles (`VehicleSpec`), support relative strike/wing sizing (`PctOfSpot`, `TargetDelta`, `Absolute`), add `VerticalSpread` and `StandardButterfly` alongside existing structures, extract organic surface features without pre-filtering, run shared-snapshot multi-vehicle matrices into a tidy Parquet DataFrame (`cs matrix`), and explore hypotheses via an interactive `# %%` Python script.

## Executable Sessions (3 Pro Dev → Pro Review → Improvement Rounds)

| Session | Round | Scope | Status |
|---|---|---|---|
| [S01](sessions/S01-domain-and-strategy-decoupling.md) | 1 | `cs-domain` types/exact piecewise-linear `max_loss` + `cs-strategy` `SignalSpec`/`VehicleSpec`/`SurfaceFeatureSnapshot` | Done |
| [S02](sessions/S02-pricing-position-and-matrix-runner.md) | 2 | `cs-pricing` `StructuredTradePricer` + `cs-position` `ExecutableTrade`/`HasBprTimeline` + `cs-backtest` shared-snapshot matrix runner | Done |
| [S03](sessions/S03-cli-dataframe-export-and-hypothesis-diagnostics.md) | 3 | `cs-cli` `cs matrix` & Polars Parquet export + `notebooks/hypothesis_lib.py` & `11_organic_hypothesis_explorer.py` + real Q3 2025 runs | Done |
