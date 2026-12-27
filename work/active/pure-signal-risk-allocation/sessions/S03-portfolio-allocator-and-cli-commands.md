# S03 — Stage 3 Portfolio Allocator & CLI Parquet Commands (`cs-backtest`, `cs-cli`)

- **Implements Spec:** [`SPEC-pure-signal-risk-targeting-and-capital-allocation.md`](../../../specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md) (§5, §6, §7)
- **Status Tracker:** [`../STATUS.md`](../STATUS.md)
- **Status:** Done

## Scope
1. `cs-backtest/src/investment/portfolio_allocator.rs`:
   - Sleeve qualification gate (explicit logged pass/fail reasons).
   - Calendar alignment across sleeves, Ledoit-Wolf shrunk covariance + downside tail correlation.
   - Walk-forward OOS weight estimation (`quarterly` / `monthly` expanding windows) with explicit `is_in_sample_only` flag & warning when history has `< 2` windows.
   - Portfolio risk overlay + unified multi-sleeve integer-lot ledger enforcing per-sleeve risk budgets and unified broker-level BPR cap.
2. `cs-cli/src/output/structured_df.rs`:
   - Add `min_capital_floor`, `notional_100x`, `expected_move_100x`, `hold_trading_days`, `ex_ante_stress_loss` to `StructuredMatrixRow` and optional `--daily-marks-output` Parquet sidecar.
   - Add Parquet reader deserializing matrix + daily-marks Parquet back into lightweight domain inputs for fast post-matrix CLI commands.
3. `cs-cli/src/args/` & `cs-cli/src/commands/`:
   - `cs evaluate` (Stage 1 Pure Signal Report + cost-stress frontier).
   - `cs risk-sweep` (Stage 2 Target-Risk Dependency Curve + `min_viable_equity_90pct` Parquet/table).
   - `cs allocate` (Stage 3 Capital Allocation + walk-forward multi-sleeve portfolio simulation).
4. Integration & CLI tests confirming `fixtures/demo_golden.txt` is unchanged and all 56 dependency rules hold (`polars`/`clap` strictly confined to `cs-cli`).

## Verification
- `cargo test --workspace --no-fail-fast`
- `cargo test -p cs-cli --features experimental-cli --lib --bin cs`
- `cargo test --no-default-features --features demo -p cs-cli --test demo_smoke`
- `bash scripts/check_arch.sh`
- `scripts/check.sh guard`
