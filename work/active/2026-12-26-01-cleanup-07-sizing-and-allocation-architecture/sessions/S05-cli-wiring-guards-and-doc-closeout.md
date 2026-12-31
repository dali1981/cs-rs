# S05: app/CLI portfolio wiring, architecture guards, and closeout

- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) (R5)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-sizing-and-allocation-architecture.md`](../audits/AUDIT-sizing-and-allocation-architecture.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings / Follow-ups:** Closes `APP-17`, `APP-18`, [`portfolio-allocator-f64-to-decimal-zero-fallback.md`](../../../review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md), and [`pure_signal.rs` hygiene review point](../../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md#points-with-no-initiative)
- **Depends on:** [`S04`](S04-wire-portfolio-into-engine.md)
- **Status:** Not started

## Goal

Expose the engine's portfolio execution mode cleanly through `cs-app` and `cs-cli`, lock in architecture guards against silent `f64 -> Decimal` fallbacks and duplicate ledger helpers, sync repository documentation, and close out all Initiative 07 review records.

## Scope

- **`cs-app` & `cs-cli` portfolio backtest wiring:**
  - Wire optional portfolio-sized execution (`BacktestUseCase::execute_portfolio` / `execute_signal_portfolio`) through the `cs-app` run facade and thin `cs-cli` DTOs (e.g. opt-in `--account-equity` / portfolio sizing config on `cs backtest`, keeping default 1-contract behavior unchanged when omitted).
  - Surface `PortfolioBacktestResult::unresolved_exits` and `trades_unresolved_exit` (on `StrategyAttribution` / `RiskResponsePoint`) explicitly in `cs-app` / `cs-cli` reporting and Parquet/JSON artifacts (per `D-S04-4` — never silently omit unresolved exits in downstream workflows).
  - Add an end-to-end CLI test running `cs backtest` in portfolio mode on hermetic/demo data and verifying sized trades, skip counts, and equity-curve output.
- **Regression guards (`scripts/check_arch.sh`):**
  - Ban `Decimal::try_from(.*)\.unwrap_or` in production code under `cs-backtest/src/portfolio/` and `cs-backtest/src/evaluation/`.
  - Guard that `can_use_marks` and `scale_trade_pnl` each have at most one `fn ` definition in `cs-backtest/src/`.
  - Verify all `cs-portfolio-math` and `cs-domain/src/portfolio/` checks in `scripts/check_arch.sh` and `scripts/check_dependencies.py` are clean with zero stale `investment` patterns.
- **Docs & review closeout:**
  - Sync `README.md`, `docs/architecture/bounded-context-map.md`, `docs/execution_paths.md`, and `docs/adr/README.md` (if present) with `cs-portfolio-math`, `cs-domain::portfolio`, `cs-backtest::{portfolio,evaluation}`, `Portfolio` engine mode, and ADR-0014 — ensuring automated doc-path existence checks pass.
  - Mark `APP-17`, `APP-18`, and the `pure_signal.rs` hygiene row as `Done` in [`REVIEW-POINTS.md`](../../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md), and mark [`portfolio-allocator-f64-to-decimal-zero-fallback.md`](../../../review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md) as `Done`.

## Out of Scope

- Live feed adapters or `cs paper` / `cs replay` commands (`SPEC-live-paper-trading-and-historical-replay.md`).
- Python research API expansion / `.pyi` stubs (Initiative 8).
- Archiving the initiative folder (handled after all sessions are committed and merged).

## How It Is Checked

- Red-phase guard tests: verify new `scripts/check_arch.sh` rules fail on an injected `Decimal::try_from(...).unwrap_or(...)` or duplicate `fn can_use_marks` / `fn scale_trade_pnl` and pass cleanly on the live tree.
- End-to-end CLI execution of portfolio-mode `cs backtest`, plus `cs evaluate`, `cs risk-sweep`, and `cs allocate` smoke tests.
- Full gate: `CARGO_LOCKED=1 CHECK_BASE=<base> bash scripts/check.sh full` (including doc-path existence checks, `check_dependencies.py`, `check_public_api.sh`, `cargo test --workspace`, `experimental-cli`, `library_examples`, `demo_smoke`).
- Reference runs: all 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md); zero number movement expected.
