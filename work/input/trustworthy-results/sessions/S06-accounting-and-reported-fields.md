# S06: returns and result fields

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R2, R7)
- **Findings:** DOM-02, 05, 14, 16, APP-06, 20, PRG-04
- **Status:** Proposed

## Scope

1. One capital rule for short premium.
2. Delete unused statistics, silent defaults and `from_string` fallbacks, or make them fallible.
3. Document the sign convention; fix or remove misleading result and Python fields.

## Acceptance

- Each finding has a test that failed before its fix, or a note that it did not reproduce.
- A short straddle has the same return on capital in campaign and backtest.
- No published field is a constant or always empty.
