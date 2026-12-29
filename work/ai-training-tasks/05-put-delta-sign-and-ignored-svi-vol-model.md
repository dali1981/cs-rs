# 05: Put-Delta Sign Inversion & Silently Ignored `--vol-model svi`

- **Category:** Smile Calibration (SVI), Option Delta Conventions & No-Op CLI Options
- **Difficulty:** Hard (quantitative conventions + root-finding in SVI + typed domain invariants)
- **Git Provenance (survives branch deletion):**
  - **Branch:** `fix/trustworthy-results`
  - **Before commit (S02):** `bcf23f1` (`bcf23f1ebc2ca5c5e3353b2a82a21d143cea9c9f`)
  - **After commit (S03):** `ba902f1` (`ba902f1824928dabb6c12a99aa1566494361e6a6`, *"fix(analytics,pricing,strategy,position,studies,backtest,python): fix put delta selection, SVI reads, and numeric edges (PRC-01,PRC-02,PRC-07)"*)
- **Primary Sources:**
  - [`work/review/2026-12-26/01-cleanup/03-analytics-and-pricing.md`](../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md) (`PRC-01`, `PRC-02`, `PRC-07`)
  - [`work/archived/2026-12-26-01-cleanup-01-trustworthy-results/STATUS.md`](../archived/2026-12-26-01-cleanup-01-trustworthy-results/STATUS.md) (S03)

## Plain-English Summary

Before `ba902f1`, three subtle calibration/selection bugs lived side by side in `cs-analytics/src/vol_slice.rs` and `delta_surface.rs`:

1. **Put-delta selection always failed (`PRC-01`):**
   - `vol_slice.rs` computed `inv_norm_cdf(delta + 1.0)`, expecting **negative** put delta in `(-1, 0)`.
   - The CLI and strategy layer passed **positive** magnitudes in `[0, 1]` (e.g. `0.25` for a 25-delta put).
   - `delta + 1.0 > 1.0` caused `inv_norm_cdf` to fail, returning `None` (`NoIVSurface`) on **every put calendar**.
2. **`--vol-model svi` was silently ignored during delta-scan (`PRC-02`):**
   - `VolSlice::get_iv_at_strike` always interpolated the raw linear smile and never read `SVIParams`.
   - `svi_interp` solved strike from linear IV and evaluated SVI there, so `--vol-model svi` computed delta-scan ratios on **linear** IVs instead of SVI.
3. **False mathematical guard & numeric leaks (`PRC-07`):**
   - `SVIParams::has_butterfly_arbitrage` checked only $d^2w/dk^2 \ge 0$ (trivially true whenever $b \ge 0$) instead of Durrleman's $g(k) \ge 0$ condition.
   - `StickyDeltaPricing::get_iv` returned non-converged loop output as `Some(...)` (e.g. `0.36168` at `max_iterations = 1`).
   - `realized_volatility` returned `Some(NaN)` / `Some(inf)` on non-positive closes.

## Principled Fix & Before/After Impact (`ba902f1`)

- Introduced typed `OptionDelta` so call/put delta sign conventions cannot be mixed up. On `2025-07-21..25`, put calendars moved from 0 trades (`NoIVSurface`) to live results (`0.25`-delta `-$224.17`, `0.50`-delta `+$406.14`, `delta-scan linear` `+$1,005.03`).
- Wired `--vol-model svi` consistently into both strike-space and delta-space reads (using Brent root-finding for SVI strike inversion). After `ba902f1`, `delta-scan linear` (`$1,005.03` on 8 trades) and `delta-scan svi` (`$325.73` on 2 trades) genuinely diverge instead of silently returning identical linear results.
- Replaced non-convergence returns and `NaN`/`inf` leaks with explicit `None`/errors and true Durrleman butterfly-arbitrage checks.

## How to Reproduce

Compare `bcf23f1` (before) vs. `ba902f1` (after):

```bash
# Unit/regression tests covering OptionDelta, SVI strike/delta reads, and Durrleman g(k):
cargo test --locked -p cs-analytics

# CLI reproduction (requires local market/earnings data):
# 1) Put-delta calendar (fails with NoIVSurface on bcf23f1; trades on ba902f1):
cargo run --locked -q -p cs-cli --bin cs -- backtest \
  --conf configs/reference.toml --option-type put --selection delta --target-delta 0.25 \
  --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel

# 2) Linear vs SVI delta-scan (identical on bcf23f1; $1,005.03/8 trades vs $325.73/2 trades on ba902f1):
cargo run --locked -q -p cs-cli --bin cs -- backtest \
  --conf configs/reference.toml --option-type put --selection delta-scan --vol-model svi \
  --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel
```

## Why It Makes a Good AI Training Task

- Bundles three classic quant-engineering failure modes in one compact diff: **sign-convention mismatch**, **no-op CLI/model switch**, and **trivially-true mathematical guard** masquerading as an arbitrage check.
