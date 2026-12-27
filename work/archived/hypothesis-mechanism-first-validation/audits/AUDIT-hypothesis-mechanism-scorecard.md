# Empirical Audit: Hypothesis-First Mechanism & Payoff Scorecard (FY2025)

- **Date:** 2026-12-23
- **Implements Spec:** [`SPEC-hypothesis-mechanism-first-validation.md`](../../../specs/SPEC-hypothesis-mechanism-first-validation.md) (§1–§3)
- **Session:** [`S02-hypothesis-first-explorer-and-report.md`](../sessions/S02-hypothesis-first-explorer-and-report.md)
- **Explorer:** `notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp.py`–`06_h6_earnings_directional_drift.py` + [`notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py`](../../../../notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py)
- **Compute Engine:** Native Rust via PyO3 FFI (`cs_rust`) — zero duplicated pricing or statistical math in Python.
- **Output Artifacts (self-contained):** `notebooks/hypothesis_mechanism/output/{unfiltered,largecap-10b,figures,tables}/` (copied from `~/cs-rs-defects/results/hypothesis-mechanism-fy2025/` and `~/cs-rs-defects/results/pure-signal-risk-allocation/multi-quarter/`)
  - Unfiltered FY2025 matrices reused from `~/cs-rs-defects/results/pure-signal-risk-allocation/multi-quarter/` (`has_daily_attr = 0.0%`; re-evaluated with updated `cs evaluate --cost-ladder --drops`).
  - `$10B+` Large-Cap FY2025 matrices freshly generated with `--min-market-cap 10B --min-exit-dte 1 --wing-pct 0.05 --attribution --drops-output --daily-marks-output` (`18,509 → 3,586` events; `has_daily_attr = 99.9%` pre, `100.0%` cross).

---

## 0. Verification & Strict CLI ↔ PyO3 FFI Parity (`atol = 1e-12`)

Unconditional payoff/inference/cost-stress statistics run on **ALL Stage-1 clean trades** per vehicle (and identically on ALL clean `all_print == True` trades); conditional mechanism→payoff evaluations join the deduplicated event-level reference series by `(symbol, earnings_date)` with `Miss n = 0` across `$10B+` H3/H5.

| Universe | Window | Vehicles | `max \|mean\|` | `max \|mean_win\|` | `max \|mean_loss\|` | `max \|payoff_r\|` | `max \|t(cl)\|` | `max \|dsr\|` | `max \|be_hs\|` | `max \|pp_mean\|` | `n/w/l` mismatches |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Unfiltered | `pre` | 11 | `1.39e-17` | `1.11e-16` | `1.11e-16` | `8.88e-16` | `8.33e-16` | `1.67e-16` | `0.00e+00` | `0.00e+00` | `0` |
| Unfiltered | `cross` | 11 | `4.16e-17` | `2.22e-16` | `1.11e-16` | `4.44e-16` | `2.66e-15` | `1.67e-16` | `0.00e+00` | `0.00e+00` | `0` |
| `$10B+` | `pre` | 11 | `2.78e-17` | `1.11e-16` | `5.55e-17` | `4.44e-16` | `8.88e-16` | `2.78e-16` | `0.00e+00` | `0.00e+00` | `0` |
| `$10B+` | `cross` | 11 | `2.78e-17` | `5.55e-17` | `1.11e-16` | `4.44e-16` | `1.33e-15` | `2.50e-16` | `0.00e+00` | `0.00e+00` | `0` |

> **Table Conventions:** Returns are unit returns on unavoidable 100× minimum capital ($C_{\min}$). `CVaR95 Loss%` is unsigned positive *loss magnitude* (matching Rust `ReturnDistributionSummary::cvar_95`). `BE hs%` is the exact breakeven half-spread on leg mid above `$0.65`/leg-side commission. `PP Mean%` / `PP t(cl)` run on ALL clean `all_print == True` rows (no surface/parity marks). Verdict rules: `fired_rate >= 50%` (35% floor for H4 tail convexity); H3 supports dual-confirmation via exact ATM straddle-implied `< 1.0×` or IV crush `ΔIV < 0`; `Capturable` requires `Mean% > 0` AND `BE hs% >= +1.0%` AND `PP Mean% > 0`.

