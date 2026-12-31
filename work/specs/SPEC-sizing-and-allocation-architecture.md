# SPEC: Sizing, Portfolio, and Allocation Architecture

- **Status:** Normative Target (Owner-approved 2026-12-30); R1–R5 done (S01–S05)
- **Initiative:** [`work/archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/`](../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/README.md) (Initiative 7 of 7 in [`PROGRAM-review-remediation.md`](PROGRAM-review-remediation.md))
- **Audit:** [`AUDIT-sizing-and-allocation-architecture.md`](../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/audits/AUDIT-sizing-and-allocation-architecture.md)
- **Related ADRs:** ADR-0001 (bounded contexts), ADR-0003 (CLI DTOs), ADR-0008 (capital basis), ADR-0010 (fill policy), ADR-0012 (pure strategy & position axes), ADR-0014 (unified engine and portfolio boundary)

---

## 1. Architectural Principle

> **One trading engine; backtest connects historical data to the engine, and live/paper connects a live feed to the exact same engine.**

Previously, `cs-backtest/src/engine/` only simulated stateless 1-contract trades (no account equity, no contract sizing, no buying-power tracking), while stateful account/portfolio capital ledgers were duplicated twice (`risk_target.rs` and `portfolio_allocator.rs`) inside an unrelated `cs-backtest/src/investment/` module that never imported `engine/`.

Under this spec:

1. **`Portfolio` is a live-capable, strictly causal engine component**, not an offline report script. It holds account equity, open positions, buying power (BPR) and open risk committed, active strategy weights, closed-trade return history, and the equity curve, driven via an explicit chronological step API (`settle_exits`, `size_entries`, `open_position`, `book_daily_marks`, `record_eod`).
2. **One `Portfolio` and one allocation model serve every execution mode:**
   - **Allocation is one concern:** risk targeting, fixed dollar allocation, equal weights, inverse volatility, ERC, mean-variance, and CVaR are allocation/sizing policies driving the same `Portfolio` — not two separate sibling simulators.
   - **Chronological engine execution** (`BacktestUseCase::execute_portfolio` on historical market data today, and live/paper feeds per [`SPEC-live-paper-trading-and-historical-replay.md`](SPEC-live-paper-trading-and-historical-replay.md) next).
   - **Fast offline parameter sweeps & multi-strategy allocation** (`RiskTargetSimulator` / `risk_sweep` and `PortfolioAllocator` replaying cached 1-contract `TradeUnitSnapshot` streams without re-reading option chains).
3. **1-contract unit execution (`cs matrix` and default `cs backtest`) stays unchanged** so unit-economics research, `fixtures/demo_golden.txt`, and all four reference runs in [`CONSTRAINTS.md`](../../CONSTRAINTS.md) remain bit-identical.
4. **Offline research diagnostics (`evaluation/`) are cleanly separated from the live-capable `portfolio/` core**, and the vague `"investment"` and `"sleeve"` names are retired across the workspace in favor of plain trading terminology (`portfolio` / `evaluation` / `cs-portfolio-math` / `strategy`).

---

## 2. Locked Owner Decisions (2026-12-30)

