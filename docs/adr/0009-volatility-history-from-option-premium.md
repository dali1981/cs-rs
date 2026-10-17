# ADR-0009: Volatility history is built from option premium, once per run

Status: Accepted (not yet implemented; task F8 in `tasks/plan.md`)
Date: 2026-10-17

## Context

Historical volatility is read per trade from daily equity bars, re-reading files each time
(review item 3.2). Equity data on disk is all there is: no TWS and no data subscription.
Option chains are on disk and finq reads them.

## Decision

The volatility history used for lookbacks is an implied-volatility series computed from
historical option premium (daily ATM IV, as `HistoricalAverageIVProvider` already does).
It is computed once per symbol and run and held in memory in the use case. An on-disk cache
is allowed, but only when the measured cost of recomputing justifies it; it is keyed by
symbol, date and a version of the IV method, so a change to the method invalidates it.

## Consequences

- This is implied volatility, not realized volatility. `entry_hv` and `current_hv` keep
  reading daily bars unless that is changed in a later ADR.
- Reads per run drop from one per trade to one per symbol; the task records the count before and after.
- The earlier note that forbids local market-data caching is relaxed for this series only.
