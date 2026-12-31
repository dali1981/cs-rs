# Portfolio-mode Greek P&L attribution and realized-vol reporting

**State:** Open

**Source:** Observed during S05 validation of [`07-sizing-and-allocation-architecture`](../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S05-plan.md) (2026-12-31).

## Problem & Motivation

In chronological portfolio mode (`cs backtest --account-equity <DOLLARS>`), `BacktestUseCase::execute_portfolio` retains 1-contract `StructuredTradeResult`s in `PortfolioBacktestResult::executed_results`, but neither `PortfolioBacktestOutputHandler` nor `write_portfolio_backtest_result` computes, displays, or persists sized portfolio-level Greek P&L attribution (`--attribution`, `--attribution-vol-source`, `--attribution-snapshots`) or hedged realized-volatility summaries (`--track-realized-vol`).

Per owner decision `D-S05-4`, `cs backtest --account-equity` rejects `--attribution` and `--track-realized-vol` as not yet supported (rather than silently discarding them).

## Proposed Feature Scope

1. **Sized Greek P&L attribution in portfolio mode:**
   - Scale per-trade `PositionAttribution` components (delta, gamma, theta, vega, hedge delta, unexplained) by each trade's integer contracts `q_i` (`SizedTradeRecord::decision.final_contracts`) in the library (`cs-backtest::portfolio`), never in `cs-cli`.
   - Aggregate across the sized portfolio (total and per-day / per-trade breakdown) and define clean semantics under `--option-only` (exclude hedge-delta attribution or reject `--option-only` + `--attribution` explicitly).
2. **Realized-vol tracking summary:**
   - Surface weighted/per-trade realized vs. implied volatility metrics for executed sized trades when `--track-realized-vol` is enabled.
3. **Artifacts & CLI reporting:**
   - Add terminal summary tables in `cs-cli/src/output/portfolio_backtest.rs` and JSON / Parquet sidecar persistence in `cs-data/src/artifacts/portfolio_backtest.rs` (wrapped by `cs-app::artifacts::save_portfolio_backtest_result`), then lift the CLI rejection for `--attribution` and `--track-realized-vol`.
