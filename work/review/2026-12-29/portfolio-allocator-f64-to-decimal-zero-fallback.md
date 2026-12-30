# Portfolio allocator turns failed `f64` to `Decimal` conversions into zero

**State:** Planned in [07-sizing-and-allocation-architecture](../../active/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/README.md).

**Source:** Observed during S02 of [nothing-stale](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S02-plan.md) (2026-12-29).

While S02 replaced `Decimal -> f64` `.unwrap_or(0.0)` sites with `InvestmentError::NumericOverflow`, four reverse `f64 -> Decimal` sites in `cs-backtest/src/investment/portfolio_allocator.rs` (`:1049`, `:1224`, `:1314`, `:1318`) still use `Decimal::try_from(...).unwrap_or(Decimal::ZERO)` (and `cs-backtest/src/investment/risk_target.rs:672` uses `Decimal::try_from(MAX_BISECTION_EQUITY).unwrap_or(...)`).

Replace those silent fallbacks with checked `InvestmentError::NumericOverflow` propagation (natural fit for [sizing-and-allocation-architecture](../../active/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/README.md)).
