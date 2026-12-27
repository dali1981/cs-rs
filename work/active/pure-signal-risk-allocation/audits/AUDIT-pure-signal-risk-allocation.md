# Empirical Audit: Pure Signal Evaluation, Target-Risk Sizing & Capital Allocation

- **Implements Spec:** [`SPEC-pure-signal-risk-targeting-and-capital-allocation.md`](../../../specs/SPEC-pure-signal-risk-targeting-and-capital-allocation.md) (§2, §6, §7)
- **Initiative Home:** [`../README.md`](../README.md)
- **Status Tracker:** [`../STATUS.md`](../STATUS.md)
- **Explorer:** [`../../../../notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py`](../../../../notebooks/signal_risk_allocation/12_signal_risk_allocation_explorer.py) / [`../../../../notebooks/signal_risk_allocation/portfolio_lib.py`](../../../../notebooks/signal_risk_allocation/portfolio_lib.py)
- **Audit Date:** 2026-12-23 (branch `feat/pure-signal-risk-allocation`, release binary `./target/release/cs`)
- **Output Directory (self-contained):** `notebooks/signal_risk_allocation/output/{q3-2025,multi-quarter}/` (copied from `~/cs-rs-defects/results/pure-signal-risk-allocation/{q3-2025,multi-quarter}/`)

---

## 1. Data Inventory, Exact Commands & Provenance

### Local Market & Earnings Data Span
- **Earnings calendar (`--earnings-source nasdaq`, `~/trading_project/nasdaq_earnings/data/nasdaq/snapshots/`):** Complete 12 months in both 2024 and 2025.
- **Options minute bars (`~/polygon/data/flatfiles/options/minute_aggs/`):**
  - `2023`: 19 days (`2023-12-04` to `2023-12-29`).
  - `2024`: 214 days (`2024-01-02` to `2024-12-31`, 38 missing vs. 252 stock trading days) — **severe gaps** in `2024-09` (only 8d present / 12d missing), `2024-10` (only 8d present / 15d missing), and `2024-11` (only 11d present / 9d missing), plus 1 missing day each in `2024-08` and `2024-12`. Excluded from the contiguous multi-quarter run to prevent missing-mark distortion.
  - `2025`: **250 trading days (`2025-01-02` to `2025-12-31`) — complete across all 12 months.** Selected as the clean 4-quarter multi-quarter walk-forward dataset.

### Exact Pipeline Commands
All runs used release binary `./target/release/cs` with zero `atm-7-30` IV-slope gate, `min_exit_dte = 1`, `wing_pct = 0.05`, and `--daily-marks-output` enabled (producing `series_mode = "daily_mtm"` across all stages):

- **Signals:**
  - `pre-earnings-7-2`: `--timing-strategy pre-earnings --entry-days-before 7 --exit-days-before 2`
  - `cross-earnings-1-1`: `--timing-strategy cross-earnings --entry-days-before 1 --exit-days-after 1`
- **Periods & Runtime:**
  - Q3 2025 (`2025-07-01` to `2025-09-30`): `pre` (~134s, 4,039 executed trades, 3,255 clean / 784 excluded / 566 pure-print clean); `cross` (88s, 5,426 executed trades, 4,366 clean / 1,060 excluded / 782 pure-print clean).
  - Full-year 2025 (`2025-01-01` to `2025-12-31`): `pre` (491s, 203,599 opportunities, 14,767 executed, 11,961 clean / 2,806 excluded / 1,732 pure-print clean); `cross` (331s, 203,610 opportunities, 20,271 executed, 16,587 clean / 3,684 excluded / 2,758 pure-print clean).
