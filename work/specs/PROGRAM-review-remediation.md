# PROGRAM: remediation of the 2026-12-26 codebase review

- **Status:** Proposed (awaiting owner validation)
- **Source:** [`work/review/2026-12-26/01-cleanup/`](../review/2026-12-26/01-cleanup/00-INDEX.md), reports 01–07, at `3486ffb`. Report 08 became [vendor-boundary](../archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md).
- **Author:** Mohamed-Ali Ben Hamouda · 2026-12-27

One initiative per property that must hold afterwards. Every finding in reports 01–06 has one home. The grouping was made mainly from finding titles; each initiative's audit confirms or moves its findings.

| # | Initiative | True afterwards | Findings | State |
|---|---|---|---|---|
| 1 | `trustworthy-results` | No silent substitutes; one set of rules | PRC-01–04, 06, 07 · STR-01, 02, 04, 10, 11 · APP-06–08, 11–13, 16, 20 · DOM-02, 05, 14, 16 · PRG-04 | [archived](../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md); R6 follow-up [archived](../archived/2026-12-26-01-cleanup-01b-read-failures-stay-loud/README.md) |
| 2 | `believable-gates` | Clean clone builds; CI passes | LAY-01–03, 05–09, 14, 17 · PRG-06, 10 | [archived](../archived/2026-12-26-01-cleanup-02-believable-gates/README.md) |
| 3 | `one-execution-path` | One trade engine (`StructuredTrade` + `CompositePricer` + main runner); campaign & legacy stacks retired; 4-strike `Condor`/`IronCondor` on `StructureKind`; single `BacktestConfig` boundary | APP-01–04 · STR-03, 05 · DOM-01, 03, 10, 15 · PRC-05, 10 (+ 2026-12-27: `F4`, campaign R6, S05/S06 legacy cleanup) | [archived](../archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) ([SPEC](SPEC-one-execution-path.md)) |
| 4 | `one-definition` | One definition per concept | PRC-08, 09, 11, 13 · STR-06–09 · DOM-04, 06, 07, 09 | [archived](../archived/2026-12-26-01-cleanup-04-one-definition/README.md) ([SPEC](SPEC-one-definition.md)) |
| 5 | `layers-hold` | Programs only parse and print | LAY-10, 12, 13 · DOM-07 (interface hygiene), DOM-11, 13 · PRG-01, 02, 07–09, 12–16 · APP-09, 10, 14, 19 · PRC-12 | [done](../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) ([SPEC](SPEC-layers-hold.md)) |
| 6 | `06-nothing-stale` | No dead code, god files, stale docs, or untyped money/unit boundaries | DOM-06 (newtypes + deferred fallbacks), DOM-08, 12 · APP-05, 15, 18 · PRC-14 · STR-12 · LAY-04, 15, 16 · PRG-03, 05, 11 | [done](../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) ([SPEC](SPEC-nothing-stale.md)) |
| 7 | `07-sizing-and-allocation-architecture` | Clear backtest vs. report boundary; one capital ledger (decide if equity/BPR sizing & multi-sleeve allocation belong inside the backtest engine or as one shared offline replay ledger) | APP-17 (related: APP-18, APP-19) | [active](../active/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/README.md) (branch `refactor/sizing-and-allocation-architecture`; `S01`–`S05` done; not yet merged) |

Already done: LAY-11. Partly done: APP-03 (2 of 3 deleted in `trustworthy-results` S06), APP-08, APP-14, DOM-11, LAY-12, DOM-06 (checked surface/model/strike conversions in `one-definition` S02; newtypes & remaining non-pricing fallbacks moved to #6 below).

### Deferred Items Handed Off to Initiative #5 (`layers-hold`)

Must be included when auditing and planning Initiative #5:
- **`DOM-07` interface hygiene (`OptionsDataRepository` wide port splitting and `TradeResult::apply_hedge_results` mutation cleanup)** — deferred from `one-definition` S05 (`D4 = A`, 2026-12-28; `TradeTiming` already deleted in S01 `e52f7a9`); full `file:line` catalog in [`work/review/2026-12-28/s05-deferred-dom07-interface-hygiene.md`](../review/2026-12-28/s05-deferred-dom07-interface-hygiene.md).

### Deferred Items Handed Off to Initiative #6 (`nothing-stale`)

Must be included when auditing and planning Initiative #6:
- **`DOM-06` money & unit newtypes (`PerShare`, `PerContract`, `Shares`, `Ratio`, `Symbol` across 7 crates)** + dead `OptionLeg::occ_ticker()`, `SpotPrice::to_f64()`, and remaining non-pricing `unwrap_or(0.0)` conversion sites — deferred from `one-definition` S02 (`D1 = A`, 2026-12-28); full `file:line` inventory in [`work/review/2026-12-28/s02-deferred-conversions-and-newtypes.md`](../review/2026-12-28/s02-deferred-conversions-and-newtypes.md).
- **`IronButterflyConfig`, `WingSelectionMode`, and `MultiLegStrikeSelection`** — deferred from `one-definition` S01 (`D-S01-3 = A`, 2026-12-28; see [`one-definition/STATUS.md`](../archived/2026-12-26-01-cleanup-04-one-definition/STATUS.md)).
- **`StructuredTrade::new` leg count, option right and expiry checks, and the two-put short straddle that still gets a capital figure** — observed in `one-definition` S04 (2026-12-28); see [`work/review/2026-12-28/s04-structured-trade-leg-validation-and-malformed-put-straddle.md`](../review/2026-12-28/s04-structured-trade-leg-validation-and-malformed-put-straddle.md).
- **The hedging engine requires both option ports (chain snapshots and day bars)**, so a snapshot-only source cannot run a backtest and `historical-iv` on IB fails mid-run — observed in `layers-hold` S01 (2026-12-28); see [`work/review/2026-12-28/s01-hedging-engine-needs-both-option-ports.md`](../review/2026-12-28/s01-hedging-engine-needs-both-option-ports.md).

### Queued After Initiative #7 (Roadmap / When)

- **Initiative 8 (Post-Program) — Granular Python Research & Backtest API (`cs-python`, `PRG-12` remainder):** Scheduled immediately after Initiative #7 (`07-sizing-and-allocation-architecture`) settles the core backtest-vs-sizing/allocation boundary. Exposes a granular Python API for specifying strategies/vehicles, running backtests/matrices directly from Python with tabular outputs, and shipping `.pyi` type stubs so notebooks do not depend on manual CLI Parquet handoffs. Recorded during `nothing-stale` S05 planning (2026-12-29); see [`work/review/2026-12-29/python-research-backtest-api.md`](../review/2026-12-29/python-research-backtest-api.md).

## How each initiative runs

1. A short spec with the rules that hold afterwards.
2. An audit of its findings against current code.
3. A test or gate per rule, failing first.
4. Sessions, review, archive.

Only the current initiative is planned in detail. New findings go to a later initiative unless they break the current one's rules.
