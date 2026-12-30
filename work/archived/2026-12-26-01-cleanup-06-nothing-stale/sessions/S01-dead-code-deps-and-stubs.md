# S01: dead code, unused dependencies, stub commands, and vestigial abstractions

- **Implements Spec:** [`SPEC-nothing-stale.md`](../../../specs/SPEC-nothing-stale.md) (R1)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-nothing-stale.md`](../audits/AUDIT-nothing-stale.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings / Handoffs:** `LAY-04`, `DOM-12`, `PRC-14`, `STR-12`, `PRG-05`, plus unused config VOs (`IronButterflyConfig`, `WingSelectionMode`, `MultiLegStrikeSelection`) from `one-definition` S01
- **Depends on:** None
- **Status:** Done · [`S01-plan.md`](S01-plan.md)

## Goal

Remove unused dependencies, dead/test-only public APIs, vestigial strategy abstractions, and unimplemented CLI stub commands/flags before any type refactoring or file splitting begins.

## Scope

- **`LAY-04` (unused dependencies):** Remove unused dependencies from `Cargo.toml` manifests (`cs-cli` → `cs-pricing`, `cs-pricing` → `serde`, `cs-strategy` → `thiserror`, `cs-studies` → `tracing`, root `Cargo.toml` → `tokio-stream` & empty `# Parallelism` comment). Note: keep `cs-backtest` → `tokio` if S04 will use `tokio::task::spawn_blocking` (confirm during S01 `plan`).
- **`DOM-12` + #4 S01 handoff:** Remove or privatize unused/test-only domain types (`ClonableCostCalculator`, `EarningsSummaryStats`, `IronButterflyConfig`, `WingSelectionMode`, `MultiLegStrikeSelection`, `from_cli_arg`).
- **`PRC-14`:** Audit and remove unused/test-only public functions in `cs-analytics` and `cs-pricing` (`get_iv_with_model`, `get_atm_term_structure`, `forward_variance`, `find_best_opportunity`, `with_selection_model`, `has_butterfly_arbitrage`, `dw_dk`, `atm_variance`, `k_to_strike`, `strike_to_k`, `expected_1day_move_from_iv`, `expected_move_from_iv`, `iv_from_straddle`, `Greeks::spread`, `IVValidator::{with_bounds,filter_valid,validate_entry_iv}`), keeping anything with a real caller or explicitly needed by library examples.
- **`STR-12`:** Audit `OptionsStrategy`, `StrikeSelector`, and `MarketSnapshot` / `PreparedData` alias in `cs-strategy`; remove vestigial wrappers/aliases with no real caller or single-impl indirection that adds no boundary value.
- **`PRG-05` (`D3 = A`):** Delete unimplemented TODO stub commands (`cs-cli/src/commands/{price,analyze,earnings}.rs`) and remove the unimplemented `--plot` flag from `atm_iv.rs`.

## Out of Scope

- `StructuredTrade` validation, `PerShare`/`PerContract` newtypes, and `.unwrap_or(0.0)` conversions (S02).
- Splitting god files (S03–S04).
- Notebooks and docs updates beyond removing direct references to deleted stub commands if needed to keep tests green (S05–S06).

## How It Is Checked

- Red-phase checks: CLI tests proving removed stub commands and `atm_iv --plot` are rejected; grep/compile verification of removed dead symbols and dependencies.
- Full gate: `scripts/check.sh full` (including `scripts/check_dependencies.py`, `tools/api-purity`, `cargo test --workspace`, `experimental-cli`, `demo_smoke`).
- Reference runs: zero number movement expected.
