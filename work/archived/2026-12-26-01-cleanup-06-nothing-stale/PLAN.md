# Plan: 06 nothing stale

- **Implements Spec:** [`SPEC-nothing-stale.md`](../../specs/SPEC-nothing-stale.md)
- **Home:** [`README.md`](README.md) · **Audit:** [`audits/AUDIT-nothing-stale.md`](audits/AUDIT-nothing-stale.md) · **Status:** [`STATUS.md`](STATUS.md)

## Locked Decisions (Owner, 2026-12-29)

| ID | Topic | Decision |
|---|---|---|
| **D1** | `DOM-06` unit newtype scope | **A:** Introduce `PerShare` + `PerContract` first (plus delete dead `OptionLeg::occ_ticker()` / `SpotPrice::to_f64()` and fix non-pricing `.unwrap_or(0.0)` conversion sites). Defer `Shares`, `Ratio`, `Symbol` unless trivial. |
| **D2** | `APP-18` god-file split vs. Initiative 07 | **A:** Split `cs-domain` (`hedging/mod.rs`, `value_objects.rs`, `entities/structured_trade.rs`) and `cs-backtest/src/engine/` (`matrix.rs`, `runner.rs`, `backtest_use_case.rs`) here; defer `cs-backtest/src/investment/` (`portfolio_allocator.rs`, `risk_target.rs`, `pure_signal.rs`) to Initiative 07 (`07-sizing-and-allocation-architecture`). |
| **D3** | `PRG-05` stub commands & `atm_iv --plot` | **A:** Delete the 3 unimplemented TODO stub commands (`price`, `analyze`, `earnings`) and remove the unimplemented `--plot` flag from `atm_iv`. |
| **D4** | `APP-15` `parallel` execution | **A:** Implement real bounded concurrency (`spawn_blocking` / `buffer_unordered`) in `BatchRunner` while preserving deterministic sorted output order. |
| **D5** | `PRG-11` notebooks & Python granularity | **A (with Owner Granularity Gate):** Include in `S05`, but **monitor abstraction granularity closely**. Do **not** turn Python notebooks into black-box `.plot()` wrappers around pre-baked Rust analytics objects where a reader cannot tell what happened without reading Rust. Keep the Rust-to-Python API granular (exposing reusable building blocks and intermediate tables without leaking Rust internals) so researchers can inspect and experiment in Python. **S05 is a beware / get-back-to-me region:** require explicit owner sign-off on each notebook's Rust-vs-Python boundary during `S05` planning. |
| **D6** | `s01` hedging port decoupling | **A:** Include in `S04` — decouple hedging engine from requiring the combined `OptionsDataRepository` supertrait when only chain snapshots are needed. |

## Sessions (Ordered by Dependency)

| Session | Goal | Findings / Handoffs | Spec Rule | Depends On |
|---|---|---|---|---|
| [S01](sessions/S01-dead-code-deps-and-stubs.md) | Delete unused dependencies, dead/test-only public APIs, vestigial strategy abstractions, and unimplemented CLI stubs | `LAY-04`, `DOM-12`, `PRC-14`, `STR-12`, `PRG-05`, #4 S01 handoff | R1 | None |
| [S02](sessions/S02-trade-invariants-and-typed-units.md) | Enforce `StructuredTrade` invariants (incl. `Deserialize`), fix silent `.unwrap_or(0.0)` conversions, and introduce `PerShare`/`PerContract` newtypes | `DOM-04` remainder, `DOM-06`, `s02`/`s04`/`s06` handoffs | R2 | S01 |
| [S03](sessions/S03-split-domain-god-files.md) | Split `cs-domain` god files (`hedging/mod.rs`, `value_objects.rs`, `entities/structured_trade.rs`) into cohesive submodules | `DOM-08` | R3 | S01–S02 |
| [S04](sessions/S04-engine-split-parallel-and-hedging-ports.md) | Split `cs-backtest/src/engine/` god files, implement real `parallel` execution, and decouple hedging option ports | `APP-15`, `APP-18` (engine), `s01` handoff | R4 | S02–S03 |
| [S05](sessions/S05-notebooks-and-root-clutter.md) | Clean up notebooks (with **Owner Granularity Gate** per D5) and consolidate stray root folders | `PRG-11`, `LAY-15` | R5 | S01–S04 |
| [S06](sessions/S06-docs-sync-and-path-checks.md) | Sync all repo docs with the final workspace and add automated doc-path existence checks | `PRG-03`, `APP-05`, `LAY-16` | R6 | S01–S05 |

## Why This Order

1. **S01 first** shrinks dead code, unused deps, and stub commands before any type refactor or file split.
2. **S02 before S03** finalizes `StructuredTrade` validation and `PerShare`/`PerContract` types so `cs-domain` files are split once in their final shape.
3. **S03 before S04** stabilizes domain module paths before splitting `cs-backtest/src/engine/` and decoupling hedging ports.
4. **S05 after S01–S04** audits notebooks against the final Rust/PyO3 API (with explicit owner review of Rust-vs-Python granularity).
5. **S06 last** updates all documentation against the finished tree and locks in automated path-existence checks so docs cannot drift again.
