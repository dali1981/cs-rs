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

---

## Current Index

### Programs

- [PROGRAM-review-remediation.md](specs/PROGRAM-review-remediation.md): the **2026-12-26 Review Remediation Program** (Report 08 + Initiatives `#1`–`#7` covering all findings of [`review/2026-12-26/`](review/2026-12-26/00-INDEX.md)). Initiatives belonging to this program are tagged **`Review Program #N`** in the tables below.

### Reviews (`work/review/`)

- [`2026-12-26/00-INDEX.md`](review/2026-12-26/00-INDEX.md): full codebase review (reports `01`–`08`, commit `3486ffb`).
- [`2026-12-27/pricing-data-calibration-decoupling.md`](review/2026-12-27/pricing-data-calibration-decoupling.md): **Provisional** findings & recommendations on decoupling quote/fill resolution, calibration/IV state, and model pricing (deferred until after `trustworthy-results`).

### Unimplemented Specs (`work/specs/`)

- [SPEC-vendor-boundary.md](specs/SPEC-vendor-boundary.md): vendor libraries only in adapter crates, finq only via `finq-sdk` (Implemented 2026-12-27, S01–S05 + `EarningsSourceConfig` follow-up).

| Spec                                                                                                           | HTML Companion                                                     | Status                                | Summary                                                                                                                                                                                                                                                                                      |
| -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [SPEC-axes-and-strategy-abstraction.md](specs/SPEC-axes-and-strategy-abstraction.md)                           | —                                                                  | Implemented (P6–P10)                  | Normative target architecture for pure Strategy axis, Position/Hedging/PnL decoupling, helper elimination, and Library vs. Program boundaries                                                                                                                                                |
| [SPEC-live-paper-trading-and-historical-replay.md](specs/SPEC-live-paper-trading-and-historical-replay.md)     | —                                                                  | Draft                                 | File-based parquet data source (any provider, no finq/IB), daily `cs paper` loop, `cs replay --as-of DATE` historical replay with point-in-time earnings, shared decision journal. Research: [live-paper-trading-and-replay-research.md](research/live-paper-trading-and-replay-research.md) |
| [SPEC-backtest-pricing-selection-and-attribution.md](specs/SPEC-backtest-pricing-selection-and-attribution.md) | [HTML](specs/SPEC-backtest-pricing-selection-and-attribution.html) | Active in `work/active/` (Groups A–D) | Provenance-decoupled P&L, single-place contract selection horizon (`min_exit_dte`), opt-in condition-tagged pricing (missing quotes & deep-ITM outside core IV surface), mechanical daily P&L attribution, and `09:30 ET` clock IT fix (Group E & §7 deferred)                               |
| [SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md](specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md) | — | Active in `work/active/` (`S01`–`S03`) | Decouple structure-blind signals (`SignalSpec`) from payoff vehicles (`VehicleSpec`), add `VerticalSpread`/`StandardButterfly` & relative wings, shared-snapshot `cs matrix` Parquet DataFrame export, and organic hypothesis explorer (`# %%`) |
| [SPEC-pure-signal-risk-targeting-and-capital-allocation.md](specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md) | — | Active in `work/active/` (`S01`–`S04` Done, `S05` Planned) | Separate allocation-free pure signal evaluation (100× min-lot unit returns, cluster-adjusted Sharpe/PSR/DSR, daily MTM, cost-stress frontier), causal target-risk discrete lot sizing & risk-response curves, and standard multi-strategy capital allocation (`EW`/`IVP`/`ERC`/`MV`/`CVaR`) |
| [SPEC-hypothesis-mechanism-first-validation.md](specs/SPEC-hypothesis-mechanism-first-validation.md) | — | Active in `work/active/` (`S01`–`S02`) | Plain-English hypothesis-first validation (H1–H6) via `cs_rust` PyO3 FFI: test each underlying market mechanism distribution (`ΔIV`, `\|move\|/implied`, signed drift) side-by-side with instrument win/loss return distributions (`mean_win`, `mean_loss`, `payoff_ratio`) and conditional Greek attribution |
| [SPEC-trustworthy-results.md](specs/SPEC-trustworthy-results.md) | — | Implemented (incl. R6 follow-up) | No silent substitute IV/Greeks/prices, explicit `None`/errors, one expiry rule per event, accepted options take effect or reject, uniform adapter time rules, loud read failures, consistent return on capital |
| [SPEC-believable-gates.md](specs/SPEC-believable-gates.md) | — | Active in `work/active/` (`S01`–`S03`) | Fail-closed local gates, 14-crate dependency allow-list, directory `.gitignore`, zero `.ipynb`, additive features, hermetic demo, pinned sibling repos with committed lockfiles, single-entrypoint CI |
| [SPEC-one-execution-path.md](specs/SPEC-one-execution-path.md) | — | Implemented (`S01`–`S04`) | Single trade engine (`StructuredTrade` + `CompositePricer` + main runner), campaign and legacy stack retirement, 4-strike `Condor`/`IronCondor` on `StructureKind` with localized geometry, single `BacktestConfig` boundary |
| [SPEC-one-definition.md](specs/SPEC-one-definition.md) | — | Implemented (`S01`–`S06`) | One structure table, one capital rule per structure, one pricing constant set, one surface builder and interpolation rule, one owner for entry rules |
| [SPEC-layers-hold.md](specs/SPEC-layers-hold.md) | — | Active in `work/active/` (`S01`–`S06`) | Programs only parse and print: clean domain ports, library artifact I/O (`schema_version`), typed investment errors, reporting summaries & policy in library, unified `cs-app` run facade, aligned Python bindings, 3 library examples |

