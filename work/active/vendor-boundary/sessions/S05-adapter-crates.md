# S05: one adapter crate per vendor

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../../specs/SPEC-vendor-boundary.md) (R4)
- **Status:** Blocked by S04

## Scope

1. Split `cs-data` into `cs-data-finq`, `cs-data-ib`, `cs-data-earnings`; `cs-data` keeps the demo and custom-file adapters and shared helpers.
2. Move `DataSourceConfig` out of `cs-domain` to the composition side.
3. Make wiring the one place that names vendors, for both CLI and Python.
4. Update the gate, `check_dependencies.py` layer rules, and docs.

## Open design point

Where the shared wiring for CLI and Python lives (a new crate or an existing one). `cs-python` must not depend on `cs-cli`. To be decided, with a short design note, before this session starts.

Splitting crates does not by itself give a clean-clone build: Cargo still reads optional path manifests (LAY-01).
