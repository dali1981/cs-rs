# S05: notebooks cleanup and root clutter consolidation

- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R5)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-nothing-stale.md`](../audits/AUDIT-nothing-stale.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `PRG-11` (`D5 = A`), `LAY-15`
- **State:** Done
- **Depends on:** [S01](S01-dead-code-deps-and-stubs.md)–[S04](S04-engine-split-parallel-and-hedging-ports.md)

> [!CAUTION]
> **OWNER GATE — BEWARE / GET-BACK-TO-ME REGION (`D5`, Owner 2026-12-29):**
> Follow the **degree of abstraction** in Python notebooks **very closely**.
>
> - **Do NOT** collapse notebooks into opaque Rust analytics objects followed by `.plot.whatever()` calls where a reader cannot understand what is happening unless they read the Rust code. That destroys the usefulness and research value of a Python notebook.
> - **Keep the Rust-to-Python API granular** (exposing reusable building blocks, primitives, and intermediate tables without exposing Rust internal implementation details) so a researcher can inspect, slice, and experiment freely in Python.
> - **Mandatory Owner Check-In during `plan S05`:** Before proposing any notebook deletion, helper removal, or Rust/Python boundary shift, present a per-notebook table showing what stays explicit/editable in Python vs. what is delegated to Rust/artifacts, and get explicit owner approval on every item.

## Goal

Clean up duplicated engine logic and unversioned-input scripts in `notebooks/` while preserving granular, inspectable Python research workflows (per the Owner Gate above), and consolidate stray root planning/config folders.

## Scope

- **`PRG-11` (`D5 = A`):**
  - Inventory every `.py` notebook and helper library under `notebooks/` (`strategy_pattern_lib.py`, `hypothesis_mechanism/hypothesis_mechanism_lib.py`, `audit_lib.py`, `hypothesis_lib.py`, `portfolio_lib.py`, `13_small_account_1k_pre_earnings_study.py`, etc.).
  - Separate true engine duplication / unversioned-file coupling (which should be removed or pointed at versioned/library outputs) from exploratory Python analysis & visualization code (which must stay transparent and granular in Python).
  - Archive or delete obsolete exploratory scripts only with explicit owner approval in `S05-plan.md`.
- **`LAY-15` (root clutter):**
  - Audit and consolidate stray root folders/files (`tasks/baseline.md`, `plans/`, `research/`, `skills/`, `examples/configs/README.md`) into their proper homes (or delete empty/superseded ones) with zero broken links.

## Out of Scope

- Changing Rust library core pricing/simulation math (S01–S04).
- Updating main repository docs (`README.md`, `CONSTRAINTS.md`, `docs/`) except any direct link repair needed for moved root files (full docs sync is S06).

## How It Is Checked

- Explicit owner sign-off in `S05-plan.md` on the per-notebook Rust-vs-Python granularity table.
- `python3 -m py_compile` passes on every remaining `.py` file under `notebooks/`.
- Zero `.ipynb` files (`scripts/check_arch.sh`), zero broken relative links across `work/` and `notebooks/`.
- Full gate: `scripts/check.sh full`.