- **Post-Matrix Stages:**
  - `cs evaluate --cost-ladder` (with `--daily-marks`, `min_capital_floor = $50`)
  - `cs risk-sweep --policy target-vol --target-grid 0.05,0.10,0.15,0.20,0.30 --equity-grid 25000,100000,500000,2000000` (with `--daily-marks`, `BsStressLoss` causal ex-ante risk)
  - `cs allocate --target-vol 0.15 --equity 500000 --policy <ew|ivp|erc|mv|cvar>`:
    - Q3 2025: `--rebalance static-diagnostic --diagnostic-all` (`is_in_sample_only = true`; note `--rebalance quarterly` on single-quarter Q3 correctly held 100% cash because zero history existed strictly before `2025-07-01`).
    - Multi-quarter 2025: `--rebalance quarterly` (`is_in_sample_only = false`, 4 rebalance dates: Q1 warm-up cash + Q2/Q3/Q4 live OOS windows), run in **both** default screened mode and `--diagnostic-all`.

### Critical Cost & Provenance Caveat
> **Polygon minute bars contain no NBBO bid-ask quotes.** Stage-1 cost ladders stress-test explicit friction levels (`gross`, `$0.65/leg-side`, and `+1%`, `+2%`, `+5%` half-spread on gross leg premium). Default Stage-2 `cs risk-sweep` and Stage-3 `cs allocate` P&L streams run on **gross** option mid/print marks (`$0` commission, `0%` half-spread). **All positive Stage-2/3 gross returns below must be interpreted strictly against Stage-1 breakeven half-spreads.**

---

## 2. Stage 1 — Pure Signal Performance (`C_min`, Allocation-Free)

### 2.1 Q3 2025 (`2025-07-01` to `2025-09-30`, `daily_mtm`)

**`pre-earnings-7-2`** (4,039 total | 3,255 clean | 784 excluded | 566 pure-print clean):

| Vehicle | Clean N | Pure N | Mean% | Med% | Win% | Skew | ExKurt | t(cl) | PSR | DSR | Pure Mean% | BE hs% | +1% hs Mean% |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `calendar-call` | 260 | 35 | +9.49% | -4.48% | 44.6% | +2.62 | 11.6 | +3.07 | 0.855 | 0.551 | +4.96% | 0.33% | -14.36% |
| `calendar-put` | 232 | 15 | +6.06% | -10.68% | 41.8% | +2.02 | 8.6 | +1.10 | 0.680 | 0.361 | +19.32% | 0.19% | -16.48% |
| `butterfly-call-long` | 118 | 21 | +4.60% | +1.03% | 52.5% | +1.04 | 2.7 | +0.97 | 0.744 | 0.466 | +10.19% | 0.05% | -26.08% |
| `calendar-straddle` | 307 | 17 | +3.92% | -8.53% | 45.0% | +2.16 | 11.5 | +1.04 | 0.664 | 0.335 | +16.11% | 0.02% | -22.08% |
| `vertical-put-long` | 206 | 49 | +3.63% | -4.14% | 46.1% | +0.84 | 0.9 | +0.84 | 0.661 | 0.357 | **-24.37%** | 0.26% | -5.57% |
| `iron-butterfly-short` | 134 | 28 | +2.82% | +3.54% | 57.5% | +0.19 | 1.6 | +0.74 | 0.689 | 0.412 | +2.85% | -0.04% | -18.98% |
| `strangle-short` | 189 | 96 | +1.54% | +2.73% | 74.1% | **-4.74** | **38.1** | +1.74 | 0.718 | 0.508 | +2.88% | **2.53%** | **+0.75%** |
| `straddle-short` | 718 | 68 | +0.25% | +1.64% | 61.0% | -3.73 | 27.9 | +0.72 | 0.560 | 0.238 | +2.63% | -0.34% | -0.93% |
| `vertical-call-long` | 220 | 83 | +0.10% | -3.83% | 45.9% | +2.54 | 16.5 | +0.02 | 0.504 | 0.220 | +10.59% | -0.21% | -9.87% |
| `straddle-long` | 691 | 64 | -0.02% | -4.85% | 39.1% | +3.39 | 22.7 | -0.02 | 0.498 | 0.186 | -9.14% | -0.49% | -2.99% |
| `strangle-long` | 180 | 90 | -6.88% | -14.08% | 26.1% | +7.54 | 78.8 | -1.75 | 0.309 | 0.165 | -14.56% | -4.11% | -9.88% |

