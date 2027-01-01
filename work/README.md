# `work/` — Project Work & Initiative Hub

This directory holds **work in progress, unimplemented design specs, audits, plans, and actionable task decompositions**—kept strictly separate from [`docs/`](../docs/), which documents the repository and library as built.

## Directory Taxonomy & Lifecycle

```text
work/
├── README.md        # This guide + active initiative index
├── specs/           # Unimplemented or normative design documents (not yet scheduled work)
├── input/           # Triaged, actionable plans ready to be approved and started
├── active/          # Currently in-flight initiatives (branch open, sessions executing)
├── blocked/         # Paused initiatives waiting on a decision, data, or external dependency
├── archived/        # Completed or superseded initiatives (kept for traceability)
├── review/          # Reviews, and dated notes made while working
└── significant-results/  # Changes and bugs that moved results, one file each
```

### State Transitions

```text
specs/ (unimplemented idea / normative target design)
   │
   ▼  decomposed into audit + actionable plan + sessions
input/ (ready to review & approve)
   │
   ▼  approved and branch started
active/ ◄────────► blocked/ (waiting on decision / external dep)
   │
   ▼  merged & verified against CONSTRAINTS.md
archived/
```

### Initiative Folder Structure

Every initiative inside `input/`, `active/`, `blocked/`, or `archived/` follows a strict three-layer separation:

```text
<initiative-slug>/
├── README.md        # Scope, links to normative SPEC, audit, plan, and sessions
├── STATUS.md        # Phase/session status tracker & verification gates
├── PLAN.md          # End-to-end actionable execution plan
├── audits/          # Point-in-time diagnostic findings & file-level evidence
└── sessions/        # Executable task cards (each declares `Implements Spec: ...`)
```

- **Normative specs** live in `work/specs/` until implemented (and remain referenced as the target contract).
- **Repository documentation** (`docs/adr/`, `docs/architecture/`, `CONSTRAINTS.md`) is only updated when code actually lands—never polluted with speculative drafts or in-flight task checklists.

### Names

| What | Folder | Example |
|---|---|---|
| Review | `review/<date>/<NN>-<name>/` | `review/2026-03-14/01-cleanup/` |
| Initiative from a review | `<review date>-<NN>-<review name>-<step>-<name>` | `active/2026-03-14-01-cleanup-05-stable-api/` |
| Initiative of a feature that takes several | `<start date>-<NN>-<feature>-<step>-<name>` | `active/2026-03-02-01-search-02-ranking/` |
| Initiative on its own | `<start date>-<NN>-<name>` | `active/2026-03-02-02-export-format/` |

- **`<NN>` is one count per date**, shared by reviews, features and initiatives on their
  own, in the order they started. No two of them share a date and a number. If two
  branches took the same one, the second to merge takes the next number.
- **`<step>` is the order inside the review or feature.** Work discovered while doing step
  `01` is a follow-up, `01b`, if it belongs to the same review or feature. Otherwise it is
  an initiative on its own.
- **Every number has two digits:** months, days, `<NN>`, `<step>` and sessions (`S05-plan.md`).
- **`<name>` is a few plain words** that say what the work achieves, never a code.
- **A branch is named after `<name>`:** `refactor/stable-api`.

### Links and records

- **An initiative's `README.md` says where it came from** directly under its title:
  `**Where it came from:**`, then words and a link to the review, feature, plan or
  initiative that led to it.
- **A review has `REVIEW-POINTS.md`** beside its reports. Every point has a row: what it
  is, in words with a link to the report; the initiatives that handle it, one or several,
  or `None` and why; and its state.
- **Refer to things in words, with a link.** Never use a code or a finding ID alone.
- **`work/README.md` lists every initiative**, grouped by where it came from, in order,
  with its origin, its state and what is left.
- **When an initiative changes state**, move its folder, repair the links to it, and
  update that list and the review's `REVIEW-POINTS.md`, all in the same change.

---

## Initiatives

Grouped by where they came from, in order.

### Cleanup, from the codebase review of 2026-12-26

[What the review found, and which initiative handles it](review/2026-12-26/01-cleanup/REVIEW-POINTS.md) ·
[why they are in this order](specs/PROGRAM-review-remediation.md)

