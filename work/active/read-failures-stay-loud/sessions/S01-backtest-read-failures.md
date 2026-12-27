# S01: backtest read failures

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R6)
- **Status:** Done (uncommitted, awaiting review)

**Rule** (decided, see [`../PLAN.md`](../PLAN.md)): `NotFound` drops the event and continues. Any other `RepositoryError` stops `cs backtest` and `cs matrix` with a non-zero exit, naming symbol, time and cause.

1. Check `cs-data-finq/src/finq_error.rs` first: its catch-all maps unlisted SDK errors to `Polars`. Any of them that means "no data" must map to `NotFound`, or normal gaps will stop runs.
2. Failing tests, using `FaultInjectingOptionsRepo` (`cs-domain/src/testing.rs`): a `Storage` error on the entry chain, on entry and exit pricing, and on a spot read during surface building, for both runner and matrix. Keep a `NotFound` test showing the run continues.
3. Keep `RepositoryError` typed up to the use case: `prepare`, the surface builder, and the paths that now drop as `PRICING_FAILED`.
4. Audit the remaining repository-read sites, including hedging. Daily marks and other optional enrichments that already record a degradation may stay as they are; list them in the status notes.

**Done when:** the tests pass, `scripts/check.sh full` passes, `guard` passes with `CHECK_BASE=29e6601`, and `fixtures/demo_golden.txt` is unchanged.
