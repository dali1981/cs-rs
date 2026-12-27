# Vendor boundary: finq-rs and other external providers

> **Review author (model): claude-sonnet-5-6 (Anthropic), via Hermes Agent** · 2026-12-26 · commit 3486ffb · full-codebase review (addendum)

## Summary

**Rule (set by the repo owner):** vendor libraries are used only at the boundary, and finq is used only through its facade, `finq-sdk`. Changing vendor should mean writing one adapter and changing one line of wiring.

> **Current state (2026-12-27, post S01–S05 + `EarningsSourceConfig` follow-up):** All seven findings (`VEN-01`–`VEN-07`) are **resolved**. `finq-core` is gone across the workspace, `finq-sdk` is confined to `cs-data-finq`, `ib-data-collector` to `cs-data-ib`, and `earnings-rs` to `cs-data-earnings`; `cs-app` is the sole composition root allowed to depend on those adapter crates (ADR-0013, 128/128 rules in `scripts/check_dependencies.py`). **Oversight caught after S05:** `VEN-03` originally listed only `DataSourceConfig` (`cs-domain/src/config/data_source.rs`) and missed `EarningsProvider`/`EarningsSourceConfig` (`cs-domain/src/config/earnings_source.rs`, also noted in `DOM-11` and `LAY-12`). Both have now moved to `cs-app` (`data_source.rs`, `earnings_source.rs`), `cs-data-earnings` uses an adapter-local `EarningsRsProvider`, `earnings_source` sits beside `data_source` on `RecordedRunConfig`, and `scripts/check_arch.sh` forbids all three symbols in `cs-domain` and `cs-backtest`. `LAY-01` (clean-clone builds without sibling path manifests) remains open.

**Today the rule is broken in both ways.** Eight crates depend on `finq-core`, including the domain. `cs-data` bypasses the facade and uses `finq-flatfiles` directly. Reports 01–07 noted only the domain leak (LAY-11); this addendum replaces that narrower view.

## Today

```mermaid
flowchart TB
  subgraph programs["Programs"]
    CLI[cs-cli]
    PY[cs-python]
  end
  subgraph inner["Inner crates"]
    BT[cs-backtest]
    STR[cs-strategy]
    POS[cs-position]
    PRC[cs-pricing]
    DOM[cs-domain]
  end
  DATA[cs-data]
  CORE[(finq-core)]
  FLAT[(finq-flatfiles)]
  SDK[(finq-sdk: unused)]
  CLI --> CORE
  PY --> CORE
  BT --> CORE
  STR --> CORE
  POS --> CORE
  PRC --> CORE
  DOM --> CORE
  DATA --> CORE
  DATA --> FLAT
```

| Crate | What it takes from finq | Needed? |
|---|---|---|
| cs-domain, cs-strategy, cs-position, cs-pricing, cs-backtest, cs-cli, cs-python | `OptionType` (Call / Put) | No. `cs-domain` already has `CallPut` (`cs-domain/src/value_objects.rs:158`) |
| cs-data | `Timeframe`, `FlatfileConfig`, `OptionBarRepository`, `StockBarRepository`, `FlatfileError` | Yes, but through `finq-sdk` |

The root `Cargo.toml:34-39` also declares `finq-rest`, `finq-websocket` and `finq-sdk`; no `.rs` file in the workspace references them.

## Findings

| ID | Severity | Finding | Evidence | Effort | Status (2026-12-27) |
|---|---|---|---|---|---|
| VEN-01 | High | A vendor enum is part of the domain's public model, so every inner crate depends on the vendor. `cs-domain` carries two call/put types | `cs-domain/src/entities.rs:2`, `ports/trade_factory.rs:6`, `value_objects.rs:158` | M | **Done (S01)** — replaced with `CallPut` |
| VEN-02 | High | The adapter uses vendor internals instead of the facade | `cs-data/src/finq_options_repo.rs:4`, `finq_equity_repo.rs:4`, `cs-data/Cargo.toml:9,16` | S–M | **Done (S03–S04)** — `cs-data-finq` uses `finq-sdk` only |
| VEN-03 | Medium | Vendor names and defaults sit in the domain: `DataSourceConfig::{Finq, Ib}`, `FINQ_DATA_DIR`, `~/polygon/data`. **Audit oversight (caught 2026-12-27):** `cs-domain/src/config/earnings_source.rs` (`EarningsProvider`, `EarningsSourceConfig`, `EARNINGS_DATA_DIR`, `~/trading_project/nasdaq_earnings/data`) sat alongside it and was missed here (already noted in `DOM-11` and `LAY-12`) | `cs-domain/src/config/data_source.rs:4-41`, `earnings_source.rs:5-75` | M | **Done (S05 + follow-up)** — both moved to `cs-app`, guarded in `check_arch.sh` |
| VEN-04 | Medium | Provider choice leaks into types in the program: `BacktestUseCaseEnum` has one variant per vendor; Python constructs finq repositories itself | `cs-cli/src/factory/use_case_factory.rs:31-121`, `cs-python/src/backtest.rs:323-326` | M | **Done (S05)** — `Arc<dyn ...>` use cases & `cs-app` root |
| VEN-05 | Medium | One crate holds all vendor adapters, and `ib-data-collector` is mandatory, so no vendor can be dropped | `cs-data/Cargo.toml:14-18` | M | **Done (S05)** — split into `cs-data-finq`, `cs-data-ib`, `cs-data-earnings`; `cs-data` vendor-free |
| VEN-06 | Medium | No gate forbids a vendor dependency in an inner crate | `scripts/check_dependencies.py` has no `finq` rule | S | **Done (S02, S04, S05)** — owner, `finq-sdk`-only & `cs-app` wiring gates + 9 tests |
| VEN-07 | Low | A test reproduces finq's on-disk path layout by hand | `cs-data/tests/asof_entry_time_spec.rs:54` | S | **Done (S04)** — `common::finq_flatfile_path` helper (moved to `cs-data-finq` in S05) |

