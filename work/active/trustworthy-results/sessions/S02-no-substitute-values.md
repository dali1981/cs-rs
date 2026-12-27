# S02: no silent substitutes

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R1, R2)
- **Findings:** PRC-03, PRC-04, PRC-06, STR-11
- **Status:** Done (uncommitted, awaiting review; see [`STATUS.md`](../STATUS.md))

## Scope

1. `get_iv` is same-type only; fallback happens in the condition policy, which tags it.
2. No Greeks from an estimated volatility; net Greeks are `None` if any leg lacks them.
3. Tag put-call parity prices and apply the freshness rule.

## Acceptance

- Each finding has a test that failed before its fix, or a note that it did not reproduce.
- Each substitute is either tagged in the result or absent.
- Hedging fails, with a reason, on partial Greeks.