---

## 1. Executive Summary (Plain English)

| ID | Plain-English Market Idea | Mechanism True? (FY2025 `$10B+`) | Best Instrument (`$10B+`) | Automated Verdict |
|---|---|---|---|---|
| **H1** | IV rises in the 5 trading days before earnings (`7→2d`) | **YES** (`86.7%` of events, mean `+20.65 vp` / `+36.31%` rel) | `calendar-put` (`+10.16%`, `t=2.01`, `BE hs +0.39%`, `PP +3.84%`, `PP t=0.60`) | **Mechanism True — Marginal/Gross Only (`<1% hs`)** |
| **H2** | Pre-earnings stocks move less than implied (`7→2d`) | **YES** (`86.0% < 1.0×` diffusive implied, median `0.44×`) | `strangle-short` (`+0.52%`, `BE hs +0.66%`, `PP +1.59%`, `PP t=2.60`) | **Mechanism True — Marginal/Gross Only (`<1% hs`)** |
| **H3** | Cross-earnings IV crush exceeds realized jump (`-1→+1d`) | **YES (exact market-priced & crush):** diffusive `<1.0×` is `49.5%`, **ATM straddle-implied `<1.0×` is `73.5%`** (median `0.57×`), **`ΔIV < 0` is `91.0%`** | `strangle-short` (`+1.06%`, `BE hs +2.15%`, `+1%hs +0.45%`, `PP +7.35%`, `PP t=6.20`) & `straddle-short` (`+0.96%`, `t=2.50`, `BE hs +1.32%`, `+1%hs +0.19%`, `PP +6.13%`, `PP t=7.65`) | **Mechanism True [2nd-confirmed] & Capturable (`>1% hs + PP`)** *(caveat: low DSR `0.14–0.17`, short skew/kurtosis, `CVaR95 Loss 44%–64%`)* |
| **H4** | Cross-earnings fat-tail jumps pay for long vol (`-1→+1d`) | **Diffusive tail `50.5% > 1.0×`; exact ATM straddle-implied `> 1.0×` only `26.5%`** (`9.9% > 1.5×`, `3.7% > 2.0×`) | `straddle-long` (`-1.64%`, `BE hs -1.10%`, `PP -19.29%`, `PP t=-7.23`) | **Mechanism True — Payoff Eaten** *(under diffusive proxy; straddle-implied shows market prices jumps well)* |
| **H5** | Cross-earnings front-IV collapses (`-1→+1d`), helping short-front / long-back vega relative to rising-IV events | **YES** (`91.0% ΔIV < 0`, mean `-17.12 vp`); **`Δ(F-X) = +37.68%` to `+51.92%`** | `calendar-call` (`+0.28%`, `BE hs -0.10%`, `PP +10.83%`); `calendar-put` (`-11.96%`, `t=-3.57`) | **Mechanism True — Payoff Eaten** (`calendar-put`, `calendar-straddle`) / **Marginal/Gross Only** (`calendar-call`) |
| **H6** | Stocks drift directionally before/across earnings | **Weak Pre / Coin-Flip Cross** (`56.1% > 0` pre; `50.0% > 0` cross) | `cross:vertical-call-long` (`+8.60%`, `t=2.30`, `BE hs +0.96%`, `PP +3.09%`, `PP t=0.55`) | **Mechanism False / Marginal (`<1% hs`)** |

**Headline Takeaway:** Two findings stand out sharply in FY2025:
1. **Why diffusive `sqrt(H/252)` misled H3/H4:** Using `S_0 * atm_iv_front * sqrt(H/252)` dilutes a 1-night earnings jump whenever `DTE_front > H`, producing `49.5% < 1.0×`. Measuring against the **exact ATM straddle-implied move** (`|entry_net_cost| / 100.0`) flips the picture to **`73.5% < 1.0×`** (`74.3%` unfiltered) with only **`26.5% > 1.0×`** (`3.7% > 2.0×`) — directly matching `straddle-short`'s `63.4%` win rate and `strangle-short`'s `67.6%` win rate!
2. **Liquidity filter transforms cross-earnings short vol:** Moving from Unfiltered to `$10B+` flips `straddle-short` from `-0.16%` (`BE hs -0.80%`) to `+0.96%` (`t=2.50`, `BE hs +1.32%`, `+1%hs +0.19%`, `PP +6.13%`, `PP t=7.65`), and boosts `strangle-short` from `+0.06%` to **`+2.15%` BE hs** (`+1%hs +0.45%`, `+2%hs +0.06%`, `PP +7.35%`, `PP t=6.20`). **Caveats:** DSR across 11 trials is `0.14–0.17`, tail risk is severe (`CVaR95 Loss = 44.2%–64.4%`), and Polygon trade bars lack NBBO quotes — OOS (2023–2024) + real closing spreads are required before promoting H3.

