# Initiative 06: nothing stale (dead code, god files, stale docs, typed units)

**Where it came from:** The [codebase review of 2026-12-26](../../review/2026-12-26/01-cleanup/00-INDEX.md). See [what the review found and who handles it](../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md).

- **State:** `active` (`work/active/2026-12-26-01-cleanup-06-nothing-stale/`) — `S01`–`S06` staged, ready for `plan S01`
- **Implements Spec:** [`SPEC-nothing-stale.md`](../../specs/SPEC-nothing-stale.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) — **Initiative 6 of 7** (2026-12-26 codebase review remediation)
- **Starts after:** [`layers-hold`](../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md)
- **Audit:** [`audits/AUDIT-nothing-stale.md`](audits/AUDIT-nothing-stale.md)
- **Plan:** [`PLAN.md`](PLAN.md) · **Status:** [`STATUS.md`](STATUS.md)

## Goal

Remove dead code and vestigial abstractions, close `StructuredTrade` validation and typed money/unit (`PerShare`/`PerContract`) handoffs, split remaining god files (`cs-domain` and `cs-backtest/src/engine/`), make `parallel` execution real and hedging ports decoupled, clean up notebooks and root clutter while preserving Python research granularity, and eliminate drifted docs.

## Locked Decisions (Owner, 2026-12-29)

| ID | Topic | Decision |
|---|---|---|
| **D1** | `DOM-06` unit newtype scope | **A:** Introduce `PerShare` + `PerContract` first (plus remove dead `occ_ticker()`/`to_f64()` and fix non-pricing `.unwrap_or(0.0)` sites). |
| **D2** | `APP-18` god-file split vs. Initiative 07 | **A:** Split `cs-domain` and `cs-backtest/src/engine/` here; defer `cs-backtest/src/investment/` (`portfolio_allocator.rs`, `risk_target.rs`, `pure_signal.rs`) to Initiative 07. |
| **D3** | `PRG-05` stub commands & `atm_iv --plot` | **A:** Delete `price`, `analyze`, `earnings` TODO stubs and remove `atm_iv --plot`. |
| **D4** | `APP-15` `parallel` execution | **A:** Implement real bounded concurrency (`spawn_blocking` / `buffer_unordered`) preserving deterministic sorted output. |
| **D5** | `PRG-11` notebooks & Python granularity | **A (Owner Gate in S05):** Monitor abstraction granularity closely — do **not** turn notebooks into opaque Rust-analytics + `.plot()` wrappers; keep the Rust/Python API granular so researchers can inspect and experiment in Python. |
| **D6** | `s01` hedging port decoupling | **A:** Include in `S04` so snapshot-only sources work cleanly without requiring `OptionBarRepository`. |

## Sessions

| Session | Scope | Findings / Handoffs | Spec Rule | Status |
|---|---|---|---|---|
| [S01](sessions/S01-dead-code-deps-and-stubs.md) | Dead code, unused deps, vestigial abstractions, CLI stubs | `LAY-04`, `DOM-12`, `PRC-14`, `STR-12`, `PRG-05`, #4 S01 handoff | R1 | Not started |
| [S02](sessions/S02-trade-invariants-and-typed-units.md) | `StructuredTrade` invariants & serde, `PerShare`/`PerContract`, silent conversions | `DOM-04` remainder, `DOM-06`, `s02`/`s04`/`s06` handoffs | R2 | Not started |
| [S03](sessions/S03-split-domain-god-files.md) | Split `cs-domain` god files (`hedging/mod.rs`, `value_objects.rs`, `structured_trade.rs`) | `DOM-08` | R3 | Not started |
| [S04](sessions/S04-engine-split-parallel-and-hedging-ports.md) | Split `cs-backtest/src/engine/` god files, real `parallel`, hedging port decoupling | `APP-15`, `APP-18` (engine), `s01` handoff | R4 | Not started |
| [S05](sessions/S05-notebooks-and-root-clutter.md) | Notebooks cleanup (**Owner Granularity Gate**, D5) & root clutter | `PRG-11`, `LAY-15` | R5 | Not started |
| [S06](sessions/S06-docs-sync-and-path-checks.md) | Sync all docs & add automated doc-path existence checks | `PRG-03`, `APP-05`, `LAY-16` | R6 | Not started |
