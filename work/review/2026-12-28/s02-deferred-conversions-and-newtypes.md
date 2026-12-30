# S02 Deferred Items: Money/Unit Newtypes & Non-Pricing Conversion Fallbacks

**State:** Open. `PerShare`/`PerContract`, `OptionLeg::occ_ticker` removal, `SpotPrice::try_to_f64`, and non-pricing `.unwrap_or(0.0)` sites done in [S02](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S02-trade-invariants-and-typed-units.md). Left: `Shares`, `Ratio`, and `Symbol` newtypes (deferred per `D1 = A`).

- **Status:** Provisional (deferred from `one-definition` S02 on 2026-12-28)
- **Target Initiative:** Initiative #6 (`nothing-stale`) in [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md)
- **Origin:** [`S02-plan.md`](../../archived/2026-12-26-01-cleanup-04-one-definition/sessions/S02-plan.md) (`D1 = A`, `D-S02-2 = A`) · [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md)

Everything intentionally left out of `one-definition` S02 is cataloged here so Initiative #6 picks it up without re-discovery.

## 1. `DOM-06` Money & Unit Newtypes (Deferred per `D1 = A`)

From [`02-domain-model.md`](../2026-12-26/01-cleanup/02-domain-model.md#dom-06-money-and-quantity-types-are-mixed-units-live-in-comments):
- Introduce `PerShare` and `PerContract` newtypes first (prevents `×100` unit mix-ups across settlement, accounting, BPR, and results).
- Follow with `Shares`, `Ratio`, and `Symbol` where domain boundaries mix raw `Decimal`, `f64`, `i32`, and `String`.
- Keep `f64` for Greeks, IV, and model math; keep `Decimal` for exact money at boundaries.
- Scope spans ~7 crates (`cs-domain`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-cli`, `cs-python`).

## 2. Dead Strike Helper (`OptionLeg::occ_ticker`)

- `cs-domain/src/entities.rs:103-128`: `OptionLeg::occ_ticker()` uses `.unwrap_or(0)` when parsing `strike_millis` to `u64`.
- Phase 0 search confirmed **zero production callers** (only 2 unit tests in `cs-domain/src/entities.rs:165-186`).
- **Action for Initiative #6 (`nothing-stale`):** delete `occ_ticker()` if still unused, or convert to `checked_mul` returning `Option<String>` if a live consumer appears.

## 3. Non-Pricing `Decimal -> f64` `unwrap_or(0.0)` / `unwrap_or(1.0)` Sites

S02 eliminated silent `0.0`/`0.5`/`1.0` numeric conversion fallbacks in surface, model, and strike paths (`iv_surface.rs`, `delta_surface.rs`, `iv_model.rs`, `Strike`, `spread_pricer.rs`, `condition_pricer.rs`, `selection/atm.rs`, `hedging/delta_providers/common.rs`, `ib_options_repo.rs`). The following non-surface/non-strike sites remain for Initiative #6 (or #7 for investment replay):

| Crate / File | Lines | Current Pattern | Notes |
|---|---|---|---|
| `cs-domain/src/value_objects.rs` | `:204` | `SpotPrice::to_f64(&self) -> f64` (`try_into().unwrap_or(0.0)`) | Used across `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-studies`; pairs naturally with `DOM-06` newtypes |
| `cs-domain/src/value_objects.rs` | `:572-574, 589` | `try_into().unwrap_or(0.0)` in earnings move stats | Check if caller/struct is still live in #6 (`DOM-12`) |
| `cs-domain/src/pnl/record.rs` | `:87, 129` | `.unwrap_or(0.0)` | Return/PnL `Decimal -> f64` |
| `cs-domain/src/pnl/statistics.rs` | `:163` | `r.peak_capital.try_into().unwrap_or(0.0)` | Statistics aggregation |
| `cs-domain/src/position/position_attribution.rs` | `:210` | `total_net_delta_pnl.to_f64().unwrap_or(0.0)` | Daily average delta P&L |
| `cs-position/src/margin/bpr.rs` | `:191` | `spot.to_f64().unwrap_or(0.0)` | BPR snapshot spot |
| `cs-position/src/hedging/analytics.rs` | `:27` | `(hedge_contribution / hedge_cost).try_into().unwrap_or(0.0)` | Hedge efficiency ratio |
| `cs-position/src/sizing/position_sizer.rs` | `:127-129` | `.to_f64().unwrap_or(0.0)` | Sizing helper |
| `cs-backtest/src/engine/runner.rs` | `:103-104` | `.to_f64().unwrap_or(0.0)` | Trade summary helper |
| `cs-backtest/src/engine/backtest_use_case.rs` | `:146, 238, 280, 328, 355, 491` | `.try_into().unwrap_or(0.0)` / `.to_f64().unwrap_or(0.0)` | Summary statistics |
| `cs-backtest/src/investment/portfolio_allocator.rs` | `:1283, 1286, 1294, 1565, 1566, 1572, 1580, 1608, 1615, 1746` | `.to_f64().unwrap_or(0.0)` / `unwrap_or(1.0)` | Investment ledger / reporting (relevant to #6 or #7) |
| `cs-backtest/src/investment/risk_target.rs` | `:267, 269, 403, 404, 410, 418, 979, 980` | `.to_f64().unwrap_or(0.0)` | Risk targeting ledger (relevant to #6 or #7) |
| `cs-cli/src/output/backtest.rs` | `:470, 490` | `.to_f64().unwrap_or(0.0)` | Display formatting |
| `cs-cli/src/output/atm_iv.rs` | `:28, 134` | `.parse::<f64>().unwrap_or(0.0)` | Display formatting |
| `cs-cli/src/commands/investment.rs` | `:320, 466, 467, 502` | `.to_f64().unwrap_or(0.0)` | Display formatting |
| `cs-studies/src/minute_aligned_iv_use_case.rs` | `:280, 316, 604` | `obs.spot.to_string().parse::<f64>().unwrap_or(0.0)` | Study summary formatting |