---

## 2. H1 — Pre-Earnings IV Ramp (`7→2d`)

*"Implied volatility increases in the 5 trading days before earnings."*

### Mechanism Distribution (deduplicated per `(symbol, earnings_date)`)

| Universe | Metric | `n_events` | `% > 0` | Mean | Median | Mean(`>0`) | Mean(`<0`) | `p5` | `p25` | `p75` | `p95` |
|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Unfiltered | `ΔIV` (`iv_exit - iv_entry`) | 2,790 | **83.8%** | `+22.08 vp` | `+15.66 vp` | `+28.52 vp` | `-11.14 vp` | `-10.72 vp` | `+3.70 vp` | `+33.76 vp` | `+79.85 vp` |
| **`$10B+`** | `ΔIV` (`iv_exit - iv_entry`) | 1,625 | **86.7%** | `+20.65 vp` | `+15.06 vp` | `+24.75 vp` | `-6.14 vp` | `-4.99 vp` | `+4.25 vp` | `+31.42 vp` | `+68.02 vp` |
| **`$10B+`** | `ΔIV / iv_entry` | 1,625 | **86.7%** | `+36.31%` | `+30.54%` | `+43.75%` | `-12.17%` | `-11.98%` | `+10.67%` | `+55.67%` | `+95.43%` |

### Unconditional Payoff, Pure-Print & Conditional Greeks (`$10B+`, `has_daily_attr = 99.9%–100.0%`)

| Vehicle | Clean (`Fill%`) | PP `n` (`%`) | Win% | PayoffR | Mean% | `t(cl)` | DSR | BE hs% | `+1%hs%` | PP Mean% (`PP t`) | `DailyAttr%` | `Vega$` (`Fired` / `Failed`) | `Theta\|Fired` | `Gamma\|Fired` | `Unexp\|Fired` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `straddle-long` | 1,553 (43.6%) | 134 (8.6%) | 41.4% | 1.54 | +0.82% | 0.77 | 0.27 | +0.12% | -1.77% | -5.19% (`-2.35`) | 99.9% | `-$58.46` (`-$26.39` / `-$283.13`) | `-$391.59` | `+$114.02` | `+$351.00` |
| `strangle-long` | 506 (14.7%) | 245 (48.4%) | 33.4% | 1.71 | -2.46% | -0.88 | 0.12 | -1.68% | -5.30% | -8.25% (`-3.70`) | 100.0% | `-$133.05` (`-$132.36` / `-$152.68`) | `-$477.43` | `+$127.35` | `+$469.89` |
| `calendar-call` | 768 (32.1%) | 75 (9.8%) | 43.6% | 1.63 | +5.21% | 2.15 | 0.57 | +0.14% | -19.31% | +2.24% (`0.45`) | 99.9% | `+$49.17` (`+$61.57` / `-$62.02`) | `+$130.86` | `-$18.11` | `-$199.64` |
| `calendar-put` | 714 (28.8%) | 44 (6.2%) | 37.1% | 2.30 | +10.16% | 2.01 | 0.58 | +0.39% | -12.36% | +3.84% (`0.60`) | 99.9% | `-$32.07` (`-$32.20` / `-$30.55`) | `+$125.18` | `-$21.28` | `-$173.89` |
| `calendar-straddle` | 887 (30.1%) | 35 (3.9%) | 42.3% | 1.75 | +6.17% | 2.24 | 0.56 | +0.13% | -20.89% | +8.86% (`1.77`) | 100.0% | `-$41.82` (`-$33.30` / `-$142.76`) | `+$231.15` | `-$33.29` | `-$259.10` |