**`cross-earnings-1-1`** (5,426 total | 4,366 clean | 1,060 excluded | 782 pure-print clean):
- Top gross vehicles: `vertical-put-long` (`+16.71%`, `t_cl=+2.99`, `BE hs=1.92%`), `iron-butterfly-short` (`+14.19%`, `t_cl=+2.25`, `BE hs=0.63%`), `butterfly-call-long` (`+7.83%`, `t_cl=+1.22`, `BE hs=0.20%`), `straddle-long` (`+3.69%`, `pure_print=-20.70%`!).
- Worst gross vehicles: `calendar-put` (`-20.61%`, `t_cl=-5.64`), `calendar-straddle` (`-12.39%`, `t_cl=-4.74`), `calendar-call` (`-3.34%`, `t_cl=-1.02`).

### 2.2 Full-Year 2025 (`2025-01-01` to `2025-12-31`, `daily_mtm`)

**`pre-earnings-7-2`** (14,767 total | 11,961 clean | 2,806 excluded | 1,732 pure-print clean):

| Vehicle | Clean N | Pure N | Mean% | Med% | Win% | Skew | ExKurt | t(cl) | PSR | DSR | Pure Mean% | BE hs% | +1% hs Mean% | +2% hs Mean% |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `calendar-put` | 917 | 46 | +9.28% | -15.12% | 38.1% | +6.17 | 59.0 | +2.33 | 0.887 | 0.573 | +3.97% | 0.37% | -12.10% | -31.30% |
| `calendar-straddle` | 1,184 | 40 | +6.03% | -10.44% | 42.8% | +3.77 | 29.6 | +2.64 | 0.880 | 0.588 | +9.02% | 0.12% | -19.22% | -41.06% |
| `calendar-call` | 982 | 89 | +5.56% | -6.72% | 43.3% | +2.25 | 8.6 | +2.62 | 0.881 | 0.611 | +1.35% | 0.16% | -17.14% | -37.61% |
| `vertical-put-long` | 700 | 157 | +2.86% | -6.38% | 44.1% | +1.80 | 9.0 | +0.91 | 0.718 | 0.409 | **-20.82%** | 0.14% | -7.02% | -15.20% |
| `iron-butterfly-short` | 462 | 80 | +0.97% | -0.64% | 49.4% | +2.62 | 21.1 | +0.38 | 0.596 | 0.307 | -0.28% | -0.12% | -22.18% | -42.00% |
| `strangle-short` | 660 | 298 | +0.55% | +2.37% | 65.5% | **-4.43** | **40.0** | +0.86 | 0.671 | 0.388 | +1.91% | **0.49%** | **-0.27%** | -0.79% |
| `vertical-call-long` | 759 | 284 | +0.38% | -7.81% | 44.9% | +1.51 | 5.7 | +0.13 | 0.531 | 0.237 | +2.68% | -0.16% | -9.81% | -18.25% |
| `straddle-long` | 2,596 | 188 | +0.32% | -4.42% | 41.7% | +5.84 | 75.3 | +0.42 | 0.553 | 0.214 | -6.91% | -0.30% | -2.60% | -4.60% |
| `straddle-short` | 2,689 | 202 | +0.19% | +1.44% | 58.3% | **-4.78** | **53.0** | +0.65 | 0.580 | 0.249 | +2.60% | -0.36% | -0.99% | -1.72% |
| `butterfly-call-long` | 381 | 64 | -1.14% | -4.40% | 45.4% | +1.94 | 9.1 | -0.36 | 0.407 | 0.178 | +6.07% | -0.15% | -32.99% | -61.63% |
| `strangle-long` | 631 | 284 | -1.81% | -11.34% | 34.9% | +4.76 | 38.4 | -0.74 | 0.359 | 0.139 | -8.31% | -1.42% | -4.80% | -6.78% |

**`cross-earnings-1-1`** (20,271 total | 16,587 clean | 3,684 excluded | 2,758 pure-print clean):

