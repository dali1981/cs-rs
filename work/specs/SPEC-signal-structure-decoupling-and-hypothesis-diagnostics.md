# SPEC: Signal × Payoff Structure Decoupling and Organic Hypothesis Diagnostics

- **Status:** Implemented; initiative in [`work/archived/signal-structure-decoupling/`](../archived/signal-structure-decoupling/README.md)
- **Date:** 2026-12-23
- **Related ADRs:** ADR-0001 (bounded contexts), ADR-0003 (CLI DTOs), ADR-0004 (repository queries), ADR-0005 (test builders), ADR-0006 (gamma hedge trigger), ADR-0008 (capital basis), ADR-0010 (fill policy), ADR-0012 (pure strategy & position axes)

---

## 1. Motivation & Non-Goals

### Motivation
Current `cs-strategy` couples **when/whether to trade** (`TimingStrategy` + `RuleEvaluator`) directly with **which concrete option structure is traded** (`CalendarSpreadStrategy`, `LongStraddleStrategy`, `ShortIronButterflyStrategy`, etc.), and emits incompatible per-structure result structs (`CalendarSpreadResult`, `StraddleResult`, `IronButterflyResult`). That coupling causes two research failures:

1. **Confounded hypotheses:** You cannot cleanly test whether an edge comes from *volatility*, *term structure*, *smile curvature*, *direction/skew*, or *fill/cost assumptions* without swapping payoff vehicles on the exact same events, market snapshots, fill policy, and cost model.
2. **Pre-filtered blind spots:** Running strategies with heavy ad-hoc filters (e.g., `atm-7-30` IV slope) hides what the organic surface features actually predict across simple structures (`Straddle`, `Strangle`, `Butterfly`, `IronButterfly`, `Vertical`, `Calendar`).

### Non-Goals
- Do not remove or break existing `OptionsStrategy` implementations or CLI `cs backtest` commands.
- Do not change `fixtures/demo_golden.txt` or default fill/pricing policies.
- Do not silently clamp arbitrage violations; detect and flag them honestly.
- Do not add `polars` to any library crate (`cs-domain`, `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-studies`). Parquet export belongs solely in `cs-cli/src/output/`.

---

## 2. Architectural Boundaries (ADR-0001, ADR-0003, ADR-0012)

| Crate | Responsibility in this Spec | Forbidden |
|---|---|---|
| `cs-domain` | `WingWidthSpec`, `StructureKind`, `VerticalSpread`, `StandardButterfly`, `StructuredTrade` (`impl CompositeTrade`), `SurfaceFeatureSnapshot`, `LegExecutionRecord`, `StructuredTradeResult` (`TradeResult`, `HasAccounting`, `ApplyCosts`, `HasTradingCost`, `ToPnlRecord`) | `cs-analytics`, `polars`, `clap`, infra |
| `cs-strategy` | `SignalSpec`, `VehicleSpec`, `VehicleBuilder`, `ComposedStrategy` (`impl OptionsStrategy<Trade = StructuredTrade>`), `extract_surface_features` | `cs-pricing`, `cs-position`, `cs-backtest`, `polars`, `clap`, tokens `PricingModel`/`FillPolicy`/`HedgeConfig`/`MarginConfig`/`BacktestConfig` |
| `cs-pricing` | `StructuredTradePricer(CompositePricer)` implementing `TradePricer<Trade = StructuredTrade, Pricing = CompositePricing>` | `cs-strategy`, `cs-position`, `polars`, `clap` |
| `cs-position` | `ExecutableTrade` impl for `StructuredTrade -> StructuredTradeResult`, `HasBprTimeline` for `StructuredTradeResult`, daily `PositionAttribution` and `HedgingEngine` reuse | `cs-strategy`, `cs-backtest`, `polars`, `clap` |
| `cs-backtest` | `TradeResultMethods` for `StructuredTradeResult`, `UnifiedBacktestResult::Structured`, `execute_vehicle_matrix` shared-snapshot runner | `cs-data`, `cs-cli`, `polars`, `clap` |
| `cs-cli` | `cs matrix` subcommand (`MatrixArgs` DTO), Polars tidy Parquet + JSON writer (`cs-cli/src/output/structured_df.rs`) | Business/math logic duplicating lower layers |
| `notebooks/` | `hypothesis_lib.py` + `11_organic_hypothesis_explorer.py` (`# %%`) | Editing Rust or duplicating pricing |

---

## 3. Organic Hypothesis-to-Vehicle Mapping