| ID | Decision | Choice |
|---|---|---|
| **D1** | Engine vs. portfolio/sizing boundary (ADR-0014) | **Path 2 (Unified Causal Engine):** One trading engine (backtest = historical feed, live = live feed). Allocation is one concern: risk targeting, fixed dollar allocation, equal allocation, ERC, MV, and CVaR are allocation policies driving one step-driven, strictly causal `Portfolio` wired into `cs-backtest/src/engine/` (historical today, live-ready next), while offline sweeps (`risk-sweep`, `allocate`) drive the exact same `Portfolio` on cached snapshots. Risk targeting is an allocation policy, not a separate sibling simulator (no single-strategy vs. allocator parity spec). |
| **D2** | Naming: retire `"investment"`, `"PortfolioLedger"`, and `"sleeve"` | **Workspace-wide plain naming (Option B + `strategy`):** Name the causal state machine `Portfolio`. Split `cs-backtest/src/investment/` into `portfolio/` and `evaluation/` (`PortfolioError`). Rename `cs-domain::investment` → `cs-domain::portfolio` and `cs-investment-math` → `cs-portfolio-math`, and replace `"sleeve"` with **`strategy`** (`StrategyInput`, `StrategySpec`, `StrategyWeight`, `StrategyAttribution`, `StrategyScreeningConfig`, `StrategyScreeningOutcome`, `strategy_id`, `max_strategy_weight`, `DuplicateStrategyId`) across the workspace in S03 (using lightweight subagents for mechanical renames). |
| **D3** | Ex-post vs. entry-only hygiene flags in signal evaluation | **Confirm & separate:** Offline `SignalEvaluator` intentionally uses full ex-post `hygiene_flags_for_snapshot` (to audit completed-trade data quality, non-finite exit P&L, and realized peak capital). Causal `Portfolio` strictly uses `entry_hygiene_flags_for_snapshot` at trade entry, and walk-forward strategy screening only runs `SignalEvaluator` on already-closed trades (`exit_date < rebalance_date`). |
| **D4** | Cost-stress scaling in shared `pnl` helpers | **Single `scale_trade_pnl` helper:** One shared `scale_trade_pnl` supporting both `CostStressSpec` and optional `TradingCostCalculator` (no silent `.map_or` fallback). `PortfolioAllocator` continues pre-applying `apply_cost_stress_to_snapshot` before screening/alignment/optimization so all Stage 3 substages and exit-day MTM marks see identical stressed economics, passing `cost_stress: None` to `Portfolio`. |

---

## 3. Rules & Invariants

### R1 — Architectural Decision, Hygiene Contract & Checked Conversions (S01)
- `docs/adr/0014-unified-engine-and-portfolio-boundary.md` records the unified engine / causal `Portfolio` boundary (backtest = historical feed, live = live feed), clarifies that risk targeting is an allocation policy alongside dollar/equal/ERC/MV/CVaR allocation (not a separate sibling simulator), and records the retirement of `"investment"` and `"sleeve"` in favor of `portfolio` / `evaluation` / `strategy`.
- Every `f64 -> Decimal` conversion in the portfolio/sizing code uses a checked helper (`decimal_from_f64`) returning `NumericOverflow` (never `.unwrap_or(Decimal::ZERO)` or `.unwrap_or(...)`), weight-scaling equity multiplications use `checked_mul`, compile-time constants like `MAX_BISECTION_EQUITY` are exact `Decimal` constants, and `scale_unit_pnl_for_history` propagates `CostModel` errors instead of swallowing them via `.map_or`.
- `PureSignalEvaluator` (later `SignalEvaluator`) explicitly documents and tests the ex-post vs. entry-only hygiene boundary (D3).

### R2 — One Step-Driven Causal `Portfolio` & Shared Sizing/P&L Helpers (`APP-17`, S02)
- Exactly **one** causal `Portfolio` state machine owns:
  - exits-before-entries at identical timestamps (`settle_exits`),
  - simultaneous-entry batch sizing with optional risk budget (`size_entries`),
  - position tracking and permutation-symmetric zero-duration settlement (`open_position` / deferred batch zero-duration P&L),
  - daily MTM mark booking (`book_daily_marks`), and
  - EOD equity curve & drawdown recording (`record_eod`).
- Exactly **one** `batch_sizing` implementation (`EqualSharePreAllocate` with deterministic cheapest-`min_capital` water-filling, `Alphabetical`, `EntryScoreDesc`) serves single- and multi-strategy budgets.
- Exactly **one** `can_use_marks`, **one** `unit_net_pnl`, and **one** `scale_trade_pnl` exist in the workspace; all duplicate copies in `risk_target.rs`, `portfolio_allocator.rs`, and `pure_signal.rs` are deleted.
- Direct step-by-step `Portfolio` unit tests and existing simulator/allocator suites pass after consolidation.

### R3 — Workspace-Wide Plain Naming & God-File Split (`APP-18`, D2, S03)
- `cs-backtest/src/investment/` is retired and replaced by focused, single-responsibility modules:
  - `cs-backtest/src/portfolio/`: `mod.rs`, `error.rs` (`PortfolioError`), `state.rs` (`Portfolio`), `batch_sizing.rs`, `pnl.rs`, `risk_sweep.rs`, `bisection.rs`, `allocator.rs`, `screening.rs`, `dependence.rs`, `weights.rs`, `metrics.rs`.
  - `cs-backtest/src/evaluation/`: `mod.rs`, `signal.rs` (`SignalEvaluator`), `cost_stress.rs`.
