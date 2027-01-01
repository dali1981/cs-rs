# 04: Missing-Quote Parity Fallback & Calendar-Arb Clamping Manufacturing Phantom P&L

- **Category:** Options Pricing, Market Microstructure & Fail-Loud Discipline
- **Difficulty:** Hard (microstructure + term-structure economics + silent-fallback hazard)
- **Git Provenance (survives branch deletion):**
  - **Branch:** `fix/trustworthy-results`
  - **Fix commit (`PRC-03`, S02):** `bcf23f1` (`bcf23f1ebc2ca5c5e3353b2a82a21d143cea9c9f`, *"fix(analytics,pricing,position): remove substitute IV, Greek and parity values (PRC-03,PRC-04,PRC-06,STR-11)"*; before: `bcf23f1~1`)
  - **A/B impact study audit:** [`work/archived/2026-11-30-01-backtest-pricing-selection-and-pnl-attribution/audits/AUDIT-2026-11-30-s04-ab-impact-study.md`](../archived/2026-11-30-01-backtest-pricing-selection-and-pnl-attribution/audits/AUDIT-2026-11-30-s04-ab-impact-study.md)
- **Primary Sources:**
  - [`work/review/2026-12-26/01-cleanup/03-analytics-and-pricing.md`](../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md) (`PRC-03`, `PRC-04`)
  - [`work/archived/2026-12-26-01-cleanup-01-trustworthy-results/STATUS.md`](../archived/2026-12-26-01-cleanup-01-trustworthy-results/STATUS.md) (S02)

## Plain-English Summary

When an option leg has no print in the pricing window, or when a noisy deep-ITM print inverts a calendar spread's variance, it is tempting to add a "helpful" fallback so more trades succeed. In Q3 2025 pre-earnings calendar spreads (`7 → 2d`, 303 baseline trades, `$5,951.11` P&L), two such fallbacks **dramatically increased backtest P&L — entirely through synthetic artifacts**:

### 1. `OppositeTypeParity` Missing-Quote Fallback (`+$661.55` Spurious P&L)
- Rescuing 4 missing exit calls (`HCA`, `BAX`, `JLL`, `SRE`) via put-call parity (`OppositeTypeParity`) lifted total P&L by **`+$716.10`** (`$6,667.20`) vs. only **`+$72.98`** (`$6,024.09`) with `SameDaySameTypePrint`.
- **Why it lied:** Only **one expiration** of puts had printed in the 15-minute exit window, so `OppositeTypeParity` assigned the exact same flat IV to both calendar legs (`iv_short_exit == iv_long_exit`), **erasing pre-earnings term-structure backwardation**.
- Single-trade example (`HCA`): `OppositeTypeParity` set `iv_s = iv_l = 39.89%` → `+$372.39`, while `SameDaySameTypePrint` gave `38.29% / 30.88%` → `-$77.73` — a **`+$450.12`** upward bias (`+$661.55` across the 4 rescued trades).
- Separately (`PRC-03`), before `bcf23f1`, `IVSurface::get_iv` silently borrowed opposite-type IV even when `MissingQuotePolicy::Error` was configured.

### 2. Deep-ITM 1-DTE Noise + `CalendarArbPolicy::Clamp` (`+$313.73` to `+$985.00` Synthetic Profit)
- **Deep-ITM IV blowup (`B` / Barrick Gold):** Spot rallied `+8.91%`, pushing a 1-DTE `21.5C` deep ITM where `$0.05–$0.10` bar noise against near-zero vega inverted BS IV to **`131.54%`** (vs. `39.56%` on the 8-DTE long leg), inverting total variance ($\sigma_1^2 T_1 = 0.00474 > \sigma_2^2 T_2 = 0.00343$) and pricing the exit at `-$2.80` vs. raw print spread `+$10.00`.
- **Silent clamping trap (`CalendarArbPolicy::Clamp`):** Clamping $\sigma_1 = \sqrt{\sigma_2^2 T_2 / T_1}$ repaired 3 inverted exits (`+$14.93`), **but also silently clamped 5 inverted entries** (`RBLX`, `CBOE`, `ABNB`, `DDOG`, `LEN`) that the baseline rightly rejected via `ENTRY_VALIDATION_FAILED`, manufacturing **`+$313.73`** (pre-calendar) and **`+$985.00`** (cross-calendar: `FSLR`, `MPLX`, `TLN`) of phantom profit.

## How to Reproduce

1. **Unit/regression verification of `PRC-03` (no silent opposite-type fallback):**
   Check out `bcf23f1~1` (before) vs. `bcf23f1` (after) and run:
   ```bash
   cargo test --locked -p cs-analytics -p cs-pricing
   ```
   Inspect `git show bcf23f1 -- cs-analytics/src/iv_surface.rs cs-pricing/src/` to see the silent opposite-type borrow and `0.30` substitute IV removals.
2. **A/B policy comparison (requires Q3 2025 market data):**
   Run pre-earnings calendars with `--missing-quote-policy error` vs. `--missing-quote-policy opposite-type-parity` and `--calendar-arb-policy allow` vs. `--calendar-arb-policy clamp` (see exact commands and per-trade tables in [`AUDIT-2026-11-30-s04-ab-impact-study.md`](../archived/2026-11-30-01-backtest-pricing-selection-and-pnl-attribution/audits/AUDIT-2026-11-30-s04-ab-impact-study.md)).

## Why It Makes a Good AI Training Task

- Illustrates the #1 backtest trap: a "helpful" fallback that boosts headline P&L by silently destroying the trade's economic structure (flattening backwardation on calendars or rescuing invalid entries).
- Tests whether an agent enforces fail-loud defaults (`MissingQuotePolicy::Error`), tags degraded pricing explicitly in outputs, and audits per-trade deltas whenever P&L jumps.
