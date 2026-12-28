# Volatility surfaces

## Source data

- Input is the trade price of one-minute option bars. No bid/ask quotes are used.
- Each price is inverted with Black-Scholes (no dividends, risk-free rate 0.05 by default) using the stock price at that bar's minute. Time runs to 16:00 New York time on the expiry, on a 365-day year.
- A point is dropped if the price or strike is not positive, the contract has expired, the solver fails, or the volatility is outside 1% to 500%.
- One function does this: `bar_to_iv_point` in `cs-pricing/src/iv_surface_builder.rs`.

A surface is built for one moment. There is no fitted or stored surface shared across a run.

## Representations

| Type | Holds | Read by |
|---|---|---|
| `IVSurface` | Raw points by strike and expiry; calls and puts kept apart | Trade pricer, attribution, hedging volatility providers, entry volatility rule |
| `DeltaVolSurface` (one `VolSlice` per expiry) | One curve per expiry in call delta; calls and puts merged, the out-of-the-money one preferred | Delta and delta-scan strike selection, ATM selection with `same_delta` matching, target-delta wings, surface features |
| `DeltaSmile` (private) | A delta view of `IVSurface`, rebuilt on each lookup | Sticky delta only |

`DeltaVolSurface` is built from an `IVSurface`.

## When the pricer uses the surface

A leg uses its own trade price when the fill policy accepts one. Otherwise it is estimated, in the order set by the fill policy (put-call parity, surface, stale trade). See [ADR-0010](../adr/0010-fill-policy-default-stays-legacy-until-measured.md). Each priced leg records its source.

## Configuration

| Setting | Values | Applies to |
|---|---|---|
| `pricing.model` | `sticky_moneyness` (default), `sticky_strike`, `sticky_delta` | Trade pricing |
| `vol_model` | `linear` (default), `svi` | `DeltaVolSurface` in delta and delta-scan selection only |

The rule across expiries has no setting.

`pricing.model` does **not** reach every reader:

- Attribution with current market volatility always uses sticky moneyness.
- The hedging volatility providers and the entry volatility rule always use sticky strike.