| Vehicle | Clean N | Pure N | Mean% | Med% | Win% | t(cl) | PSR | DSR | Pure Mean% | BE hs% | +1% hs Mean% |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| `iron-butterfly-short` | 730 | 158 | +8.82% | -0.14% | 49.7% | +2.69 | 0.932 | 0.243 | +31.69% | 0.33% | -11.27% |
| `butterfly-call-long` | 628 | 90 | +7.88% | -2.05% | 48.1% | +2.36 | 0.904 | 0.232 | +37.49% | 0.19% | -18.65% |
| `vertical-put-long` | 1,050 | 288 | +7.76% | -19.56% | 44.7% | +2.28 | 0.847 | 0.121 | +0.72% | **0.83%** | -1.27% |
| `vertical-call-long` | 1,118 | 446 | +6.11% | -20.40% | 44.3% | +1.76 | 0.795 | 0.103 | +0.29% | 0.58% | -3.20% |
| `straddle-long` | 3,262 | 275 | +1.59% | -13.50% | 37.4% | +1.58 | 0.674 | 0.031 | **-17.85%** | 0.35% | -1.31% |
| `strangle-short` | 1,134 | 471 | +0.33% | +5.93% | 66.8% | +0.39 | 0.570 | 0.032 | +7.38% | 0.06% | -0.44% |
| `straddle-short` | 3,370 | 297 | -0.17% | +4.51% | 62.7% | -0.41 | 0.452 | 0.008 | +6.68% | -0.80% | -1.34% |
| `strangle-long` | 1,065 | 445 | -1.82% | -38.74% | 33.8% | -0.50 | 0.415 | 0.013 | -32.54% | -1.50% | -4.95% |
| `calendar-call` | 1,384 | 154 | -2.51% | -11.06% | 41.8% | -1.38 | 0.328 | 0.009 | +7.05% | -0.30% | -20.12% |
| `calendar-straddle` | 1,626 | 62 | -9.72% | -17.09% | 38.1% | -4.85 | 0.059 | 0.000 | +16.03% | -0.75% | -30.16% |
| `calendar-put` | 1,220 | 72 | -16.31% | -30.45% | 31.8% | -5.84 | 0.024 | 0.000 | +19.71% | -1.21% | -33.38% |

### Key Stage-1 Empirical Findings
1. **Zero vehicles survive 1% half-spread across full-year 2025.** While Q3 2025 `pre-earnings strangle-short` showed `BE hs = 2.53%` (positive at `+1%` and `+2%` hs), across the full year its `BE hs` collapsed to **`0.49%`** (`-0.27%` at `+1%` hs). The highest full-year `BE hs` across all 22 `(signal, vehicle)` pairs is `cross-earnings vertical-put-long` at **`0.83%`** — still negative (`-1.27%`) at 1% half-spread.
2. **Multiple-testing penalty (DSR) rejects every vehicle at 0.95.** Although 3 `pre-earnings` calendars (`t_cl` 2.33–2.64) and 3 `cross-earnings` defined-risk spreads (`t_cl` 2.28–2.69) cross `t_cl > 2.0` gross, **max DSR is only 0.611 (`pre calendar-call`) and 0.243 (`cross iron-butterfly-short`)**.
3. **Raw unallocated mean return vs. dollar P&L distortion:** Full-year `pre-earnings calendar-put` and `calendar-straddle` report `+9.28%` / `+6.03%` pure unit mean return (and `+33.0%` / `+25.2%` raw uncleaned `Mean Ret%`) yet lost **`-$51,695` / `-$57,855`** in 1-contract total P&L. Similarly, `cross-earnings straddle-short` made `+$146,444` in 1-contract dollar P&L (stock-price weighting) yet returned **`-0.17%`** on $C_{\min}$!
4. **Surface-mark vs. pure-print divergence:** `straddle-long` flips from positive gross (`+0.32%` pre / `+1.59%` cross) to strongly negative on `pure_print_only` (`-6.91%` pre / **`-17.85%`** cross). `vertical-put-long` (`pre`) flips from `+2.86%` to **`-20.82%`** pure-print. Surface interpolation artifacts are a material hazard for illiquid names.

