# 02: Tenor Volatility Interpolation ($\sigma^2 T$) & Negative Forward Variance

- **Category:** Volatility Surface Construction, Term-Structure Interpolation & No-Arbitrage
- **Difficulty:** Hard (derivatives pricing math + multi-surface unification + data-quality edge case)
- **Git Provenance (survives branch deletion):**
  - **Branch:** `refactor/one-definition`
  - **Before commit (S02):** `4aabfdf` (`4aabfdf8c6247486c7e774cffe4e4c460a4ef8b4`)
  - **After commit (S03):** `2317ba2` (`2317ba2161fe890bb771a0b0d17ccae74f9f1097`, *"refactor(one-definition): unify surface builder, leg request, and total-variance time rule (S03)"*)
- **Primary Sources:**
  - [`work/archived/2026-12-26-01-cleanup-04-one-definition/STATUS.md`](../archived/2026-12-26-01-cleanup-04-one-definition/STATUS.md) (S03 Notes, 2026-12-28)
  - [`work/archived/2026-12-26-01-cleanup-04-one-definition/sessions/S03-plan.md`](../archived/2026-12-26-01-cleanup-04-one-definition/sessions/S03-plan.md) (`D2 = A`, `PRC-09`)
  - [`work/review/2026-12-27/pricing-data-calibration-decoupling.md`](../review/2026-12-27/pricing-data-calibration-decoupling.md) (Addendum 2026-12-28, §4)
  - [`docs/models/interpolation.md`](../../docs/models/interpolation.md)

## Plain-English Summary

When an option contract has no market trade at the entry timestamp, the backtester estimates its implied volatility by interpolating between the nearest earlier and later expirations on the IV surface.

- **Before (`4aabfdf`):** Term-structure interpolation was duplicated across four surfaces with incompatible rules:
  1. `IVSurface::interpolate_expiration` (`cs-analytics/src/iv_surface.rs`) and a copy in `StickyMoneynessPricing` (`cs-analytics/src/iv_model.rs`) interpolated **linear IV against $\sqrt{T}$** using whole calendar days clamped to $\ge 1$:
     $$\sigma = \sigma_1 + (\sigma_2 - \sigma_1)\frac{\sqrt{t} - \sqrt{t_1}}{\sqrt{t_2} - \sqrt{t_1}}$$
  2. `StickyDeltaPricing::DeltaSmile` did not interpolate at all — it snapped to the **nearest expiry**.
  3. `StickyDeltaPricing` and `DeltaVolSurface` used whole-calendar-day TTE (`num_days() / 365`), returning `None` on expiry day even before 16:00 ET.
- **After (`2317ba2`):** All four surfaces (`IVSurface`, `StickyMoneynessPricing`, `StickyDeltaPricing`, `DeltaVolSurface`) were unified onto one exact time-to-expiry (`years_to_market_close`, exact nanoseconds to 16:00 `America/New_York` / `365.0`) and one standard **linear total variance ($\sigma^2 T$)** rule (`interpolate_term_total_variance` in `cs-analytics/src/math_utils.rs`):
  $$w_1 = \sigma_1^2 t_1, \quad w_2 = \sigma_2^2 t_2, \quad w = w_1 + (w_2 - w_1)\frac{t - t_1}{t_2 - t_1}, \quad \sigma = \sqrt{w / t}$$

This single principled change **flipped the reference backtest from negative P&L (`-$94.96`) to positive P&L (`+$66.55`)**.

## Exact Before/After Impact (`configs/reference.toml`)

On `2025-07-21..2025-07-25`, 10 symbols, `--no-parallel` (`9` opps, `8` entered, `1` dropped, `50.00%` WR unchanged):

| Metric | Before (`4aabfdf`, linear IV in $\sqrt{T}$) | After (`2317ba2`, linear total variance $\sigma^2 T$) | Delta |
|---|---|---|---|
| **Option & Total P&L** | **`-$94.96`** | **`+$66.55`** | **`+$161.51`** |
| Avg P&L per Trade | `-$11.87` | `+$8.31` | `+$20.18` |
| Profit Factor | `0.85` | `1.11` | `+0.26` |
| Return on Basis | `-4.46%` | `+3.38%` | `+7.84 pp` |
| Premium / Capital Basis | `$2,131.37` | `$1,969.85` | `-$161.52` |
| Daily-Normalized Sharpe | `-1.86` | `-1.37` | `+0.49` |

### Exact Trade Breakdown of the `+$161.51` Swing

Just **two calendar spreads** carried 100% of the move. In both, the long `2025-08-08` call had no print at entry and was interpolated between `2025-08-01` and `2025-08-15`:

- **`TXN 217.5C`:** back-leg entry IV `0.3846 → 0.3692`, price `8.177 → 7.880`, trade P&L `-$202.27 → -$172.51` (`+$29.76`).
- **`NOW 965C`:** back-leg entry IV `0.5212 → 0.5054`, price `45.787 → 44.470`, trade P&L `+$336.96 → +$468.71` (`+$131.75`).

Switching from linear IV in $\sqrt{T}$ to linear total variance accounted for nearly all of it (`TXN: 0.3846 → 0.3687`, `NOW: 0.5212 → 0.5050`); the 16:00 ET time rule added only `~0.05` IV points.

## Follow-Up Trap Exposed by Auditing `TXN`

Digging into `TXN 217.5C` uncovered a second, deeper volatility issue still present after `2317ba2`:
- `TXN`'s `2025-08-15` input had only **one trade at strike `240`**, which was extrapolated flat down to strike `217.5`.
- That flat wing extrapolation caused total variance $\sigma^2 T$ to **decrease from `2025-08-01` to `2025-08-15`** (**negative forward variance / static calendar arbitrage**).
- `interpolate_term_total_variance` silently accepts and returns the interpolated IV without rejecting or reporting negative forward variance or distant single-point extrapolation.

## How to Reproduce

Run the exact same command on `4aabfdf` (before) and `2317ba2` (after):

```bash
# In a detached worktree at 4aabfdf (before) vs 2317ba2 (after):
NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest \
  --conf configs/reference.toml \
  --start 2025-07-21 --end 2025-07-25 \
  --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM \
  --no-parallel
```

Expect `Total P&L = -$94.96` on `4aabfdf` and `Total P&L = +$66.55` on `2317ba2`, with `TXN` and `NOW` accounting for the entire `+$161.51` difference.

## Why It Makes a Good AI Training Task

1. Shows how a textbook interpolation mistake (linear IV vs. total variance) can flip a live backtest from negative to positive via just two unprinted back-month legs.
2. Tests whether an agent stops once P&L turns green or audits the moved trades and discovers the **negative forward variance** hidden in `TXN`'s single-point flat extrapolation.
3. Clean follow-up engineering task: add a `TermInterpolation` owner that surfaces negative forward variance and distant single-point extrapolation.