- `cs-domain/src/investment/` is renamed to `cs-domain/src/portfolio/` (preserving acyclic internal layering checks in `scripts/check_arch.sh` and no root `pub use portfolio::*` re-export).
- `cs-investment-math` is renamed to `cs-portfolio-math` across `Cargo.toml`, workspace manifests, `scripts/check_dependencies.py`, `scripts/test_check_dependencies.py`, `scripts/warning_baseline.json`, `scripts/check.sh`, `scripts/check_arch.sh`, and `cs-python`.
- `"sleeve"` terminology is replaced with `"strategy"` (`StrategyInput`, `StrategySpec`, `StrategyWeight`, `StrategyAttribution`, `StrategyScreeningConfig`, `StrategyScreeningOutcome`, `strategy_id`, `max_strategy_weight`, `DuplicateStrategyId`) workspace-wide.
- Every renamed caller across `cs-backtest`, `cs-position`, `cs-data`, `cs-app`, `cs-cli`, `cs-python`, and examples compiles and passes all tests with zero broken references.

### R4 — Chronological Portfolio Mode in the Trading Engine (Path 2, S04)
- `cs-backtest/src/engine/` separates **entry preparation & pricing** (at `entry_time`) from **position lifecycle / hedging / exit simulation** (from `entry_time` to `exit_time`) so events can be processed chronologically with a live `Portfolio`.
- `BacktestUseCase::execute_portfolio(...)` drives `Portfolio` step-by-step across chronological timestamps:
  1. Settle positions exiting at `<= ts` (`Portfolio::settle_exits`).
  2. Prepare & price entry candidates at `ts` (shared market snapshot per event, strictly entry-observable risk & margin).
  3. Size candidates through `Portfolio::size_entries` to obtain integer contracts `q_i`.
  4. Simulate lifecycle/hedging and open positions for `q_i > 0` (and handle causal return history transparently if `CausalRollingVol` is selected).
  5. Book daily MTM marks and EOD equity (`Portfolio::book_daily_marks`, `Portfolio::record_eod`).
- **Engine-vs-Replay Parity Invariant:** An automated integration test proves that running `BacktestUseCase::execute_portfolio(...)` on historical market data produces identical `SizingDecision`s, `SizedTradeRecord`s, and `EquityCurvePoint`s to running 1-contract `execute_vehicle_matrix(...)` and replaying the resulting `TradeUnitSnapshot`s through `Portfolio`.
- Default 1-contract `execute()` and `execute_vehicle_matrix()` behavior, `fixtures/demo_golden.txt`, and all 4 reference runs remain bit-identical.

### R5 — App/CLI Wiring, Regression Guards & Documentation Sync (S05)
- `cs-app` and `cs-cli` expose the engine's portfolio execution mode cleanly (keeping CLI types as thin DTOs per ADR-0003 and all wiring in `cs-app`).
- `scripts/check_arch.sh` enforces:
  - zero `Decimal::try_from(...).unwrap_or` fallbacks in `cs-backtest/src/portfolio/` and `cs-backtest/src/evaluation/`,
  - single definition of `can_use_marks` and `scale_trade_pnl` across `cs-backtest`,
  - updated acyclic `cs-domain/src/portfolio/` and `cs-portfolio-math` checks (zero stale `investment` guard references).
- `docs/architecture/bounded-context-map.md`, `docs/execution_paths.md`, `README.md`, `REVIEW-POINTS.md`, and `work/review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md` are synced and pass doc-path checks.

---

## 4. Non-Goals

- Live broker order routing or live feed ingestion adapters (covered by [`SPEC-live-paper-trading-and-historical-replay.md`](SPEC-live-paper-trading-and-historical-replay.md), which will plug directly into the chronological engine and `Portfolio` created here).
- Cross-trade broker portfolio-margin netting or size-dependent order-book impact modeling (contract P&L, BPR, and MTM remain linear in integer `q` unless a `TradingCostCalculator` is supplied).
- Redesigning the Python research API or adding `.pyi` stubs (queued in Initiative 8: [`work/review/2026-12-29/python-research-backtest-api.md`](../review/2026-12-29/python-research-backtest-api.md)).
- Changing `fixtures/demo_golden.txt` or any of the 4 reference runs in [`CONSTRAINTS.md`](../../CONSTRAINTS.md).