---

## 3. Stage 2 — Target-Risk Sizing, Integer-Lot Quantization & MVE (`target_ann_vol = 15%`)

### Minimum Viable Equity (`MVE_90%`: `< 10%` min-lot skip at `σ* = 15%`, full-year 2025)

| Vehicle | `pre-earnings` MVE (σ*=15%) | `pre` Skip% @ $100k | `pre` Vol Ratio @ $2M | `cross-earnings` MVE (σ*=15%) | `cross` Skip% @ $100k | `cross` Vol Ratio @ $2M |
|---|---:|---:|---:|---:|---:|---:|
| `butterfly-call-long` | **$152,052** | 16.0% | 1.050 | **$215,432** | 23.2% | 1.488 |
| `iron-butterfly-short` | **$173,921** | 17.7% | 1.085 | **$265,121** | 28.5% | 1.615 |
| `vertical-call-long` | $245,474 | 27.1% | 1.312 | $300,278 | 31.0% | 1.493 |
| `vertical-put-long` | $262,100 | 27.2% | 1.913 | $390,769 | 36.0% | 1.358 |
| `calendar-put` | $308,307 | 34.1% | 1.615 | $740,265 | 51.6% | 0.824 |
| `calendar-call` | $317,449 | 31.7% | 1.451 | $535,045 | 45.7% | 0.705 |
| `strangle-long` | $524,293 | 40.4% | 2.061 | $468,736 | 44.3% | 1.706 |
| `calendar-straddle` | $581,396 | 46.8% | 1.010 | $1,096,692 | 59.5% | 0.694 |
| `straddle-long` | $1,612,447 | 64.4% | 0.973 | $1,433,961 | 62.5% | 1.077 |
| `strangle-short` | **$2,385,922** | 74.1% | **0.309** | **$2,561,502** | 76.9% | **0.321** |
| `straddle-short` | **$6,326,294** | **83.2%** | **0.272** | **$4,324,888** | **80.6%** | **0.423** |

### Key Stage-2 Empirical Findings
1. **Retail accounts (`$25k`–`$100k`) are completely dominated by 100-multiplier quantization.** At `$100k` and `σ* = 15%`, every single vehicle is in `MinLotQuantized` or near-boundary regime: undefined-risk shorts skip **74%–83%** of signals; calendars skip **32%–60%**; even defined-risk butterflies skip **16%–28%**.
2. **MVE cleanly separates vehicles into 3 capital tiers:** Defined-risk spreads (`$152k–$391k`), calendars/long strangles (`$308k–$1.10M`), and undefined-risk short straddles/strangles (`$2.39M–$6.33M`!).
3. **Conservative `BsStressLoss` under-targets short-vol realized volatility:** At `$2M` equity, `straddle-short` and `strangle-short` realize only `0.27×–0.42×` of the `15%` target vol (`~4%–6%` ann vol) because `±3σ / ±35% IV` BS stress loss severely penalizes naked convexity/vega relative to typical daily MTM vol. Defined-risk `butterfly-call-long`, `iron-butterfly-short`, `calendar-straddle`, and `straddle-long` track near `0.97×–1.09×` on `pre-earnings`.
4. **BPR saturation was zero in standalone sweeps (`skip_rate_bpr_pct = 0.0%` everywhere)** because `BsStressLoss` risk caps bound position size before the 80% BPR limit. (In multi-sleeve Stage 3 with shared BPR, minor BPR skips did appear on `pre-earnings` e.g. 92–318 skips on `vertical-put-long`.)

---

## 4. Stage 3 — Capital Allocation: In-Sample Q3 vs. Multi-Quarter Walk-Forward OOS

### 4.1 Q3 2025 Single-Quarter (`static-diagnostic`, **`is_in_sample_only = true`**, `E₀ = $500k`, `σ* = 15%`)
> **WARNING:** Single-quarter weights are **strictly in-sample** and NOT OOS performance.

