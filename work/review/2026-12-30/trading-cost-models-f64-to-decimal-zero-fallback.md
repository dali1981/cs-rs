# Silent `f64 -> Decimal` zero fallbacks in `cs-domain` trading-cost slippage models

**State:** Planned in [01-triage-silent-bugs-and-hygiene](../2026-12-31/01-triage-silent-bugs-and-hygiene/REVIEW-POINTS.md) (`TRG2-02`)

**Source:** Observed during `S01` of [`sizing-and-allocation-architecture`](../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S01-plan.md) (2026-12-30).

Two `Decimal::try_from(...).unwrap_or(Decimal::ZERO)` fallbacks remain in `cs-domain` outside Initiative 07's scope:

- [`cs-domain/src/trading_costs/models/half_spread.rs`](../../../cs-domain/src/trading_costs/models/half_spread.rs#L82-L90): `HalfSpreadSlippage::half_spread` guards `!self.spread_pct.is_finite() || self.spread_pct < 0.0` (returning `Decimal::ZERO`) and then converts `self.spread_pct` with `Decimal::try_from(self.spread_pct).unwrap_or(Decimal::ZERO)` (line 86).
- [`cs-domain/src/trading_costs/models/iv_based.rs`](../../../cs-domain/src/trading_costs/models/iv_based.rs#L103-L108): `IVBasedSlippage::half_spread_cost` converts `half_spread` with `Decimal::try_from(half_spread).unwrap_or(Decimal::ZERO)` (line 106), and `spread_percentage` (lines 94–100) returns `0.0` on non-finite IV or parameters.

Validate `spread_pct` / `base_spread_pct` / `iv_multiplier` / `max_spread_pct` in the model constructors (`clean-design` R5) so unrepresentable or non-finite parameters cannot be constructed and these silent zero fallbacks can be removed (`clean-design` R6).
