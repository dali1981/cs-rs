# Portfolio mode has not been run on real data with an unresolved exit

**State:** Open

**Source:** [the S05 validation report](../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S05-plan.md) (2026-12-31).

An unresolved exit is a sized trade whose exit could not be priced. No demo or reference-week symbol produces one, so the warning and the saved records of `cs backtest --account-equity` are covered by automated tests only. The next real-data portfolio run that reports one should check the printed warning and the `_unresolved_exits` output.
