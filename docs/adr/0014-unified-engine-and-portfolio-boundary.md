# ADR-0014: One Trading Engine and One Causal Portfolio

Status: Accepted; R1–R5 implemented (S01–S05)
Date: 2026-12-30

## Context

The engine in `cs-backtest/src/engine/` is stateless and trades one contract. Capital lives elsewhere, in two disconnected ledgers in `cs-backtest/src/investment/`: one for single-strategy risk targeting and one for multi-strategy allocation. Live and paper trading (`SPEC-live-paper-trading-and-historical-replay.md`) needs one engine and one place that owns capital; two ledgers would have to be kept consistent with each other and with a third, live one.

## Decision

1. **One engine, one allocation concern (D1):** There is one trading engine; a backtest feeds it historical data and live or paper trading feeds it live data. Allocation is one concern: risk targeting, fixed dollar allocation, equal weights, inverse volatility, equal risk contribution (ERC), mean-variance and CVaR are allocation policies that drive one step-driven, strictly causal `Portfolio` (`settle_exits`, `size_entries`, `open_position`, `book_daily_marks`, `record_eod`), not sibling simulators. Chronological engine execution and offline snapshot sweeps drive that same `Portfolio`. Stateless one-contract execution (`cs backtest`, `cs matrix`) does not change.
2. **Plain names (D2):** The words "investment" and "sleeve" are retired across the workspace in favour of `cs-portfolio-math`, `cs-domain::portfolio`, `cs-backtest::portfolio` (`Portfolio`, `PortfolioError`), `cs-backtest::evaluation` (`SignalEvaluator`, `cost_stress`) and "strategy" (`StrategyInput`, `StrategySpec`, `StrategyWeight`, `StrategyAttribution`, `strategy_id`). Offline research diagnostics stay separate from the live-capable `Portfolio` core.
3. **Hygiene boundary (D3):** The offline `SignalEvaluator` uses the ex-post `hygiene_flags_for_snapshot` on purpose, to audit completed trades. The causal `Portfolio` uses only `entry_hygiene_flags_for_snapshot`. Walk-forward strategy screening calls `SignalEvaluator` only on trades already closed (`exit_date < rebalance_date`).
4. **Checked numbers and one cost-stress rule (D4):** A float that cannot be represented as a `Decimal` is an error (`NumericOverflow`), never zero; equity-times-weight uses `checked_mul`; fixed limits are exact `Decimal` constants. One shared `scale_trade_pnl` helper scales cost stress and propagates `CostModel` errors, while `PortfolioAllocator` keeps applying `CostStressSpec` to snapshots beforehand.

## Consequences

- A parity check holds (S04): the engine and an offline replay of the same trades give the same portfolio result.
- Historical runs, live trading and sweeps share one `Portfolio`.
- Architecture guards in `scripts/check_arch.sh` keep one `Decimal` conversion owner, one definition of each ledger helper and the retired names out (S05).
- `cs backtest --account-equity` is the command-line entry to the chronological portfolio.