**Diagnosis:** The IV ramp is unequivocally real (`86.7%` of `$10B+` events), yet long vol loses to theta decay and negative pure-print returns (`PP t = -2.35` / `-3.70`), while calendars collapse to `-12.4%` to `-20.9%` at `+1%` half-spread and rely on `90%+` surface-interpolated legs.

---

## 3. H2 — Pre-Earnings Calm Drift (`7→2d`, Theta > Gamma)

*"Before earnings, stocks move less than implied so selling vol or pinning collects theta."*

- **Mechanism (`$10B+`, `n=1,625`):** `86.0% < 1.0×` diffusive implied (`4.0% > 1.5×`, `1.2% > 2.0×`, median `0.44×`, mean `0.55×`). Unfiltered (`n=2,792`): `85.6% < 1.0×`, median `0.44×`.

| Vehicle | Clean (`Fill%`) | PP `n` (`%`) | Win% | PayoffR | Mean% | `t(cl)` | BE hs% | `+1%hs%` | PP Mean% (`PP t`) | `DailyAttr%` | `Vega$` (`Fired` / `Failed`) | `Theta\|Fired` | `Gamma\|Fired` | `Unexp\|Fired` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `strangle-short` | 528 (14.7%) | 256 (48.5%) | 66.9% | 0.57 | +0.52% | 0.85 | +0.66% | -0.16% | +1.59% (`2.60`) | 100.0% | `+$127.73` (`-$8.02` / `+$1,046.03`) | `+$447.21` | `-$102.23` | `-$261.58` |
| `straddle-short` | 1,565 (43.6%) | 136 (8.7%) | 58.5% | 0.68 | -0.13% | -0.39 | -0.51% | -0.92% | +1.49% (`2.15`) | 99.9% | `+$58.24` (`-$19.22` / `+$536.87`) | `+$368.57` | `-$98.37` | `-$206.46` |
| `iron-butterfly-short` | 425 (14.7%) | 78 (18.4%) | 49.9% | 1.12 | +1.69% | 0.67 | -0.07% | -21.15% | +0.59% (`0.17`) | 100.0% | `+$8.05` (`-$13.20` / `+$157.14`) | `+$70.85` | `-$18.78` | `-$30.57` |
| `butterfly-call-long` | 358 (11.8%) | 62 (17.3%) | 46.1% | 1.16 | -0.08% | -0.02 | -0.11% | -31.69% | +6.40% (`0.94`) | 100.0% | `-$19.38` (`-$26.36` / `+$25.71`) | `+$78.27` | `-$17.95` | `-$37.85` |

**Diagnosis:** Stocks stay calmer than implied `86.0%` of the time before earnings, **but H1's IV ramp works directly against short vega**, and the `14%` move-through tail eats the edge below `+1%` half-spread (`strangle-short` best at `BE hs +0.66%`).

---

## 4. H3 — Cross-Earnings IV Crush > Realized Jump (`-1→+1d`)

*"Across earnings, options overprice the announcement jump so IV crush exceeds the stock move."*

### Why Diffusive `sqrt(H/252)` Understates 1-Night Earnings Jumps
In `cs-position`, `expected_move_100x = 100 * S_0 * atm_iv_front * sqrt(H / 252)` smears the single-night announcement variance evenly across all remaining days to front expiry (`DTE_front`). Whenever `DTE_front > H` (here `H = 2` trading days while `DTE_front` is typically 5–30 days), the diffusive proxy **systematically understates the market's true event-day move** (e.g., `RPM`: diffusive `$4.14` vs. ATM straddle cost `$7.00`; `STZ`: `$8.74` vs. `$16.75`). Measuring against the **exact ATM straddle-implied move** (`|entry_net_cost_straddle| / 100.0`) removes diffusive dilution completely.

### Dual Mechanism Distribution (deduplicated per `(symbol, earnings_date)`)

