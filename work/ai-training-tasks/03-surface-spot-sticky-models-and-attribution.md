# 03: Minute-Aligned Surface Spot Bug, Sticky Models & Attribution Coupling

- **Category:** Volatility Surface Semantics, Sticky-Strike vs. Sticky-Moneyness & P&L Attribution
- **Difficulty:** Hard (subtle timestamp/spot semantics + cross-layer model coupling)
- **Git Provenance (survives branch deletion):**
  - **Branch:** `refactor/one-definition`
  - **Before commit (S05):** `8706874` (`8706874641c165e9acefac5060a05d733de1b16f`)
  - **After commit (S06):** `29986c8` (`29986c87edede9099e074abac3b3e79e20ce19f1`, *"refactor(one-definition): attribution pricing model and load invariants (S06)"*)
  - **Docs / Addendum commit:** `480cd89` (`docs(models): describe how volatility surfaces and interpolation work`)
- **Primary Sources:**
  - [`work/archived/2026-12-26-01-cleanup-04-one-definition/sessions/S06-plan.md`](../archived/2026-12-26-01-cleanup-04-one-definition/sessions/S06-plan.md) ("The plan is wrong on one fact", 2026-12-28)
  - [`work/review/2026-12-28/s06-surface-spot-serde-and-sample-order.md`](../review/2026-12-28/s06-surface-spot-serde-and-sample-order.md)
  - [`work/archived/2026-12-26-01-cleanup-04-one-definition/STATUS.md`](../archived/2026-12-26-01-cleanup-04-one-definition/STATUS.md) (S06 Notes, 2026-12-28)
  - [`work/review/2026-12-27/pricing-data-calibration-decoupling.md`](../review/2026-12-27/pricing-data-calibration-decoupling.md) (Addendum 2026-12-28, §3 & §5)

## Plain-English Summary

Immediately after unifying tenor interpolation in S03, `one-definition` S06 wired P&L attribution (`cs-position/src/attribution/valuation.rs`) to use the run's configured `PricingModel` (`StickyStrike`, `StickyMoneyness`, `StickyDelta`) instead of hardcoding `StickyMoneyness`. That seemingly routine plumbing task uncovered **three major volatility-surface subtleties**:

### 1. `build_iv_surface_minute_aligned` Silently Collapses `StickyStrike == StickyMoneyness`
When writing a red-phase test asserting that `StickyStrike` and `StickyMoneyness` give different IVs after spot moves, both returned the **exact same number** (`0.5804995933911155`).
- **Why:** `build_iv_surface_minute_aligned` (`cs-pricing/src/iv_surface_builder.rs`) sets `surface.spot_price()` to `latest_spot` (the equity spot at the **latest option print** in the chain) instead of the equity spot at the **requested snapshot timestamp**.
- Whenever all option bars in a chain share one print minute, every `IVPoint`'s `spot_at_bar == surface.spot_price()`. At lookup time, sticky-moneyness rescales strike by `spot_at_bar / surface.spot_price() = 1.0`, silently collapsing `StickyMoneyness` into `StickyStrike` even if the underlying moved between the print minute and the snapshot timestamp!

### 2. Hardcoded `StickyMoneyness` in Attribution & Unreached Consumers
Fixing attribution to honor `--pricing-model sticky-strike` on `configs/reference.toml --attribution` moved all 8 trades' Greek P&L decomposition (and the unexplained residual actually *grew*):

| Attribution Component | Before (`8706874`, hardcoded `StickyMoneyness`) | After (`29986c8`, run's `StickyStrike`) |
|---|---|---|
| Gross / Net Delta P&L | `$207.73` | **`$103.80`** |
| Gamma P&L | `-$24.32` | `-$25.50` |
| Theta P&L | `$2,637.95` | `$2,597.98` |
| **Vega P&L** | **`-$1,446.74`** | **`-$1,043.66`** |
| Unexplained Residual | `-$1,313.79` | `-$1,571.79` |

Moreover, hedging delta providers (`current_market_iv.rs`, `historical_average_iv.rs`) and the entry IV rule (`cs-strategy/src/rules/evaluator.rs`) still call `IVSurface::get_iv` directly (always `StickyStrike`), ignoring `pricing.model`.

### 3. Two-Surface Missing-Data Asymmetry
Even after S03 unified time-to-expiry and $\sigma^2 T$ tenor interpolation, `IVSurface` and `DeltaVolSurface` (`cs-analytics/src/delta_surface.rs`) still have conflicting contracts:
- If a target expiry exists on `DeltaVolSurface` but its curve is empty (e.g. strikes far from spot so delta rounds to `0` or `1`), `DeltaVolSurface::get_iv` returns `None`, whereas `IVSurface` interpolates across neighboring expiries.
- `IVSurface` separates calls and puts; `DeltaVolSurface` merges them into one curve.

## How to Reproduce

Compare attribution under `--pricing-model sticky-strike` on `8706874` (before) vs. `29986c8` (after):

```bash
NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest \
  --conf configs/reference.toml \
  --pricing-model sticky-strike --attribution \
  --start 2025-07-21 --end 2025-07-25 \
  --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM \
  --no-parallel
```

To inspect the `latest_spot` collapse directly, read `build_iv_surface_minute_aligned` in `cs-pricing/src/iv_surface_builder.rs` at `29986c8` and check the S06 attribution tests in `cs-position/src/attribution/` (which had to place option prints on two distinct minutes so `spot_at_bar != surface.spot_price()`).

## Why It Makes a Good AI Training Task

- Classic "red-phase test exposes a deeper design bug": a simple config-plumbing task reveals that print-time spot and snapshot/valuation-time spot were conflated on the IV surface.
- Tests methodological honesty: reporting accurately when the consistent model increases the unexplained attribution residual (`-$1,313.79 → -$1,571.79`) rather than fudging it.
