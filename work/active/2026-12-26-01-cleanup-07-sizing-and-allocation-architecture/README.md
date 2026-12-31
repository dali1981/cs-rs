# Initiative 07: sizing and allocation architecture

**Where it came from:** The [codebase review of 2026-12-26](../../review/2026-12-26/01-cleanup/00-INDEX.md). It was split on 2026-12-27 from the initiative on [one execution path](../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md). See [what the review found and who handles it](../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md).

- **State:** `active` (`work/active/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/`, branch `refactor/sizing-and-allocation-architecture`) — `S01` Done; `S02` Done; `S03` Done; `S04` Done; `S05` Done
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) — **Initiative 7 of 7** (2026-12-26 codebase review remediation; split from Initiative 3 on 2026-12-27)
- **Starts after:** [`06-nothing-stale`](../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) (archived)
- **Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../specs/SPEC-sizing-and-allocation-architecture.md)
- **Audit:** [`audits/AUDIT-sizing-and-allocation-architecture.md`](audits/AUDIT-sizing-and-allocation-architecture.md)
- **Plan:** [`PLAN.md`](PLAN.md)
- **Status:** [`STATUS.md`](STATUS.md)

## Goal

Align the architecture around one trading engine (backtest = historical feed; live = live feed) with one step-driven, strictly causal `Portfolio` shared across chronological engine execution and fast offline sweeps, retire the duplicated capital ledgers (`APP-17`) and `"investment"` god files (`APP-18`) in favor of plain workspace naming (`portfolio` / `evaluation` / `cs-portfolio-math`), and eliminate silent `f64 -> Decimal` fallbacks.

## Done when

- ADR-0014 documents the unified engine and causal `Portfolio` boundary (backtest = historical feed, live = live feed), frames risk targeting as an allocation policy alongside dollar/equal/ERC/MV/CVaR allocation, and records the ex-post vs. entry-only hygiene contract and plain naming (`portfolio` / `evaluation` / `strategy`).
- One step-driven causal `Portfolio` implements exits-before-entries, permutation-symmetric zero-duration settlement, causal history, MTM booking, batch sizing, and cost-stressed P&L scaling — replacing both parallel ledgers (`APP-17`), duplicate `scale_trade_pnl`, and triple `can_use_marks`.
- Engine-vs-Replay parity (`BacktestUseCase::execute_portfolio` vs. 1-contract replay through `Portfolio`) is pinned by automated tests.
- `"investment"` and `"sleeve"` are retired workspace-wide (`cs-portfolio-math`, `cs-domain::portfolio`, `cs-backtest::{portfolio,evaluation}`, `strategy` types) and the remaining god files are split into cohesive submodules (`APP-18`).
- Silent `f64 -> Decimal` and cost-stress fallbacks are replaced with checked error propagation and guarded in `scripts/check_arch.sh`.
- Full repo gate (`scripts/check.sh full`) and all 4 reference runs stay green.

## Findings & Triaged Follow-Ups (Audited 2026-12-30)

| ID / Source | Severity | Title | Live Status | Report |
|---|---|---|---|---|
| `APP-17` | High | Two capital ledgers (`RiskTargetSimulator::simulate` vs. `simulate_unified_ledger`), duplicate batch sizing, `scale_trade_pnl`, and `can_use_marks` | Done in [S02](sessions/S02-plan.md) ([audit](audits/AUDIT-sizing-and-allocation-architecture.md)) | [05-application](../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L359) |
| `APP-18` (remainder) | Medium | God files in `cs-backtest/src/investment/` (`portfolio_allocator.rs` 2,325 LOC, `risk_target.rs` 2,000 LOC, `pure_signal.rs` 1,522 LOC) | Done in [S03](sessions/S03-plan.md) ([audit](audits/AUDIT-sizing-and-allocation-architecture.md)) | [05-application](../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L365) |
| Triaged 2026-12-29 | Medium | Silent `f64 -> Decimal` zero/fallback conversions (6 sites + 1 cost-stress `.map_or`) | Done in [S01](sessions/S01-plan.md) ([audit](audits/AUDIT-sizing-and-allocation-architecture.md)) | [portfolio-allocator-f64-to-decimal-zero-fallback.md](../../review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md) |
| Triaged 2026-12-29 | Low | Confirm/separate ex-post exit-info hygiene flags in `pure_signal.rs` vs. causal entry-only flags | Confirmed live & settled (`D3`) | [04-strategy-and-position.md](../../review/2026-12-26/01-cleanup/04-strategy-and-position.md#causality-and-look-ahead) |

## Sessions

1. [S01 — ADR-0014, hygiene contract & checked conversions](sessions/S01-adr-parity-pin-and-checked-conversions.md)
2. [S02 — Extract step-driven causal `Portfolio` & shared sizing/P&L core (`APP-17`)](sessions/S02-extract-step-driven-portfolio-core.md)
3. [S03 — Workspace-wide rename (`portfolio`/`evaluation`/`strategy`/`cs-portfolio-math`) & god-file split (`APP-18`)](sessions/S03-rename-and-split-portfolio-and-evaluation.md)
4. [S04 — Wire causal `Portfolio` directly into the trading engine (Path 2)](sessions/S04-wire-portfolio-into-engine.md)
5. [S05 — App/CLI portfolio wiring, architecture guards & closeout](sessions/S05-cli-wiring-guards-and-doc-closeout.md)
