# Session S05 (P10): Lock Library vs. Program Boundaries, `cs-studies` I/O & Docs

- **Implements Spec:** [`SPEC-axes-and-strategy-abstraction.md`](../../../specs/SPEC-axes-and-strategy-abstraction.md) — §2 (Invariants 5, 7), §8, §9
- **Addresses Audit Defects:** D-10
- **Depends On:** [S04](S04-shrink-backtest-to-pure-runner-and-unify-campaign.md)
- **Status:** Pending

## Objective

Seal the Library vs. Program boundary cleanly across `cs-cli`, `cs-studies`, and all library crates; lock every architectural invariant mechanically in CI scripts; and refresh repository documentation so `docs/` accurately describes the finished system.

## Concrete Tasks

1. **Decouple `cs-studies` computation from Parquet file I/O:**
   - Move `save_to_parquet` out of `GenerateIvTimeSeriesUseCase` and `MinuteAlignedIvUseCase` into an explicit persistence helper/writer in `cs-cli` (or an explicit `io` adapter module), so study use cases return typed `IvTimeSeriesResult` / `Vec<Row>` without touching the filesystem.
   - Evaluate whether `cs-studies` can drop `polars` completely once Parquet serialization moves to `cs-cli`/I/O layer (or keep `polars` strictly behind an `io` feature).
2. **Audit `cs-cli` as the single composition root:**
   - Ensure `cs-cli/src/factory/` cleanly composes: `cs-data` (repos) + `cs-strategy` (strategy, selector, rules) + `cs-pricing` (pricer, fill policy) + `cs-position` (hedging, costs, BPR, attribution) + `cs-backtest` (runner).
   - Ensure zero domain/strategy/pricing business logic remains inside `cs-cli/src/commands/` or `cs-cli/src/config/`.
3. **Extend mechanical architectural enforcement:**
   - Update `scripts/check_dependencies.py` with the full 10-crate forbidden dependency matrix (`cs-domain`, `cs-analytics`, `cs-data`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-studies`, `cs-cli`, `cs-python`).
   - Update `scripts/check_arch.sh` to enforce:
     - Zero files named `*_helpers.rs` or `helpers.rs` in `cs-*/src/`.
     - Zero `pub use cs_pricing::` re-exports in `cs-backtest/src/lib.rs`.
     - Zero `PricingModel`, `FillPolicy`, `HedgeConfig`, `MarginConfig`, or `BacktestConfig` identifiers in `cs-strategy/src/`.
     - Zero `polars` in `Cargo.toml` of `cs-domain`, `cs-analytics`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`.
   - Update `scripts/warning_baseline.json` and `scripts/check.sh` crate lists (including `cargo fmt` crate list for `cs-data`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-studies`).
4. **Refresh repository documentation & archive initiative:**
   - Update `docs/architecture/bounded-context-map.md` to reflect the real 10-crate workspace and exact Library vs. Program separation.
   - Update `CONSTRAINTS.md` with new crate count, updated dependency rule count, and measured LOC.
   - Add an ADR (`docs/adr/0012-pure-strategy-and-position-axes.md`) recording why Strategy and Position Mechanics are separate from Pricing and Backtest.
   - Update `work/specs/SPEC-axes-and-strategy-abstraction.md` status to `Implemented` and move `work/active/axes-and-strategy-refactor/` → `work/archived/`.

## Acceptance Criteria & Verification

- `scripts/check.sh full` exits `0` (all tests, `experimental-cli`, `cs-python`, `demo_smoke`, `cargo fmt`, `clippy`).
- `scripts/check.sh guard` exits `0`.
- `python3 scripts/check_dependencies.py && bash scripts/check_public_api.sh && bash scripts/check_arch.sh && python3 scripts/check_warning_budget.py` all exit `0`.
- `fixtures/demo_golden.txt` unchanged.
