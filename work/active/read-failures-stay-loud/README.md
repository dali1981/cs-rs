# Initiative: read failures stay loud

- **State:** `active` (S01 Done — uncommitted, awaiting review; stop-the-run decided 2026-12-27)
- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md) (R6)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md), follow-up to initiative 1
- **Plan:** [`PLAN.md`](PLAN.md) · **Status:** [`STATUS.md`](STATUS.md) · **Audit:** [`audits/AUDIT-read-failures.md`](audits/AUDIT-read-failures.md)
- **Session:** [S01](sessions/S01-backtest-read-failures.md)
- **Author (model):** claude-sonnet-5-6 (Anthropic), via Hermes Agent

## Goal

A corrupt or unreadable file is never reported by `cs backtest` or `cs matrix` as `NO_MARKET_DATA` or as a thinner IV surface.
