# Initiative 05: layers hold (programs only parse and print)

**Where it came from:** The [codebase review of 2026-12-26](../../review/2026-12-26/01-cleanup/00-INDEX.md). See [what the review found and who handles it](../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md).

- **State:** `archived` (`work/archived/2026-12-26-01-cleanup-05-layers-hold/`, branch `refactor/layers-hold`, all six sessions done) — `D1`–`D5` approved 2026-12-28
- **Implements Spec:** [`SPEC-layers-hold.md`](../../specs/SPEC-layers-hold.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) — **Initiative 5 of 7** (2026-12-26 codebase review remediation)
- **Starts after:** [`one-definition`](../../archived/2026-12-26-01-cleanup-04-one-definition/README.md) (`29986c8` / `2b548da`)
- **Audit:** [`audits/AUDIT-layers-hold.md`](audits/AUDIT-layers-hold.md)
- **Plan:** [`PLAN.md`](PLAN.md) · **Status:** [`STATUS.md`](STATUS.md)

## Goal

Make `cs-cli` and `cs-python` thin entry points that only parse inputs, call the shared `cs-app` library facade, and print/render results — while finishing the domain port cleanup (`OptionsDataRepository`, `RepositoryError`, `test-support` feature) and moving artifact I/O, reporting maths, and research policy into the library.

## Done when

- `cs-domain` has no `Polars`/`std::io::Error` in `RepositoryError`, no `tracing` in value-object parsing, `testing` gated behind `test-support`, and split snapshot vs. bar repository ports.
- Matrix/investment Parquet & JSON I/O lives in the library with `schema_version`, and investment use cases return typed `InvestmentError`.
- `cs-cli` output handlers and arg parsers contain zero inline Sharpe/RoC/average maths and zero hard-coded research/risk-sweep constants.
- `cs-app` exposes one run facade used by both `cs-cli` and `cs-python`; `cs-cli/src/lib.rs` stops exposing all internal modules publicly.
- Three runnable library examples compile-check under `scripts/check.sh`.
- Full repo gate (`scripts/check.sh full`) and baseline parity stay green.

## Findings (re-checked against current code on 2026-12-28)

| ID | Severity | Title | Re-checked | Report |
|---|---|---|---|---|
| `PRG-01` | High | The matrix artifact contract and its reader live in the program | Partly resolved | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L121) |
| `PRG-02` | High | Run assembly has no library facade, so callers diverge | Partly resolved | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L131) |
| `LAY-10` | Medium | `cs-domain` is still a catch-all | Partly resolved | [01-workspace](../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md#L316) |
| `LAY-12` | Medium | Infrastructure concerns remain in `cs-domain` | Partly resolved | [01-workspace](../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md#L343) |
| `DOM-07` | Medium | Traits are wide or misplaced (deferred interface hygiene from #4 S05) | Partly resolved | [02-domain](../../review/2026-12-26/01-cleanup/02-domain-model.md#L589) |
| `APP-09` | Medium | ADR-0004 is not implemented | Partly resolved | [05-application](../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L308) |
| `APP-14` | Medium | Composition roots are duplicated and feature-switched | Partly resolved | [05-application](../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L340) |
| `APP-19` | Medium | Investment use cases lack typed errors and an input port | Still present | [05-application](../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L370) |
| `PRG-07` | Medium | Config layering differs by subcommand | Partly resolved | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L178) |
| `PRG-08` | Medium | Research-stage policy is hard-coded in the CLI argument layer | Still present | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L200) |
| `PRG-09` | Medium | Reporting metrics are computed in output handlers | Partly resolved | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L206) |
| `PRG-12` | Medium | PyO3 surface is uneven and unpackaged | Partly resolved | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L229) |
| `PRG-13` | Medium | The library target of `cs-cli` exposes everything | Still present | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L235) |
| `LAY-13` | Low | Composition and binaries in entry points | Partly resolved | [01-workspace](../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md#L357) |
| `DOM-11` | Low | Infrastructure concerns in the domain | Partly resolved | [02-domain](../../review/2026-12-26/01-cleanup/02-domain-model.md#L613) |
| `DOM-13` | Low | Serde couples the model to output formats | Still present | [02-domain](../../review/2026-12-26/01-cleanup/02-domain-model.md#L624) |
| `APP-10` | Low | Earnings adapters | Partly resolved | [05-application](../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L314) |
| `PRC-12` | Low | Investment and portfolio math live in the options-analytics crate | Partly resolved | [03-analytics](../../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md#L319) |
| `PRG-14` | Low | No library examples | Still present | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L242) |
| `PRG-15` | Low | CLI ergonomics | Partly resolved | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L245) |
| `PRG-16` | Low | Flag-to-config copying is manual | Still present | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L249) |

## Decisions (see [`SPEC-layers-hold.md`](../../specs/SPEC-layers-hold.md))

- **D1 (Approved `cs-data`, 2026-12-28):** Matrix/investment Parquet & JSON reading/writing moves to `cs-data` over flat `cs-domain` record types (`cs-backtest` builds the rows, `cs-data` stays strictly `cs-domain`-only, `polars` removed from `cs-cli`).
- **D2 (Approved `A`, 2026-12-28):** Align `cs-python` default times (`09:35/15:55` → `10:00/15:45`) strictly as user-overridable defaults, add clean `#[pyo3(name = ...)]` exports + `pyproject.toml`.
- **D3 (Approved `B`, 2026-12-28):** Clean break on `DeltaComputation` (`_marker: ()` → unit variants) and `HedgeStrategy` (`rename_all`); no legacy serde aliases.
- **D4 (Approved `B`, 2026-12-28):** Extract `cs-analytics/src/investment/` into a dedicated `cs-investment-math` crate now.
- **D5 (Approved `A`, 2026-12-28):** Remove the `"Calendar Spread Backtest - Rust Edition"` stdout banner completely.

## Sessions

| Session | Scope | Findings | Spec Rules | Status |
|---|---|---|---|---|
| [S01](sessions/S01-domain-ports-and-infra-cleanup.md) | Clean `RepositoryError`, gate `cs-domain::testing`, split `OptionsDataRepository`, tighten earnings adapters | `LAY-12` · `DOM-07, 11` · `APP-09, 10` | R1, R7 | Done |
| [S02](sessions/S02-artifact-io-and-typed-investment-usecases.md) | Move matrix/investment Parquet & JSON I/O to library with `schema_version`; add typed `InvestmentError` | `PRG-01` · `LAY-13` · `APP-19` | R2, R7 | Done |
| [S03](sessions/S03-reporting-maths-and-research-policy.md) | Move BPR/matrix summary maths and hard-coded research policy out of `cs-cli`; single `CONTRACT_MULTIPLIER` | `PRG-08, 09` · `PRC-12` | R3, R7 | Done |
| [S04](sessions/S04-app-facade-config-layering-and-cli-thinning.md) | Add `cs-app` run facade, unify config layering, `CommonRunArgs`, `--data-source` enum, thin `cs-cli/src/lib.rs` | `PRG-02, 07, 13, 15, 16` · `APP-14` | R4, R7 | Done |
| [S05](sessions/S05-python-alignment-and-domain-serde.md) | Align `cs-python` with `cs-app` facade & add `pyproject.toml`; clean `DeltaComputation`/`HedgeStrategy` serde | `PRG-12` · `DOM-13` · `LAY-10` | R5, R7 | Done |
| [S06](sessions/S06-library-examples-and-arch-guards.md) | Add 3 runnable library examples & wire into `scripts/check.sh` | `PRG-14` | R6, R7 | Done |