Run organic, minimally filtered events (no `atm-7-30` IV-slope gate; only universe/data hygiene and `min_exit_dte >= 1`) across complementary payoff vehicles sharing the exact same market snapshot:

| Economic Hypothesis | Surface / Arb Analog | Vehicles | Diagnostic Comparison |
|---|---|---|---|
| Outright volatility (IV vs RV, gamma vs theta) | Level / ATM variance | `straddle-long`, `straddle-short`, `strangle-long`, `strangle-short` | Directional neutrality (hedged vs unhedged); gamma vs theta |
| Smile curvature / wing richness & execution friction | Butterfly ($\partial^2 C/\partial K^2 \ge 0$) | `butterfly-call-long`, `butterfly-put-long`, `iron-butterfly-short`, `iron-butterfly-long` | `Long Call Butterfly - Short Iron Butterfly ≈ 0` by put-call parity (gap = microstructure/fill/cost friction); `Short Straddle - Short Iron Butterfly` = OTM wing cost |
| Directional drift / put-call skew | Vertical ($\partial C/\partial K \in [-1,0]$) | `vertical-call-long`, `vertical-put-long` | Isolates directional drift & skew exposure masquerading as vol edge |
| Term structure (`iv_front` vs `iv_back`) | Calendar ($\partial(\sigma^2 T)/\partial T \ge 0$) | `calendar-call`, `calendar-put`, `calendar-straddle` | `Call Calendar - Put Calendar` checks symmetry vs directional/dividend leak |

---

## 4. Domain Model (`cs-domain`)

### 4.1 `cs-domain/src/value_objects/structure_spec.rs`
- `WingWidthSpec`:
  - `Absolute(Decimal)` — dollar width (legacy/explicit)
  - `PctOfSpot(f64)` — fraction of entry spot (e.g. `0.05` = 5% wing/width; validates `> 0` and finite)
  - `TargetDelta(f64)` — target absolute OTM option delta (e.g. `0.25`; validates `(0, 0.5)`)
- `StructureKind` enum (`#[serde(rename_all = "snake_case")]`):
  `Straddle`, `Strangle`, `Butterfly`, `IronButterfly`, `Vertical`, `Calendar`, `CalendarStraddle`.
- `TradeDirection` reuse (`Long`, `Short`) — verify existing enum in `cs-domain::value_objects`.
- `SurfaceFeatureSnapshot` (all optional `f64` / `i32` / `usize` so missing data never drops a trade):
  - `atm_iv_front: Option<f64>`
  - `atm_iv_back: Option<f64>`
  - `iv_term_ratio: Option<f64>` (`atm_iv_front / atm_iv_back` when `atm_iv_back > 0`)
  - `iv_term_diff: Option<f64>` (`atm_iv_front - atm_iv_back`)
  - `skew_25d_front: Option<f64>` (`iv_25d_put - iv_25d_call`)
  - `butterfly_25d_front: Option<f64>` (`0.5 * (iv_25d_put + iv_25d_call) - atm_iv_front`)
  - `surface_point_count: usize`
  - `dte_front: Option<i32>`
  - `dte_back: Option<i32>`
  - `days_to_earnings: Option<i32>`

### 4.2 `cs-domain/src/entities/structured_trade.rs`
- `VerticalSpread`: `long_leg`, `short_leg` (same expiry, same `OptionType`, distinct strikes `long.strike != short.strike`). Implements `CompositeTrade`.
- `StandardButterfly`: `lower_wing` (qty 1), `center_leg` (qty 2 via two `OptionLeg` entries with opposite sign), `upper_wing` (qty 1), all same expiry and same `OptionType`, strict ordering `lower_wing.strike < center_leg.strike < upper_wing.strike`, `is_long: bool` (long = `+1 lower, -2 center, +1 upper`; short = `-1 lower, +2 center, -1 upper`). Implements `CompositeTrade` returning 4 `(&OptionLeg, LegPosition)` entries `[lower, center, center, upper]`.
- `StructuredTrade`:
  - `vehicle_id: String` (e.g. `"butterfly-call-long"`, `"iron-butterfly-short"`)
  - `structure_kind: StructureKind`
  - `direction: TradeDirection`
  - `option_type: OptionType` (primary type; Call by convention for straddles/strangles/iron butterflies/calendar straddles)
  - `legs: Vec<(OptionLeg, LegPosition)>` (signed multiset; implements `CompositeTrade`)
  - `wing_width_abs: Option<Decimal>` (actual wider wing or spread width in dollars)
  - `is_asymmetric_wings: bool`
