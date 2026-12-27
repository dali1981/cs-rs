# Audit: findings in scope

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md)
- **Author (model):** claude-sonnet-5-6 (Anthropic), via Hermes Agent · 2026-12-27
- **Method:** static search at `4943b59`. **Nothing was reproduced by running it.** Full descriptions are in [`work/review/2026-12-26/`](../../../review/2026-12-26/00-INDEX.md), reports 02–06.

| Finding | Session | State | Evidence |
|---|---|---|---|
| STR-02 | S01 | Fixed in S01 (`d835fc3`, `c447350`) | Reproduced in red-phase tests; replaced `min_straddle_dte` with per-slot `ExpirySchedule` + `LegSpec` and rejected delta selection on non-calendars |
| PRC-03 | S02 | Fixed in S02 (`bcf23f1`) | Reproduced in red-phase tests; `IVSurface::get_iv` is now same-type only; opposite-type IV fallback happens solely via `condition_pricer` with tag |
| PRC-04 | S02 | Fixed in S02 (`bcf23f1`) | Reproduced in red-phase tests; removed ATM/`0.30` fallback in `leg_from_print`; `CompositePricing` net Greeks are `Option<f64>`; `LegAttributionCalculator` rejects missing entry leg Greeks |
| PRC-06 | S02 | Fixed in S02 (`bcf23f1`) | Reproduced in red-phase tests; `try_put_call_parity` selects latest valid bar (`closed_ns <= now_ns`), enforces freshness, guards finite `> 0.0`, and emits `PricingConditionTag::PutCallParityPrice` |
| STR-11 | S02 | Fixed in S02 (`bcf23f1`) | Reproduced in red-phase tests; `HasDelta`/`HasGamma`/`HedgePathInput` use `Option<f64>` and `GammaApproximation` fails with explicit reason on missing/partial leg Greeks |
| PRC-01 | S03 | Fixed in S03 (`ba902f1`) | Reproduced in red-phase tests; added typed `OptionDelta` and updated `VolSlice`, `DeltaVolSurface`, `SelectionIVProvider`, `OpportunityAnalyzer`, `DeltaStrategy`, `ATMStrategy`, `vehicle.rs`, and `matrix.rs` to map puts onto `1 + Δ_put` |
| PRC-02 | S03 | Fixed in S03 (`ba902f1`) | Reproduced in 3 `cs-analytics` red-phase tests; `VolSlice` now solves SVI strikes via Brent root finding and dispatches `get_iv`, `get_iv_at_strike`, and `delta_to_strike` on `self.mode` |
| PRC-07 | S03 | Fixed in S03 (`ba902f1`) | All 5 sub-items reproduced in red-phase tests: `FixedWindow` rejects `<= 0`/non-finite prints; `realized_volatility` returns `None` on invalid inputs; `bs_price`/`bs_greeks` return `Option<_>` with domain guards; `CompositePricing::avg_iv` is `Option<f64>`; `StickyDeltaPricing::get_iv` returns `None` on non-convergence |
| STR-01 | S04 | Fixed in S04 (`71f6d5b`) | Reproduced in 4 red-phase tests; added `cs-domain::RehedgePolicy` / `HedgePolicyError`, removed `last_gamma.unwrap_or(0.0)`, and rejected gamma triggers paired with non-gamma delta modes in domain/engine/backtest/CLI |
| STR-04 | S04 | Fixed in S04 (`71f6d5b`) | Reproduced in 6 red-phase tests (incl. deferred `GreeksComputer` `0.30` fallback); added `AttributionConfig::validate` (rejects `HistoricalAverageIV` and HV `window < 2`), `SnapshotValuator`, single-pass fallback-free `GreeksComputer::evaluate_with_surface`, and wired `entry_iv` into `compute_position_attribution` |
| STR-10 | S04 | Fixed in S04 (`71f6d5b`) | Reproduced in 2 red-phase tests; extracted `cs-domain::payoff` (`wider_wing_width`, piecewise-linear terminal payoff) and reused across `StructuredTrade`, `StandardButterfly`, `IronButterfly`/`LongIronButterfly`, `cs-strategy`, and legacy iron butterfly settlement |
| APP-07 | S05 | Fixed in S05 (`109b1ca`) | Reproduced in 2 full-port contract tests; added `latest_closed_within` and `first_after_within` (unified with `last_prints_within` via `pick_per_contract`), wired `max_bar_age` & `session_spot_bar` & `in_regular_session` into demo adapters, and covered all 7 options + 3 equity port methods in `within_adapter_contract.rs` |
| APP-08 | S05 | Fixed in S05 (`109b1ca`) | Reproduced in 5 IB tests + 1 demo test; added `RepositoryError::{Storage, Unsupported}`, `cs-data-ib/src/ib_error.rs::map_ib_error`, propagated non-`NotFound` errors in IB forward loop, added `path.exists()` checks in `Demo*Repository::from_dir`, mapped `earnings_rs::Error` in `map_earnings_rs_error`, and added corrupt-file tests across all adapters |
| APP-11 | S05 | Fixed in S05 (`109b1ca`) | Reproduced in 2 IV study tests (`pricing_study` already propagated); added `IvSkipCounts`, `MinuteAlignedSkipCounts`, `Repository(#[from] RepositoryError)`, `TradingCalendar::is_trading_day` loop filter, checked EOD spot before contract loop, removed `eprintln!` swallowing, and printed skip counts in `cs-cli/src/commands/atm_iv.rs` |
| APP-12 | S05 | Fixed in S05 (`109b1ca`) | Reproduced with 65-trading-day HV 60d test (`hv_60d` was `None`); replaced calendar-day `collect_daily_closes` with `get_daily_closes` keyed by ET date in `BTreeMap` |
| APP-13 | S05 | Fixed in S05 (`109b1ca`) | Reproduced in `runner.rs` + `matrix.rs` tests; added `EnrichmentDegradation` + `count_degraded_enrichments`/`count_degraded_trades`, `StructuredTradeResult::degraded_enrichments: BTreeSet<EnrichmentDegradation>`, `BprTimelineOutput`, unified post-trade enrichment in `cs-backtest/src/engine/enrichment.rs` (hedged + unhedged attribution, BPR, daily marks), `cs-domain/src/testing.rs` stubs, summary counts on `BacktestResult`/`MatrixBacktestResult`, `degraded_enrichments` column in `StructuredMatrixRow`, and conditional CLI/JSON display |
| APP-16 | S05 | Fixed in S05 (`109b1ca`) | Reproduced in 3 ordering tests (`cs-domain`, `cs-data`, `cs-data-finq`); derived `PartialOrd, Ord` on `CallPut`, added `sort_option_bars`, and applied across `last_prints_within`, `latest_closed_within`, `first_after_within`, demo, finq, and IB |
| DOM-02 | S06 | Code present | `rolling_result.rs:219` (3x credit), `capital.rs:146` |
| DOM-05 | S06 | Code present | `accounting_statistics` is called only by tests |
| DOM-14 | S06 | Code present | `rollable.rs:74-78` does not state signs |
| DOM-16 | S06 | Code present | `has_accounting.rs:64` returns 0.0 for missing capital |
| APP-06 | S06 | Code present | `matrix.rs:389` hard-codes `sessions_processed` |
| APP-20 | S06 | Code present | `config/mod.rs:285,319`; no caller found |
| PRG-04 | S06 | Code present | `cs-python/src/domain.rs:237-244` Greeks are `None`; `test = false` |
