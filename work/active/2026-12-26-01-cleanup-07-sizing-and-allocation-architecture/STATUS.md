# Status: 07 sizing and allocation architecture

- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../specs/SPEC-sizing-and-allocation-architecture.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) — **Initiative 7 of 7**
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-sizing-and-allocation-architecture.md`](audits/AUDIT-sizing-and-allocation-architecture.md)
- **State:** Active in `work/active/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/` (branch `refactor/sizing-and-allocation-architecture`; `S01` Done; `S02` Done; `S03` Done; `S04` Done; `S05` Done)
- **Numbers moved (S02):** the 4 reference runs are unchanged; `risk-sweep --policy bpr-capped` moved by owner decision. See the [significant result](../../significant-results/2026-12-30-bpr-capped-leftover-buying-power-unused.md).

| Session | Scope | Plan | Status | Commit |
|---|---|---|---|---|
| [S01](sessions/S01-adr-parity-pin-and-checked-conversions.md) | ADR-0014, `pure_signal` hygiene contract, checked `f64 -> Decimal` conversions & checked multiplication | [`S01-plan.md`](sessions/S01-plan.md) | Done | the commit that adds [S01-plan](sessions/S01-plan.md) |
| [S02](sessions/S02-extract-step-driven-portfolio-core.md) | Extract one step-driven causal `Portfolio`, unified batch sizer, and shared `pnl`/`can_use_marks` (`APP-17`) | [`S02-plan.md`](sessions/S02-plan.md) | Done | the commit that adds [S02-plan](sessions/S02-plan.md) |
| [S03](sessions/S03-rename-and-split-portfolio-and-evaluation.md) | Workspace-wide `"investment"` & `"sleeve"` rename (`cs-portfolio-math`, `cs-domain::portfolio`, `portfolio/` + `evaluation/`, `strategy` types) and god-file split (`APP-18`) | [`S03-plan.md`](sessions/S03-plan.md) | Done | — |
| [S04](sessions/S04-wire-portfolio-into-engine.md) | Chronological portfolio execution in `cs-backtest/src/engine/` driving `Portfolio` directly + Engine-vs-Replay Parity Test | [`S04-plan.md`](sessions/S04-plan.md) | Done | the commit that adds [S04-plan](sessions/S04-plan.md) |
| [S05](sessions/S05-cli-wiring-guards-and-doc-closeout.md) | `cs-app`/`cs-cli` portfolio backtest wiring, architecture guards, doc sync, and closeout | [`S05-plan.md`](sessions/S05-plan.md) | Done | — |

## Checklist Before Starting

- [x] Owner decision on engine vs. portfolio/sizing boundary (`D1` = Path 2), naming (`D2` = workspace-wide plain naming), hygiene flags (`D3`), and cost-stress scaling (`D4`)
- [x] Re-audit `APP-17`, `APP-18`, triaged follow-ups, and `cs-backtest/src/{engine,investment}/` against live tree
- [x] Write `work/specs/SPEC-sizing-and-allocation-architecture.md`, `audits/AUDIT-sizing-and-allocation-architecture.md`, `PLAN.md`, and session cards `S01`–`S05`
- [x] Owner approved spec direction and 5-session breakdown
