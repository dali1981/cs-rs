# Two checks of the portfolio explorer notebook were not run

**State:** Open

**Source:** [the S03 validation report](../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S03-plan.md) (2026-12-31).

`notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py` ran on single-week pre-earnings outputs only, so:

- its cross-earnings and multi-quarter sections printed `[SKIP]` and have not been exercised since the rename to `strategy`;
- nobody has looked at its figures.

To close this, generate cross-earnings and multi-quarter outputs, run the explorer, and inspect the figures.
