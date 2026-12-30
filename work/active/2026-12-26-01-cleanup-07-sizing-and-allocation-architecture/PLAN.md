# Plan: 07 sizing and allocation architecture

- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../specs/SPEC-sizing-and-allocation-architecture.md)
- **Home:** [`README.md`](README.md) · **Audit:** [`audits/AUDIT-sizing-and-allocation-architecture.md`](audits/AUDIT-sizing-and-allocation-architecture.md) · **Status:** [`STATUS.md`](STATUS.md)

## Locked Decisions (Owner, 2026-12-30)

| ID | Topic | Decision |
|---|---|---|
| **D1** | Backtest vs. sizing/portfolio boundary (ADR-0014) | **Path 2 (Unified Causal Engine):** One trading engine; backtest feeds it historical data, live feeds it live data. Allocation is one unified concern (risk targeting, fixed dollar allocation, equal weights, ERC, MV, CVaR are allocation policies — not separate sibling simulators). Build one step-driven, strictly causal `Portfolio` (`settle_exits`, `size_entries`, `open_position`, `book_daily_marks`, `record_eod`) and wire it directly into `cs-backtest/src/engine/` for chronological portfolio execution, while offline sweeps (`risk-sweep`, `allocate`) drive the exact same `Portfolio` over cached 1-contract snapshots. |
| **D2** | Naming: retire `"investment"`, `"PortfolioLedger"`, and `"sleeve"` | **Workspace-wide plain naming (Option B + `strategy`):** Name the causal state machine `Portfolio`. Replace `cs-backtest/src/investment/` with `portfolio/` + `evaluation/` (`PortfolioError`, `SignalEvaluator`). Rename `cs-domain::investment` → `cs-domain::portfolio`, `cs-investment-math` → `cs-portfolio-math`, and `"sleeve"` → `"strategy"` (`StrategyInput`, `StrategySpec`, `StrategyWeight`, `StrategyAttribution`, `strategy_id`, `max_strategy_weight`) across the workspace in S03 (using lightweight subagents such as Haiku/Flash for mechanical renames). |
| **D3** | Ex-post vs. entry-only hygiene flags in `pure_signal.rs` | **Confirm & separate (Option A):** Offline `SignalEvaluator` intentionally uses ex-post `hygiene_flags_for_snapshot` to audit completed-trade quality; causal `Portfolio` strictly uses `entry_hygiene_flags_for_snapshot` at entry (and walk-forward strategy screening only runs `SignalEvaluator` on already-closed trades `exit_date < rebalance_date`). Document and test this boundary explicitly. |
| **D4** | Cost-stress scaling in shared `pnl` helpers | **Single `scale_trade_pnl` helper:** Consolidate into one shared helper supporting both `CostStressSpec` and optional `TradingCostCalculator` (eliminating silent `.map_or` fallback). `PortfolioAllocator` keeps pre-applying `apply_cost_stress_to_snapshot` before screening/alignment/optimization and passes `cost_stress: None` to `Portfolio`. |

## Sessions (Ordered by Dependency)

| Session | Goal | Findings / Follow-ups | Spec Rule | Depends On |
|---|---|---|---|---|
| [S01](sessions/S01-adr-parity-pin-and-checked-conversions.md) | Write ADR-0014, document/test `pure_signal` hygiene contract, and eliminate all 6 silent `f64 -> Decimal` + cost-stress fallbacks (with checked equity-weight multiplication) | Triaged 2026-12-29 follow-ups (`f64 -> Decimal`, `pure_signal` hygiene) | R1 | None |
| [S02](sessions/S02-extract-step-driven-portfolio-core.md) | Replace the two duplicate capital ledgers, batch sizers, `scale_trade_pnl`, and `can_use_marks` copies with one step-driven causal `Portfolio` core | `APP-17` | R2 | S01 |
| [S03](sessions/S03-rename-and-split-portfolio-and-evaluation.md) | Retire `"investment"` and `"sleeve"` workspace-wide (`cs-portfolio-math`, `cs-domain::portfolio`, `cs-backtest::{portfolio,evaluation}`, `strategy` types) and split the remaining god files into cohesive submodules | `APP-18` (investment god files), D2 | R3 | S02 |
| [S04](sessions/S04-wire-portfolio-into-engine.md) | Add chronological portfolio execution to `cs-backtest/src/engine/` driving `Portfolio` directly on market data, pinned by an Engine-vs-Replay Parity Test | Path 2 (D1) | R4 | S03 |
| [S05](sessions/S05-cli-wiring-guards-and-doc-closeout.md) | Wire portfolio backtest execution through `cs-app` / `cs-cli`, add architecture guards, sync docs, and close out `APP-17`, `APP-18`, and triaged notes | `APP-17`, `APP-18`, guards & closeout | R5 | S04 |

## Why This Order

1. **S01 first** locks the architectural contract (ADR-0014), confirms the hygiene contract, and eliminates silent numeric and cost-stress fallbacks while the old sites are still easy to inspect side-by-side.
2. **S02 before S03** merges the two duplicated ledgers into one step-driven `Portfolio` first, so S03 splits and renames clean, deduplicated modules once rather than moving duplicated code around.
3. **S03 before S04** establishes the final crate/module names (`cs-portfolio-math`, `cs-domain::portfolio`, `cs-backtest::portfolio`, `cs-backtest::evaluation`) before wiring `Portfolio` into `cs-backtest/src/engine/`, avoiding churn across newly written engine integration code.
4. **S04 before S05** builds and proves Engine-vs-Replay parity at the library layer before exposing CLI flags, wiring `cs-app`, adding final architecture guards, and updating docs.
5. **S05 last** verifies every boundary guard, CLI end-to-end flow, and documentation path against the finished workspace.
