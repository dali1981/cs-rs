# ADR-0011: Repository adapters implement chain methods explicitly; IB stays as an adapter

Status: Accepted (not yet implemented; task A3 in `tasks/plan.md`)
Date: 2026-10-17

## Context

`get_option_bars_at_time_within` has a default body built on `get_option_minute_bars`
(`cs-domain/src/repositories.rs`). The comment says "one rule for every adapter". The IB
adapter's `get_option_minute_bars` always returns NotFound, so under `--fill-policy density`
every IB trade fails with a pricing error. The demo and finq adapters also differ from the
legacy chain at the edges (bar at exactly the target time; a null close after a valid one).
The IB code cannot be run today: there is no TWS and no data access.

## Decision

- The trait method has no default body. finq, demo and IB each implement it from their own
  source, and all call one shared pure function, `last_prints_within`, for the age rule.
  An adapter that forgets it fails to compile.
- The IB adapters are kept, as implementations of the repository traits.
- A contract test runs one fixture through every adapter that can be built offline (finq on
  a temporary parquet, demo). IB is covered by a fake client if the collector crate allows;
  otherwise by compile and an explicit "unsupported" error when its bars carry no close time.
  The result is never an empty chain returned as `Ok`.

## Consequences

- The IB path stays unexercised end to end. The doc says so.
- A new adapter must pass the contract test to be accepted.
