# SPEC: vendor libraries stay at the boundary

- **Status:** Approved 2026-12-26, not implemented
- **Initiative:** [`work/active/vendor-boundary/`](../active/vendor-boundary/README.md)
- **Author (model):** claude-sonnet-5-6 (Anthropic), via Hermes Agent · 2026-12-26 · base `3486ffb`

## Rules

1. **R1.** Only adapter crates depend on a vendor library (`finq-*`, `earnings-rs`, `ib-data-collector`). Today the only adapter crate is `cs-data`.
2. **R2.** finq is used only through `finq-sdk`.
3. **R3.** No vendor type appears in a port, a domain type or an application type. Option right is `cs_domain::value_objects::CallPut`.
4. **R4.** Swapping a vendor means a new adapter crate and a change in the composition root. No inner crate changes.
5. **R5.** R1 and R2 are enforced by `scripts/check_dependencies.py`, with tests.
6. **R6.** Adapters keep "not found" and "read failed" apart (ADR-0004).

## Related decisions

ADR-0001 (adapters live outside the domain), ADR-0002 (demo path), ADR-0004 (repositories speak business queries), ADR-0011 (adapters implement chain methods explicitly).

## Out of scope

Renaming repository methods (ADR-0004 follow-up), a self-contained demo build (LAY-01) and CI (LAY-05), except where R1 makes them easier.