| Policy | Pre Ret% | Pre AnnVol | Pre Sharpe | Pre MaxDD | Cross Ret% | Cross AnnVol | Cross Sharpe | Cross MaxDD |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| `EW` | +2.51% | 15.79% | +0.65 | 5.94% | -14.01% | 14.27% | -4.15 | 16.06% |
| `IVP` | +1.63% | 13.16% | +0.51 | 5.55% | -11.81% | 14.35% | -3.43 | 14.88% |
| `ERC` | +1.12% | 14.64% | +0.35 | 4.63% | -13.02% | 15.25% | -3.58 | 13.80% |
| `ShrinkageMV` | **+4.06%** | 13.35% | **+1.16** | 5.65% | -5.35% | 21.36% | -0.92 | 11.42% |
| `CVaR` | **+6.93%** | 16.47% | **+1.57** | 5.97% | -2.33% | 9.69% | -0.92 | 4.45% |

- Downside tail correlation clustering is visibly stronger than full-sample correlation on Q3 `pre-earnings` (e.g., `calendar-put` ↔ `calendar-straddle` rises from `0.57` full-sample to **`0.80`** downside; `straddle-long` ↔ `straddle-short` approaches `-0.99`; `vertical-put-long` ↔ `iron-butterfly-short` jumps from `-0.32` to **`-0.79`**).
- Exact ERC risk-contribution parity confirmed empirically: **all 11 sleeves = `9.091%` (`100% / 11`)**.

### 4.2 Full-Year 2025 Walk-Forward OOS (`--rebalance quarterly`, **`is_in_sample_only = false`**, `E₀ = $500k`, `σ* = 15%`)
Rebalance dates: Q1 warm-up held 100% cash (`2025-01-02`/`06`); **3 live OOS quarterly windows** (`2025-04-01`, `2025-07-01`, `2025-10-01`), strictly causal history `< t_k`. **All figures below are GROSS of bid-ask spread.**

**`pre-earnings-7-2` (`--diagnostic-all`, 11 sleeves):**

| Policy | Tot Ret% | CAGR% | AnnVol% | Sharpe | MaxDD% | Peak BPR% |
|---|---:|---:|---:|---:|---:|---:|
| `IVP` | **+4.61%** | +4.83% | **14.91%** | **+0.39** | **6.36%** | 48.25% |
| `ERC` | **+1.54%** | +1.61% | 16.08% | +0.18 | 9.04% | 53.66% |
| `EW` | -1.21% | -1.27% | 18.55% | +0.02 | 17.77% | 36.20% |
| `ShrinkageMV` | **-8.29%** | -8.65% | 24.68% | -0.24 | **28.15%** | 52.47% |
| `CVaR` | **-8.08%** | -8.44% | 23.09% | -0.27 | **27.57%** | 45.18% |

**`pre-earnings-7-2` (default screened mode, gross `net_mean > 0`):**
- `EW`: `-8.44%` (Vol `20.12%`, SR `-0.36`, DD `21.15%`)
- `IVP`: `-6.39%` (Vol `24.23%`, SR `-0.16`, DD `24.69%`)
- `ERC`: `-6.67%` (Vol `24.35%`, SR `-0.18`, DD `24.98%`)
- `ShrinkageMV`: `-3.82%` (Vol `21.36%`, SR `-0.08`, DD `22.16%`)
- `CVaR`: `-8.76%` (Vol `23.57%`, SR `-0.29`, DD `27.84%`)

**`cross-earnings-1-1` (default screened mode, gross `net_mean > 0`):**

| Policy | Tot Ret% | CAGR% | AnnVol% | Sharpe | MaxDD% | Cash% | Peak BPR% |
|---|---:|---:|---:|---:|---:|---:|---:|
| `EW` | +1.38% | +1.44% | 14.39% | +0.17 | 13.00% | 0.0% | 19.20% |
| `IVP` | +4.72% | +4.92% | 14.63% | +0.40 | 13.10% | 0.0% | 23.00% |
| `ERC` | **+13.62%** | +14.22% | 12.72% | +1.11 | 6.69% | 0.0% | 27.28% |
| `ShrinkageMV` | **+14.60%** | +15.25% | 12.20% | +1.22 | 6.98% | 0.0% | 24.20% |
| `CVaR` | **+8.36%** | +8.72% | 6.45% | **+1.33** | **3.75%** | 63.7% | 18.35% |

