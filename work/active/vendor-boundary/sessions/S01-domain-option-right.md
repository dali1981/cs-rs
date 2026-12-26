# S01: one option-right type, owned by the domain

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../../specs/SPEC-vendor-boundary.md) (R1, R3)
- **Status:** Implemented, not committed, not reviewed (see [`STATUS.md`](../STATUS.md))

## Scope

1. Add a test in `cs-domain` pinning `CallPut` serde and `Display` as `call` / `put`, and `Debug` as `Call` / `Put` (error messages use `{:?}`).
2. Replace `finq_core::OptionType` with `CallPut` in cs-domain, cs-strategy, cs-pricing, cs-position, cs-backtest, cs-cli and cs-python, tests included.
3. Remove `finq-core` from those seven manifests. `cs-data` keeps it until S04.
4. Simplify conversions that become identity. `cs-pricing/src/spread_pricer.rs:775` maps to the **opposite** right on purpose (put-call parity); keep that meaning.
5. Add `CallPut` to `docs/architecture/canonical-domain-vocabulary.md`.

## Acceptance

- No `finq` reference in those seven crates (`.rs` or `Cargo.toml`).
- Test count does not drop; demo golden unchanged.
- `CHECK_BASE=3486ffb scripts/check.sh full` passes, plus `task`.

This is a public API change for `cs-domain`. The Python interface takes strings and is unaffected.
