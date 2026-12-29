# Initiative: read failures stay loud

**Where it came from:** A follow-up to the initiative on [trustworthy results](../2026-12-26-01-cleanup-01-trustworthy-results/README.md), which came from the [codebase review of 2026-12-26](../../review/2026-12-26/01-cleanup/00-INDEX.md).

- **State:** `archived`, completed (`3a8cac4`, validated by owner 2026-12-27; stop-the-run decided 2026-12-27)
- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md) (R6)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md), follow-up to initiative 1
- **Plan:** [`PLAN.md`](PLAN.md) · **Status:** [`STATUS.md`](STATUS.md) · **Audit:** [`audits/AUDIT-read-failures.md`](audits/AUDIT-read-failures.md)
- **Session:** [S01](sessions/S01-backtest-read-failures.md)
- **Author:** Mohamed-Ali Ben Hamouda

## Goal

A corrupt or unreadable file is never reported by `cs backtest` or `cs matrix` as `NO_MARKET_DATA` or as a thinner IV surface.
