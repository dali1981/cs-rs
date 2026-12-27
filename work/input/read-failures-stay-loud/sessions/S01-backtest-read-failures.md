# S01: backtest read failures

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R6)

1. Failing tests first, using `FaultInjectingOptionsRepo` (`cs-domain/src/testing.rs`): a `Storage` error on the entry chain, and on a spot read during surface building, for both runner and matrix.
2. Keep `RepositoryError` typed through `prepare` and the surface builder; `NotFound` keeps today's behaviour.
3. Apply the decision in [`../PLAN.md`](../PLAN.md) to non-`NotFound` errors.
4. Audit the remaining repository-read sites listed in the audit.

**Done when:** the tests pass, `scripts/check.sh full` passes, `guard` passes with `CHECK_BASE=29e6601`, and `fixtures/demo_golden.txt` is unchanged.