| Initiative | Where it came from | State | What is left |
|---|---|---|---|
| [vendor-boundary](archived/2026-12-26-01-cleanup-00-vendor-boundary/README.md) | The [codebase review of 2026-12-26](review/2026-12-26/01-cleanup/00-INDEX.md), vendor report | Done | Nothing |
| [trustworthy-results](archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md) | Same review | Done | Nothing |
| [read-failures-stay-loud](archived/2026-12-26-01-cleanup-01b-read-failures-stay-loud/README.md) | Follow-up to trustworthy-results | Done | Nothing |
| [believable-gates](archived/2026-12-26-01-cleanup-02-believable-gates/README.md) | Same review | Archived (sessions done) | One live run of the online checks |
| [one-execution-path](archived/2026-12-26-01-cleanup-03-one-execution-path/README.md) | Same review | Done | Nothing |
| [one-definition](archived/2026-12-26-01-cleanup-04-one-definition/README.md) | Same review | Done | Nothing |
| [layers-hold](archived/2026-12-26-01-cleanup-05-layers-hold/README.md) | Same review | Done | Nothing of the initiative; three review points were done in part and stay open |
| [nothing-stale](archived/2026-12-26-01-cleanup-06-nothing-stale/README.md) | Same review | Done | Nothing of the initiative; some review points it shares stay open |
| [sizing-and-allocation-architecture](archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/README.md) | Same review; split from one-execution-path | Done, in `work/archived/` | Nothing |

Placing vendor-boundary first is inferred: the program only says that the vendor report became it.

### Triage hardening and fixes, from the triage review of 2026-12-29

[What the review found, and which initiative handles it](review/2026-12-29/01-triage-hardening-and-fixes/REVIEW-POINTS.md) ·
[why they are in this order](specs/PROGRAM-triage-hardening-and-fixes.md)

