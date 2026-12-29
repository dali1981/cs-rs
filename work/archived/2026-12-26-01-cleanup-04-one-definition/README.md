# Initiative: one definition per concept

**Where it came from:** The [codebase review of 2026-12-26](../../review/2026-12-26/01-cleanup/00-INDEX.md). See [what the review found and who handles it](../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md).

- **State:** `archived`, completed (`29986c8`) — branch `refactor/one-definition` (cut from `refactor/one-execution-path` @ `0917d9c`)
- **Implements Spec:** [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md), initiative 4
- **Starts after:** [`one-execution-path`](../2026-12-26-01-cleanup-03-one-execution-path/README.md)
- **Audit:** [`audits/AUDIT-one-definition.md`](audits/AUDIT-one-definition.md)
- **Plan:** [`PLAN.md`](PLAN.md) · **Status:** [`STATUS.md`](STATUS.md)

## Goal

Retire dead duplicate definitions and consolidate pricing constants, surface construction/time rules, structure identity/margin formulas, entry rules/timing, and attribution model/load invariants onto one existing canonical owner each — no new crate, trait, or config type.

## To Validate

Owner decisions `D1`–`D5` in [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md) are all approved (2026-12-28).

## Sessions

| Session | Scope | Findings | Spec Rules | Status |
|---|---|---|---|---|
| [S01](sessions/S01-delete-dead-second-definitions.md) | Delete dead duplicate definitions & add `check_arch.sh` guards | `DOM-09, 07` · `STR-09` · `PRC-08, 11, 13` | R1, R8 | Done (`e52f7a9`) |
| [S02](sessions/S02-pricing-constants-and-checked-conversions.md) | Single home for pricing constants; remove silent numeric fallbacks | `PRC-13` · `STR-08` · `DOM-06` | R2, R6 (rate), R8 | Done (`4aabfdf`) |
| [S03](sessions/S03-surface-builder-and-total-variance-time-rule.md) | Unify surface builder, total-variance time rule & leg request | `PRC-08, 09, 11` | R3, R8 | Done |
| [S04](sessions/S04-single-structure-definition-and-margin-rules.md) | Single vehicle table, strangle/static-arb rules & retire `TradeType` | `STR-06, 09` · `DOM-09, 04` | R4, R8 | Done |
| [S05](sessions/S05-per-structure-entry-rules-and-single-timing-owner.md) | Per-structure entry rules; `TradingPeriodSpec` sole timing owner | `STR-07` · `DOM-07` | R5, R8 | Done |
| [S06](sessions/S06-attribution-pricing-model-and-load-invariants.md) | Attribution uses run's pricing model; load-time & no-legs invariants | `STR-08` · `DOM-04` | R6, R7, R8 | Done |
