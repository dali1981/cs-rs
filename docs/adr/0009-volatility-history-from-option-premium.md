# ADR-0009: Volatility history is built from option premium, computed once

Status: Accepted; implemented per trade (task F8). Sharing across trades of a run is not built (see Implementation)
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
- Reads per trade drop from legs x checks x days to the distinct days in the windows (see Implementation).
- The earlier note that forbids local market-data caching is relaxed for this series only.

## Implementation

The only consumer of an option-premium IV history is `HistoricalAverageIVProvider`. It now builds each
past day's IV surface once per trade and keeps it (`day_surfaces`), where it used to read the day's chain
and rebuild the surface for every leg at every hedge check. A calendar spread with a nine-trading-day
window went from 18 chain reads on the first check to 9, and a second check on the same window reads
none (pinned by `a_day_chain_is_read_once_however_many_legs_and_checks_use_it`). The values are the
same: a warm provider and a cold one return the same delta.

Not built: a cache shared across the trades of a run, and an on-disk cache. Consecutive earnings events of
one symbol are about a quarter apart, so their lookback windows do not overlap unless the lookback is
longer than that, and a shared cache would add locking and a lifetime across trades for no reads saved.
Revisit both if a lookback longer than a quarter is used, or if a measured run shows the reads dominate.
