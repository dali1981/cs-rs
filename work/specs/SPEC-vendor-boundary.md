# SPEC: vendor libraries stay at the boundary

- **Status:** Implemented 2026-12-27 (S01–S05)
- **Initiative:** [`work/archived/2026-12-26-01-cleanup-00-vendor-boundary/`](../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md)
- **Author:** Mohamed-Ali Ben Hamouda · 2026-12-26 · base `3486ffb`

## Rules

1. **R1.** Only adapter crates depend on a vendor library (`finq-*`, `earnings-rs`, `ib-data-collector`). Today each vendor has its own adapter crate (`cs-data-finq`, `cs-data-ib`, `cs-data-earnings`); `cs-data` is vendor-free.
2. **R2.** finq is used only through `finq-sdk`.
3. **R3.** No vendor type or vendor/source config appears in a port, a domain type or an application type. Option right is `cs_domain::value_objects::CallPut`. Both `DataSourceConfig` and `EarningsProvider`/`EarningsSourceConfig` live in `cs-app` (not `cs-domain` or `cs-backtest`), enforced by `scripts/check_arch.sh`.
4. **R4.** Swapping a vendor means a new adapter crate and a change in the composition root (`cs-app`). No inner crate changes.
5. **R5.** R1 and R2 are enforced by `scripts/check_dependencies.py`, with tests.
6. **R6.** Adapters keep "not found" and "read failed" apart (ADR-0004). Met for `cs-data-finq`; `cs-data-ib` is still open (`APP-08`).

## Implementation note (2026-12-27)

- The initial S05 pass moved `DataSourceConfig` to `cs-app` but overlooked `EarningsProvider` and `EarningsSourceConfig` (`cs-domain/src/config/earnings_source.rs`, also re-exported by `cs-backtest`). The S05 follow-up completed `VEN-03` by moving both to `cs-app/src/earnings_source.rs`, decoupling `cs-data-earnings` via an adapter-local `EarningsRsProvider`, moving `earnings_source` onto `RecordedRunConfig`, and guarding both symbols in `scripts/check_arch.sh`.

## Related decisions

ADR-0001 (adapters live outside the domain), ADR-0002 (demo path), ADR-0004 (repositories speak business queries), ADR-0011 (adapters implement chain methods explicitly).

## Out of scope

Renaming repository methods (ADR-0004 follow-up), a self-contained demo build (LAY-01) and CI (LAY-05), except where R1 makes them easier.
