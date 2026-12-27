# SOLID and clean design: scorecard and roadmap

> **Review author (model): claude-sonnet-5-6 (Anthropic), via Hermes Agent** · 2026-12-26 · commit 3486ffb · full-codebase review

## Verdict

The crate split is good: acyclic, enforced by scripts, with a domain crate, ports and injected adapters on the main path. The design is let down by **migrations that stopped halfway**: the new path was built and the old one stayed. The two now disagree on units and rules, so this is a correctness problem as well as a tidiness one.

| Old | New | Findings |
|---|---|---|
| Per-structure settlement impls (10) | Generic structured settlement | STR-05, STR-10 |
| Per-structure result records (9) | `StructuredTradeResult` | DOM-03 |
| `TradeSimulator` (campaign) | Backtest runner | APP-01, PRC-05 |
| Older surface and pricer code | `CompositePricer` | PRC-08, 09, 10 |
| Ledger in `risk_target.rs` | Ledger in `portfolio_allocator.rs` (parallel, not a replacement) | APP-17 |

## Scorecard

Grades are judgement, A (good) to D (poor).

| Principle | Grade | Holds up | Breaks down |
|---|---|---|---|
| **Single responsibility** | C− | Crate-level roles are clear | God files: `portfolio_allocator.rs` (2.3k lines), `risk_target.rs` (1.9k), `entities.rs` and `vehicle.rs` (1.75k); `SpreadPricer` (PRC-11); DOM-08, APP-18 |
| **Open/closed** | C− | Vehicle and signal types; delta providers | A new structure touches about 8–12 files and most omissions fail silently (STR-06); closed `HedgingEngine` switch (STR-08) |
| **Liskov** | C | Repository adapters are swappable by type | Not by behaviour: demo time rules differ (APP-07); legacy pricers break the trait contract (PRC-10) |
| **Interface segregation** | C+ | Separate repository ports | Wide or misplaced traits (DOM-07); partial trait coverage across results (DOM-03) |
| **Dependency inversion** | C− | Ports in the domain, adapters injected | Eight crates depend on the vendor crate `finq-core`, and the adapter bypasses `finq-sdk` ([08](08-vendor-boundary.md)); duplicated composition roots (APP-14); CLI owns artifact I/O (PRG-01). *(2026-12-27: `VEN-01`–`VEN-07`, `LAY-11`, and the `VEN-03` oversight on `EarningsProvider`/`EarningsSourceConfig` are resolved; `cs-app` unifies composition (`APP-14` largely done); `PRG-01` remains open.)* |
| **DRY** | D+ | | The table above |
| **Fail loudly** | D+ | Drop reasons are explicit on the main path | Errors become "not found", defaults or zeros (APP-08, APP-11, DOM-16, PRC-03, PRC-04, STR-01). *(2026-12-27: `APP-08` is resolved for `cs-data-finq` via `finq-sdk`, still open for `cs-data-ib`.)* |

## Choices: library, program, example, use case

| Kind | Today | Recommendation |
|---|---|---|
| Libraries | Core and axis crates are sensible | Add one facade for "assemble and run", used by CLI and Python (PRG-02) |
| Program | `cs-cli` also holds schemas, presets and reporting maths | Keep parsing and printing only (PRG-01, 08, 09) |
| Examples | Almost no library examples | Add 3: price a structure, run a demo backtest, run matrix → evaluate (PRG-14) |
| Debug binaries | Ad hoc probes, two do not compile | Delete, or turn into tests (PRG-06) |
| Notebooks | Re-implement engine logic | Consume exported artifacts through the library (PRG-11) |
| Use cases | `BacktestUseCase` is the good one | Fold campaign into it; give investment use cases typed inputs and errors (APP-01, APP-19) |

## Roadmap

```mermaid
flowchart LR
  P0["0. Make results trustworthy"] --> P1["1. Build from a clean clone"]
  P1 --> P2["2. One path for each job"]
  P2 --> P3["3. Boundaries and facade"]
  P3 --> P4["4. Split god files, tidy"]
```

### 0. Make results trustworthy
Write a failing test for each, then fix. These were found by reading code.

| Finding | Problem |
|---|---|
| PRC-01 | A positive put-delta target never selects a strike (code re-checked by the lead) |
| PRC-03, PRC-04 | Silent opposite-type IV; Greeks from an estimated volatility |
| STR-01 | Gamma-triggered hedging never trades with five of six delta modes |
| STR-02 | Matrix vehicles can sit on different expiries |
| STR-04 | `entry_iv` / `entry_hv` attribution cannot succeed (re-checked: `set_entry_vol` has no caller) |
| DOM-01 | Campaign calendar ignores the planned exit date (hard-coded DTE, re-checked) |
| DOM-02 | Three capital rules, so returns are not comparable |
| APP-07, APP-12 | Demo time rules differ; HV lookback counts calendar days |
| PRG-04 | Python Greeks are `None` |

Until these are settled, treat gamma-hedged, entry-vol-attributed and campaign results with caution. Check `cs matrix` cross-vehicle comparisons for matching expiries.

### 1. Build from a clean clone
LAY-01 (self-contained demo), LAY-05 (green CI), LAY-06 (warning gate that fails on build errors), LAY-14 and LAY-02 (`.gitignore`, commit `Cargo.lock`).

### 2. One path for each job
Campaign onto the main runner (APP-01), delete legacy settlement and result types (STR-05, DOM-03), one surface builder and interpolator (PRC-08, 09), one capital ledger (APP-17). This is the largest block of work. Pin current outputs with golden tests first.

### 3. Boundaries and facade
Vendors only at the edge: `CallPut` instead of `finq_core::OptionType`, a dependency gate, then `finq-sdk` and adapter crates (VEN-01 to 06), artifact schema out of the CLI (PRG-01), library facade (PRG-02), one config layering for every subcommand (PRG-07).

*Current state (2026-12-27):* `VEN-01`–`VEN-07` are **done** (including the `VEN-03` follow-up moving `EarningsProvider`/`EarningsSourceConfig` alongside `DataSourceConfig` into `cs-app`), `LAY-11` is **done**, `LAY-12` and `DOM-11` are partially done (source configs moved & guarded; `RepositoryError` & `testing` remain), `APP-08` is done for `cs-data-finq` (`cs-data-ib` open), and `APP-14`/`PRG-02` have the shared `cs-app` root. Remaining in Phase 3: `PRG-01`, rest of `PRG-02`, and `PRG-07`.

### 4. Tidy
Split god files (DOM-08, APP-18), remove dead code after a compiler check (PRC-14, DOM-12, APP-03), fix docs that point to missing files (PRG-03, LAY-16).

## What to keep
- Acyclic crate graph with automated direction and API-purity checks.
- Signal × vehicle design and the structure-blind matrix path.
- `backtest` and `matrix` on one engine with explicit drop reasons.
- `cs-analytics` free of I/O.
- Demo golden test, ADRs, and `CONSTRAINTS.md`.
