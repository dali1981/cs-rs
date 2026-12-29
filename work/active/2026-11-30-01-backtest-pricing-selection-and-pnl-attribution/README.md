# Initiative: Backtest Pricing Provenance, Selection Horizon & Mechanical P&L Attribution (Groups A–D)

**Where it came from:** An [audit of 2026-11-30](audits/AUDIT-2026-11-30-baseline-defects-and-working-tree.md) of baseline backtest defects and uncommitted edits, written up as the plan for [pricing, contract selection and attribution](../../specs/SPEC-backtest-pricing-selection-and-attribution.md).

- **State:** `activeactive` (ExecutingExecuting in `work/active/` onon branchbranch `refactor/cs-backtest``refactor/cs-backtest`)
- **Implements Spec:** [`SPEC-backtest-pricing-selection-and-attribution.md`](../../specs/SPEC-backtest-pricing-selection-and-attribution.md) ([HTML](../../specs/SPEC-backtest-pricing-selection-and-attribution.html))
- **Diagnostic Audit:** [`audits/AUDIT-2026-11-30-baseline-defects-and-working-tree.md`](audits/AUDIT-2026-11-30-baseline-defects-and-working-tree.md)
- **Actionable Plan:** [`PLAN.md`](PLAN.md)
- **Status Tracker:** [`STATUS.md`](STATUS.md)

## Goal

Reconcile the uncommitted prototype edits and implement **Spec Groups A, B, C, and D** under strict fail-loud, single-owner, provenance-decoupled architecture:

1. **Group A (`S01`):** Revert all silent fallbacks and unapproved global pricing/surface policies from the current working tree so nothing runs behind the user's back.
2. **Group B (`S02`):** Factor contract selection remaining-maturity enforcement (`expiry - exit_date >= min_exit_dte`) out of individual strategy files into **one** shared selection boundary.
3. **Group C (`S03`):** Keep daily **P&L attribution** running mechanically for all trades (hedged and unhedged), and fix the `09:30:00 ET` snapshot IT/clock-convention bug explicitly with zero silent clock fallbacks.
4. **Group D (`S04`):** Investigate the Q3 2025 zero-call-volume exit trades (`HCA`, `JLL`, `SRE`, `UNP`, `CVE`), design opt-in condition-tagged pricing (missing same-type quotes and deep-ITM handled _outside_ the core IV surface builder), and run controlled with-vs-without impact studies.

## Explicit Out-of-Scope (Deferred)

- **Group E (Iron Butterfly Wing Selection & `max_loss`):** Deferred to its own dedicated spec and session (starting from [`notebooks/05_iron_butterfly_max_loss_study.py`](../../../notebooks/legacy/05_iron_butterfly_max_loss_study.py)).
- **Spec §7 (Open Strategy & Risk Policy Decisions D1–D4):** Not included in this initiative.

## Executable Sessions

| Session                                                                | Group | Scope                                                                                            | Parallelism                     | Status      |
| ---------------------------------------------------------------------- | ----- | ------------------------------------------------------------------------------------------------ | ------------------------------- | ----------- |
| [S01](sessions/S01-revert-silent-fallbacks-and-unapproved-policies.md) | A     | Revert silent fallbacks & unapproved global pricing/surface policies                             | Must run first                  | In Progress |
| [S02](sessions/S02-factor-selection-horizon-min-exit-dte.md)           | B     | Factor contract-selection exit horizon (`min_exit_dte`) into one shared boundary                 | Parallel with `S03` after `S01` | Pending     |
| [S03](sessions/S03-mechanical-pnl-attribution-and-snapshot-clock.md)   | C     | Mechanical daily P&L attribution + explicit snapshot clock IT fix (zero silent fallbacks)        | Parallel with `S02` after `S01` | Pending     |
| [S04](sessions/S04-condition-tagged-pricing-and-impact-studies.md)     | D     | Missing-quote & deep-ITM condition-tagged pricing (outside core IV surface) + A/B impact studies | Runs after `S01`–`S03`          | Pending     |
| [S01](sessions/S01-revert-silent-fallbacks-and-unapproved-policies.md) | A     | Revert silent fallbacks & unapproved global pricing/surface policies                             | Must run first                  | Done        |
| [S02](sessions/S02-factor-selection-horizon-min-exit-dte.md)           | B     | Factor contract-selection exit horizon (`min_exit_dte`) into one shared boundary                 | Parallel with `S03` after `S01` | Done        |
| [S03](sessions/S03-mechanical-pnl-attribution-and-snapshot-clock.md)   | C     | Mechanical daily P&L attribution + explicit snapshot clock IT fix (zero silent fallbacks)        | Parallel with `S02` after `S01` | Done        |
| [S04](sessions/S04-condition-tagged-pricing-and-impact-studies.md)     | D     | Missing-quote & deep-ITM condition-tagged pricing (outside core IV surface) + A/B impact studies | Runs after `S01`–`S03`          | In Progress |