- Exact `theoretical_max_loss_per_share(&self, entry_net_cost_per_share: Decimal) -> Option<Decimal>`:
  - Only defined for single-expiry trades (returns `None` for multi-expiry calendars where terminal payoff depends on unmodeled back-expiry IV).
  - Evaluates the exact piecewise-linear expiration payoff `P(S) = sum(sign_i * intrinsic_i(S)) - entry_net_cost_per_share` across breakpoints `{0} ∪ {distinct strikes}` (using `entry_net_cost_per_share > 0` for debit paid, `< 0` for credit received).
  - Computes asymptotic right-tail slope `slope_inf = sum(sign_i for call legs)`. If `slope_inf < 0`, max loss is unbounded (`None`). Otherwise, `max_payoff_loss = -min_S P(S)`. Returns `Some(max_payoff_loss.max(Decimal::ZERO))` (with separate raw unbounded check for static-arb detection when a defined-risk spread has `min_S P(S) > 0`, i.e., negative unclamped max loss).
  - Also exposes `unclamped_min_terminal_pnl_per_share(&self, entry_net_cost_per_share: Decimal) -> Option<Decimal>` so `has_static_arb_violation` can detect impossible credits (`min_S P(S) > 0`) without hiding them via `.max(0)`!
- Helper accessors: `front_expiry()`, `back_expiry()`, `center_strike()`, `lower_strike()`, `upper_strike()`, `trade_type()` (mapping to `TradeType` — adding `TradeType::VerticalSpread` and `TradeType::StandardButterfly` or updating exhaustive matches cleanly across the workspace).

### 4.3 `cs-domain/src/entities/structured_result.rs`
- `LegExecutionRecord`: `symbol`, `strike`, `expiration`, `option_type`, `position` (`Long`/`Short` as string or enum), `entry_price`, `exit_price`, `entry_iv`, `exit_iv`, `entry_source`, `exit_source`.
- `StructuredTradeResult`: unified completed-trade record storing:
  - Identity & structure metadata (`signal_name`, `vehicle_id`, `structure_kind`, `direction`, `option_type`, `symbol`, `earnings_date`, `earnings_time`, `entry_time`, `exit_time`, `n_legs`, `center_strike`, `lower_strike`, `upper_strike`, `front_expiry`, `back_expiry`, `wing_width_abs`, `wing_width_pct_spot`, `is_asymmetric_wings`)
  - Organic surface features (`surface_features: SurfaceFeatureSnapshot`, plus `iv_entry`, `iv_exit`, `iv_change`)
  - Spot & timing (`spot_at_entry`, `spot_at_exit`, `spot_ret_pct`, `is_0dte_exit`)
  - Execution & provenance (`entry_net_cost`, `exit_net_cost`, `capital_required_val`, `theoretical_max_loss`, `has_static_arb_violation`, `entry_leg_sources`, `exit_leg_sources`, `entry_pricing_conditions`, `exit_pricing_conditions`, `entry_surface_time`, `exit_surface_time`, `legs: Vec<LegExecutionRecord>`)
  - Normalized Greeks (per-share: `net_delta`, `net_gamma`, `net_theta`, `net_vega`, `front_vega`, `back_vega`, `weighted_vega`; dimensionless: `gamma_1pct_delta_drift`, `vega_pct_spot`, `theta_pct_spot`)
  - P&L, costs, hedging & attribution (`gross_pnl`, `trading_costs`, `pnl`, `pnl_pct`, `ret_on_max_loss_pct`, `hedge_position`, `hedge_pnl`, `total_pnl_with_hedge`, `cost_summary`, `position_attribution`, `bpr_timeline`, `delta_pnl`, `gamma_pnl`, `theta_pnl`, `vega_pnl`, `unexplained_pnl`, `success`, `failure_reason`)
  - Implements `TradeResult`, `HasAccounting`, `ApplyCosts`, `HasTradingCost`, `ToPnlRecord`.
  - Sign convention: `entry_net_cost` and `exit_net_cost` are **per-contract signed cash costs** (`> 0` = debit to enter / cost to close; wait — be explicit and uniform!):
    - `entry_net_cost = entry_pricing.net_cost * 100` (`+` = debit paid, `-` = credit received).
    - `exit_net_cost = exit_pricing.net_cost * 100` (same `CompositePricing` sign convention: `+` = long value received when closing? Wait: `exit_pricing.net_cost` is the cost to *establish* the same position at exit, so closing it yields `+exit_pricing.net_cost`!).
    - Therefore, for **every** structure and direction: `gross_pnl = exit_net_cost - entry_net_cost`.
      - Example Long Straddle: pay `+$1000` (`entry_net_cost = +1000`), sell at exit for `$1200` (`exit_net_cost = +1200`), `pnl = +200`.
      - Example Short Straddle: receive `$1000` (`entry_net_cost = -1000`), buy back at `$700` (`exit_net_cost = -700`), `pnl = -700 - (-1000) = +300`.
      - Example Short Iron Butterfly: receive `$800` (`entry_net_cost = -800`), close for `$500` (`exit_net_cost = -500`), `pnl = -500 - (-800) = +300`.
      - Example Long Call Butterfly: pay `$200` (`entry_net_cost = +200`), close for `$450` (`exit_net_cost = +450`), `pnl = +250`.

