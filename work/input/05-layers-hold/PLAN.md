# Plan: 05 layers hold (programs only parse and print)

- **Implements Spec:** [`SPEC-layers-hold.md`](../../specs/SPEC-layers-hold.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) — **Initiative 5 of 7**
- **Home:** [`README.md`](README.md) · **Audit:** [`audits/AUDIT-layers-hold.md`](audits/AUDIT-layers-hold.md) · **Status:** [`STATUS.md`](STATUS.md)

## Sequencing Strategy

Work from the innermost boundary outward so every layer builds on clean types below it:

1. **`S01` (Domain & adapter ports):** Remove infrastructure leakage from `cs-domain` (`RepositoryError`, `tracing`, `test-support` feature), split `OptionsDataRepository` and simplify `TradeResult`, and unify/tighten the earnings adapters.
2. **`S02` (Artifact I/O in `cs-data` & typed investment use cases):** Separate row construction (`cs-backtest` → flat `cs-domain` records with `schema_version`) from Parquet/JSON persistence (`cs-data`, keeping `"cs-data": {"cs-domain"}` and removing `polars` from `cs-cli`), and replace `Result<_, String>` with typed `InvestmentError` across `cs-backtest::investment`.
3. **`S03` (Reporting maths, research policy & `cs-investment-math`):** Move BPR/matrix summary computations and hard-coded investment/risk-sweep constants out of `cs-cli` into `cs-backtest` / `cs-domain`, extract `cs-investment-math` from `cs-analytics` (`D4 = B`), and unify `CONTRACT_MULTIPLIER`.
4. **`S04` (Run facade, config layering & CLI thinning):** Add the high-level `cs-app` run facade, wire `atm-iv`/`pricing-study` through `AppConfig`, collapse manual flag copying with `CommonRunArgs`, convert `--data-source` to `ValueEnum`, remove `Demo*::default()` panics and the stdout banner (`D5 = A`), and narrow `cs-cli/src/lib.rs`.
5. **`S05` (Python alignment & domain serde):** Route `cs-python` through the `cs-app` facade with aligned user-overridable defaults (`D2 = A`), add `pyproject.toml`, and do a clean-break serde cleanup on `DeltaComputation`/`HedgeStrategy` (`D3 = B`).
6. **`S06` (Library examples & guards):** Add 3 runnable library examples and wire them + boundary guards into `scripts/check.sh`.

## Verification Policy

Every session follows `session-execution` (red-phase failing test or arch guard first, then implementation, then independent validation, then one single commit):
- `CARGO_LOCKED=1 CHECK_BASE=<branch-base> bash scripts/check.sh full` exits `0` with zero new warnings, `#[allow]`, or `#[ignore]`.
- `fixtures/demo_golden.txt` SHA-256 and `configs/reference.toml` baseline metrics match the post-`one-definition` anchor in [`STATUS.md`](STATUS.md).
