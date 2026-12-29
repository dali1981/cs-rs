# Initiative: trustworthy results

**Where it came from:** The [codebase review of 2026-12-26](../../review/2026-12-26/01-cleanup/00-INDEX.md). See [what the review found and who handles it](../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md).

- **State:** Completed & Archived 2026-12-27 (merge pending); R6 gap completed & archived in [`read-failures-stay-loud`](../2026-12-26-01-cleanup-01b-read-failures-stay-loud/README.md)
- **Branch:** `fix/trustworthy-results` (from `519f84f`, above tag `vendor-boundary-2026-12-27`)
- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md), initiative 1
- **Audit:** [`audits/AUDIT-trustworthy-results.md`](audits/AUDIT-trustworthy-results.md)
- **Plan:** [`PLAN.md`](PLAN.md) · **Status:** [`STATUS.md`](STATUS.md)
- **Author:** Mohamed-Ali Ben Hamouda

## Goal

What `cs backtest` and `cs matrix` report is either correct or visibly missing.

## To validate

| # | Question | Recommendation |
|---|---|---|
| 1 | All six sessions, or S01–S04 first? | All six, approved one at a time (`S01` approved) |
| 2 | STR-01: reject unsupported gamma hedging, or implement it? | Reject now, implement later if wanted (confirmed in S04) |
| 3 | PRC-04: no Greeks, or a tagged estimate, when the IV solve fails? | No Greeks (confirmed in S02) |
| 4 | DOM-02: which capital rule is canonical? | The margin formulas in `HasAccounting` (confirmed in S06) |
| 5 | STR-10: fix now, or leave until the legacy stack is deleted? | Fix now; it is small (confirmed in S04) |

## Sessions

| Session | Scope | Findings |
|---|---|---|
| [S01](sessions/S01-matrix-comparability.md) | One expiry per event | STR-02 |
| [S02](sessions/S02-no-substitute-values.md) | No silent IV or Greeks | PRC-03, 04, 06 · STR-11 |
| [S03](sessions/S03-selection-and-numerics.md) | Delta selection and numeric edges | PRC-01, 02, 07 |
| [S04](sessions/S04-hedging-and-attribution.md) | Hedging, attribution, max loss | STR-01, 04, 10 |
| [S05](sessions/S05-data-reads-and-time-rules.md) | Loud data failures, one time rule | APP-07, 08, 11, 12, 13, 16 |
| [S06](sessions/S06-accounting-and-reported-fields.md) | Returns and result fields | DOM-02, 05, 14, 16 · APP-06, 20 · PRG-04 |