| Universe | Diffusive `< 1.0×` (`>1.5×` / `>2.0×`) | **ATM Straddle-Implied `< 1.0×`** (`>1.5×` / `>2.0×`) | Straddle Ratio Mean / Median (`p95`) | **IV Crush `ΔIV < 0`** (Mean / Median) |
|---|---:|---:|---:|---:|
| Unfiltered (`n=3,514` / `3,370` strad) | `48.5%` (`35.1%` / `22.2%`) | **`74.3%`** (`10.8%` / `4.3%`) | `0.72×` / `0.57×` (`1.91×`) | **`87.8%`** (`-19.74 vp` / `-16.39 vp`) |
| **`$10B+` (`n=1,933` / `1,847` strad)** | `49.5%` (`33.9%` / `20.4%`) | **`73.5%`** (`9.9%` / `3.7%`) | `0.72×` / `0.57×` (`1.80×`) | **`91.0%`** (`-17.12 vp` / `-13.96 vp`) |

### Unconditional Payoff, Cost Stress & Pure-Print (`$10B+`, `ALL clean trades`)

| Vehicle | Clean (`Fill%`) | PP `n` (`%`) | Win% | PayoffR | Mean% | Med% | `CVaR95 Loss%` | `t(cl)` | DSR | BE hs% | `+1%hs%` | PP Mean% (`PP t`) | Automated Verdict |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---|
| `straddle-short` | 1,847 (51.5%) | 193 (10.4%) | **63.4%** | 0.69 | **+0.96%** | +4.29% | 44.22% | **2.50** | 0.17 | **+1.32%** | **+0.19%** | **+6.13% (`7.65`)** | **True [2nd-confirmed] & Capturable** |
| `strangle-short` | 887 (24.7%) | 374 (42.2%) | **67.6%** | 0.55 | **+1.06%** | +5.44% | 64.44% | 1.33 | 0.14 | **+2.15%** | **+0.45%** | **+7.35% (`6.20`)** | **True [2nd-confirmed] & Capturable** |
| `iron-butterfly-short` | 666 (24.7%) | 151 (22.7%) | 51.1% | 1.37 | +10.88% | +2.66% | 98.20% | 3.16 | 0.44 | +0.47% | -8.67% | +33.10% (`5.33`) | True [2nd-confirmed] — Marginal (`<1% hs`) |
| `butterfly-call-long` | 569 (20.3%) | 86 (15.1%) | 50.1% | 1.42 | +10.77% | +0.01% | 97.58% | 3.14 | 0.48 | +0.33% | -15.69% | +40.13% (`4.44`) | True [2nd-confirmed] — Marginal (`<1% hs`) |

### Event-Aligned Conditional Payoff & Greek Attribution (`$10B+`, `Miss n = 0`)

| Vehicle | `Ret\|<1×` (Win%) | `Ret\|>=1×` (Win%) | `Δ(F-X)` | `DailyAttr%` | `Delta$` | `Gamma$` | `Theta$` | `Vega$` (`Fired` / `Failed`) | `Unexp$` (`Fired`) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `straddle-short` | +9.81% (94.5%) | -7.65% (33.1%) | **+17.47%** | 99.9% | `+$16.23` | `-$103.95` | `+$144.09` | `+$191.52` (`+$215.94` / `+$167.74`) | `-$164.23` (`+$95.40`) |
| `strangle-short` | +13.46% (98.4%) | -11.71% (35.9%) | **+25.18%** | 100.0% | `+$33.23` | `-$104.01` | `+$313.78` | `+$61.86` (`+$106.91` / `+$15.47`) | `-$236.90` (`+$0.57`) |
| `iron-butterfly-short` | +56.70% (80.9%) | -38.65% (18.8%) | **+95.36%** | 100.0% | `+$27.66` | `-$32.33` | `+$79.87` | `+$24.89` (`+$50.27` / `-$2.57`) | `-$34.14` (`+$46.20`) |
| `butterfly-call-long` | +55.16% (79.7%) | -40.88% (15.6%) | **+96.04%** | 100.0% | `+$40.49` | `-$36.25` | `+$68.10` | `+$7.18` (`+$17.97` / `-$5.38`) | `-$17.74` (`+$75.61`) |

*(Unfiltered FY2025 comparison: `straddle-short -0.16%`, `BE hs -0.80%`; `strangle-short +0.33%`, `BE hs +0.06%`. Note: `strangle-short` `$10B+` even stays `+0.06%` at `+2%` half-spread, though `DSR = 0.14–0.17` across 11 trials and heavy negative skew `-2.13` / `-2.81` demand OOS + real NBBO spread testing.)*

