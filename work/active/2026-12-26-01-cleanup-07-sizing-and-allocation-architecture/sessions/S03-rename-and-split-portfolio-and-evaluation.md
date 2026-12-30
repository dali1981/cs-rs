# S03: workspace-wide rename (`portfolio` / `evaluation` / `strategy` / `cs-portfolio-math`) and god-file split

- **Implements Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md) (R3)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-sizing-and-allocation-architecture.md`](../audits/AUDIT-sizing-and-allocation-architecture.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings / Follow-ups:** `APP-18` (remaining investment god files), Owner Decision `D2` (retire `"investment"` and `"sleeve"` workspace-wide)
- **Depends on:** [`S02`](S02-extract-step-driven-portfolio-core.md)
- **Status:** Not started

## Goal

Retire both `"investment"` and `"sleeve"` across the workspace (`cs-portfolio-math`, `cs-domain::portfolio`, `cs-backtest::{portfolio,evaluation}`, and `strategy` types) and split the remaining large files in `cs-backtest` into cohesive, single-responsibility submodules (`APP-18`).

## Scope

- **Crate rename (`cs-investment-math` → `cs-portfolio-math`):**
  - Move `cs-investment-math/` → `cs-portfolio-math/` and rename `InvestmentMathError` → `PortfolioMathError` (or confirm during S03 `plan`).
  - Update root `Cargo.toml`, `cs-backtest/Cargo.toml`, `cs-python/Cargo.toml`, `scripts/check_dependencies.py`, `scripts/test_check_dependencies.py`, `scripts/warning_baseline.json`, `scripts/check.sh`, and `scripts/check_arch.sh`.
- **Domain module & terminology rename (`cs-domain::investment` → `cs-domain::portfolio`, `"sleeve"` → `"strategy"`):**
  - Rename `cs-domain/src/investment/` → `cs-domain/src/portfolio/`, keeping `pub mod portfolio;` namespaced (no root `pub use portfolio::*`) and updating the acyclic layering checks in `scripts/check_arch.sh`.
  - Retire `"sleeve"` workspace-wide in favor of `"strategy"` (`StrategyInput`, `StrategySpec`, `StrategyWeight`, `StrategyAttribution`, `StrategyScreeningConfig`, `StrategyScreeningOutcome`, `strategy_id`, `max_strategy_weight`, `DuplicateStrategyId`).
- **Split `cs-backtest/src/investment/` into `portfolio/` + `evaluation/` (`APP-18`):**
  - `cs-backtest/src/portfolio/`: `mod.rs`, `error.rs` (`PortfolioError`), `state.rs` (`Portfolio`), `batch_sizing.rs`, `pnl.rs`, `risk_sweep.rs` (`RiskTargetSimulator`, `RiskTargetConfig`, `RiskSimulationOutput`), `bisection.rs` (`find_min_viable_equity`, `probe_upward`), `allocator.rs` (`PortfolioAllocator`, `PortfolioAllocatorConfig`, `StrategyInput`), `screening.rs`, `dependence.rs`, `weights.rs`, `metrics.rs`.
  - `cs-backtest/src/evaluation/`: `mod.rs`, `signal.rs` (`SignalEvaluator`, formerly `PureSignalEvaluator`, calendar book & inference), `cost_stress.rs` (`UnitCostInput`, `CostStressReport`, breakeven solvers).
- **Caller & boundary updates:** Update all workspace imports across `cs-position`, `cs-data` (`artifacts/portfolio.rs`), `cs-app`, `cs-cli` (`commands/portfolio.rs`, `args/portfolio.rs`), `cs-python` (`portfolio.rs`), and `cs-app/examples/run_matrix_and_evaluate.rs`.
- **Execution guidance (Owner preference):** Dispatch lightweight write subagents (Haiku / Flash) for mechanical path/import renames across crates and codemod uniform import rewrites (`>= 5` files), verifying with a single combined check pass.

## Out of Scope

- Changing ledger, sizing, allocation, or signal-evaluation algorithms (all behavior stays bit-identical to S02).
- Wiring `Portfolio` into `cs-backtest/src/engine/` (S04).
- New CLI options for portfolio backtesting or new `check_arch.sh` rules beyond keeping existing dependency/layering/warning-budget checks green for the renamed paths (S05).

## How It Is Checked

- Pre-flight & post-flight `rg` across the entire repo confirms zero stale `cs_investment_math`, `cs-investment-math`, `cs_domain::investment`, or `sleeve` references in code, manifests, and check scripts.
- `python3 scripts/check_dependencies.py` and `python3 scripts/test_check_dependencies.py` pass with `cs-portfolio-math` in the 15-crate allow-list.
- Full gate: `CARGO_LOCKED=1 CHECK_BASE=<base> bash scripts/check.sh full` (including `cs-python` build, `library_examples`, `check_public_api.sh`, `check_arch.sh`, `cargo test --workspace`).
- Reference runs: all 4 reference runs in [`CONSTRAINTS.md`](../../../../CONSTRAINTS.md); zero number movement expected.
