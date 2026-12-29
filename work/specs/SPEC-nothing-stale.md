# SPEC: nothing stale

- **Status:** Implemented. Archived in [`work/archived/2026-12-26-01-cleanup-06-nothing-stale/`](../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md)
- **Initiative:** [`work/archived/2026-12-26-01-cleanup-06-nothing-stale/`](../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md)
- **Program:** [`PROGRAM-review-remediation.md`](PROGRAM-review-remediation.md), initiative 6
- **Source reviews:** [`work/review/2026-12-26/01-cleanup/00-INDEX.md`](../review/2026-12-26/01-cleanup/00-INDEX.md) (`01`–`06`), plus deferred handoffs in [`work/review/2026-12-28/`](../review/2026-12-28/)
- **Date:** 2026-12-29

Remove dead code, unused dependencies, stub commands, and vestigial abstractions; close `StructuredTrade` validation and typed money/unit gaps; split remaining domain and backtest-engine god files; make `parallel` execution real and hedging ports decoupled; clean up notebooks and root clutter while preserving Python research granularity; and bring all documentation into automated sync with the live workspace.

## Rules

1. **R1 — Nothing dead, unused, or stubbed (`LAY-04`, `DOM-12`, `PRC-14`, `STR-12`, `PRG-05`, #4 S01 handoff).**
   - Every dependency declared in workspace and crate `Cargo.toml` manifests has a real caller (production or explicitly dev-only).
   - Unused or test-only public APIs (`ClonableCostCalculator`, `EarningsSummaryStats`, `IronButterflyConfig`, `WingSelectionMode`, `MultiLegStrikeSelection`, `from_cli_arg`, unused `cs-analytics`/`cs-pricing` functions, vestigial `cs-strategy` abstractions) are removed or made private where only internal tests use them.
   - Unimplemented TODO stub CLI commands (`price`, `analyze`, `earnings`) and unimplemented flags (`atm_iv --plot`) are removed (`clean-design` R7 + R11).

2. **R2 — Validated `StructuredTrade` invariants and typed money/unit boundaries (`DOM-04` remainder, `DOM-06`, handoffs `s02`, `s04`, `s06`).**
   - `StructuredTrade::new` validates per-`StructureKind` leg count, option right, and expiry invariants (rejecting malformed structures such as a two-put short straddle).
   - Deserializing `StructuredTrade` goes through the same validation (`clean-design` R5); no public-field `Deserialize` bypass remains.
   - `PerShare` and `PerContract` newtypes protect per-share vs. per-contract boundaries against ×100 unit mistakes (`D1 = A`). Dead `OptionLeg::occ_ticker()` and `SpotPrice::to_f64()` are removed, and remaining silent `.unwrap_or(0.0)` conversion sites are replaced with checked/explicit handling (`s02` handoff). `surface_spot` handling in `build_iv_surface_minute_aligned` (`s06` handoff) is verified and fixed if needed.

3. **R3 — Cohesive domain modules (`DOM-08`).**
   - `cs-domain/src/hedging/mod.rs`, `cs-domain/src/value_objects.rs`, and `cs-domain/src/entities/structured_trade.rs` are split into focused submodules (one job per module, `clean-design` R10) with zero behavior change and zero reference-run drift.

4. **R4 — Cohesive engine modules, real `parallel` execution, and decoupled hedging ports (`APP-15`, `APP-18` engine scope, `s01` handoff).**
   - `cs-backtest/src/engine/{matrix.rs,runner.rs,backtest_use_case.rs}` are split into cohesive submodules (`D2 = A`; `cs-backtest/src/investment/{portfolio_allocator.rs,risk_target.rs,pure_signal.rs}` are deferred to Initiative 07 so they are not moved right before ledger unification).
   - `BatchRunner` (`APP-15`, `D4 = A`) executes `parallel: true` with real bounded concurrency (`spawn_blocking` / `buffer_unordered`) while preserving deterministic sorted output order.
   - The hedging engine (`s01` handoff, `D6 = A`) no longer requires the combined `OptionsDataRepository` supertrait when only chain snapshots are needed, so snapshot-only sources work cleanly.

5. **R5 — Granular Python notebooks and clean root layout (`PRG-11`, `LAY-15`, `D5 = A`).**
   - **Owner Granularity Boundary (Beware Region):** Cleaning up `PRG-11` must **not** collapse notebooks into opaque Rust analytics objects followed by `.plot()` calls that hide methodology from the notebook reader. The Rust/Python boundary must remain **granular** (exposing reusable data/pricing/simulation building blocks and intermediate tables without leaking Rust internals) so researchers can inspect and experiment freely in Python. Every notebook refactor requires explicit owner sign-off on abstraction granularity during `S05` planning.
   - Obsolete exploratory scripts depending on unversioned local files are archived or removed.
   - Stray root planning/config folders (`tasks/baseline.md`, `plans/`, `examples/configs/README.md`, etc.) are consolidated or removed cleanly without losing active material.

6. **R6 — Truthful, machine-checked documentation (`PRG-03`, `APP-05`, `LAY-16`).**
   - `README.md`, `CONSTRAINTS.md`, `docs/execution_paths.md`, `docs/ARCHITECTURE_AND_RUN_SPEC.md`, `docs/adr/0002-demo-is-first-class.md`, and `configs/README.md` match the live 15-crate workspace, actual CLI commands, and real file paths.
   - `cs-backtest/tests/execution_paths_spec.rs` verifies that every file path referenced in `docs/execution_paths.md` actually exists on disk, failing closed if docs drift again (`clean-design` R12).
