# PROGRAM: triage hardening, surgical bug fixes, and dead-code cleanup

- **Status:** Done (all 3 initiatives merged to `main` via PRs #24, #25, #26 and archived in `work/archived/`)
- **Source:** [`work/review/2026-12-29/01-triage-hardening-and-fixes/`](../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md) ([`REVIEW-POINTS.md`](../review/2026-12-29/01-triage-hardening-and-fixes/REVIEW-POINTS.md))
- **Date:** 2026-12-29
- **Sequencing:** Runs as a focused pass **before** Initiative 7 ([sizing-and-allocation-architecture](../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/README.md)) and Initiative 8 ([python-research-backtest-api.md](../review/2026-12-29/python-research-backtest-api.md)).

One initiative per property that must hold afterwards. Every finding in the triage review (`TRG-01`–`TRG-13`) is assigned to one initiative.

| # | Initiative | True afterwards | Findings | Depends on | State |
|---|---|---|---|---|---|
| 1 | [margin-and-pnl-correctness](../archived/2026-12-29-01-triage-hardening-and-fixes-01-margin-and-pnl-correctness/README.md) | Multi-contract iron-butterfly margin, BPR exit-spot conversion, and summary P&L metrics cannot silently miscalculate or mix option-only and hedge-included semantics | `TRG-01`, `TRG-02`, `TRG-03` | None | Done & archived (`work/archived/`, merged via PR #24) |
| 2 | [dead-code-and-cli-cleanup](../archived/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/README.md) | No unused hedging/runner/result helpers, duplicate discarded IV computation, or stale CLI help copy remain | `TRG-10`, `TRG-11`, `TRG-12`, `TRG-13` | #1 | Done & archived (`work/archived/`, merged via PR #25) |
| 3 | [hardened-gates-and-clean-design-checks](../archived/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/README.md) | Local and CI quality gates fail closed, isolate demo/test environments, anchor `.gitignore`, lower `PROD_MAX`, and machine-enforce the first four `clean-design` checks | `TRG-04`, `TRG-05`, `TRG-06`, `TRG-07`, `TRG-08`, `TRG-09` | #2 | Done & archived (`work/archived/`, merged via PR #26) |

## Why in this order

1. **Silent wrong results first (#1):** `TRG-01`–`TRG-03` affect margin and P&L correctness and may move reference numbers, so they land cleanly on their own before any structural or gate work.
2. **Dead code before new baselines (#2):** Removing unused `BacktestResult` helpers (`TRG-11`, sharing `results.rs` with #1) and unused runner/hedging paths (`TRG-10`, `TRG-12`) ensures #3 measures `.unwrap()`, `unwrap_or(0.0)`, `Result<_, String>`, and `cargo machete` against live code only.
3. **Hardened gates and machine checks last (#3):** Locks in the cleaned baseline with fail-closed local/CI guards and automated `clean-design` enforcement before larger architectural work in Initiatives 7 and 8.
