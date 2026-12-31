# Granular Python Research & Backtest API (`cs-python`)

**State:** Planned — scheduled as **Initiative 8** (immediately after Initiative 7 [`07-sizing-and-allocation-architecture`](../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/README.md)) in [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md).

## Why & Principle (Owner Direction, 2026-12-29)

- **Rust does the expensive, reusable core:** data loading (option chains, equity bars, earnings), IV surface construction, strike selection, leg pricing, trade/hedge simulation, backtest/matrix execution, and exact statistical/cost-stress primitives.
- **Python does the cheap, transparent research:** interactive filtering, slicing, feature engineering, exploratory statistics, and plotting directly in `# %%` notebooks (`pandas` + `matplotlib`) — never opaque `.plot()` wrappers hiding what happened.
- Today, `cs-python` (`cs_rust`) only exposes a single-structure `BacktestUseCase`, Black-Scholes pricing/Greeks, and Stage-1 distribution/inference functions (`PRG-12` remainder). As a result, notebooks still depend on pre-generated CLI Parquet files (`cs matrix` → `*_matrix.parquet`).
- The target API lets a Python researcher specify a strategy/signal/vehicle, run a backtest or vehicle matrix directly from Python through `cs_rust`, and receive transparent tabular results (DataFrame/Arrow/Parquet-compatible) ready for immediate inspection and experimentation in Python.

## Calendar / Sequence Placement ("When")

1. **Now — Initiative 6 (`06-nothing-stale`), S05–S06:** Finish notebook cleanup (granular `v2` style for `01_h1`–`06_h6`, remove `hypothesis_mechanism_lib.py`), root clutter consolidation, and repo docs sync.
2. **Next — Initiative 7 (`07-sizing-and-allocation-architecture`):** Settle the backtest-vs-sizing/allocation architecture boundary (`APP-17`, `APP-18`, `cs-backtest/src/investment/`).
3. **Immediately After Initiative 7 — Initiative 8 (Granular Python Research & Backtest API):** Design and implement the Pythonic `cs_rust` experimentation API (strategy/vehicle specs, `run_backtest` / `run_matrix` / `evaluate` returning tabular outputs, `.pyi` type stubs completing `PRG-12` remainder, and demo-fixture Python tests).

**Why after Initiative 7 (not before):** Initiative 7 finalizes the core backtest vs. sizing/allocation engine boundary. Building the Python API right after Initiative 7 exposes the final stable Rust engine once rather than wrapping an architecture that is about to change.
