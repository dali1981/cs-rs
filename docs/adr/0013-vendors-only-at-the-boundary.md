# ADR-0013: Vendor Libraries Stay at the Boundary

Status: Accepted; R1/R2/R4/R5 implemented 2026-12-27 (`SPEC-vendor-boundary.md`, S02, S04, S05)
Date: 2026-12-27

## Context

Data-vendor libraries (`finq-*`, `earnings-rs`, `ib-data-collector`) are external dependencies whose APIs, types, and error models change independently of this workspace. Previously, `cs-domain` and other inner crates could reference vendor types directly (for example `finq_core::OptionType`, replaced in S01 with `cs_domain::value_objects::CallPut`), and all adapters lived inside a single `cs-data` crate alongside mandatory `ib-data-collector`, `DataSourceConfig`, and `EarningsProvider`/`EarningsSourceConfig` in `cs-domain`. Without dedicated per-vendor crates, a single composition root, and automated dependency gates, vendor libraries leak across layers and swapping a vendor touches multiple crates.

## Decision

1. **One adapter crate per vendor (R1, R4):** Each vendor library lives in its own adapter crate and may be depended on directly (normal, `dev`, `build`, or `optional`) only by that crate:
   - `finq-sdk` -> `cs-data-finq`
   - `ib-data-collector` -> `cs-data-ib`
   - `earnings-rs` -> `cs-data-earnings`
   - `cs-data` holds only vendor-free shared helpers, demo fixtures, and custom-file/Parquet earnings repositories.
2. **No vendor types inside the core (R3):** Ports, domain types, and application types expose workspace-owned types (such as `cs_domain::value_objects::CallPut`), never vendor types.
3. **Facade-only `finq` usage (R2):** Even `cs-data-finq` must depend on `finq` strictly through `finq-sdk` (never `finq-core`, `finq-flatfiles`, `finq-rest`, or `finq-websocket` directly).
4. **Single shared composition root (`cs-app`, R4):** `cs-app` owns `DataSourceConfig`, `EarningsProvider`, `EarningsSourceConfig`, `RunInput`, `RunOutput`, `RecordedRunConfig`, `RepositoryFactory`, and `UseCaseFactory`. It is the sole crate allowed to depend directly on `cs-data-finq`, `cs-data-ib`, and `cs-data-earnings` (additive optional features `finq`, `ib`, `earnings`, grouped under `full = ["finq", "ib", "earnings"]`; `cs-data` demo fixtures are always compiled and selected at runtime via `--data-source demo`). `cs-cli` and `cs-python` both wire exclusively through `cs-app`, and `cs-python` does not depend on `cs-cli`. Use cases (`BacktestUseCase`, `GenerateIvTimeSeriesUseCase`, `MinuteAlignedIvUseCase`) hold trait-object repositories with identical signatures across all feature combinations and without `BacktestUseCaseEnum`.
5. **Automated enforcement (R5):** `scripts/check_dependencies.py` enforces layer direction, per-vendor ownership, `finq-sdk`-only usage, and `cs-app`-only wiring against `cargo metadata --format-version=1` (`package["dependencies"]` for every workspace member). Unit tests live in `scripts/test_check_dependencies.py` and run in `scripts/check.sh fast` and CI. `scripts/check_arch.sh` also guards against `DataSourceConfig`, `EarningsSourceConfig`, and `EarningsProvider` in `cs-domain`/`cs-backtest`, `BacktestUseCaseEnum` in `cs-cli`/`cs-app`, and vendor repository names in `cs-cli`/`cs-python`.

## Consequences

- Adding a direct vendor dependency (normal, dev, build, or optional) outside its owner adapter crate, or adding any non-SDK `finq-*` dependency, fails `scripts/check_dependencies.py`, `scripts/check.sh fast`, and CI.
- Adding a direct dependency on `cs-data-finq`, `cs-data-ib`, or `cs-data-earnings` outside `cs-app` fails `scripts/check_dependencies.py`.
- Swapping or adding a vendor means writing a new adapter crate and updating wiring in `cs-app`, with no changes to inner crates, `cs-cli`, or `cs-python`.
- Note on clean builds (LAY-01): Cargo still inspects optional path dependency manifests in a workspace, so clean-clone builds without sibling repos remain out of scope for this ADR.
