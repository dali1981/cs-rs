# Bounded Context Map (15-Crate Workspace)

This repository is organized as a strict 15-crate DAG separating **pure domain/library axes** from **shared and per-vendor data adapters**, **composition/wiring (`cs-app`)**, and **program entrypoints**.

## Crate Dependency Layers

```text
Entrypoints (Programs):
  cs-cli (clap, I/O via cs-app) cs-python (PyO3 bindings)
         \                             /
          +------------+--------------+
                       |
                    cs-app (sole composition root for vendor adapters, DataSourceConfig & EarningsSourceConfig)
        /     |        |        \          \          \
cs-backtest cs-studies cs-data cs-data-finq cs-data-ib cs-data-earnings
   /    |   \    /       |          |           |            |
cs-pos cs-str cs-prc   (demo,    (finq-sdk)  (ib-data-    (earnings-rs)
    \    |    /       custom-                collector)
    cs-domain           file,
        |              mappers)
        +------------------+---------------------------------------+
 cs-analytics and cs-portfolio-math are leaves (no workspace dependencies)
```

## Library Crates

| Crate | Role | Allowed Core Dependencies | Forbidden |
|---|---|---|---|
| `cs-domain` | Entities, value objects, repository traits, trading periods, cost traits, `portfolio/` sizing and result types (`cs-domain/src/portfolio/`) | Standard/math/time/serde | all other workspace crates, `clap`, `polars`, vendor crates |
| `cs-analytics` | Black-Scholes, IV solver, Greeks, SVI/vol surfaces | none (leaf crate) | all other workspace crates, `clap`, `polars`, vendor crates |
| `cs-portfolio-math` | Return distributions and portfolio allocation mathematics | Standard/math/time (leaf crate; used by `cs-backtest` and `cs-python`) | all other workspace crates, `clap`, `polars`, vendor crates |
| `cs-data` | Vendor-free demo repos, custom-file/Parquet earnings repos, shared `option_bar_conversions` and non-vendor mappers | `cs-domain`, `polars` | `cs-analytics`, `cs-data-finq`, `cs-data-ib`, `cs-data-earnings`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-app`, `cs-cli`, `cs-python`, `clap`, vendor crates |
| `cs-data-finq` | Finq market-data adapter (`FinqOptionsRepository`, `FinqEquityRepository`) | `cs-domain`, `cs-data`, `finq-sdk`, `polars` | `cs-analytics`, `cs-data-ib`, `cs-data-earnings`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-app`, `cs-cli`, `cs-python`, `clap`, non-SDK `finq-*`, other vendors |
| `cs-data-ib` | IB market-data adapter (`IbOptionsRepository`, `IbEquityRepository`) | `cs-domain`, `ib-data-collector` | `cs-analytics`, `cs-data`, `cs-data-finq`, `cs-data-earnings`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-app`, `cs-cli`, `cs-python`, `clap`, other vendors |
| `cs-data-earnings` | Earnings calendar adapter (`EarningsReaderAdapter`, `EarningsRsProvider`, `mapper`) | `cs-domain`, `earnings-rs` | `cs-analytics`, `cs-data`, `cs-data-finq`, `cs-data-ib`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-app`, `cs-cli`, `cs-python`, `clap`, other vendors |
| `cs-pricing` | Pure valuation, pricer implementations, chain/surface valuation | `cs-domain`, `cs-analytics` | `cs-data*`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-app`, `cs-cli`, `cs-python`, `clap`, `polars` |
| `cs-strategy` | Pure strategy axis: `SignalSpec`, `VehicleSpec`, `ComposedStrategy`, `selection/`, `rules/` | `cs-domain`, `cs-analytics` | `cs-data*`, `cs-pricing`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-app`, `cs-cli`, `cs-python`, `clap`, `polars` |
| `cs-position` | Position mechanics: `hedging/`, `settlement/`, `margin/`, `attribution/`, `sizing/` | `cs-domain`, `cs-analytics`, `cs-pricing` | `cs-data*`, `cs-strategy`, `cs-studies`, `cs-backtest`, `cs-app`, `cs-cli`, `cs-python`, `clap`, `polars` |
| `cs-studies` | I/O-free analytical studies (ATM IV, minute-aligned IV, pricing studies) | `cs-domain`, `cs-analytics`, `cs-pricing` | `cs-data*`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-app`, `cs-cli`, `cs-python`, `clap`, `polars` |
| `cs-backtest` | Pure DI engine (`cs-backtest/src/engine/`, including chronological `cs-backtest/src/engine/portfolio_execution/`), the causal `Portfolio` (`cs-backtest/src/portfolio/`) and offline diagnostics (`cs-backtest/src/evaluation/`); see [ADR-0014](../adr/0014-unified-engine-and-portfolio-boundary.md) | `cs-domain`, `cs-analytics`, `cs-portfolio-math`, `cs-pricing`, `cs-strategy`, `cs-position` | `cs-data*`, `cs-studies`, `cs-app`, `cs-cli`, `cs-python`, `clap`, `polars` |
| `cs-app` | Shared composition root (`DataSourceConfig`, `EarningsProvider`, `EarningsSourceConfig`, `RecordedRunConfig`, `RepositoryFactory`, `UseCaseFactory`) | `cs-domain`, `cs-strategy`, `cs-backtest`, `cs-studies`, `cs-data`, optional `cs-data-finq` (`finq`)/`cs-data-ib` (`ib`)/`cs-data-earnings` (`earnings`), grouped as `full` | `cs-cli`, `cs-python`, direct vendor deps, `clap` |

## Program Entrypoints

| Crate | Role | Notes |
|---|---|---|
| `cs-cli` | CLI binary (`clap`), study/backtest Parquet/JSON output | Wires exclusively through `cs-app`; no direct `cs-data*` dependency |
| `cs-python` | PyO3 Python extension module | Wires exclusively through `cs-app`; must not depend on `cs-cli` or `cs-data*` |

## Automated Enforcement

- **Dependency DAG, Vendor Boundary & Wiring:** `python3 scripts/check_dependencies.py` (the 15-crate internal allow-list + per-vendor owner gate allowing `finq-sdk` only in `cs-data-finq`, `ib-data-collector` only in `cs-data-ib`, `earnings-rs` only in `cs-data-earnings` + adapter-wiring gate allowing `cs-data-finq`/`cs-data-ib`/`cs-data-earnings` only in `cs-app`; ADR-0013), tested by `python3 scripts/test_check_dependencies.py`
- **Domain Purity:** `bash scripts/check_public_api.sh`
- **Vocabulary, `clap`/`polars` & Leakage:** `bash scripts/check_arch.sh`
- **Compiler Warnings:** `python3 scripts/check_warning_budget.py` (0 warnings across all 15 crates)