`earnings-rs` is already confined to `cs-data` in code, and so is `ib-data-collector` apart from a hard-coded path in `cs-cli/src/bin/test_ib_chain_schema.rs:25`. The same gate should cover both.

## Target

```mermaid
flowchart TB
  APP["composition root (CLI, Python facade)"]
  CORE["inner crates<br/>cs-domain owns CallPut and the ports"]
  FQ["cs-data-finq"]
  IB["cs-data-ib"]
  EA["cs-data-earnings"]
  SDK[(finq-sdk)]
  IBL[(ib-data-collector)]
  ERS[(earnings-rs)]
  APP --> CORE
  APP --> FQ
  APP --> IB
  APP --> EA
  FQ --> CORE
  IB --> CORE
  EA --> CORE
  FQ --> SDK
  IB --> IBL
  EA --> ERS
```

```mermaid
classDiagram
  class OptionsDataRepository {
    <<port in cs-domain>>
  }
  class EquityDataRepository {
    <<port in cs-domain>>
  }
  class FinqOptionsRepository
  class FinqEquityRepository
  class NewVendorRepository
  OptionsDataRepository <|.. FinqOptionsRepository
  EquityDataRepository <|.. FinqEquityRepository
  OptionsDataRepository <|.. NewVendorRepository
```

The ports already exist (`cs-domain/src/repositories.rs:113, 227`), so the hard part of the design is done.

## Gaps to close in finq-rs first

Checked in `/Users/mohamedali/finq-rs`.

| Need in cs-rs | finq-sdk today | Gap |
|---|---|---|
| Option chain for a date | `options().chain_df` | none |
| Option minute bars | `options().bars_minute` | Any read error, or an empty frame, becomes `NoData` (`namespaces/options.rs`, `bars`). A corrupt file would look like an empty market |
| Stock bars | `stocks().bars` / `bars_df` | Same collapse into `NoData`. The log says "using REST API" but no fallback exists |
| Offline, files-only use | `Finq::builder()` | An API key is mandatory (`config.rs`, `MissingApiKey`), even to read local parquet |
| Typed data | Returns polars `DataFrame` | cs-rs must know finq's column names and dtypes (`cs-data/src/option_bar_conversions.rs`). Acceptable inside the adapter; typed option bars in finq-rs would be better |

So VEN-02 is partly a finq-rs change: add a files-only constructor and keep the error kinds. Switching to the SDK without that would make APP-08 worse.

## Migration order

1. **Replace `finq_core::OptionType` with `CallPut`** in the seven crates that only need it. `cs-data` already produces `CallPut`. Both types serialize and display as lowercase `call` / `put`; keep the demo golden unchanged.
2. **Add the gate:** only adapter crates may depend on `finq-*`, `ib-data-collector` or `earnings-rs` (VEN-06). Doing this second stops the leak returning.
3. **finq-rs:** files-only constructor, distinct not-found and read errors.
4. **Move the finq adapter to `finq-sdk`**, pinned by the existing parity and as-of tests.
5. **Split the adapters into crates** and move `DataSourceConfig` to the composition root.

**Note on clean builds (LAY-01):** Cargo reads the manifest of a path dependency even when it is optional. Splitting crates alone does not make a clone build without the sibling repos. Vendor crates need git dependencies pinned to a revision, or to sit outside the default workspace.

## Limits

Static reading only: nothing was changed, built or run for this addendum.
