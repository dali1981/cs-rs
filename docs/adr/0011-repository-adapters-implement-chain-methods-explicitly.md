# ADR-0011: Repository adapters implement chain methods explicitly; IB stays as an adapter

Status: Accepted; implemented 2026-10-17 (task A3)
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
- finq and demo call `within_from_minute_bars` (the shared age rule over their minute bars). IB
  answers from its own bid/ask mids with the explicit age bound (`chain_at`), because it stores no
  trade minute bars. The result is never an empty chain returned as `Ok`; a test pins that for the
  shared helper.
- A cross-adapter fixture test (`FinqOptionsRepository` on a temporary parquet vs
  `DemoOptionsRepository` on the same fixture) lives in
  `cs-data-finq/tests/within_adapter_contract.rs` (added in task G4; moved from `cs-domain` in
  `vendor-boundary`).

## Consequences

- The IB path stays unexercised end to end (no TWS). Only its pure `latest_mid` is unit-tested.
- A new adapter must implement the method; leaving it out is a compile error.
