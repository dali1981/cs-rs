# S05: loud data failures, one time rule

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R5, R6)
- **Findings:** APP-07, 08, 11, 12, 13, 16
- **Status:** Proposed

## Scope

1. Demo adapter uses the same closed-bar and age rules as finq.
2. IB adapter keeps `NotFound` for missing data only.
3. IV studies count skips by reason; HV lookback counts trading days.
4. Record degraded enrichments on results; return chains in a fixed order.

## Acceptance

- Each finding has a test that failed before its fix, or a note that it did not reproduce.
- The adapter contract test covers every port method.
- A corrupt file is an error in every adapter and study.