---

## 5. Pure Strategy Decoupling (`cs-strategy`)

- **`cs-strategy/src/signal.rs`:** `SignalSpec { name: String, timing: TimingStrategy, rules: RuleEvaluator }` — completely structure-blind.
- **`cs-strategy/src/vehicle.rs`:**
  - `VehicleSpec { id: String, kind: StructureKind, direction: TradeDirection, option_type: OptionType, wing_width: WingWidthSpec, min_straddle_dte: i32 }`.
  - `VehicleSpec::parse(token: &str, wing_width: WingWidthSpec, min_straddle_dte: i32)` supporting canonical IDs:
    `straddle-long`, `straddle-short`, `strangle-long`, `strangle-short`, `butterfly-call-long`, `butterfly-call-short`, `butterfly-put-long`, `butterfly-put-short`, `iron-butterfly-short`, `iron-butterfly-long`, `vertical-call-long`, `vertical-call-short`, `vertical-put-long`, `vertical-put-short`, `calendar-call`, `calendar-call-short`, `calendar-put`, `calendar-put-short`, `calendar-straddle`, `calendar-straddle-short`.
  - `VehicleBuilder::build_trade(spec: &VehicleSpec, ctx: &StrategyContext<'_>, selector: &dyn StrikeSelector) -> Result<StructuredTrade, SelectionError>`:
    - Uses `ctx.criteria` (already tightened by `StrategyContext::new` for `min_exit_dte`) for **every** vehicle.
    - Resolves `WingWidthSpec` (`Absolute`, `PctOfSpot`, or `TargetDelta` via `DeltaVolSurface`).
    - Requires **strictly distinct strikes** on `Vertical` (`lower < upper`) and `Butterfly` / `IronButterfly` (`lower < center < upper`), failing loudly with `SelectionError` if snapping collapses two strikes.
    - Validates `max_short_dte` on single-expiry structures.
  - `ComposedStrategy { signal: SignalSpec, vehicle: VehicleSpec }` implementing `OptionsStrategy<Trade = StructuredTrade>`.
- **`cs-strategy/src/surface_features.rs`:**
  - `extract_surface_features(spot, surface, entry_time, earnings_date, short_exp, long_exp) -> SurfaceFeatureSnapshot`.
  - Standard conventions: `skew_25d_front = iv_25d_put - iv_25d_call`, `butterfly_25d_front = 0.5 * (iv_25d_put + iv_25d_call) - atm_iv_front`.
  - Uses `DeltaVolSurface` with `DEFAULT_RISK_FREE_RATE` (0.05) and gracefully returns `None` for any unavailable metric — never fails a trade.

---

## 6. Valuation & Settlement (`cs-pricing`, `cs-position`)

- **`cs-pricing/src/composite_pricer.rs`:** Add `StructuredTradePricer(pub CompositePricer)` implementing `TradePricer<Trade = StructuredTrade, Pricing = CompositePricing>` (same newtype pattern as existing pricers). Full `ConditionPricingConfig` and `FillPolicy` support inherited automatically.
- **`cs-position/src/settlement/structured_trade_impl.rs`:** `impl ExecutableTrade for StructuredTrade` -> `StructuredTradeResult`.
  - `validate_entry`: enforces `max_leg_iv`, debit sign (`> 0`) for long debit spreads / credit sign (`< 0`) for short credit spreads, and `min_entry_cost` on `|net_cost|`.
  - Computes exact `theoretical_max_loss` and `has_static_arb_violation` (true if single-expiry `unclamped_min_terminal_pnl < 0` is violated — i.e., `min_terminal_pnl > 0` for riskless arb on entry credit — OR realized `exit_value < 0` on long debit structures, OR realized `pnl < -theoretical_max_loss - tol` on defined-risk structures; multi-expiry calendar checks `entry_net_cost <= 0` or `exit_net_cost < 0` for long / opposite for short).
  - Normalizes Greeks per share (`net_delta`, `net_gamma`, `net_theta`, `net_vega`), dimensionless (`gamma_1pct_delta_drift = |net_gamma| * spot * 0.01`, `vega_pct_spot = net_vega / spot * 100`, `theta_pct_spot = net_theta / spot * 100`), separate `front_vega` / `back_vega` and Sinclair Ch. 13 `weighted_vega` (`sum_i sign_i * vega_i * sqrt(30 / max(dte_i, 1))`) for multi-expiry structures.
  - Populates `LegExecutionRecord`s, `entry_leg_sources`, `exit_leg_sources`, `is_0dte_exit`, and single-step `LegAttributionCalculator`.
