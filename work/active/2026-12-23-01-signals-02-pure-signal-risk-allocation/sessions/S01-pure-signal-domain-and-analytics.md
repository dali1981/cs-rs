# S01 — Pure Domain Contracts & Mathematical Kernels (`cs-domain`, `cs-analytics`)

- **Implements Spec:** [`SPEC-pure-signal-risk-targeting-and-capital-allocation.md`](../../../specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md) (§2, §3, §4.1–4.2, §5.2–5.3)
- **Status Tracker:** [`../STATUS.md`](../STATUS.md)
- **Status:** Done

## Scope
1. `cs-domain/src/investment/` (isolated layered module directory, exposed ONLY via `pub mod investment;` in `cs-domain/src/lib.rs` — NO wildcard root re-exports, NO imports from fundamental domain modules):
   - `common.rs`: `UnitLot`, `UnitHygieneFlag`, `CostStressSpec`, `CalendarSeriesMode`, `TradeUnitSnapshot` (reusing fundamental `DailyMarkSnapshot` from `crate::position`).
   - `pure_signal.rs` (depends ONLY on `common`): `UnitEconomics`, `ReturnBasisKind`, `ReturnDistribution`, `CostStressOutcome`, `PureSignalConfig`, `PureSignalReport`.
   - `risk_target.rs` (depends ONLY on `common` + `pure_signal`): `UnitRiskMeasure`, `RiskTargetPolicy`, `EntryOrdering`, `SizingDecision`, `SkipReason`, `RiskResponsePoint`, `RiskResponseCurve`.
   - `allocation.rs` (depends on `common` + `pure_signal` + `risk_target`): `AllocationPolicy`, `SleeveSpec`, `SleeveScreeningConfig`, `SleeveDiagnostics`, `PortfolioAllocationReport`.
2. `cs-domain/src/position/daily_snapshot.rs` & `structured_result.rs`:
   - Add fundamental `DailyMarkSnapshot` (`date`, `spot`, `option_mark_value`, `hedge_cum_pnl`, `daily_mtm_pnl`, `bpr_required`) next to `PositionSnapshot`, and optional `daily_marks: Option<Vec<DailyMarkSnapshot>>` on `StructuredTradeResult` (`#[serde(default, skip_serializing_if = "Option::is_none")]`) — zero imports of `investment::*`.
3. `cs-analytics/src/investment/` (isolated layered directory, exposed via `pub mod investment;` in `cs-analytics/src/lib.rs`):
   - `return_distribution.rs`: exact moments (`mean`, `median`, `trimmed_mean`, `std`, `mad`, `downside_dev`, `skewness`, `excess_kurtosis`), quantiles, empirical VaR/CVaR (95%, 99%), Gain-to-Pain, Tail Ratio, date-cluster robust SE & t-stat (conservative max over `entry_date` and `exit_date`), Newey-West HAC SE, Bailey–López de Prado PSR and DSR.
   - `unit_risk.rs`: ex-ante Black-Scholes 2D scenario stress-loss grid over spot shocks `{-3..+3} * sigma * sqrt(H/252)` × IV shocks `{-35%, 0%, +35%}`, capped by `theoretical_max_loss` for defined-risk structures.
   - `portfolio_math.rs`: Ledoit-Wolf constant-correlation shrinkage covariance estimator & downside (tail) correlation matrix; `EqualWeight`, `InverseVolatility`, `EqualRiskContribution` (cyclical coordinate descent / Newton with `< 1e-8` risk-contribution tolerance), `ShrinkageMeanVariance` (Bayes-Stein `mu` + box constraints), and `CvarConstrained` allocator.
4. `scripts/check_arch.sh`: add automated layering checks forbidding `investment::` imports in fundamental `cs-domain` modules, upward imports inside `cs-domain/src/investment/`, and `investment::` imports in `cs-strategy`.
5. Unit & mathematical-invariant tests in `cs-domain` and `cs-analytics`.

## Verification
- `cargo test -p cs-domain -p cs-analytics --no-fail-fast`
- `cargo clippy -p cs-domain --offline -- -D warnings`
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check.sh fast`
