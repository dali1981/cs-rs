# ADR-0013: Vendor Libraries Stay at the Boundary

Status: Accepted; R1/R2/R5 gate implemented 2026-12-27 (`SPEC-vendor-boundary.md`, S02, S04)
Date: 2026-12-27

## Context

Data-vendor libraries (`finq-*`, `earnings-rs`, `ib-data-collector`) are external dependencies whose APIs, types, and error models change independently of this workspace. Previously, `cs-domain` and other inner crates could reference vendor types directly (for example `finq_core::OptionType`, replaced in S01 with `cs_domain::value_objects::CallPut`). Without an automated dependency gate, vendor crates can creep back into domain, analytics, strategy, pricing, position, studies, backtest, or entrypoint crates—making vendor swaps invasive and preventing self-contained builds.

## Decision

1. **Adapters only:** Only adapter crates may declare a direct dependency on a vendor library (`finq-*`, `earnings-rs`, `ib-data-collector`), including normal, `dev`, `build`, and `optional` dependencies. Today the only adapter crate is `cs-data`.
2. **No vendor types inside the core:** Ports, domain types, and application types expose workspace-owned types (such as `cs_domain::value_objects::CallPut`), never vendor types.
3. **Automated enforcement:** `scripts/check_dependencies.py` enforces this rule against `cargo metadata --format-version=1` (`package["dependencies"]` for every workspace member). It is covered by unit tests in `scripts/test_check_dependencies.py`, which run in `scripts/check.sh fast` and the CI `dep-direction` job.
4. **Facade-only `finq` usage (R2):** Even adapter crates must depend on `finq` strictly through `finq-sdk` (never `finq-core`, `finq-flatfiles`, `finq-rest`, or `finq-websocket` directly). Enforced by the same gate in `scripts/check_dependencies.py`.

## Consequences

- Adding a direct vendor dependency (normal, dev, build, or optional) to any non-adapter crate fails `scripts/check_dependencies.py`, `scripts/check.sh fast`, and CI.
- Adding a direct dependency on `finq-core`, `finq-flatfiles`, `finq-rest`, or `finq-websocket` fails the gate even in adapter crates.
- Swapping or isolating a vendor becomes a change in the adapter crate and the composition root rather than across inner crates.
- `cs-data` remains allowed to depend on `finq-sdk`, `earnings-rs`, and `ib-data-collector` until split into per-vendor adapter crates (S05).
