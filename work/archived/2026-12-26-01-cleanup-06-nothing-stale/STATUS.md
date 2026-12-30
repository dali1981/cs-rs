# Status: 06 nothing stale

- **Implements Spec:** [`SPEC-nothing-stale.md`](../../specs/SPEC-nothing-stale.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) — **Initiative 6 of 7**
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-nothing-stale.md`](audits/AUDIT-nothing-stale.md)
- **State:** Done and archived in `work/archived/2026-12-26-01-cleanup-06-nothing-stale/` (S01–S06 done)

| Session | Scope | Plan | Status | Commit |
|---|---|---|---|---|
| [S01](sessions/S01-dead-code-deps-and-stubs.md) | Dead code, unused deps, vestigial abstractions, CLI stubs | [S01-plan](sessions/S01-plan.md) | Done | the commit that adds [S01-plan](sessions/S01-plan.md) |
| [S02](sessions/S02-trade-invariants-and-typed-units.md) | `StructuredTrade` invariants & serde, `PerShare`/`PerContract`, silent conversions | [S02-plan](sessions/S02-plan.md) | Done | the commit that adds [S02-plan](sessions/S02-plan.md) |
| [S03](sessions/S03-split-domain-god-files.md) | Split `cs-domain` god files (`hedging/mod.rs`, `value_objects.rs`, `structured_trade.rs`) | [S03-plan](sessions/S03-plan.md) | Done | the commit that adds [S03-plan](sessions/S03-plan.md) |
| [S04](sessions/S04-engine-split-parallel-and-hedging-ports.md) | Split `cs-backtest/src/engine/` god files, real `parallel`, hedging port decoupling | [S04-plan](sessions/S04-plan.md) | Done | the commit that adds [S04-plan](sessions/S04-plan.md) |
| [S05](sessions/S05-notebooks-and-root-clutter.md) | Notebooks cleanup (**Owner Granularity Gate**, D5) & root clutter | [S05-plan](sessions/S05-plan.md) | Done | the commit that adds [S05-plan](sessions/S05-plan.md) |
| [S06](sessions/S06-docs-sync-and-path-checks.md) | Sync all docs & add automated doc-path existence checks | [S06-plan](sessions/S06-plan.md) | Done | the commit that adds [S06-plan](sessions/S06-plan.md) |

## Checklist Before Execution

- [x] Initiative 05 (`05-layers-hold`) archived
- [x] Re-audit findings (`PRG-03, 05, 11`, `DOM-06, 08, 12`, `APP-05, 15, 18`, `LAY-04, 15, 16`, `PRC-14`, `STR-12` + 4 handoffs) against live tree
- [x] Owner approved open decisions (`D1`–`D6`) and session breakdown
- [x] Write `work/specs/SPEC-nothing-stale.md`, `audits/AUDIT-nothing-stale.md`, `PLAN.md`, and session cards `S01`–`S06`
- [x] Commit prep docs & cut `refactor/nothing-stale` branch
