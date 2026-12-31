# Triage Review: Silent Bugs, Config Fail-Closed Fixes, and Hygiene

- **Date:** 2026-12-31
- **Origin:** `/session-execution triage` across `work/review/2026-12-26/01-cleanup/REVIEW-POINTS.md` and loose notes in `work/review/2026-12-27..31/`

Every item below was verified against the live codebase at `1469aa2` on 2026-12-31.

---

## 1. Silent Bugs & Numeric / Config Fail-Closed Fixes

### `TRG2-01`: `BprCapped` labels buying-power shortfalls as `MinLotExceedsRiskBudget` and skips Pass 2 water-filling
- **Where noted:** [bpr-capped-skip-reason-mislabeled-as-risk-budget.md](../../2026-12-30/bpr-capped-skip-reason-mislabeled-as-risk-budget.md)
- **Evidence:** `cs-position/src/sizing/position_sizer.rs:190` sets `q_risk = q_bpr` for `RiskTargetPolicy::BprCapped`, and lines `195-202` check `if q_risk == 0` before `else if q_bpr == 0`, labeling every buying-power shortfall as `SkipReason::MinLotExceedsRiskBudget` instead of `SkipReason::InsufficientBpr`. Downstream, `cs-backtest/src/portfolio/batch_sizing.rs:256-265` skips Pass 2 water-filling for `BprCapped` trades when `available_risk_budget` is `None`. (Fixing this may move reference portfolio numbers and require a significant-result entry.)

### `TRG2-02`: Silent `f64 -> Decimal` zero fallbacks in `cs-domain` trading-cost slippage models
- **Where noted:** [trading-cost-models-f64-to-decimal-zero-fallback.md](../../2026-12-30/trading-cost-models-f64-to-decimal-zero-fallback.md)
- **Evidence:** `cs-domain/src/trading_costs/models/half_spread.rs:83-86` returns `Decimal::ZERO` on non-finite or negative `spread_pct` and uses `Decimal::try_from(self.spread_pct).unwrap_or(Decimal::ZERO)`. `cs-domain/src/trading_costs/models/iv_based.rs:95-107` returns `0.0` on non-finite IV/parameters and converts `half_spread` with `Decimal::try_from(half_spread).unwrap_or(Decimal::ZERO)`; `entry_cost` (`:113, :120`) falls back to `0.30` / `default_iv`. Validate model parameters at construction (`clean-design` R5) and remove silent zero fallbacks (`clean-design` R6).

### `TRG2-03`: Non-finite raw `f64` `sim.exit_spot` forwarded to downstream post-simulation consumers
- **Where noted:** [non-finite-exit-spot-downstream-consumers.md](../../2026-12-30/non-finite-exit-spot-downstream-consumers.md)
- **Evidence:** `cs-backtest/src/engine/runner/mod.rs:172-247` records `Decimal::try_from(sim.exit_spot)` errors in `build_bpr_contexts`, but still passes raw `f64` `sim.exit_spot` directly to `trade.to_result` (`:181-193`), `exec_config.apply_trading_costs` (`:196-206`), and `enrichment::attach_post_trade_enrichments` (`:230-247`). Audit reachability and guard with a validated spot type (`clean-design` R5/R6).

### `TRG2-04`: TOML `[hedging] track_realized_vol = true` silently ignored when hedging is disabled
- **Where noted:** [toml-track-realized-vol-ignored-when-hedging-disabled.md](../toml-track-realized-vol-ignored-when-hedging-disabled.md)
- **Evidence:** `cs-cli/src/config/app.rs:737-746` returns `HedgeConfig::default()` (`track_realized_vol: false`) early when `!self.hedging.enabled`, silently dropping `[hedging] track_realized_vol = true` from TOML configs, whereas the CLI fails closed when `--track-realized-vol` is passed without `--hedge`. Reject non-default `[hedging]` execution keys when `enabled = false` (`clean-design` R7).

### `TRG2-05`: `Avg Winner` / `Avg Loser` formatted as `$0.00 (0.00%)` when there are zero winners or losers
- **Where noted:** [s06-accounting-and-result-followups.md](../../2026-12-27/s06-accounting-and-result-followups.md) (item 6)
- **Evidence:** `cs-cli/src/output/backtest.rs:41-44, 123-129` reads `summary.avg_winner` / `summary.avg_loser` (which default to `0` / `0.0` in `cs-domain/src/pnl/summary.rs:54-55` when empty) and prints `$0.00 (0.00%)` (visible in `fixtures/demo_golden.txt:29`). Represent undefined winner/loser averages as `Option` (or read from `TradeStatistics`) and display `N/A` / `—` instead of `$0.00 (0.00%)`.

---

## 2. Single-Owner Constants & Test Hygiene

### `TRG2-06`: `TRADING_DAYS_PER_YEAR` (`252.0`) duplicated across four crates + bare literals
- **Where noted:** [trading-days-per-year-duplicated-across-crates.md](../trading-days-per-year-duplicated-across-crates.md)
- **Evidence:** Defined separately in `cs-analytics/src/stress_loss.rs:11`, `cs-backtest/src/portfolio/pnl.rs:15`, `cs-position/src/sizing/position_sizer.rs:14`, and `cs-position/src/sizing/unit_risk.rs:22`, plus bare `252.0` literals in `cs-domain/src/value_objects/volatility.rs:256`, `cs-domain/src/hedging/metrics.rs:31`, and `cs-pricing/src/historical_volatility.rs:59`. Promote one `pub const TRADING_DAYS_PER_YEAR: f64 = 252.0` in `cs-domain` (with parity test for `cs-analytics`) per `clean-design` R1.

### `TRG2-07`: Ignored unit tests in `cs-data/src/demo_repos.rs` query stale November 2024 dates
- **Where noted:** [demo-repos-ignored-tests-stale-dates.md](../../2026-12-30/demo-repos-ignored-tests-stale-dates.md)
- **Evidence:** `cs-data/src/demo_repos.rs:393-421` (`test_demo_options_repository`, `test_demo_equity_repository`, `test_demo_earnings_repository`) query `2024-11-14` and `2024-11-01..2024-11-30`, whereas `fixtures/earnings.csv:1-2` contains August 2024 NVDA data (`2024-08-14` to `2024-08-28`). Update the dates to match the fixtures and un-ignore if hermetic.