**`cross-earnings-1-1` (`--diagnostic-all`, 11 sleeves):**
- `EW`: `-19.18%` (SR `-1.52`, DD `20.56%`)
- `IVP`: `-17.15%` (SR `-1.50`, DD `18.66%`)
- `ERC`: `-8.17%` (SR `-0.55`, DD `10.68%`)
- `ShrinkageMV`: `+15.35%` (SR `+1.15`, DD `8.27%`)
- `CVaR`: `+24.61%` (SR `+1.84`, DD `5.57%`, Cash `18.1%`)

### Key Stage-3 Empirical Findings
1. **In-sample vs. OOS reversal is dramatic on `pre-earnings`:** Q3 2025 in-sample optimization made `ShrinkageMV` (`+4.06%`, SR `+1.16`) and `CVaR` (`+6.93%`, SR `+1.57`) look best. Full-year 2025 quarterly walk-forward OOS completely reversed that ranking: `MV` (`-8.29%`, DD `28.15%`) and `CVaR` (`-8.08%`, DD `27.57%`) blew up from return-estimation noise, while variance/risk-based allocators `IVP` (`+4.61%`, Vol `14.91%`, DD `6.36%`) and `ERC` (`+1.54%`, Vol `16.08%`, DD `9.04%`) held steady near the `15%` vol target.
2. **Screening gate helped strongly on `cross-earnings` (dropping bleeding calendars) but hurt on `pre-earnings`:** On `cross-earnings`, causal quarterly screening rejected `calendar-put` (`-16.3%`), `calendar-straddle` (`-9.7%`), `calendar-call` (`-2.5%`), and `straddle-short` (`-0.2%`), flipping `EW` (`-19.18%` → `+1.38%`), `IVP` (`-17.15%` → `+4.72%`), and `ERC` (`-8.17%` → `+13.62%`). On `pre-earnings`, mean-return screening chased prior-quarter winners that mean-reverted (`-3.8%` to `-8.8%` across all 5 policies).
3. **Zero live-trading claim without bid-ask quotes:** Even the strongest gross OOS portfolio (`cross-earnings` screened `ERC` / `MV` / `CVaR` at `+8%` to `+15%` gross) is heavily concentrated in `iron-butterfly-short` (`BE hs=0.33%`), `butterfly-call-long` (`0.19%`), `vertical-call-long` (`0.58%`), and `vertical-put-long` (`0.83%`). Under realistic 1%–5% retail/mid-cross half-spreads, **every sleeve in that basket flips deeply negative in Stage 1**.

---

## 5. Open Methodological Questions & Recommended Follow-Ups
1. **Transaction-cost-aware Stage 2 & Stage 3:** Add an optional `--half-spread-pct` / `--commission-per-leg-side` flag to `cs risk-sweep` and `cs allocate` so walk-forward screening and realized portfolio curves can be evaluated directly net of spread assumptions.
2. **Short-vol `stress_to_sigma_divisor` calibration:** `BsStressLoss / 2.5` consistently delivered `0.27×–0.42×` of target vol on naked short straddles/strangles; compare against `CausalRollingVol` and `MaxLossOrMargin` in a multi-year dataset once `2024-09..2024-11` gaps are backfilled.
3. **Pure-print liquidity filter:** Surface-assisted fills distort `straddle-long` and `vertical-put-long` significantly; consider a Stage-1/Stage-3 `pure_print_only` toggle or minimum-quote-depth filter before any live deployment research.
4. **Expanded OOS history:** Backfill the 38 missing Polygon options days in 2024 (36 missing across `2024-09`–`2024-11`: 12d Sep, 15d Oct, 9d Nov; plus 1d each in `2024-08` and `2024-12`) and ingest 2026+ to expand walk-forward OOS beyond 3 live quarterly rebalance windows.
