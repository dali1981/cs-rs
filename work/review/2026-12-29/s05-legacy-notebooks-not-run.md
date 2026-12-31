# Most legacy audit notebooks have not been run since they moved

**State:** Dropped — legacy archive notebooks; low value unless reopened.

- **Date:** 2026-12-29
- **Origin:** [S05](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S05-plan.md) validation; the check was still not run when the owner approved the commit.

The notebooks in `notebooks/legacy/` other than the stock pattern one for pre-earnings calendars (`06`) were not executed end to end. They need a Jupyter kernel and the run results from 2026-11-28, which are outside the worktree used for S05. Compilation and library imports were checked. Run them once from `notebooks/legacy/` with those results present.
