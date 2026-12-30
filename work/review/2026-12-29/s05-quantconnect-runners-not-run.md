# The QuantConnect runners have not been run since their output folder changed

**State:** Open

- **Date:** 2026-12-29
- **Origin:** [S05](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S05-plan.md) validation; the check was still not run when the owner approved the commit.

`research/quantconnect/run_qc_butterfly_1k.py` and `run_qc_small_account_1k.py` were not executed, because they need QuantConnect Cloud credentials. Only their output path changed. Check on the next cloud run that the results land in `research/quantconnect/notebooks/output/`.