---

## 5. H4 — Cross-Earnings Fat-Tail Jump / Cheap Convexity (`-1→+1d`)

*"Across earnings, surprise moves exceed implied move enough to pay for long vol."*

- **Diffusive vs. Exact ATM Straddle-Implied Tails:**
  - Unfiltered: diffusive `>1.0×` = `51.5%` (`35.1% > 1.5×`, `22.2% > 2.0×`) vs. **ATM straddle-implied `>1.0×` = `25.7%`** (`10.8% > 1.5×`, `4.3% > 2.0×`).
  - **`$10B+`**: diffusive `>1.0×` = `50.5%` (`33.9% > 1.5×`, `20.4% > 2.0×`) vs. **ATM straddle-implied `>1.0×` = `26.5%`** (`9.9% > 1.5×`, `3.7% > 2.0×`).
- **Instruments (`$10B+`):**
  - `straddle-long` (`n=1,833`, `DailyAttr 99.9%`): `Win 36.6%`, `PayoffR 1.59`, `Mean -1.64%`, `Med -15.82%`, `CVaR95 Loss 59.60%`, `BE hs -1.10%`, **`PP -19.29%` (`PP t=-7.23`)**. Greeks: `Gamma +$104.71`, `Theta -$145.13`, `Vega -$193.00` (`Fired -$168.68` / `Failed -$218.16`), `Unexp +$165.42` (`Fired +$418.73`).
  - `strangle-long` (`n=832`, `DailyAttr 100.0%`): `Win 33.5%`, `PayoffR 1.79`, `Mean -4.00%`, `Med -42.69%`, `CVaR95 Loss 96.78%`, `BE hs -2.55%`, **`PP -35.86%` (`PP t=-7.80`)**. Greeks: `Gamma +$110.25`, `Theta -$332.75`, `Vega -$65.81` (`Fired -$16.18` / `Failed -$115.20`), `Unexp +$251.78` (`Fired +$505.85`).
- **Verdict:** **Mechanism True — Payoff Eaten.** (Once evaluated against the exact ATM straddle price, only `26.5%` of `$10B+` earnings exceed implied move — consistent with heavy long-vol losses.)

---

## 6. H5 — Cross-Earnings Front-IV Collapse (`-1→+1d`)

*"Across earnings, front-expiry IV collapses harder than back-expiry IV (benefiting short-front / long-back vega unless jump gamma & back-IV crush dominate)."*

**Sign Correction (Review Fix C1):** A **long** calendar spread (short front expiry, long back expiry) has `∂V/∂σ_front = -Vega_front < 0` and `∂V/∂σ_back = +Vega_back > 0`. It is **LONG front-IV collapse (relative to back IV)** and **SHORT earnings spot-jump gamma + parallel/back-IV crush** — NOT short front-IV crush. The empirical conditional spread proves this directly: long calendars outperform events where IV rises by **`+37.7pp` to `+51.9pp`**!

- **Mechanism (`$10B+`, `n=1,933`):** **`91.0% ΔIV < 0`** (mean `-17.12 vp`, median `-13.96 vp`, `p5 -50.32 vp`, `p95 +4.62 vp`). Unfiltered (`n=3,514`): `87.8% < 0`, mean `-19.74 vp`.

| Vehicle (`$10B+`) | Clean (`Fill%`) | PP `n` (`%`) | Win% | Mean% | `t(cl)` | BE hs% | `+1%hs%` | PP Mean% (`PP t`) | `Ret\|ΔIV<0` | `Ret\|ΔIV>=0` | **`Δ(F-X)`** | `Theta$` | `Vega$` (`Fired` / `Failed`) | `Unexp\|Fired` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `calendar-call` | 1,011 (38.9%) | 132 (13.1%) | 44.0% | +0.28% | 0.12 | -0.10% | -18.23% | +10.83% (`2.16`) | +2.87% | -35.16% | **+38.03%** | `+$133.54` | `-$45.22` (`-$52.41` / `+$53.05`) | `-$84.36` |
| `calendar-put` | 901 (35.3%) | 64 (7.1%) | 35.1% | -11.96% | -3.57 | -0.86% | -29.86% | +25.96% (`3.18`) | -9.58% | -47.26% | **+37.68%** | `+$142.10` | `-$156.29` (`-$154.29` / `-$185.81`) | `-$47.24` |
| `calendar-straddle` | 1,150 (36.8%) | 54 (4.7%) | 40.4% | -5.97% | -2.29 | -0.47% | -27.65% | +19.44% (`2.65`) | -2.41% | -54.33% | **+51.92%** | `+$242.07` | `-$177.86` (`-$183.81` / `-$97.15`) | `-$99.71` |