### Staged Input (`work/input/`)

| Initiative | Program | Spec | Plan | Status |
|---|---|---|---|---|
| [06-nothing-stale](input/06-nothing-stale/README.md) | [Review Program #6](specs/PROGRAM-review-remediation.md) | _After #5_ | _After #5_ | Staged (queued after #5; 14 findings + 3 handoffs) |
| [07-sizing-and-allocation-architecture](input/07-sizing-and-allocation-architecture/README.md) | [Review Program #7](specs/PROGRAM-review-remediation.md) | _After #6 / boundary decision_ | _After #6_ | Staged (queued after #6; `APP-17` single capital ledger) |

Review of earlier closed initiative: [2026-12-27, trustworthy-results](input/REVIEW-2026-12-27-trustworthy-results.md).

### Active (`work/active/`)

| Initiative | Program | Spec | Plan | Sessions | Status |
|---|---|---|---|---|---|
| [layers-hold](active/layers-hold/README.md) | [Review Program #5](specs/PROGRAM-review-remediation.md) | [SPEC-layers-hold.md](specs/SPEC-layers-hold.md) | [PLAN.md](active/layers-hold/PLAN.md) | `S01`–`S06` | Active (`S01` planning) |
| [believable-gates](active/believable-gates/README.md) | [Review Program #2](specs/PROGRAM-review-remediation.md) | [SPEC-believable-gates.md](specs/SPEC-believable-gates.md) | [PLAN.md](active/believable-gates/PLAN.md) | `S01`–`S03` | Validated 2026-12-27 (live CI secret pending); [known gaps](review/2026-12-27/believable-gates-and-read-failures-known-gaps.md) |
| [backtest-pricing-selection-and-pnl-attribution](active/backtest-pricing-selection-and-pnl-attribution/README.md) | — | [SPEC-backtest-pricing-selection-and-attribution.md](specs/SPEC-backtest-pricing-selection-and-attribution.md) | [PLAN.md](active/backtest-pricing-selection-and-pnl-attribution/PLAN.md) | Groups A–D (`S01`–`S04`) | In Progress |
| [signal-structure-decoupling](active/signal-structure-decoupling/README.md) | — | [SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md](specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md) | [PLAN.md](active/signal-structure-decoupling/PLAN.md) | Rounds 1–3 (`S01`–`S03`) | Done (`b48e653`) |
| [pure-signal-risk-allocation](active/pure-signal-risk-allocation/README.md) | — | [SPEC-pure-signal-risk-targeting-and-capital-allocation.md](specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md) | [PLAN.md](active/pure-signal-risk-allocation/PLAN.md) | Rounds 1–4 (`S01`–`S04` Done) + `S05` Planned | S01–S04 Done (`S05` Planned) |
| [hypothesis-mechanism-first-validation](active/hypothesis-mechanism-first-validation/README.md) | — | [SPEC-hypothesis-mechanism-first-validation.md](specs/SPEC-hypothesis-mechanism-first-validation.md) | [PLAN.md](active/hypothesis-mechanism-first-validation/PLAN.md) | Rounds 1–2 (`S01`–`S02` Done) | Done |

### Blocked (`work/blocked/`)

_(none)_

### Archived (`work/archived/`)

| Initiative | Program | HTML Plan | Spec | Phases | Status |
|---|---|---|---|---|---|
| [axes-and-strategy-refactor](archived/axes-and-strategy-refactor/README.md) | — | [index.html](archived/axes-and-strategy-refactor/index.html) | [SPEC-axes-and-strategy-abstraction.md](specs/SPEC-axes-and-strategy-abstraction.md) | P6–P10 (5 sessions) | Completed & Archived |
| [vendor-boundary](archived/vendor-boundary/README.md) | [Review Program (Report 08)](specs/PROGRAM-review-remediation.md) | — | [SPEC-vendor-boundary.md](specs/SPEC-vendor-boundary.md) | S01–S05 | Completed & Archived (merge pending) |
| [trustworthy-results](archived/trustworthy-results/README.md) | [Review Program #1](specs/PROGRAM-review-remediation.md) | — | [SPEC-trustworthy-results.md](specs/SPEC-trustworthy-results.md) | S01–S06 | Completed & Archived (merge pending) |
| [read-failures-stay-loud](archived/read-failures-stay-loud/README.md) | [Review Program #1b](specs/PROGRAM-review-remediation.md) | — | [SPEC-trustworthy-results.md](specs/SPEC-trustworthy-results.md) (R6) | S01 | Completed & Archived (merge pending) |
| [one-execution-path](archived/one-execution-path/README.md) | [Review Program #3](specs/PROGRAM-review-remediation.md) | — | [SPEC-one-execution-path.md](specs/SPEC-one-execution-path.md) | S01–S04 | Completed & Archived (merge pending) |
| [one-definition](archived/one-definition/README.md) | [Review Program #4](specs/PROGRAM-review-remediation.md) | — | [SPEC-one-definition.md](specs/SPEC-one-definition.md) | S01–S06 | Completed & Archived (merge pending) |
