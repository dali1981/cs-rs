# Provisional follow-ups: data adapters and IV studies

**State:** Done. Items 1, 3, and 4 in [read-failures-stay-loud](../../archived/2026-12-26-01-cleanup-01b-read-failures-stay-loud/README.md) and [layers-hold](../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md); item 2 (duplicate `compute_atm_ivs`) in [session S02](../../archived/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/sessions/S02-plan.md).

- **Date:** 2026-12-27
- **Status:** Provisional (out of scope for S05; not a normative spec)
- **Context:** Observed during execution of [`S05-data-reads-and-time-rules.md`](../../archived/2026-12-26-01-cleanup-01-trustworthy-results/sessions/S05-data-reads-and-time-rules.md) under [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md) (R5, R6).

## Observations & recommendations

1. **`TradeSimulator::prepare` collapses all `RepositoryError` variants into `NO_MARKET_DATA` drops** ([`trade_simulator.rs`](../../../cs-backtest/src/engine/trade_simulator.rs#L86-L115)).
   - While adapters now preserve `Storage`/`Polars`/`Io`/`Parse`/`Unsupported` vs. `NotFound` (APP-08), the backtest engine still converts every prepare-time `RepositoryError` into a `NO_MARKET_DATA` dropped event rather than distinguishing missing data from read corruption (or aborting on corrupt files).
   - **Recommendation:** Decide whether non-`NotFound` `RepositoryError`s in `TradeSimulator::prepare` (and entry/exit pricing reads) should abort the backtest run or emit a distinct `DATA_READ_ERROR` reason.

2. **Unused duplicate `compute_atm_ivs` call in `GenerateIvTimeSeriesUseCase`** ([`atm_iv_use_case.rs`](../../../cs-studies/src/atm_iv_use_case.rs)).
   - `let _results = self.atm_computer.compute_atm_ivs(...)` runs and discards its output before `compute_rolling_ivs` calls it again.
   - **Recommendation:** Remove the redundant call during future `cs-studies` cleanup.

3. **Deferred `APP-09` (ADR-0004 port split and `RepositoryError::Polars` retirement)** from [report 05](../2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md).
   - `RepositoryError::Polars(String)` remains alongside the new `Storage(String)` and `Unsupported(String)` variants.
   - `OptionsDataRepository` still mixes snapshot-chain methods (used by backtest engine and implemented by IB) with day/minute bar methods (used by studies and returning `Unsupported` on IB).
   - **Recommendation:** Split into a snapshot-chain port and a day-bars port, and retire `RepositoryError::Polars` into `Storage`.

4. **Deferred `APP-10` (earnings adapter cleanup)** from [report 05](../2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md).
   - Case-sensitive symbol matching in `ParquetEarningsRepository` / `CustomFileEarningsReader`, duplicated DataFrame row mapping, and `.filter_map(|e| e.into_normalized().ok())` in `EarningsReaderAdapter`.
   - **Recommendation:** Share one DataFrame mapper, normalize symbol casing, and propagate conversion errors with `collect::<Result<_, _>>()`.
