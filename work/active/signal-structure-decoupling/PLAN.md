# Plan: Signal × Payoff Structure Decoupling (3 Rounds)

- **Implements Spec:** [`SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md`](../../specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md)
- **Status Tracker:** [`STATUS.md`](STATUS.md)

## Execution Sequence

1. **Step 0 — Environment & Docs:** Restore sibling symlinks (`finq-rs`, `trading_project`), confirm baseline `check.sh fast` and `demo_smoke`, create spec and initiative hub.
2. **Round 1 ([S01](sessions/S01-domain-and-strategy-decoupling.md)):** `pro-refactor-dev` implements `cs-domain` and `cs-strategy` decoupling + unit tests → `pro-code-reviewer` audits diff & math → `pro-refactor-dev` applies fixes and verifies.
3. **Round 2 ([S02](sessions/S02-pricing-position-and-matrix-runner.md)):** `pro-refactor-dev` implements `cs-pricing`, `cs-position`, and `cs-backtest` matrix runner + put-call parity test → `pro-code-reviewer` audits diff & signs/accounting → `pro-refactor-dev` applies fixes and verifies.
4. **Round 3 ([S03](sessions/S03-cli-dataframe-export-and-hypothesis-diagnostics.md)):** `pro-refactor-dev` implements `cs-cli` `cs matrix` + Polars Parquet writer, `notebooks/hypothesis_lib.py`, and `notebooks/11_organic_hypothesis_explorer.py`, runs Q3 2025 pre- and cross-earnings matrices + explorer script → `pro-code-reviewer` performs full-diff review → `pro-refactor-dev` applies fixes and runs `scripts/check.sh full` & `guard`.
