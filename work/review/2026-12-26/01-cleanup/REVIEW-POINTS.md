# What the review found, and which initiative handles it

The [review](00-INDEX.md) lists what is wrong. The initiatives are the work that fixes it. They do not
match one to one: an initiative takes points from several reports, and some points need more than one
initiative. The state of each initiative is in [`work/README.md`](../../../README.md#initiatives).

States were read from each initiative's documents on 2026-12-29; the code was not re-audited. `*` marks
what was inferred. "ID" is the finding's name inside its report, for searching.

## Points with no initiative

Every numbered finding has at least one initiative. These parts do not:

| What the review found | ID | Initiatives | Why |
|---|---|---|---|
| This workspace and `earnings-rs` use different versions of the `polars` library | part of LAY-02 | None | Left out by the [believable-gates spec](../../../specs/SPEC-believable-gates.md) |
| The delta methods have no factory, and how often hedging is checked cannot be configured | part of STR-08 | None | Left out by the [one-definition spec](../../../specs/SPEC-one-definition.md) |
| The pure-signal evaluation uses quality flags that include exit information; the review asks to confirm that this is intended | none; [strategy and position](04-strategy-and-position.md#causality-and-look-ahead) | [sizing-and-allocation-architecture](../../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/README.md) | Done ([session S01](../../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S01-plan.md): intended, documented and tested) |

## Workspace layout and crates ([report](01-workspace-layout-and-crate-architecture.md))

| What the review found | ID | Severity | Initiatives | State |
|---|---|---|---|---|
| The demo cannot be built from this repository alone; it needs sibling projects on disk | LAY-01 | High | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Done |
| Versions of outside dependencies are not pinned, and no lockfile is committed | LAY-02 | Medium | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Done, except using the same `polars` version as `earnings-rs` (see the first table) |
| Build features exclude each other (full or demo) instead of adding up | LAY-03 | Medium | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Done |
| Several crates declare dependencies that they do not use | LAY-04 | Low | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done: [S01](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S01-dead-code-deps-and-stubs.md) |
| The online build check (CI) cannot build the workspace | LAY-05 | High | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md), [hardened-gates-and-clean-design-checks](../../../archived/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/README.md) | Done (`TRG-04` in [S01](../../../archived/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/sessions/S01-plan.md); live run [52830769628](https://github.com/dali1981/cs-rs/actions/runs/52830769628) recorded in [online-ci-run-not-yet-recorded.md](../../2026-12-30/online-ci-run-not-yet-recorded.md)) |
| A second copy of the compiler-warning check passes crates that do not compile | LAY-06 | High | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Done |
| The local quality checks skip formatting and miss new files | LAY-07 | Medium | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Done, with a [recorded gap](../../2026-12-27/believable-gates-and-read-failures-known-gaps.md)* |
| The online checks run less than the local ones | LAY-08 | Medium | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Done |
| The dependency check lists what is forbidden, so anything not listed passes | LAY-09 | Low | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Done |
| The domain crate holds too many unrelated subjects and exports nearly everything | LAY-10 | Medium | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Open. The export-everything part is done in [S05](../../../archived/2026-12-26-01-cleanup-05-layers-hold/sessions/S05-plan.md). Left: the domain crate still holds many unrelated modules |
| A vendor's call/put type is part of the domain's public interface | LAY-11 | Medium | [vendor-boundary](../../../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md) | Done |
| The domain crate still holds storage errors, logging and test helpers | LAY-12 | Medium | [vendor-boundary](../../../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md), [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| The command-line program holds file input/output and debug binaries | LAY-13 | Low | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md)*, [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| Git ignores files by extension, so new documents and scripts vanish silently | LAY-14 | Medium | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Done, with a [recorded gap](../../2026-12-27/believable-gates-and-read-failures-known-gaps.md)* |
| Stray files at the repository root, and plans kept in four places | LAY-15 | Low | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done, in [S05](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S05-plan.md) |
| The documentation gives outdated crate lists, counts and paths | LAY-16 | Medium | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done: [S06](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S06-docs-sync-and-path-checks.md) |
| The licence and Rust version are declared but not applied or backed by files | LAY-17 | Low | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Done |

## Domain model ([report](02-domain-model.md))

| What the review found | ID | Severity | Initiatives | State |
|---|---|---|---|---|
| Campaign trades ignore the planned exit date and use fixed parameters | DOM-01 | High | [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| Three different capital rules for trades that collect premium, so returns cannot be compared | DOM-02 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Nine separate result types with copied behaviour | DOM-03 | High | [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| Invalid values, such as a negative strike, can be created or loaded from a file | DOM-04 | Medium | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md), [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done: [S02](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S02-trade-invariants-and-typed-units.md) |
| The trade statistics type is used only by tests and is partly wrong | DOM-05 | Medium | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Per-share, per-contract and money values are mixed, with units only in comments | DOM-06 | Medium | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md), [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Open. `PerShare`/`PerContract`, checked conversions, and dead-helper removal done in [S02](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S02-trade-invariants-and-typed-units.md). Left: `Shares`, `Ratio`, and `Symbol` newtypes (deferred per `D1 = A`) |
| Some interfaces are too wide or sit in the wrong place | DOM-07 | Medium | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md), [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| Three domain files (`hedging.rs`, `entities.rs`, `value_objects.rs`) are far too large | DOM-08 | Medium | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done: [S03](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S03-plan.md) |
| The same idea, such as the kind of strategy, has several types | DOM-09 | Medium | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md) | Done |
| Optional settings allow campaigns that can never run | DOM-10 | Low | [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| The domain knows about data folders, environment variables and storage formats | DOM-11 | Low | [vendor-boundary](../../../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md), [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| Domain code that nothing uses, or only tests use | DOM-12 | Low | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done: [S01](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S01-dead-code-deps-and-stubs.md) |
| The shape of saved files is tied directly to the domain types | DOM-13 | Low | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Open. The hedging types are done in [S05](../../../archived/2026-12-26-01-cleanup-05-layers-hold/sessions/S05-plan.md). Left: the trade result type still defines the saved format itself |
| Nothing says whether trade results are positive or negative for money paid | DOM-14 | Low | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| The campaign type mixes scheduling with strategy settings | DOM-15 | Low | [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| Missing values in the domain silently become zero or empty | DOM-16 | Low | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |

## Analytics and pricing ([report](03-analytics-and-pricing.md))

| What the review found | ID | Severity | Initiatives | State |
|---|---|---|---|---|
| Choosing a strike by delta never works for puts | PRC-01 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| The SVI volatility option has no effect when strikes are chosen by delta | PRC-02 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| A missing call volatility is taken from the put, or the reverse, whatever the policy says | PRC-03 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Greeks are computed from an invented volatility when the real one is missing | PRC-04 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Campaign trades ignore the chosen pricing settings | PRC-05 | Medium | [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| Put-call parity prices are used without a tag, an option to refuse them or an age limit | PRC-06 | Medium | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Small numeric gaps, such as accepting a zero price or returning "not a number" | PRC-07 | Low | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Two volatility-surface builders that have drifted apart | PRC-08 | Medium | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md) | Done |
| Volatility between dates is computed in several places with different time rules | PRC-09 | Medium | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md) | Done |
| Each new option structure needs its own pricer, and the old pricers behave differently | PRC-10 | Medium | [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| One file prices legs, builds surfaces, applies fill rules and logs (`SpreadPricer`) | PRC-11 | Medium | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md) | Done |
| Portfolio maths lives in the option-pricing crate | PRC-12 | Low | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| The interest rate and volatility limits are written as numbers in many places | PRC-13 | Low | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md) | Done |
| Public pricing functions that nothing uses | PRC-14 | Low | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done: [S01](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S01-dead-code-deps-and-stubs.md) |

## Strategy and position ([report](04-strategy-and-position.md))

| What the review found | ID | Severity | Initiatives | State |
|---|---|---|---|---|
| Hedging triggered by gamma never trades in five of the six delta modes | STR-01 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Structures compared in one `cs matrix` run can use different expiries | STR-02 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Campaign hedging uses per-contract Greeks as if they were per share (100 times too large) | STR-03 | High | [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| Attribution using the volatility at entry can never give a result | STR-04 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Two parallel implementations of trade settlement, with much copied code | STR-05 | Medium | [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| Adding an option structure means editing many files, and a missed one fails silently | STR-06 | Medium | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md) | Done |
| The trading signal and the option structure still influence each other | STR-07 | Medium | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md) | Done |
| The hedging engine has fixed constants and a closed list of delta methods | STR-08 | Medium | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md) | Done, except the delta-method factory and the rehedge schedule (see the first table) |
| Hedging and margin rules are repeated in several places, and part is unused | STR-09 | Medium | [one-definition](../../../archived/2026-12-26-01-cleanup-04-one-definition/README.md) | Done |
| The maximum loss of an uneven iron butterfly looks only at the call side | STR-10 | Medium | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Hedging can run when some legs have no Greeks | STR-11 | Medium | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Strategy abstractions with one implementation or no real caller | STR-12 | Low | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done: [S01](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S01-dead-code-deps-and-stubs.md) |

## Application layer and data adapters ([report](05-application-layer-usecases-and-data-adapters.md))

| What the review found | ID | Severity | Initiatives | State |
|---|---|---|---|---|
| Two separate engines execute trades | APP-01 | High | [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| The `cs campaign` command is only partly connected | APP-02 | Medium | [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| Trade-execution functions that nothing calls | APP-03 | Low | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md), [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| The documented run command and its types are not what the program really uses | APP-04 | Medium | [one-execution-path](../../../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Done |
| The documentation describes files and layers that do not exist | APP-05 | Medium | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done: [S06](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S06-docs-sync-and-path-checks.md) |
| Some reported run details are constant or misnamed, such as "sessions processed" | APP-06 | Low | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| The demo data source uses different time rules from the real ones | APP-07 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| An unreadable options file is reported as "not found" | APP-08 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md), [read-failures-stay-loud](../../../archived/2026-12-26-01-cleanup-01b-read-failures-stay-loud/README.md) | Done |
| The agreed redesign of the data-reading interfaces was never carried out | APP-09 | Medium | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| The earnings readers match symbols by letter case, repeat code and drop bad rows | APP-10 | Low | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| The implied-volatility studies hide read failures | APP-11 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Historical volatility counts calendar days where it needs trading days | APP-12 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Extra results such as margin or attribution can fail without the report saying so | APP-13 | Medium | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| The program is assembled in several places that differ by build feature | APP-14 | Medium | [vendor-boundary](../../../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md), [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| The `parallel` setting mostly runs trades one after another | APP-15 | Medium | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done |
| The order of option chains changes from run to run | APP-16 | Low | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Two separate capital ledgers do the same job | APP-17 | High | [sizing-and-allocation-architecture](../../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/README.md) | Done ([session S02](../../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S02-plan.md)) |
| Several application files are far too large, such as the 2,314-line portfolio allocator | APP-18 | Medium | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md), [sizing-and-allocation-architecture](../../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/README.md) | Done in [the S03 session](../../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S03-plan.md) (backtest engine split earlier; portfolio and signal-evaluation files split in S03) |
| The investment commands return plain text errors and have no defined input interface | APP-19 | Medium | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| An unknown option name silently becomes the default | APP-20 | Low | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |

## Program, library, examples and Python ([report](06-program-library-examples-and-python.md))

| What the review found | ID | Severity | Initiatives | State |
|---|---|---|---|---|
| The saved matrix file format and its reader live in the command-line program | PRG-01 | High | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| No shared library function assembles a run, so Python and the command line differ | PRG-02 | High | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| Commands and files named in the documentation do not exist | PRG-03 | High | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done: [S06](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S06-docs-sync-and-path-checks.md) |
| Python results have empty or misleading fields, and their tests cannot run | PRG-04 | High | [trustworthy-results](../../../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Done |
| Some commands do nothing but still report success | PRG-05 | Medium | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done: [S01](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S01-dead-code-deps-and-stubs.md) |
| One-off debug programs sit behind build options, and some no longer compile | PRG-06 | Medium | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Done |
| Each command reads its configuration differently | PRG-07 | Medium | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| Research choices, such as risk limits, are fixed inside the command-line code | PRG-08 | Medium | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| Reported figures are calculated in the code that prints them | PRG-09 | Medium | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| The demo and tests depend on the developer's own machine settings | PRG-10 | Medium | [believable-gates](../../../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Done, with a [recorded gap](../../2026-12-27/believable-gates-and-read-failures-known-gaps.md)* |
| Notebooks repeat engine logic and read files that are not versioned | PRG-11 | Medium | [nothing-stale](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Done, in [S05](../../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S05-plan.md) |
| The Python package covers few features, names them unevenly and has no packaging | PRG-12 | Medium | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Planned in [Initiative 8 (python-research-backtest-api.md)](../../2026-12-29/python-research-backtest-api.md) (names and packaging done in [S05](../../../archived/2026-12-26-01-cleanup-05-layers-hold/sessions/S05-plan.md); `.pyi` stubs remaining) |
| The command-line crate exposes all its internals | PRG-13 | Medium | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| There are no examples of using the library | PRG-14 | Low | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done in [S06](../../../archived/2026-12-26-01-cleanup-05-layers-hold/sessions/S06-plan.md) |
| Small command-line problems, such as options accepted as free text | PRG-15 | Low | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |
| Command-line options are copied into the configuration by hand, so some get lost | PRG-16 | Low | [layers-hold](../../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Done |

## Vendor boundary ([report](08-vendor-boundary.md))

| What the review found | ID | Severity | Initiatives | State |
|---|---|---|---|---|
| A vendor's type is part of the domain, so every inner crate depends on that vendor | VEN-01 | High | [vendor-boundary](../../../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md) | Done |
| The data adapter uses the vendor's internal crates instead of its public one | VEN-02 | High | [vendor-boundary](../../../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md) | Done |
| Vendor names and default folders sit in the domain | VEN-03 | Medium | [vendor-boundary](../../../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md) | Done |
| The choice of data vendor shows in program types, and Python builds its own data readers | VEN-04 | Medium | [vendor-boundary](../../../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md) | Done |
| One crate holds every vendor adapter, so none can be dropped | VEN-05 | Medium | [vendor-boundary](../../../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md) | Done |
| No check stops an inner crate from depending on a vendor | VEN-06 | Medium | [vendor-boundary](../../../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md) | Done |
| A test copies the vendor's folder layout by hand | VEN-07 | Low | [vendor-boundary](../../../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md) | Done |
