# Bounded Context Map (10-Crate Workspace)

This repository is organized as a strict 10-crate DAG separating **pure domain/library axes** from **data adapters**, **composition/execution**, and **program entrypoints**.

## Crate Dependency Layers

```text
Entrypoints (Programs):
  cs-cli (clap, polars I/O)     cs-python (PyO3 bindings)
         \                             /
          +------------+--------------+
                       |
                 cs-backtest (Pure DI Runner & Campaign Orchestration)
                /      |      \
      cs-position   cs-strategy   cs-studies (I/O-free)
          |            |           /
      cs-pricing ------+----------+
          |            |
      cs-analytics     |
          \           /
           cs-domain  <---  cs-data (Parquet / FinQ / Demo / IB adapters)
```

## Library Crates

| Crate | Role | Allowed Core Dependencies | Forbidden |
|---|---|---|---|
| `cs-domain` | Entities, value objects, repository traits, trading periods, cost traits | Standard/math/time/serde | `cs-analytics`, `cs-data`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-cli`, `cs-python`, `clap`, `polars` |
| `cs-analytics` | Black-Scholes, IV solver, Greeks, SVI/vol surfaces | `cs-domain` | `cs-data`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-cli`, `cs-python`, `polars` |
| `cs-data` | Parquet/FinQ, Demo, and IB repository trait implementations | `cs-domain`, `polars` | `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-cli`, `cs-python`, `clap` |
| `cs-pricing` | Pure valuation, pricer implementations, chain/surface valuation | `cs-domain`, `cs-analytics` | `cs-data`, `cs-strategy`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-cli`, `cs-python`, `clap`, `polars` |
| `cs-strategy` | Pure strategy axis: `MarketSnapshot`, `selection/`, `rules/`, `timing`, `strategies/` | `cs-domain`, `cs-analytics` | `cs-data`, `cs-pricing`, `cs-position`, `cs-studies`, `cs-backtest`, `cs-cli`, `cs-python`, `clap`, `polars` |
| `cs-position` | Position mechanics: `hedging/`, `settlement/`, `margin/`, `attribution/` | `cs-domain`, `cs-analytics`, `cs-pricing` | `cs-data`, `cs-strategy`, `cs-studies`, `cs-backtest`, `cs-cli`, `cs-python`, `clap`, `polars` |
| `cs-studies` | I/O-free analytical studies (ATM IV, minute-aligned IV, pricing studies) | `cs-domain`, `cs-analytics`, `cs-pricing` | `cs-data`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-cli`, `cs-python`, `clap`, `polars` |
| `cs-backtest` | Pure DI backtest runner (`BacktestUseCase`, `BacktestDependencies`) & `campaign/` orchestration | `cs-domain`, `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position` | `cs-data`, `cs-studies`, `cs-cli`, `cs-python`, `clap`, `polars` |

## Program Entrypoints

| Crate | Role | Notes |
|---|---|---|
| `cs-cli` | CLI binary (`clap`), composition root (`UseCaseFactory`), Parquet output (`output/atm_iv.rs`) | Owns all CLI DTOs and study Parquet I/O |
| `cs-python` | PyO3 Python extension module | Wires `cs-data` + `cs-backtest` for Python; must not depend on `cs-cli` |

## Automated Enforcement

- **Dependency DAG & Vendor Boundary:** `python3 scripts/check_dependencies.py` (56 forbidden-edge rules + direct vendor-crate gate allowing `finq-sdk` alone among `finq-*`, plus `earnings-rs` and `ib-data-collector`, only in adapter crates such as `cs-data`; ADR-0013), tested by `python3 scripts/test_check_dependencies.py`
- **Domain Purity:** `bash scripts/check_public_api.sh`
- **Vocabulary, `clap`/`polars` & Leakage:** `bash scripts/check_arch.sh`
- **Compiler Warnings:** `python3 scripts/check_warning_budget.py` (0 warnings across all 10 crates)
