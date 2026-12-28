# Interpolation

A lookup works across strikes within each expiry, then across expiries if the wanted expiry gives no answer.

## Across strikes

| Lookup | Coordinate | Between points | Outside the points |
|---|---|---|---|
| Sticky strike | Strike | Linear | Flat |
| Sticky moneyness | Strike divided by stock price | Linear | Flat |
| Sticky delta | Black-Scholes delta, solved iteratively | Linear | Flat |
| Delta surface, linear | Call delta | Linear | Flat |
| Delta surface, SVI | Log strike over forward | Fitted curve | Fitted curve |

- Sticky moneyness places each point using the stock price of its own trade, and the wanted strike using the surface's stock price (that of the latest bar).
- Sticky delta returns nothing if it does not converge.
- SVI needs at least five points per expiry. A failed fit is an error, with no fall back to linear. SVI describes one expiry; it says nothing about the rule across expiries.

## Across expiries

One function for every lookup: `interpolate_term_total_variance` in `cs-analytics/src/math_utils.rs`.

With volatility `σ` and time `t`, between an earlier expiry (1) and a later one (2):

```
w1 = σ1² × t1,  w2 = σ2² × t2
w  = w1 + (w2 − w1) × (t − t1) / (t2 − t1)
σ  = √(w / t)
```

- `t` is the time to 16:00 New York time on the expiry, on a 365-day year.
- **Assumption:** each day between the two expiries adds the same variance.
- Outside the available expiries the volatility is flat.
- At or after the close of the wanted expiry there is no volatility.

## Known limits

1. **Negative forward variance is not detected.** If total variance is lower at the later expiry, the result is still returned.
2. **A distant single point counts like any other.** Flat extrapolation from one far strike can feed the rule across expiries.
3. **Missing data is handled differently.** If the wanted expiry exists but its delta curve gives nothing, `DeltaVolSurface` returns nothing. The strike, moneyness and delta lookups on `IVSurface` go on to other expiries.
4. **Calls and puts** are kept apart on `IVSurface` and merged on `DeltaVolSurface`.
