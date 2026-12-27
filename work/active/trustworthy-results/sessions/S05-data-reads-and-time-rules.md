# S05: loud data failures, one time rule

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R5, R6)
- **Findings:** APP-07, 08, 11, 12, 13, 16
- **Status:** Done (`109b1ca`)

## Scope

1. Demo adapter uses the same closed-bar and age rules as finq (`latest_closed_within`, `first_after_within`, and `last_prints_within` unified via `pick_per_contract` in `cs-domain/src/repositories.rs`).
2. IB adapter keeps `NotFound` for missing data only.
3. IV studies count skips by reason; HV lookback counts trading days.
4. Record degraded enrichments on `StructuredTradeResult::degraded_enrichments` (`BTreeSet<EnrichmentDegradation>`, attached via `cs-backtest/src/engine/enrichment.rs` without `HasDegradedEnrichments`, counted via `cs_domain::{count_degraded_enrichments, count_degraded_trades}`); return chains in a fixed order; reuse `cs-domain/src/testing.rs` repository doubles (`StubOptionsRepo`, `StubEquityRepo`, `FaultInjectingOptionsRepo`).

## Acceptance

- Each finding has a test that failed before its fix, or a note that it did not reproduce. (Done — see [`STATUS.md`](../STATUS.md#s05-notes).)
- The adapter contract test covers every port method. (Done — `within_adapter_contract.rs` covers all 7 `OptionsDataRepository` and all 3 `EquityDataRepository` methods between Finq and Demo; `cs-data-ib/tests/ib_error_and_contract.rs` covers IB.)
- A corrupt file is an error in every adapter and study. (Done — verified across Finq, Demo, IB, `ParquetEarningsRepository`, `CustomFileEarningsReader`, `EarningsReaderAdapter`, `GenerateIvTimeSeriesUseCase`, `MinuteAlignedIvUseCase`, and `pricing_study::run`.)
- Pre-commit architecture review recorded in [`s05-architecture-review.md`](../../../review/2026-12-27/s05-architecture-review.md).
