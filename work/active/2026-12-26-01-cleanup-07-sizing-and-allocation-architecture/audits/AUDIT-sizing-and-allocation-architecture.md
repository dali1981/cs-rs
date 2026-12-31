# Audit: 07 sizing and allocation architecture

- **Date:** 2026-12-30
- **Implements / Feeds Spec:** [`SPEC-sizing-and-allocation-architecture.md`](../../../specs/SPEC-sizing-and-allocation-architecture.md)
- **Home:** [`../README.md`](../README.md) · **Plan:** [`../PLAN.md`](../PLAN.md)
- **Sources audited against live tree:**
  - `APP-17` & `APP-18` (investment god files) from [`05-application-layer-usecases-and-data-adapters.md`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L359)
  - Ex-post vs. entry-only hygiene flags in `pure_signal.rs` from [`04-strategy-and-position.md`](../../../review/2026-12-26/01-cleanup/04-strategy-and-position.md#L384)
  - Silent `f64 -> Decimal` zero fallbacks from [`portfolio-allocator-f64-to-decimal-zero-fallback.md`](../../../review/2026-12-29/portfolio-allocator-f64-to-decimal-zero-fallback.md)

---

## 1. Crate & Module Footprint (Measured 2026-12-30)

`cs-backtest/src/investment/` is 5,911 lines (nearly as large as `cs-backtest/src/engine/` at 6,459 lines) and has **zero Rust imports in either direction** with `cs-backtest/src/engine/`, `config/`, `reporting.rs`, or `artifacts.rs`.

| Location | Lines | Files | Notes |
|---|---:|---:|---|
| `cs-backtest/src/engine/` | 6,459 | 22 | Stateless 1-contract trade & matrix engine; no `Portfolio`, equity, or BPR state |
| `cs-backtest/src/investment/` | 5,911 | 5 | `portfolio_allocator.rs` (2,325), `risk_target.rs` (2,000), `pure_signal.rs` (1,522), `error.rs` (47), `mod.rs` (17) |
| `cs-investment-math/src/` | 2,706 | 4 | `return_distribution.rs` (1,410), `portfolio_math.rs` (1,253), `lib.rs` (24), `error.rs` (19) |
| `cs-domain/src/investment/` | 1,699 | 5 | `common.rs` (507), `risk_target.rs` (494), `pure_signal.rs` (340), `allocation.rs` (330), `mod.rs` (28) |
| `cs-position/src/sizing/` | 1,570 | 3 | `unit_risk.rs` (1,002), `position_sizer.rs` (554), `mod.rs` (14); called only by `investment/` and `cs-backtest/src/artifacts.rs` |
| `cs-cli/src/{commands,args}/investment.rs` | 1,409 | 2 | `commands/investment.rs` (1,132), `args/investment.rs` (277) |

---

## 2. Live Findings Inventory

### F1 — Two Parallel Capital Ledgers (`APP-17`, Confirmed Live)
**Resolved by S02** (see [`S02-plan.md`](../sessions/S02-plan.md)); the lines below describe the code before it.

- **Ledger #1:** `cs-backtest/src/investment/risk_target.rs:154-475` (`RiskTargetSimulator::simulate`).
- **Ledger #2:** `cs-backtest/src/investment/portfolio_allocator.rs:1138-1618` (`simulate_unified_ledger`).
- **Duplicated mechanics:** Event calendar assembly (`exits_by_ts`, `entries_by_ts`, `all_timestamps`, `all_dates`), exits-before-entries at identical timestamps, zero-duration settlement (`snap.exit_time == ts`), causal history tracking (`pending_history` → `closed_unit_returns` / `closed_by_sleeve`), daily MTM mark cursor & `cum_mtm_booked`, EOD `EquityCurvePoint` calculation (`peak_equity`, `drawdown_pct`, `daily_return`, `bpr_utilization_pct`), and canonical output sorting.
- **Subtle behavioral differences to preserve/unify carefully:**
  - `portfolio_allocator.rs:1303,1480,1525` defers zero-duration P&L (`batch_zero_dur_pnl`) until all sleeves at `ts` finish sizing so multi-sleeve simultaneous entries remain permutation-symmetric; `risk_target.rs:373` applies `equity += scaled_net` inside the single-sleeve loop (identical for 1 sleeve since `equity` was already captured before `size_simultaneous_batch`, so deferred settlement unifies both).
  - `risk_target.rs:112` (`OpenPosition`) tracks `risk_committed: f64` (for `FixedFractionalRisk::max_open_risk_pct`), whereas `portfolio_allocator.rs:216` (`OpenPortfolioPosition`) tracks `sleeve_id: String` and `SleeveLedgerStats` (and always uses `TargetAnnualizedVol` where `max_open_risk_pct = None`). One `OpenPosition` holding both `sleeve_id` and `risk_committed` serves both cleanly.

### F2 — Duplicate Batch Sizing, P&L Scaling & Mark Eligibility (`APP-17`, Confirmed Live)
**Resolved by S02** (see [`S02-plan.md`](../sessions/S02-plan.md)); the lines below describe the code before it.

- **Batch sizing (2 copies):**
  - `cs-backtest/src/investment/risk_target.rs:695-901` (`size_simultaneous_batch`, supports `total_avail_risk: Option<f64>`).
  - `cs-backtest/src/investment/portfolio_allocator.rs:1620-1730` (`size_sleeve_batch`, identical 2-pass `EqualSharePreAllocate` + cheapest-`min_capital` water-filling and sequential `Alphabetical`/`EntryScoreDesc`, without `total_avail_risk`).
- **`can_use_marks` (3 identical copies):**
  - `cs-backtest/src/investment/risk_target.rs:181-190` (closure).
  - `cs-backtest/src/investment/portfolio_allocator.rs:1088-1099` (free function).
  - `cs-backtest/src/investment/pure_signal.rs:461-472` (closure).
- **`scale_trade_pnl` (2 drifted copies) & `unit_net_pnl` (3 copies):**
  - `cs-backtest/src/investment/risk_target.rs:927-975` (`scale_trade_pnl`, supports `CostStressSpec` + `TradingCostCalculator`, returns `Result<_, InvestmentError>`).
  - `cs-backtest/src/investment/portfolio_allocator.rs:1114-1129` (`scale_trade_pnl`, no cost-stress or calculator support; allocator pre-stresses snapshots via `apply_cost_stress_to_snapshot` at `:537-563`, which also adjusts exit-day `daily_mtm_pnl`).
  - `unit_net_pnl` / `unit_pnl` duplicated at `pure_signal.rs:345`, `portfolio_allocator.rs:1106`, and `risk_target.rs:904,935`.

### F3 — Silent `f64 -> Decimal` & Cost-Stress Fallbacks (Confirmed Live + 2 Additional Sites Found)

**Resolved by S01** (see [`S01-plan.md`](../sessions/S01-plan.md)) and guarded in S05; the lines below describe the code before it.
1. `cs-backtest/src/investment/portfolio_allocator.rs:1049` — `Decimal::try_from(w).unwrap_or(Decimal::ZERO)`
2. `cs-backtest/src/investment/portfolio_allocator.rs:1224` — `Decimal::try_from(sw.weight).unwrap_or(Decimal::ZERO)`
3. `cs-backtest/src/investment/portfolio_allocator.rs:1314` — `Decimal::try_from(w_s).unwrap_or(Decimal::ZERO)`
4. `cs-backtest/src/investment/portfolio_allocator.rs:1318` — `Decimal::try_from(sleeve_avail_bpr_f64).unwrap_or(Decimal::ZERO)`
5. `cs-backtest/src/investment/risk_target.rs:310-311` *(new live finding)* — `Decimal::try_from(total_avail_bpr).unwrap_or(Decimal::ZERO)`
6. `cs-backtest/src/investment/risk_target.rs:672` — `Decimal::try_from(MAX_BISECTION_EQUITY).unwrap_or(Decimal::from(100000000))` (should be an exact `Decimal` constant)
7. `cs-backtest/src/investment/risk_target.rs:914-922` *(new live finding)* — `scale_unit_pnl_for_history` swallows `stress_round_trip_cost_for_contracts` errors via `.map_or(unit_net_realized, ...)`.

### F4 — Ex-Post vs. Entry-Only Hygiene Flags in `pure_signal.rs` (Confirmed Live)

**Resolved by S01** (see [`S01-plan.md`](../sessions/S01-plan.md)); the lines below describe the code before it.
- `cs-backtest/src/investment/pure_signal.rs:62` calls `cs_position::sizing::hygiene_flags_for_snapshot` (`cs-position/src/sizing/unit_risk.rs:252`), which inspects exit-derived fields (`NonFinitePnl`, `compute_min_capital_floor` using peak BPR & realized hedge capital, `has_static_arb_violation`).
- `risk_target.rs:730` and `portfolio_allocator.rs:1363` call `entry_hygiene_flags_for_snapshot` (`cs-position/src/sizing/unit_risk.rs:302`), which is strictly entry-observable.
- `portfolio_allocator.rs` calls `PureSignalEvaluator` only on strictly closed trades (`exit_date < rebalance_date`), so no look-ahead occurs. Owner confirmed (D3) that this separation is intentional and must be explicitly documented and tested.

### F5 — God Files (`APP-18` Remainder) & Workspace `"investment"` Naming Footprint (Confirmed Live)

**Addressed by S03, done** (see [`S03-plan.md`](../sessions/S03-plan.md)); the lines below describe the code before it.
- Three god files remain in `cs-backtest/src/investment/`: `portfolio_allocator.rs` (2,325 lines), `risk_target.rs` (2,000 lines), `pure_signal.rs` (1,522 lines).
- Workspace-wide rename footprint (`cs-investment-math` → `cs-portfolio-math`, `cs-domain::investment` → `cs-domain::portfolio`, `cs-backtest::investment` → `portfolio` + `evaluation`): **26 files** outside `work/` and `Cargo.lock`:
  - Manifests & scripts (8): `Cargo.toml`, `cs-investment-math/Cargo.toml`, `cs-backtest/Cargo.toml`, `cs-python/Cargo.toml`, `scripts/check_dependencies.py`, `scripts/test_check_dependencies.py`, `scripts/check_arch.sh`, `scripts/check.sh`, `scripts/warning_baseline.json` (9 files total).
  - Source files (15): `cs-domain/src/investment/*`, `cs-position/src/sizing/{unit_risk,position_sizer}.rs`, `cs-backtest/src/investment/*`, `cs-data/src/artifacts/{matrix,investment}.rs`, `cs-app/src/artifacts.rs`, `cs-app/examples/run_matrix_and_evaluate.rs`, `cs-cli/src/{commands,args}/investment.rs`, `cs-python/src/investment.rs`.
  - Docs (2+): `README.md`, `docs/architecture/bounded-context-map.md`, `docs/execution_paths.md`.

### F6 — Engine Architecture Gap (Path 2 Target)

**Resolved by S04** (engine) **and S05** (command line); the lines below describe the code before them.
- `cs-backtest/src/engine/matrix/mod.rs:141-145` executes all filtered events in parallel via `BatchRunner::try_run`, calling `EventExecutionContext::execute_event_across_vehicles` (`event_execution.rs:42-336`), which couples entry preparation/pricing (`prepare` → `passes_market_rules` → `build_trade` → `price_entry_with_fill_policy` → `validate_structured_entry`) directly to full position lifecycle (`simulate_and_finalize_trade`).
- Separating entry preparation/pricing at `entry_time` from position lifecycle simulation enables a chronological timestamp loop in `cs-backtest/src/engine/` that drives `Portfolio` step-by-step on historical data (and exposes the exact seam needed for live/paper feeds).