| Initiative | Where it came from | State | What is left |
|---|---|---|---|
| [margin-and-pnl-correctness](archived/2026-12-29-01-triage-hardening-and-fixes-01-margin-and-pnl-correctness/README.md) | The [triage review of 2026-12-29](review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md) | Done (merged via PR #24, archived) | Nothing |
| [dead-code-and-cli-cleanup](archived/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/README.md) | Same review | Done | Nothing |
| [hardened-gates-and-clean-design-checks](archived/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/README.md) | Same review | Done (merged via PR #26, archived) | Nothing |

### Pricing, calibration, and data decoupling, from the note of 2026-12-27

[Source note](review/2026-12-27/pricing-data-calibration-decoupling.md) ·
[why they are in this order](specs/PROGRAM-pricing-decoupling.md)

| Initiative | Where it came from | State | What is left |
|---|---|---|---|
| [unified-vol-surface-and-models](input/2026-12-31-02-pricing-decoupling-01-unified-vol-surface-and-models/README.md) | The [pricing, calibration, and data decoupling note of 2026-12-27](review/2026-12-27/pricing-data-calibration-decoupling.md) | Input (awaiting review) | Owner review, normative spec, `to-sessions`, and execution |
| [pricing-market-data-and-service-decoupling](input/2026-12-31-02-pricing-decoupling-02-pricing-market-data-and-service-decoupling/README.md) | Same note | Input (awaiting review) | Depends on `unified-vol-surface-and-models`; normative spec, `to-sessions`, and execution |
| [vol-math-and-config-correctness](input/2026-12-31-02-pricing-decoupling-03-vol-math-and-config-correctness/README.md) | Same note | Input (awaiting review) | Depends on `pricing-market-data-and-service-decoupling`; `to-sessions` and execution |

### Signals, feature work started on 2026-12-23

This grouping is inferred: no document calls it a program. The second initiative names the first as its
prerequisite, and the third names both.

| Initiative | Where it came from | State | What is left |
|---|---|---|---|
| [signal-structure-decoupling](archived/2026-12-23-01-signals-01-signal-structure-decoupling/README.md) | Feature: [separating signals from option structures](specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md) | Done | Nothing |
| [pure-signal-risk-allocation](archived/2026-12-23-01-signals-02-pure-signal-risk-allocation/README.md) | Feature: [signal evaluation, sizing and allocation](specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md) | Archived (four sessions done) | The rest moved to [short-volatility-result-check](input/2027-01-01-01-short-volatility-result-check/README.md) |
| [hypothesis-mechanism-first-validation](archived/2026-12-23-01-signals-03-hypothesis-mechanism-first-validation/README.md) | Feature: [testing each market idea before its trade](specs/SPEC-hypothesis-mechanism-first-validation.md) | Done | Nothing |

### Follow-up to the signals work

| Initiative | Where it came from | State | What is left |
|---|---|---|---|
| [short-volatility-result-check](input/2027-01-01-01-short-volatility-result-check/README.md) | The [market-idea scorecard](archived/2026-12-23-01-signals-03-hypothesis-mechanism-first-validation/audits/AUDIT-hypothesis-mechanism-scorecard.md) of 2026-12-23 and the unfinished follow-up of [signal allocation](archived/2026-12-23-01-signals-02-pure-signal-risk-allocation/README.md) | Input (awaiting review) | Everything except the first rerun |

### On their own

| Initiative | Where it came from | State | What is left |
|---|---|---|---|
| [axes-and-strategy-refactor](archived/2026-11-28-01-axes-and-strategy-refactor/README.md) | Plan: [separating strategy, position and pricing](specs/SPEC-axes-and-strategy-abstraction.md) | Done | Nothing |
| [backtest-pricing-selection-and-pnl-attribution](archived/2026-11-30-01-backtest-pricing-selection-and-pnl-attribution/README.md) | Feature: [pricing, contract selection and attribution](specs/SPEC-backtest-pricing-selection-and-attribution.md) | Done | Nothing; no code review of the last session is recorded |

---

## Other Documents

### Programs

- [PROGRAM-review-remediation.md](specs/PROGRAM-review-remediation.md): the **2026-12-26 Review Remediation Program** (Report 08 + Initiatives `#1`–`#7` covering all findings of [`review/2026-12-26/01-cleanup/`](review/2026-12-26/01-cleanup/00-INDEX.md)). Initiatives belonging to this program are tagged **`Review Program #N`** in the tables below.
- [PROGRAM-triage-hardening-and-fixes.md](specs/PROGRAM-triage-hardening-and-fixes.md): the **2026-12-29 Triage Hardening & Fixes Program** (Initiatives `#1`–`#3` covering `TRG-01`–`TRG-13` in [`review/2026-12-29/01-triage-hardening-and-fixes/`](review/2026-12-29/01-triage-hardening-and-fixes/REVIEW-POINTS.md), queued before Initiatives 7 and 8).
- [PROGRAM-pricing-decoupling.md](specs/PROGRAM-pricing-decoupling.md): the **2026-12-31 Pricing, Calibration, and Data Decoupling Program** (Initiatives `#1`–`#3` in `work/input/`, covering [`review/2026-12-27/pricing-data-calibration-decoupling.md`](review/2026-12-27/pricing-data-calibration-decoupling.md) in order: unified `cs-analytics` vol surface/models → `cs-pricing` market-data/service decoupling → vol math bounds and config-propagation correctness).

### Reviews (`work/review/`)

- [Codebase review of 2026-12-26](review/2026-12-26/01-cleanup/00-INDEX.md): full codebase review (reports `01`–`08`, commit `3486ffb`).
- [Triage hardening and fixes review of 2026-12-29](review/2026-12-29/01-triage-hardening-and-fixes/REVIEW-POINTS.md): triaged silent bugs, gate/CI hardening, and dead-code cleanup queued before Initiatives 7 and 8.
- [Triage silent bugs and hygiene review of 2026-12-31](review/2026-12-31/01-triage-silent-bugs-and-hygiene/REVIEW-POINTS.md): triaged silent sizing/slippage/spot/config bugs, summary formatting, `TRADING_DAYS_PER_YEAR` deduplication, and stale demo-repo test dates (`TRG2-01`–`TRG2-07`).
- [`2026-12-27/pricing-data-calibration-decoupling.md`](review/2026-12-27/pricing-data-calibration-decoupling.md): **Planned** in [`PROGRAM-pricing-decoupling.md`](specs/PROGRAM-pricing-decoupling.md) (3 initiatives in `work/input/`, awaiting owner review) — findings & recommendations on decoupling quote/fill resolution, calibration/IV state, and model pricing.
- [Closing review of trustworthy-results](review/2026-12-27/trustworthy-results-closing-review.md), 2026-12-27.

### Unimplemented Specs (`work/specs/`)

- [SPEC-vendor-boundary.md](specs/SPEC-vendor-boundary.md): vendor libraries only in adapter crates, finq only via `finq-sdk` (Implemented 2026-12-27, S01–S05 + `EarningsSourceConfig` follow-up).

| Spec                                                                                                           | HTML Companion                                                     | Status                                | Summary                                                                                                                                                                                                                                                                                      |
| -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [SPEC-axes-and-strategy-abstraction.md](specs/SPEC-axes-and-strategy-abstraction.md)                           | —                                                                  | Implemented (P6–P10)                  | Normative target architecture for pure Strategy axis, Position/Hedging/PnL decoupling, helper elimination, and Library vs. Program boundaries                                                                                                                                                |
| [SPEC-live-paper-trading-and-historical-replay.md](specs/SPEC-live-paper-trading-and-historical-replay.md)     | —                                                                  | Draft                                 | File-based parquet data source (any provider, no finq/IB), daily `cs paper` loop, `cs replay --as-of DATE` historical replay with point-in-time earnings, shared decision journal. Research: [live-paper-trading-and-replay-research.md](research/live-paper-trading-and-replay-research.md) |
| [SPEC-backtest-pricing-selection-and-attribution.md](specs/SPEC-backtest-pricing-selection-and-attribution.md) | [HTML](specs/SPEC-backtest-pricing-selection-and-attribution.html) | Implemented (Groups A–D; archived) | Provenance-decoupled P&L, single-place contract selection horizon (`min_exit_dte`), opt-in condition-tagged pricing (missing quotes & deep-ITM outside core IV surface), mechanical daily P&L attribution, and `09:30 ET` clock IT fix (Group E & §7 deferred)                               |
| [SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md](specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md) | — | Implemented; archived | Decouple structure-blind signals (`SignalSpec`) from payoff vehicles (`VehicleSpec`), add `VerticalSpread`/`StandardButterfly` & relative wings, shared-snapshot `cs matrix` Parquet DataFrame export, and organic hypothesis explorer (`# %%`) |
| [SPEC-pure-signal-risk-targeting-and-capital-allocation.md](specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md) | — | Implemented except the follow-up; archived | Separate allocation-free pure signal evaluation (100× min-lot unit returns, cluster-adjusted Sharpe/PSR/DSR, daily MTM, cost-stress frontier), causal target-risk discrete lot sizing & risk-response curves, and standard multi-strategy capital allocation (`EW`/`IVP`/`ERC`/`MV`/`CVaR`) |
| [SPEC-hypothesis-mechanism-first-validation.md](specs/SPEC-hypothesis-mechanism-first-validation.md) | — | Implemented; archived | Plain-English hypothesis-first validation (H1–H6) via `cs_rust` PyO3 FFI: test each underlying market mechanism distribution (`ΔIV`, `\|move\|/implied`, signed drift) side-by-side with instrument win/loss return distributions (`mean_win`, `mean_loss`, `payoff_ratio`) and conditional Greek attribution |
| [SPEC-trustworthy-results.md](specs/SPEC-trustworthy-results.md) | — | Implemented (incl. R6 follow-up) | No silent substitute IV/Greeks/prices, explicit `None`/errors, one expiry rule per event, accepted options take effect or reject, uniform adapter time rules, loud read failures, consistent return on capital |
| [SPEC-believable-gates.md](specs/SPEC-believable-gates.md) | — | Implemented (`S01`–`S03`; archived) | Fail-closed local gates, 14-crate dependency allow-list, directory `.gitignore`, zero `.ipynb`, additive features, hermetic demo, pinned sibling repos with committed lockfiles, single-entrypoint CI |
| [SPEC-one-execution-path.md](specs/SPEC-one-execution-path.md) | — | Implemented (`S01`–`S04`) | Single trade engine (`StructuredTrade` + `CompositePricer` + main runner), campaign and legacy stack retirement, 4-strike `Condor`/`IronCondor` on `StructureKind` with localized geometry, single `BacktestConfig` boundary |
| [SPEC-one-definition.md](specs/SPEC-one-definition.md) | — | Implemented (`S01`–`S06`) | One structure table, one capital rule per structure, one pricing constant set, one surface builder and interpolation rule, one owner for entry rules |
| [SPEC-layers-hold.md](specs/SPEC-layers-hold.md) | — | Implemented (`S01`–`S06`) | Programs only parse and print: clean domain ports, library artifact I/O (`schema_version`), typed investment errors, reporting summaries & policy in library, unified `cs-app` run facade, aligned Python bindings, 3 library examples |
| [SPEC-nothing-stale.md](specs/SPEC-nothing-stale.md) | — | Implemented; initiative archived | Remove dead code, unused deps, stub commands & vestigial abstractions; enforce `StructuredTrade` validation & `PerShare`/`PerContract` newtypes; split domain & engine god files; real `parallel` & decoupled hedging ports; granular Python notebooks & synced machine-checked docs |
| [SPEC-sizing-and-allocation-architecture.md](specs/SPEC-sizing-and-allocation-architecture.md) | — | Done (`S01`–`S05`), in `work/archived/` | Unified trading engine (backtest = historical feed, live = live feed) with one step-driven causal `Portfolio` shared across engine execution and offline sweeps; workspace-wide rename (`cs-portfolio-math`, `cs-domain::portfolio`, `cs-backtest::{portfolio,evaluation}`); god-file split & checked numeric conversions |
