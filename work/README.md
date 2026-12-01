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
└── archived/        # Completed or superseded initiatives (kept for traceability)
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

### Unimplemented Specs (`work/specs/`)

| Spec                                                                                                           | HTML Companion                                                     | Status                                | Summary                                                                                                                                                                                                                                                        |
| -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [SPEC-axes-and-strategy-abstraction.md](specs/SPEC-axes-and-strategy-abstraction.md)                           | —                                                                  | Implemented (P6–P10)                  | Normative target architecture for pure Strategy axis, Position/Hedging/PnL decoupling, helper elimination, and Library vs. Program boundaries                                                                                                                  |
| [SPEC-backtest-pricing-selection-and-attribution.md](specs/SPEC-backtest-pricing-selection-and-attribution.md) | [HTML](specs/SPEC-backtest-pricing-selection-and-attribution.html) | Active in `work/active/` (Groups A–D) | Provenance-decoupled P&L, single-place contract selection horizon (`min_exit_dte`), opt-in condition-tagged pricing (missing quotes & deep-ITM outside core IV surface), mechanical daily P&L attribution, and `09:30 ET` clock IT fix (Group E & §7 deferred) |

### Staged Input (`work/input/`)

_(none)_

### Active (`work/active/`)

| Initiative                                                                                                        | Spec                                                                                                           | Plan                                                                     | Sessions                 | Status      |
| ----------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ | ------------------------ | ----------- |
| [backtest-pricing-selection-and-pnl-attribution](active/backtest-pricing-selection-and-pnl-attribution/README.md) | [SPEC-backtest-pricing-selection-and-attribution.md](specs/SPEC-backtest-pricing-selection-and-attribution.md) | [PLAN.md](active/backtest-pricing-selection-and-pnl-attribution/PLAN.md) | Groups A–D (`S01`–`S04`) | In Progress |

### Blocked (`work/blocked/`)

_(none)_

### Archived (`work/archived/`)

| Initiative                                                                  | HTML Plan                                                    | Spec                                                                                 | Phases              | Status               |
| --------------------------------------------------------------------------- | ------------------------------------------------------------ | ------------------------------------------------------------------------------------ | ------------------- | -------------------- |
| [axes-and-strategy-refactor](archived/axes-and-strategy-refactor/README.md) | [index.html](archived/axes-and-strategy-refactor/index.html) | [SPEC-axes-and-strategy-abstraction.md](specs/SPEC-axes-and-strategy-abstraction.md) | P6–P10 (5 sessions) | Completed & Archived |
