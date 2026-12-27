# S03 — `cs-cli` Matrix, Polars Parquet Export & Organic Hypothesis Diagnostics

- **Implements Spec:** [`SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md`](../../../specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md) (§8, §9)
- **Status Tracker:** [`../STATUS.md`](../STATUS.md)
- **Status:** Done

## Scope
1. `cs-cli/src/args/matrix.rs`, `cs-cli/src/commands/matrix.rs`, `cs-cli/src/output/structured_df.rs` (tidy Parquet + JSON writer via Polars strictly in `cs-cli`).
2. `notebooks/hypothesis_lib.py` & `notebooks/11_organic_hypothesis_explorer.py` (`# %%` interactive script).
3. Run `cs matrix` on Q3 2025 pre-earnings & cross-earnings (`--min-exit-dte 1 --wing-pct 0.05 --attribution`, no IV-slope filter), then run `11_organic_hypothesis_explorer.py`.

## Verification
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check.sh full`
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check.sh guard`
- End-to-end `cs matrix` + `ipython notebooks/11_organic_hypothesis_explorer.py` exit `0`.
