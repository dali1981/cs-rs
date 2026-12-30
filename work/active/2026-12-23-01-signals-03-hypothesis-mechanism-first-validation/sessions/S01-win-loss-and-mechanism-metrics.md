# S01 — Explicit Win/Loss Breakdown & Mechanism Metrics (`cs-domain`, `cs-analytics`, `cs-cli`)

- **Implements Spec:** [`SPEC-hypothesis-mechanism-first-validation.md`](../../../specs/SPEC-hypothesis-mechanism-first-validation.md) (§2, §3)
- **Related Follow-Up:** [`pure-signal-risk-allocation/S05`](../../2026-12-23-01-signals-02-pure-signal-risk-allocation/sessions/S05-followup-largecap-net-costs-and-win-loss-metrics.md)
- **Status Tracker:** [`../STATUS.md`](../STATUS.md)
- **Status:** Done

## Scope
1. `cs-domain/src/investment/pure_signal.rs` & `cs-analytics/src/investment/return_distribution.rs`:
   - Add explicit win/loss distribution fields to `ReturnDistribution`:
     - `win_n: usize`, `loss_n: usize`, `flat_n: usize`
     - `mean_win: Option<f64>`, `mean_loss: Option<f64>` (signed negative for losses)
     - `median_win: Option<f64>`, `median_loss: Option<f64>`
     - `payoff_ratio: Option<f64>` (`mean_win / |mean_loss|`, `None` if either side is empty or `|mean_loss| == 0`)
   - Add unit tests verifying exact win/loss partitions (`win_n + loss_n + flat_n == n`), all-wins / all-losses / all-zero edge cases, and `gain_to_pain` consistency (`gain_to_pain == (win_n * mean_win) / (loss_n * |mean_loss|)`).
2. `cs-cli/src/output/investment_io.rs` & `cs-cli/src/commands/investment.rs`:
   - Export all new win/loss columns in `cs evaluate` Parquet & console tables (for both `all_clean` and `pure_print_only`).
   - Support optional `--drops <PATH>` on `cs evaluate` to report exact `opportunities_n` and `fill_rate_pct = executed / opportunities` per vehicle.
3. **`cs-python` (`cs_rust` PyO3 FFI) + `scripts/install_cs_rust.sh`:**
   - Add `cs-python/src/investment.rs` exposing native Rust statistical & hypothesis-evaluation kernels to Python via PyO3 FFI (`py_return_distribution`, `py_mechanism_distribution`, `py_date_clustered_inference`, `py_evaluate_hypothesis`, `py_cost_stress_report`, `py_cross_trial_sr_variance`) — zero duplicated math in Python, strictly honoring `cs-python !-> cs-cli`.
   - Add `scripts/install_cs_rust.sh` to build `cs-python` in release mode against the active Python venv (`~/.local/share/venvs/cs-rs/bin/python`) and install `cs_rust.so` into its `site-packages`.

## Verification
- `cargo test --workspace --no-fail-fast`
- `cargo clippy -p cs-domain --offline -- -D warnings`
- `cargo test --no-default-features --features demo -p cs-cli --test demo_smoke`
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check_arch.sh`
