# The interactive implied volatility viewer has not been run

**State:** Open

- **Date:** 2026-12-29
- **Origin:** [S05](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S05-plan.md) validation; the check was still not run when the owner approved the commit.

`notebooks/interactive_iv_viewer.py` was not executed. Build the command line tool with `cargo build --release -p cs-cli --features experimental-cli`, then run the viewer in a kernel.
