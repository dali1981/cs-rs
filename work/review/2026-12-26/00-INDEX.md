# cs-rs full codebase review: start here

> **Review author (model): claude-sonnet-5-6 (Anthropic), via Hermes Agent** · 2026-12-26 · commit 3486ffb · full-codebase review
> Reports 01–06 were each written by a parallel subagent running the same model. 00, 07 and 08 were written by the lead.
>
> **Current state (2026-12-27, post vendor-boundary S01–S05 + `EarningsSourceConfig` follow-up):** The workspace is now **14 crates**: vendor adapters live in `cs-data-finq` (`finq-sdk` only), `cs-data-ib` (`ib-data-collector` only), and `cs-data-earnings` (`earnings-rs` only); `cs-data` is vendor-free; `cs-app` is the sole composition root shared by `cs-cli` and `cs-python` (ADR-0013). `finq-core` is gone (`CallPut` everywhere). Both `DataSourceConfig` and `EarningsProvider`/`EarningsSourceConfig` (the latter was missed by the initial `VEN-03` audit and caught on 2026-12-27) have moved out of `cs-domain`/`cs-backtest` to `cs-app`, guarded by `scripts/check_arch.sh`. Cross-referenced updates are recorded in reports [01](01-workspace-layout-and-crate-architecture.md)–[08](08-vendor-boundary.md).

## The repo in one minute

`cs-rs` is an offline research and backtesting engine for options volatility strategies, mostly around earnings. Ten crates, about 90k lines of Rust, one CLI (`cs`), PyO3 bindings (`cs_rust`) and research notebooks.

```mermaid
flowchart TB
  subgraph entry["Programs"]
    CLI["cs-cli<br/>binary cs"]
    PY["cs-python<br/>module cs_rust"]
  end
  subgraph app["Application"]
    BT["cs-backtest<br/>engine, campaign, investment"]
    ST["cs-studies<br/>IV and pricing studies"]
    DATA["cs-data<br/>repository adapters"]
  end
  subgraph axes["Trading logic"]
    STR["cs-strategy<br/>signal, vehicle, selection"]
    POS["cs-position<br/>settlement, hedging, attribution"]
    PRC["cs-pricing<br/>pricers, surfaces"]
  end
  subgraph core["Core"]
    DOM["cs-domain<br/>model and ports"]
    ANA["cs-analytics<br/>Black-Scholes, IV, statistics"]
  end
  CLI --> BT & ST & DATA
  PY --> BT & DATA
  BT --> STR & POS & PRC
  ST --> PRC
  STR & POS & PRC --> DOM
  STR & POS & PRC --> ANA
  DATA --> DOM
  DOM --> EXT["sibling repos:<br/>finq-rs, earnings-rs, ib-data-collector"]
  DATA --> EXT
```

This is a simplified view. The exact edges are in [01](01-workspace-layout-and-crate-architecture.md).

## Main flow: `cs backtest` / `cs matrix`

```mermaid
sequenceDiagram
  participant CLI as cs-cli
  participant UC as BacktestUseCase (cs-backtest)
  participant R as Repositories (cs-data)
  participant S as SignalSpec and VehicleSpec (cs-strategy)
  participant P as Pricers (cs-pricing)
  participant X as Settlement, hedging (cs-position)
  CLI->>UC: command built from config layers
  UC->>R: earnings events, chains, spot
  UC->>S: select contracts
  S-->>UC: structured trade
  UC->>P: entry and exit prices
  UC->>X: settle, hedge, attribute
  UC-->>CLI: results and drop reasons
```

`cs campaign` uses a second, thinner pipeline (APP-01).

## Reading order

| # | Report | Read it for | Findings (High) |
|---|---|---|---|
| 07 | [SOLID scorecard and roadmap](07-solid-scorecard-and-roadmap.md) | Verdict and what to do first | summary |
| 08 | [Vendor boundary (finq, IB, earnings)](08-vendor-boundary.md) | Keeping vendors at the edge; supersedes LAY-11 | VEN, 7 (2) |
| 01 | [Workspace, layout, crates](01-workspace-layout-and-crate-architecture.md) | Scaffolding, build, CI, target layout | LAY, 17 (3) |
| 02 | [Domain model](02-domain-model.md) | Entities, ports, class diagrams | DOM, 16 (3) |
| 03 | [Analytics and pricing](03-analytics-and-pricing.md) | Surfaces, pricers, numeric hazards | PRC, 14 (4) |
| 04 | [Strategy and position](04-strategy-and-position.md) | Signal/vehicle split, adding a structure | STR, 12 (4) |
| 05 | [Use cases and data adapters](05-application-layer-usecases-and-data-adapters.md) | Use-case catalog, execution paths | APP, 20 (6) |
| 06 | [Program, library, examples, Python](06-program-library-examples-and-python.md) | CLI, bindings, notebooks, how to run | PRG, 16 (4) |

## Where do I go to…

| Task | Start in | Details |
|---|---|---|
| Run the demo | `scripts/demo_command.sh` | 06 |
| Add an option structure | `cs-strategy/src/vehicle.rs` | 04, "How to add a new structure" |
| Change pricing or fills | `cs-pricing/` | 03 |
| Change the backtest loop | `cs-backtest/src/engine/runner.rs` | 05 |
| Add a data source | `cs-data/` and the ports in `cs-domain` | 05 |
| Change sizing or allocation | `cs-backtest/src/investment/` | 05 |
| Add a CLI command | `cs-cli/src/args/`, `cs-cli/src/commands/` | 06 |
| Understand the quality gates | `CONSTRAINTS.md`, `scripts/check.sh` | 01 |

## Status of evidence

- **Run on this commit:** `cargo test --workspace`: 762 pass, 0 fail, 16 ignored. Dependency rules 56/56. `cs-domain` API purity clean. Demo smoke test 2/2.
- **Repo gates:** `scripts/check.sh fast` and `full` pass; all ten crates have 0 warnings. An earlier draft reported a `cs-python` warning. That was wrong: the gate script had been run without the `PYO3_PYTHON` setting that `check.sh` provides.
- **Behavioural findings come from reading code.** Unless a report says otherwise, they were not reproduced by execution. Write a failing test before fixing one.
- **Coverage is not line by line.** Each report states what was only sampled.
- Tracked with `git add -f` (`.gitignore` ignores `*.md`). Follow-up plan: [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md).
