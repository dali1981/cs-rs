# Design review 03: `cs-analytics` and `cs-pricing`

> **Review author (model): claude-sonnet-5-6 (Anthropic), via Hermes Agent** · 2026-12-26 · commit 3486ffb · full-codebase review

## Contents

1. [Two-minute summary](#two-minute-summary)
2. [Where to find X](#where-to-find-x)
3. [Architecture](#architecture)
4. [Data flow and sequence](#data-flow-and-sequence)
5. [Correctness hazards](#correctness-hazards)
6. [Design findings](#design-findings)
7. [Dead code](#dead-code)
8. [Strengths](#strengths)
9. [Suggested order](#suggested-order)
10. [Method and limits](#method-and-limits)

## Two-minute summary

> - **Foundations are sound.** `cs-analytics` does no I/O, and `cs-pricing` depends only on `cs-analytics`, `cs-domain` and `finq-core` *(2026-12-27: `finq-core` removed in vendor-boundary S01; `cs-pricing` now depends only on `cs-analytics` and `cs-domain`)*. One Black-Scholes kernel serves the Rust code.
> - **The main structural problem is several answers to "what is the IV here?"** There are two surfaces (`IVSurface`, `DeltaVolSurface`), several interpolators with different time rules, and two strike-space surface builders that have drifted apart.
> - **The pricer abstraction is half-migrated.** `CompositePricer` prices any `CompositeTrade`, yet four multi-leg pricers and six newtype wrappers remain. The multi-leg ones ignore parts of the `TradePricer` contract.
> - **Fix first (correctness):** put-leg delta selection always fails (PRC-01); SVI is ignored by strike-space comparison (PRC-02); `IVSurface::get_iv` borrows the opposite option type even when the policy says not to (PRC-03); Greeks can come from a made-up vol (PRC-04); campaign multi-leg pricers ignore pricing configuration (PRC-05).
> - Hazards below were found by reading code. None was reproduced by running it.

## Where to find X

| Topic | Location |
|---|---|
| BS price, IV solver, delta, Greeks | `cs-analytics/src/black_scholes.rs:39,71,125,164` |
| `Greeks` value object | `cs-analytics/src/greeks.rs:5` |
| Strike-space surface | `cs-analytics/src/iv_surface.rs:37` |
| Delta-space surface and slice | `cs-analytics/src/delta_surface.rs:18`, `vol_slice.rs:42` |
| Sticky strike / moneyness / delta | `cs-analytics/src/iv_model.rs:45,73,246` |
| SVI model and fitter | `cs-analytics/src/svi.rs:16`, `svi_fitter.rs:35` |
| Selection model, opportunity scan | `cs-analytics/src/selection_model.rs:68`, `opportunity.rs:67` |
| Constant-maturity ATM IV, straddle | `cs-analytics/src/atm_iv_computer.rs:72`, `straddle.rs:24` |
| P&L attribution | `cs-analytics/src/pnl_attribution.rs` |
| Investment and portfolio math | `cs-analytics/src/investment/` |
| `TradePricer`, leg pricing, fill policy | `cs-pricing/src/spread_pricer.rs:36,370,589` |
| Composite pricer and wrappers | `cs-pricing/src/composite_pricer.rs:213,377` |
| Multi-leg pricers | `cs-pricing/src/multi_leg_pricer.rs` |
| Condition policies (deep ITM, calendar arb, fallbacks) | `cs-pricing/src/condition_pricer.rs` |
| IV surface builders | `cs-pricing/src/iv_surface_builder.rs:20,97,120`, `spread_pricer.rs:882` |
| Historical volatility | `cs-pricing/src/historical_volatility.rs:17` |

## Architecture

### Pricers

```mermaid
classDiagram
    class TradePricer {
        <<trait>>
        +price_with_surface()
        +fill_policy() FillPolicy
        +condition_pricing() ConditionPricingConfig
        +price_with_same_day_fallback()
    }
    class SpreadPricer {
        -BSConfig bs_config
        -MarketTime market_close
        -PricingModel pricing_model
        -FillPolicy fill_policy
        +price_leg()
        +build_iv_surface()
    }
    class CompositePricer {
        -SpreadPricer inner
        +price(CompositeTrade)
    }
    class CalendarSpreadPricer
    class ShortStraddlePricer
    class IronButterflyCompositePricer
    class LongIronButterflyCompositePricer
    class CalendarStraddleCompositePricer
    class StructuredTradePricer
    class StranglePricer
    class ButterflyPricer
    class CondorPricer
    class IronCondorPricer

    TradePricer <|.. SpreadPricer : CalendarSpread
    TradePricer <|.. CompositePricer : LongStraddle
    TradePricer <|.. CalendarSpreadPricer
    TradePricer <|.. ShortStraddlePricer
    TradePricer <|.. IronButterflyCompositePricer
    TradePricer <|.. LongIronButterflyCompositePricer
    TradePricer <|.. CalendarStraddleCompositePricer
    TradePricer <|.. StructuredTradePricer
    TradePricer <|.. StranglePricer
    TradePricer <|.. ButterflyPricer
    TradePricer <|.. CondorPricer
    TradePricer <|.. IronCondorPricer
    CompositePricer *-- SpreadPricer
    CalendarSpreadPricer *-- CompositePricer
    ShortStraddlePricer *-- CompositePricer
    IronButterflyCompositePricer *-- CompositePricer
    LongIronButterflyCompositePricer *-- CompositePricer
    CalendarStraddleCompositePricer *-- CompositePricer
    StructuredTradePricer *-- CompositePricer
    StranglePricer *-- SpreadPricer
    ButterflyPricer *-- SpreadPricer
    CondorPricer *-- SpreadPricer
    IronCondorPricer *-- SpreadPricer
```

### Volatility types

```mermaid
classDiagram
    class IVSurface {
        -points
        +get_iv(strike, expiration, is_call)
    }
    class IVPoint
    class PricingIVProvider {
        <<trait>>
        +get_iv()
    }
    class StickyStrikePricing
    class StickyMoneynessPricing
    class StickyDeltaPricing
    class DeltaVolSurface {
        +get_iv(delta, expiration)
    }
    class VolSlice {
        +get_iv(delta)
        +get_iv_at_strike(strike)
        +fit_svi()
    }
    class SVIFitter
    class SVIParams
    class SelectionIVProvider {
        <<trait>>
        +get_iv_pair()
    }
    class StrikeSpaceSelection
    class DeltaSpaceSelection
    class OpportunityAnalyzer

    IVSurface *-- IVPoint
    PricingIVProvider <|.. StickyStrikePricing
    PricingIVProvider <|.. StickyMoneynessPricing
    PricingIVProvider <|.. StickyDeltaPricing
    PricingIVProvider ..> IVSurface
    DeltaVolSurface ..> IVSurface : from_iv_surface
    DeltaVolSurface *-- VolSlice
    VolSlice ..> SVIFitter
    VolSlice o-- SVIParams
    SelectionIVProvider <|.. StrikeSpaceSelection
    SelectionIVProvider <|.. DeltaSpaceSelection
    SelectionIVProvider ..> DeltaVolSurface
    OpportunityAnalyzer o-- SelectionIVProvider
```

## Data flow and sequence

### Option chain to leg price

```mermaid
flowchart TD
    A["chain: OptionBar slice"] --> B["build_iv_surface_minute_aligned<br/>spot per bar, bs_implied_volatility, bounds 0.01 to 5.0"]
    B --> C["IVSurface"]
    A --> D["SpreadPricer::price_leg_with_same_day"]
    C --> D
    D --> E{"fill_policy"}
    E -->|FixedWindow| F{"matching bar?"}
    F -->|yes| P["leg_from_print"]
    F -->|no| G["put-call parity"]
    G -->|fails| H["deep ITM, opt-in"]
    H -->|not applicable| I["PricingIVProvider::get_iv"]
    I -->|none| J["MissingQuotePolicy, else error"]
    E -->|Density| K{"print fresh?"}
    K -->|yes| P
    K -->|no| L["deep ITM, surface, stale print, parity, policy"]
    I -->|some| Q["leg_from_surface_iv: bs_price, bs_greeks"]
    P --> R["LegPricing: Decimal price, f64 iv and Greeks"]
    Q --> R
    G -->|ok| R
    L --> R
```

### Structured trade pricing

```mermaid
sequenceDiagram
    participant Run as engine runner
    participant Fall as price_trade_with_same_day_fallback
    participant STP as StructuredTradePricer
    participant CP as CompositePricer
    participant SP as SpreadPricer
    participant IVP as PricingIVProvider
    participant BS as black_scholes
    Run->>Fall: trade, chain, spot, time, surface
    Fall->>STP: price_with_surface
    STP->>CP: price(trade)
    loop each leg
        CP->>SP: price_leg_with_same_day
        alt print used
            SP->>BS: bs_implied_volatility and bs_greeks
        else surface used
            SP->>IVP: get_iv
            SP->>BS: bs_price and bs_greeks
        end
        SP-->>CP: LegPricing
    end
    CP->>CP: calendar arbitrage policy
    CP-->>Fall: CompositePricing
    opt InvalidIV and SameDaySameTypePrint
        Fall->>Fall: fetch same-day chain and build surface
        Fall->>STP: price_with_same_day_fallback
    end
    Fall-->>Run: result
```

## Correctness hazards

All are labelled **HAZARD**: established from the code, not reproduced at runtime.

### PRC-01 · HAZARD · High · Delta selection cannot select put strikes

> **Scope (checked by the lead reviewer):** this holds for a positive put-delta target, which includes the default (0.50). `delta + 1.0` then exceeds 1, `inv_norm_cdf` returns infinity and the function returns `None`. CLI validation only accepts `target_delta` in 0..1, so a negative value is not available as a workaround there.

- **Evidence:** `cs-strategy/src/selection/delta.rs:180-200` passes `is_call = false` with the positive `target_delta` to `delta_to_strike`. `cs-analytics/src/vol_slice.rs:379-387` computes `inv_norm_cdf(delta + 1.0)`; `math_utils.rs:19-21` returns infinity for any argument of 1 or more, so the result is `None`. The caller maps it to `SelectionError::NoIVSurface`. CLI validation restricts `target_delta` to `[0, 1]` (`cs-cli/src/config/validation.rs:107`), so a negative put delta cannot be supplied. A put calendar is a real configuration (`cs-backtest/src/config/compose.rs:114`, `:194-207`).
- **Also:** `get_iv(delta, …)` on these slices is indexed by **call** delta (`vol_slice.rs:80`), so passing a negative put delta would silently read the flat edge of the smile.
- **Principle:** make illegal states unrepresentable; one delta convention per type.
- **Recommendation:** introduce `CallDelta` / `PutDelta` newtypes, or convert at the boundary (`call_delta = 1 - |put_delta|`) before both the IV read and the strike inversion. Add a put-calendar selection test.
- **Effort:** S.

### PRC-02 · HAZARD · High · `--vol-model svi` does not affect the delta-scan comparison

- **Evidence:** `VolSlice::get_iv_at_strike` (`vol_slice.rs:298-353`) interpolates the raw smile and never reads `mode` or `svi_params`. `StrikeSpaceSelection` (the default, `selection_model.rs:108-116`; `opportunity.rs:76`) gets both IVs through it. `delta.rs:152-172` fits SVI and then scans with that analyzer. So the ratios and the chosen target delta use linear IVs; only the later `delta_to_strike` uses SVI.
- **Secondary:** `svi_interp` (`vol_slice.rs:256-265`) finds its strike from the **linear** IV, then evaluates SVI there, so the returned IV does not belong to the requested delta.
- **Principle:** LSP and mode encapsulation: every read on a slice should honour its mode.
- **Recommendation:** make the smile a strategy (`trait Smile { fn iv_at_log_moneyness(k) }`) and derive both delta and strike reads from it.
- **Effort:** M.

### PRC-03 · HAZARD · High · Opposite-type IV is used regardless of policy

- **Evidence:** `IVSurface::get_iv` (`iv_surface.rs:119-146`) silently falls back to the other option type. `StickyStrikePricing` delegates to it (`iv_model.rs:56`). `StickyMoneyness` (`iv_model.rs:105-113`) and `StickyDelta` do not fall back. The opt-in `MissingQuotePolicy::OppositeTypeParity` (`condition_pricer.rs:220-233`) therefore has no effect under sticky strike: the leg is priced from the other type, untagged, even under `Error`.
- **Principle:** LSP (the three providers have different contracts); no silent fallbacks.
- **Recommendation:** make `get_iv` same-type only; leave the fallback to the condition policy, which tags it.
- **Effort:** S. It can change sticky-strike results.

### PRC-04 · HAZARD · High · Greeks from an invented volatility

- **Evidence:** `spread_pricer.rs:715-756`: when the IV solve fails on a print, Greeks use `price / (0.4·S·√t)` clamped to `[0.10, 2.0]`, or `0.30`. The result carries `iv: None` but `greeks: Some(..)` with no `PricingConditionTag`, only a `debug!` log. The values flow into `net_delta` and friends (`composite_pricer.rs:67-72`) and on into position delta (`cs-position/src/settlement/iron_butterfly_impl.rs:117`).
- **Related:** legs with `greeks: None` (parity with no IV, `spread_pricer.rs:822`) are skipped, so net Greeks can be a partial sum that looks complete.
- **Principle:** fail loudly; `Option` should mean unknown.
- **Recommendation:** return `greeks: None`, and make composite net Greeks `Option` if any leg is missing. If an estimate is needed for hedging, tag it.
- **Effort:** S to M.

### PRC-05 · HAZARD · Medium · Campaign multi-leg execution ignores pricing configuration

- **Evidence:** `cs-backtest/src/campaign/session_executor.rs:430,528,651` use default calendar, composite and iron-butterfly pricers; `:763,872,981,1090` use `SpreadPricer::new()`. No `pricing_model`, fill policy or condition policy is applied. The structured engine path does apply all three (`engine/backtest_use_case.rs:530-534`).
- **Principle:** DIP: construct pricers once at the composition root and inject them.
- **Recommendation:** pass a configured pricer factory into `SessionExecutor`, or move the campaign path onto `StructuredTradePricer`.
- **Effort:** M.

### PRC-06 · HAZARD · Medium · Put-call parity is unconditional, untagged and unaged

- **Evidence:** `try_put_call_parity` (`spread_pricer.rs:764-841`) takes the first opposite-type bar with no timestamp check and adds no condition tag. In `FixedWindow` it runs **before** the surface (`:422-431`); in `Density` it runs after the surface and the stale print (`:650-662`). It ignores `MissingQuotePolicy::Error`. The formula is European with no dividends.
- **Recommendation:** express the fallback order as one explicit chain shared by both fill policies, tag parity, and apply the freshness rule.
- **Effort:** M.

### PRC-07 · HAZARD · Low · Smaller numeric gaps

- **FixedWindow accepts a non-positive print** (`spread_pricer.rs:532-536`; `price_to_decimal` rejects only non-finite values). `Density` filters `> 0` (`:623`).
- **`realized_volatility` can return `Some(NaN)` or `Some(inf)`** for a zero or negative close (`realized_volatility.rs:23-40`).
- **`bs_price` and `bs_greeks` do not guard `spot` or `strike` ≤ 0** (`black_scholes.rs:47,172`).
- **`CompositePricing::avg_iv` uses `0.0` for "none"** (`composite_pricer.rs:91-95`), so consumers test `> 0.0` (`iron_butterfly_impl.rs:123`) although `avg_iv_from_legs` already returns `Option`.
- **`StickyDeltaPricing` returns a non-converged value as success** (`iv_model.rs:330-343`).

**Recommendation:** validate at these edges and return `Option`/`Result`. **Effort:** S.

## Design findings

### PRC-08 · Medium · Two strike-space surface builders that have diverged

- **Evidence:** `SpreadPricer::build_iv_surface` (`spread_pricer.rs:882-962`) and `iv_surface_builder::build_iv_surface` (`iv_surface_builder.rs:20-89`) are near copies. The first uses the pricer's `bs_config` and `market_close` with inline `0.01..5.0` bounds; the second hard-codes `BSConfig::default()`, 16:00 and `validate_iv_for_surface`. The minute-aligned builder (`:120-297`) is a third loop. `SpreadPricer::with_market_close` therefore cannot affect surfaces from the builder. Hedging providers call one of these builders (`cs-position/src/hedging/delta_providers/current_market_iv.rs:69`).
- **Principle:** DRY, single source of truth.
- **Recommendation:** one `SurfaceBuilder { bs_config, market_close, validator }` with a spot-source function; delete the `SpreadPricer` copy.
- **Effort:** S to M.

### PRC-09 · Medium · Interpolation is re-implemented with different time rules

| Where | Strike axis | Time axis |
|---|---|---|
| `iv_surface.rs:200-302` | strike, linear | linear IV in √T |
| `iv_model.rs:132-233` | moneyness, linear | linear IV in √T (copy) |
| `iv_model.rs:371-447` | delta, linear | nearest expiry only |
| `vol_slice.rs:225-353` | delta or strike, linear | n/a |
| `delta_surface.rs:163-209` | per slice | linear total variance |
| `atm_iv_computer.rs:83-163` | ATM | linear total variance |
| `condition_pricer.rs:80-127` | median of 3 near ATM | nearest expiry |

Time-to-expiry also differs: pricing uses time to the market close (`spread_pricer.rs:872-876`), while the delta surface and sticky delta use whole calendar days (`delta_surface.rs:93`, `iv_model.rs:311`), so sticky delta returns `None` on expiry day.

- **Principle:** DRY; consistent numerics.
- **Recommendation:** one `interp1d(xs, ys, x)` with a stated extrapolation rule, and one `TermInterpolation` policy (total variance is the usual choice) used by every surface.
- **Effort:** M. Results will move; re-baseline deliberately.

### PRC-10 · Medium · Adding a structure costs a new pricer, and the old ones break the trait contract

- **Evidence:** `CompositePricer::price<T: CompositeTrade>` already covers any leg list (`composite_pricer.rs:241`). Yet six newtypes repeat the same three or four methods (`:377-693`) only because `TradePricer::Trade` is an associated type, and four multi-leg pricers copy `price_leg` calls, a result struct and `to_trading_context` (`multi_leg_pricer.rs:20-650`).
- **LSP:** the multi-leg impls (`:540-602`) do not override `fill_policy`, `condition_pricing` or `price_with_same_day_fallback`. A `StranglePricer` built from a density-configured `SpreadPricer` reports `FixedWindow` to callers that pick the chain (`cs-position/src/hedging/engine.rs:397`), and drops the same-day policy. They also skip the calendar-arbitrage check. Latent today because they are built with defaults (PRC-05).
- **Principle:** OCP, LSP, ISP.
- **Recommendation:** `impl<T: CompositeTrade> TradePricer<T> for CompositePricer` (trait generic over the trade, or a single `PhantomData<T>` wrapper). Delete the newtypes and multi-leg pricers; map leg positions from `CompositeTrade::legs()`. Remove the trait defaults so omissions do not compile.
- **Effort:** M.

### PRC-11 · Medium · `SpreadPricer` has too many jobs

- **Evidence:** `spread_pricer.rs` is one 1,009-line file holding the generic trait and error type, leg pricing, the calendar spread, two fill policies, parity, condition fallbacks, a surface builder and diagnostic logging (`:452-508`). Other pricers depend on it for leg pricing. `PricingError` still has `Polars` and `MissingColumn` (`:93-95`), never constructed, and `NoData` (`:90`), constructed only in a test stub (`cs-position/src/attribution/daily_marks.rs:366`). `price_leg` takes nine arguments (`:342-353`), including a provider the pricer could build from its own config, as every caller does.
- **Principle:** SRP.
- **Recommendation:** split into `trade_pricer.rs` (trait, error), `leg_pricer.rs` (with a `LegRequest` and `MarketSnapshot`), `quote_chain.rs` (ordered price sources) and the surface builder.
- **Effort:** M.

### PRC-12 · Low · Investment and portfolio math live in the options-analytics crate

- **Evidence:** `cs-analytics/src/investment/` is about 2,980 of the crate's lines: distribution inference, Ledoit-Wolf, ERC, FISTA and CVaR allocation. Only `unit_risk.rs:3-4` uses the options code (`bs_price`, `YEAR_DAYS`). `cs-domain/src/investment/pure_signal.rs:98,140` keeps mirror DTOs of its summaries. It uses `Vec<Vec<f64>>` and `String` errors.
- **Related:** the contract multiplier is defined three times (`cs-domain/src/lib.rs:6`, `cs-domain/src/trading_costs/models/mod.rs:30`, `cs-analytics/src/investment/unit_risk.rs:7`).
- **Note:** `cvar_constrained_allocation` (`portfolio_math.rs:863-1006`) is a seeded subgradient heuristic, feasible by rescaling but not proven optimal; name or document it so.
- **Principle:** SRP at crate level; common closure.
- **Recommendation:** move distribution and allocation math to a `cs-investment-math` crate; leave `unit_risk` depending on analytics; introduce a `Matrix` type and a typed error.
- **Effort:** M.

### PRC-13 · Low · Configuration scattered as literals; money boundary partly untyped

- **Evidence:** `r = 0.05` appears in `black_scholes.rs:28`, `iv_model.rs:255` and `cs-strategy/src/selection/delta.rs:59,73,89` (among others). IV bounds appear in `BSConfig` (`0.0001..5.0`), `IVValidator` (`0.01..5.0`) and inline at `spread_pricer.rs:926`. `pnl_attribution.rs:50-60` turns non-finite terms into zero with `unwrap_or_default`, shifting them into `unexplained`; that function is itself unused. `iv_surface.rs:22-27,170,228-234` substitutes `1.0`, `0.0` or `0.5` on failed conversions.
- **Recommendation:** one `PricingConfig` injected everywhere; keep `f64` for model math and `Decimal` for money, converting through one checked helper like `price_to_decimal` (`spread_pricer.rs:122`).
- **Effort:** S.

## Dead code

"Dead" means no non-test use outside definitions and re-exports in a workspace-wide text search of `.rs`, `.py` and `.ipynb`. A compiler-based check should confirm before deletion.

### PRC-14 · Low · Unused public API

| Item | Location |
|---|---|
| `TradeExecutorFactory` (re-exported, never constructed) | `cs-backtest/src/campaign/trade_executor_factory.rs:19` (outside scope; affects pricer wiring) |
| `calculate_spread_pnl_attribution`, `PnLAttribution` | `pnl_attribution.rs:35` |
| `IVSurface::get_iv_with_model`, `get_atm_term_structure` | `iv_surface.rs:153,177` |
| `DeltaVolSurface::forward_variance` | `delta_surface.rs:253` |
| `OpportunityAnalyzer::find_best_opportunity` | `opportunity.rs:138` |
| `OpportunityAnalyzer::with_selection_model` (no caller, so `DeltaSpaceSelection` never runs outside tests) | `selection_model.rs:15`, `opportunity.rs:80` |
| `SVIParams::has_butterfly_arbitrage`, `dw_dk`, `atm_variance`, `k_to_strike`, `strike_to_k` | `svi.rs:72-111` |
| `expected_1day_move_from_iv`, `expected_move_from_iv`, `iv_from_straddle` | `straddle.rs:228-263` |
| `PricingModel::from_string`, `InterpolationMode::from_string` | `iv_model.rs:474`, `vol_slice.rs:24` |
| `IVValidator::with_bounds`, `filter_valid`, `validate_entry_iv` | `iv_validation.rs:19,48,65` |
| `SpreadPricer::price_spread` | `spread_pricer.rs:235` |
| `CompositePricing::iv_ratio` | `composite_pricer.rs:143` |
| `Greeks::spread` | `greeks.rs:44` |

- `has_butterfly_arbitrage` is also the wrong test: `d²w/dk²` is non-negative whenever `b ≥ 0` (`svi.rs:79-91`), so it cannot detect butterfly arbitrage. Delete it, or implement the Durrleman `g(k) ≥ 0` condition.
- Both `from_string` functions silently map typos to a default; delete them.
- **Effort:** S.

## Strengths

- **Clean dependency direction.** `cs-analytics/Cargo.toml` has no I/O dependencies; `cs-pricing` stays free of Polars and strategy code (`lib.rs:1-4`).
- **Explicit, opt-in condition policies** with sorted, deduplicated tags and a `PriceSource` on each leg (`condition_pricer.rs`). This is the right place to move the remaining silent fallbacks.
- **Non-finite prices are errors** at the `Decimal` boundary (`spread_pricer.rs:122`), and `delta_to_strike_with_iv` rejects NaN (`vol_slice.rs:373`).
- **SVI fitting rejects poor fits** and scales variance for conditioning (`svi_fitter.rs:62-131`); a failed fit fails selection instead of degrading (`delta.rs:152-161`).
- **No look-ahead in historical volatility** (`historical_volatility.rs:23-33`), with a test for it.
- **Defensive investment kernels:** input, symmetry and PSD validation, convergence errors (`portfolio_math.rs`), and hard input checks in `compute_bs_stress_loss` (`unit_risk.rs:64-126`).
- **Small, real seams:** `PricingIVProvider` and `SelectionIVProvider` are narrow traits.
- **`YEAR_DAYS` duplication is pinned by a test** (`cs-pricing/src/lib.rs:36-43`).

## Suggested order

1. PRC-01, PRC-03, PRC-04, PRC-07: small, local, each with a failing test first.
2. PRC-02 and PRC-05.
3. PRC-08 and PRC-14 (delete before refactoring).
4. PRC-10 then PRC-11.
5. PRC-09 and PRC-06 with a deliberate result re-baseline.
6. PRC-12 and PRC-13.

## Method and limits

- Read-only review; nothing was built or run. The Mermaid diagrams were not machine-rendered (`mmdc` is not installed).
- Read closely: the pricing crate's production code, and the analytics kernels, surfaces and selection code. Test modules were mostly skimmed or skipped.
- `investment/return_distribution.rs` was only sampled (header, types, `empirical_cvar`, signatures). Its statistics are **not** reviewed for correctness.
- Callers in other crates were opened only where needed to support a finding.
