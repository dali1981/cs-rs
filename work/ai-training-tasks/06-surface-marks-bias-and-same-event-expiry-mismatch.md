# 06: Surface Marks Bias, Same-Event Expiry Mismatch & Diffusive Jump Dilution

- **Category:** Empirical Validation, Multi-Vehicle Payoff Identities & Event Volatility Scaling
- **Difficulty:** Hard (empirical diagnostics + multi-structure accounting invariants)
- **Git Provenance (survives branch deletion):**
  - **Same-event expiry fix (`STR-02`, S01):** branch `fix/trustworthy-results`, commits `d835fc3` (`d835fc397a0a1e79ecc8406e4a69bb6a078a8ad1`) and `c447350` (`c44735005cfc95d3634c3d4df9b53d6121875d1c`; before: `d835fc3~1`)
  - **Empirical audit reports:** [`AUDIT-2026-12-23-strategy-recap-and-organic-hypothesis-diagnostics.md`](../archived/2026-12-23-01-signals-01-signal-structure-decoupling/audits/AUDIT-2026-12-23-strategy-recap-and-organic-hypothesis-diagnostics.md) and [`AUDIT-hypothesis-mechanism-scorecard.md`](../archived/2026-12-23-01-signals-03-hypothesis-mechanism-first-validation/audits/AUDIT-hypothesis-mechanism-scorecard.md)
- **Primary Sources:**
  - [`work/review/2026-12-26/01-cleanup/04-strategy-and-position.md`](../review/2026-12-26/01-cleanup/04-strategy-and-position.md) (`STR-02`)
  - [`work/archived/2026-12-26-01-cleanup-01-trustworthy-results/STATUS.md`](../archived/2026-12-26-01-cleanup-01-trustworthy-results/STATUS.md) (S01)

## Plain-English Summary

Three interlocking research and modeling traps discovered while validating multi-vehicle earnings strategies (`cs matrix`):

### 1. Surface Marks Flattering Long Straddles (`straddle-long` Flips Sign)
- In Q3 2025 pre-earnings runs, `straddle-long` loses overall (`-$5,734.53`) and loses heavily when every leg is priced from real market prints (`all_print == True`, `n = 47`: **`-$92.26/trade`**, $t = -2.63$, `20.8%` win rate).
- Restricting to trades with at least one surface-interpolated mark (`any_surface == True`, including 25 trades with exit IV `> 200%`) flips `straddle-long` sharply **positive (`+$16,058.57`, $t = +2.10$)**.
- **Lesson:** Always stratify backtest P&L by **quote provenance** (`all_print` vs. `any_surface`) before trusting a positive backtest on illiquid or event-day options.

### 2. Same-Event Expiry Mismatch Breaking Payoff Identities (`STR-02`)
- **Before (`d835fc3~1`):** `Straddle` used `min_straddle_dte` (default `7`) while `IronButterfly`, `Strangle`, `Butterfly`, and `Vertical` used `min_short_dte` (default `3`). On an option chain with 4-DTE and 11-DTE expiries, `straddle-short` picked 11 DTE while `iron-butterfly-short` picked 4 DTE — silently turning the algebraic identity `straddle-short - iron-butterfly-short = strangle-short` into an accidental cross-term-structure comparison!
- **After (`d835fc3` + `c447350`):** Shared `ExpirySchedule` resolved once per event (`matrix_rows = 51`, `mismatches = {}`, exact algebraic identity `$2,134.99 - $848.62 = $1,286.37`).

### 3. Diffusive $\sqrt{H/252}$ Scaling Diluting 1-Night Earnings Jumps
- Estimating the implied 1-night earnings move as $S_0 \cdot \text{IV}_{\text{front}} \cdot \sqrt{H / 252}$ spreads a discrete 1-night jump across all remaining `DTE_front` days whenever `DTE_front > H`, making only `49.5%` of realized moves look `< 1.0x` implied — whereas comparing against the actual ATM straddle-implied move shows **`73.5% < 1.0x`** (the real earnings-vol risk premium).

## How to Reproduce

1. **Same-event expiry identity (`STR-02`):**
   Compare `d835fc3~1` (before) vs. `c447350` (after):
   ```bash
   cargo test --locked -p cs-strategy -p cs-backtest
   ```
   And on local market data, run `cs matrix --vehicles straddle-short,iron-butterfly-short,strangle-short ...` and verify that all three vehicles select identical expiries per event and satisfy `straddle_short_pnl - iron_butterfly_short_pnl == strangle_short_pnl`.
2. **Surface-mark bias & jump dilution:**
   See the exact Q3 2025 notebook diagnostics and tables in [`AUDIT-2026-12-23-strategy-recap-and-organic-hypothesis-diagnostics.md`](../archived/2026-12-23-01-signals-01-signal-structure-decoupling/audits/AUDIT-2026-12-23-strategy-recap-and-organic-hypothesis-diagnostics.md) and [`AUDIT-hypothesis-mechanism-scorecard.md`](../archived/2026-12-23-01-signals-03-hypothesis-mechanism-first-validation/audits/AUDIT-hypothesis-mechanism-scorecard.md).

## Why It Makes a Good AI Training Task

- Tests whether an agent checks **model-free algebraic invariants** (`straddle - iron_butterfly = strangle`), **quote-provenance stratification** (`all_print` vs. `any_surface`), and **discrete-event vs. diffusive volatility scaling** rather than accepting aggregate backtest numbers at face value.
