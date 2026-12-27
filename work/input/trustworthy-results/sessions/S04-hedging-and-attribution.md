# S04: hedging, attribution, max loss

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R2, R4)
- **Findings:** STR-01, STR-04, STR-10
- **Status:** Proposed

## Scope

1. Reject gamma hedging with delta modes that provide no gamma.
2. Pass entry IV/HV to attribution, or reject those sources at config validation.
3. Iron butterfly max loss uses the wider wing.

## Acceptance

- Each finding has a test that failed before its fix, or a note that it did not reproduce.
- No accepted configuration reports a hedge or attribution that did not happen.
