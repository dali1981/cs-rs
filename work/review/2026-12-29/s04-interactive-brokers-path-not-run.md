# The Interactive Brokers data path has not been run on real data

**State:** Open

- **Date:** 2026-12-29
- **Origin:** [S04](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S04-engine-split-parallel-and-hedging-ports.md) validation; the check was still not run when the owner approved the commit.

S04 changed how the Interactive Brokers source is wired: it now offers option chain snapshots only,
and commands that need a day of option bars reject it at startup. There is no Interactive Brokers
data on the development machine, so only unit tests cover this. When such data exists, run a backtest
with it, and run `atm-iv` to see the startup rejection.
