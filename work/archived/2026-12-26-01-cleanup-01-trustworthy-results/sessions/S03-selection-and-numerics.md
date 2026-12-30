# S03: delta selection and numeric edges

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R2, R4)
- **Findings:** PRC-01, PRC-02, PRC-07
- **Status:** Done (see [`STATUS.md`](../STATUS.md))

## Scope

1. Put delta targets resolve to a strike.
2. `--vol-model svi` drives both delta and strike reads.
3. Return `None` or an error at the numeric edges listed in PRC-07.

## Acceptance

- Each finding has a test that failed before its fix, or a note that it did not reproduce.
- A 0.25 and 0.50 put delta each select a strike.
- SVI and linear modes differ on a smile where they should.