- **`cs-position/src/margin/bpr.rs`:** `impl HasBprTimeline for StructuredTradeResult`.

---

## 7. Shared-Snapshot Matrix Runner (`cs-backtest`)

- **`cs-backtest/src/engine/matrix.rs`:**
  - `MatrixBacktestResult { signal_name, vehicles, results: Vec<StructuredTradeResult>, dropped_events: Vec<(String, TradeGenerationError)>, total_opportunities, sessions_processed, return_basis, margin_config, hedge_capital_basis, hedge_margin_rate }`.
  - `BacktestUseCase::execute_vehicle_matrix(&self, signal: &SignalSpec, vehicles: &[VehicleSpec]) -> Result<MatrixBacktestResult, BacktestError>`:
    1. Loads & filters earnings events **once**.
    2. For each event, prepares `PreparedData` **once** (`TradeSimulator::prepare`), checks `signal.rules()` market rules **once**, and extracts `SurfaceFeatureSnapshot` **once** (using the first vehicle's or canonical front/back expiries when available, refined per-vehicle with exact trade expiries `dte_front`/`dte_back`/`atm_iv_front`/`atm_iv_back`!).
    3. Iterates every `VehicleSpec` on the exact same `PreparedData`, builds `StructuredTrade`, executes via `execute_priced_trade`, attaches `SurfaceFeatureSnapshot`, applies hedging/daily attribution/costs, and appends either `StructuredTradeResult` or `(vehicle_id, TradeGenerationError)`.
- Add `UnifiedBacktestResult::Structured(BacktestResult<StructuredTradeResult>)` and `TradeResultMethods for StructuredTradeResult`.

---

## 8. CLI & Tidy DataFrame Export (`cs-cli`)

- **`cs-cli/src/args/matrix.rs`:** `MatrixArgs` DTO (ADR-0003) with `--vehicles`, `--wing-pct`, `--wing-delta`, `--wing-width`, `--min-exit-dte`, `--min-straddle-dte`, timing, data/earnings source, hedging, attribution, cost, fill-policy, condition-pricing, and `--output` / `--drops-output`.
- **`cs-cli/src/commands/matrix.rs`:** Thin composition root wiring `UseCaseFactory` -> `execute_vehicle_matrix` -> `output::structured_df`.
- **`cs-cli/src/output/structured_df.rs`:** Polars Parquet writer (and JSON writer) exporting one tidy row per `(event, vehicle)` with flat typed columns covering identity, organic surface features, normalized Greeks, provenance, P&L/costs/hedging/attribution.

---

## 9. Organic Hypothesis Diagnostics & Interactive Python Script (`notebooks/`)

- **`notebooks/hypothesis_lib.py`:** Standalone, clean library with explicit NaN masks, standard Python `bool(...)`, and dimensionless feature matrices (no raw share price in clustering/classification!).
  - `load_matrix_df(path)`
  - `vehicle_scorecard(df)`
  - `paired_hypothesis_decomposition(df)` — matches on `(symbol, earnings_date)` for `Butterfly − IronButterfly`, `Short Straddle − Short IronButterfly`, `Call Calendar − Put Calendar`, `Call Vertical` vs `Put Vertical`, plus pure-print sub-checks.
  - `organic_feature_diagnostics(df, vehicle_id, target="total_pnl")` — Spearman correlations, quantile buckets, temporal + `GroupKFold(symbol)` OOS classification (ROC-AUC, balanced accuracy, Q4 − Q1 OOS P&L), and dimensionless k-means clustering with permutation test. **Zero target leakage** (only entry-time features in predictors).
- **`notebooks/11_organic_hypothesis_explorer.py`:** Percent-format (`# %%`) interactive script runnable in Zed/VS Code (`Python (cs-rs)` kernel) and headlessly via `ipython`.