*(Open schema note: `atm_iv_front_exit` / `atm_iv_back_exit` are not yet exported on `StructuredMatrixRow`, so H5 measures front-weighted trade `iv_change` rather than `Δ(iv_term_diff)`. Note also the strong pure-print selection anomaly: the `4.7%–13.1%` `all_print` subset is strongly positive `+10.8%` to `+26.0%`, `PP t = 2.16–3.18`, opposite the full-sample bleed — diagnose leg-level surface/print bias before trading calendar symmetry.)*

---

## 7. H6 — Earnings Directional / Skew Drift (`7→2d` & `-1→+1d`)

*"Stocks systematically drift up or down before or across earnings."*

| Universe | Window | `% > 0` | Mean `spot_ret` | Median | `vertical-call-long` Mean% (`BE hs%`, `PP%`, `PP t`) | `vertical-put-long` Mean% (`BE hs%`, `PP%`, `PP t`) |
|---|---|---:|---:|---:|---:|---:|
| Unfiltered | `pre` (`7→2d`) | `50.2%` | `-0.24%` | `+0.04%` | `+0.38%` (`-0.16%`, `+2.68%`, `0.65`) | `+2.86%` (`+0.14%`, `-20.82%`, `-5.16`) |
| **`$10B+`** | `pre` (`7→2d`) | **`56.1%`** | `+0.72%` | `+0.68%` | `+3.40%` (`+0.21%`, `+3.34%`, `0.79`) | `+1.04%` (`-0.07%`, `-22.68%`, `-5.67`) |
| Unfiltered | `cross` (`-1→+1d`) | `47.8%` | `-0.02%` | `-0.45%` | `+6.11%` (`+0.58%`, `+0.29%`, `0.05`) | `+7.76%` (`+0.83%`, `+0.72%`, `0.12`) |
| **`$10B+`** | `cross` (`-1→+1d`) | **`50.0%`** | `+0.37%` | `+0.00%` | `+8.60%` (`+0.96%`, `+3.09%`, `0.55`) | `+2.55%` (`+0.16%`, `-5.46%`, `-0.91`) |

**Diagnosis:** No durable directional drift (`50.0%` cross, modest `56.1%` pre-earnings upward drift in `$10B+` during a bullish 2025 tape). `cross:vertical-call-long` stays just below `+1%` half-spread (`+0.96%` BE hs, `+1%hs -0.26%`, `DSR 0.24`, `PP t=0.55`).

---

## 8. Recommended Next Steps

1. **Out-of-sample & quote validation for H3 (`$10B+` `straddle-short`, `strangle-short`):** Test **2023–2024** and benchmark `BE hs +1.32%` / `+2.15%` against real NBBO earnings-day closing spreads before considering capital allocation.
2. **H5 schema & selection diagnostic:** Export `atm_iv_front_exit` / `atm_iv_back_exit` on `StructuredMatrixRow` to measure `Δ(iv_term_diff)` directly, and diagnose why `all_print` cross-earnings calendars earn `+10.8%` to `+26.0%` (`PP t = 2.16–3.18`) while surface-heavy rows bleed.
3. **Avoid unconditional pre-earnings / cross-earnings long vol (`H1`, `H4`):** Both lose after spread and on pure prints (`PP t = -2.35` to `-7.80`).
4. **Daily Taylor Attribution Refinement:** Discrete open/close snapshot attribution leaves large `Unexp$` residuals on earnings jumps (e.g., `-$164` to `+$419`/trade on `Fired` events); higher-frequency snapshots or jump/vanna/volga terms would tighten the decomposition.
