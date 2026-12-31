# Run a strategy on QuantConnect, then on Interactive Brokers

**State:** Open

**Source:** asked for on 2026-12-31. The order is decided: QuantConnect first, Interactive Brokers (IBKR) second.

## What exists

- QuantConnect runners in [`research/quantconnect/`](../../../research/quantconnect/). Their last change has [not been checked on a cloud run](../2026-12-29/s05-quantconnect-runners-not-run.md).
- A draft design for [paper trading and historical replay](../../specs/SPEC-live-paper-trading-and-historical-replay.md), not implemented. It is written to avoid depending on IBKR, so the IBKR step needs its own design.

## What is left to do

1. Choose the strategy.
2. Run it on QuantConnect and compare its trades with a `cs backtest` of the same period.
3. Check which IBKR access and market data are available.
4. Run the same strategy on an IBKR paper account before any real money.
