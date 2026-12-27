# QuantConnect Stage 1 Results: Pre-Earnings IV Ramp (FY2024–FY2025)

- **Project:** `Pre-Earnings IV Ramp Research` (`projectId = 41523834`) — https://www.quantconnect.com/terminal/41523834
- **Plan:** [`01_quantconnect-pre-earnings-research-and-backtest-plan.md`](01_quantconnect-pre-earnings-research-and-backtest-plan.md)
- **Next Methodology Note:** [`03_distributions-first-research-methodology.md`](03_distributions-first-research-methodology.md)
- **Data:** Real QuantConnect **OPRA minute `QuoteBar`s** (instantaneous `bidclose` / `askclose` at bar end, not minute H/L range) + **`EODHDUpcomingEarnings`** scheduled earnings dates + `DataNormalizationMode.RAW` vs. `ADJUSTED` corporate-action checks. Zero Rust (`cs_rust`) or local `.parquet` dependency.

---

## 1. Code Inventory

| File | Purpose |
|---|---|
| [`research/quantconnect/01_pre_earnings_iv_ramp_research.py`](../research/quantconnect/01_pre_earnings_iv_ramp_research.py) | Standalone `# %%` QuantConnect `QuantBook` notebook script (synced to `research.ipynb` in project `41523834`). |
| [`research/quantconnect/qc_stage1_cloud_runner.py`](../research/quantconnect/qc_stage1_cloud_runner.py) | Baseline `QCAlgorithm` runner (`7 → 2` trading days, `$10B+`, 5 vehicles, OPRA NBBO spread & fill-fraction ladder). |
| [`research/quantconnect/qc_pre_earnings_grid.py`](../research/quantconnect/qc_pre_earnings_grid.py) | Parameterized `QCAlgorithm` grid & blind OOS validator (`STUDY_YEAR = 2024 \| 2025`, Top-100 dollar-volume US stocks, no market-cap filter, BMO/AMC `T_last` exit, `W15/W10/W5/W3 × front/monthly`, live entry-quote filter, Greek attribution, frozen FY2025 rules). |

---

## 2. Index of QuantConnect Cloud Runs

| Run | Backtest ID (QC Link) | Period & Universe | Setup | Runtime | Headline Result |
|---|---|---|---|---:|---|
| **Run 1** | [`81907acc4cb32b254b236c58b58f1b0a`](https://www.quantconnect.com/terminal/41523834#open/81907acc4cb32b254b236c58b58f1b0a) | FY2025, `$10B+` (240 / 3,773 events) | `7 → 2d`, `10:00 → 15:45 ET`, 5 vehicles | 35.9s | **NO-GO**: calendars negative even at mid (`−0.06%` to `−2.49%`), natural combo spreads `155%–200%` of debit |
| **Run 2** | [`dd82ce0f50677485cf0672458a40bc54`](https://www.quantconnect.com/terminal/41523834#open/dd82ce0f50677485cf0672458a40bc54) | Jan 2025 raw data inspection | `AAPL` + 8 `$10B+` Jan 2025 calendars | 3.2s | Confirmed `bidclose`/`askclose` matches live `TradeBar` prints; tight `AAPL` calendar still had `28.6%` spread vs `1.7%` straddle |
| **Run 3** | [`ff008f858390bdc33f7f31631a19b52d`](https://www.quantconnect.com/terminal/41523834#open/ff008f858390bdc33f7f31631a19b52d) | FY2025, no `$10B+` (`px>=$10`, `dvol>=$50M`, 300 events) | `7 → 2d`, `15:30 → 15:45 ET`, live-quote filter (`leg<=8%`, `combo<=15%`) | 39.6s | `straddle-long` Greek tug-of-war: Vega `+$281` vs Theta `−$285` → flat at mid (`−$8.7`); `−1.18%` at `k=0.25` |
| **Run 4** | [`a55fdd266794b09efcf475665a85f974`](https://www.quantconnect.com/terminal/41523834#open/a55fdd266794b09efcf475665a85f974) | FY2025, Top-100 dollar-volume (360 / 406 events, no mcap filter) | BMO/AMC `T_last` exit, `W15/W10/W5/W3 × front/monthly`, `leg<=6%`, `combo<=10%` | 99.9s | Monthly beat front in all 4 windows; `W10_monthly` `+2.88%` (`spd<=3%`: `+4.48%`); `IV/RV<=1.10` jumped to `+10.98%` IS (`t=+2.57`) |
| **Run 5** | [`d92bc72f1c7c15d985e45ee5e7979b0f`](https://www.quantconnect.com/terminal/41523834#open/d92bc72f1c7c15d985e45ee5e7979b0f) | **FY2024 Blind OOS**, Top-100 dollar-volume (360 / 383 events) | Exact frozen FY2025 rules, zero re-fitting | 96.9s | **`IV/RV<=1.10` FAILED (`−0.67%` / `−$334`)**; **unconditional `W10_monthly` (`+6.77%`) & `W10_monthly + spd<=3%` (`+7.25%`, `4/4 Qs`) PASSED strongly!** |

---

## 3. Baseline Audit: Run 1 (`7 → 2d`, `$10B+`) vs. Local `cs-rs`

- **Funnel (Run 1):** `raw = 1,128` → `valid_nbbo = 1,067` (94.6%) → `no_corp_action = 1,067` → `clean (debit >= $50) = 912`.

| Vehicle | Local `cs-rs` (Polygon + IV surface) | QC OPRA Mid (`k=0`, 0 comm) | QC `k=0.25` (`+$0.65`) | QC `k=1.00` (natural) | QC Combo Spd p50 |
|---|---:|---:|---:|---:|---:|
| `straddle-long` | `+0.82%` (`t=0.77`) | `−0.95%` / `+$4.27` | `−7.24%` / `−$69.0` | `−24.57%` / `−$281.2` | `21.8%` |
| `strangle-long` | `−2.46%` (`t=−0.88`) | `+0.28%` / `+$23.97` | `−9.40%` / `−$43.9` | `−35.66%` / `−$239.7` | `34.9%` |
| `calendar-call` | `+5.21%` (`t=2.15`, `−$13` mean $) | `−2.12%` / `−$11.20` | `−47.63%` / `−$109.8` | `−178.66%` / `−$398.0` | **`154.7%`** |
| `calendar-put` | `+10.16%` (`t=2.01`, `−$64` mean $) | `−2.49%` / `−$8.80` | `−50.51%` / `−$104.8` | `−188.52%` / `−$385.1` | **`200.0%`** |
| `calendar-straddle` | `+6.17%` (`t=2.24`, `−$54` mean $) | `−0.06%` / `−$12.81` | `−52.83%` / `−$181.2` | `−202.34%` / `−$670.8` | **`177.3%`** |

**Takeaway:** The apparent pre-cost calendar `%` edge in local `cs-rs` (where 90%–96% of rows relied on surface-interpolated marks) vanished on real OPRA midpoints, while the negative dollar P&L matched. Tight `7 → 2d` calendars also suffer massive spread-to-debit ratios (e.g., Run 2 showed `ABT` `450%`, `HES` `941%`, `XOM` `156%`, even `AAPL` `28.6%` vs `1.7%` on `AAPL`'s straddle).

---

## 4. Run 3: Long-Vol Greek Tug-of-War (`7 → 2d`, Live-Quote Filter, No `$10B+`)

- **Funnel:** `raw = 1,013` → `valid_nbbo = 834` → `base_clean = 754` → `live_quote_15% = 94` (`ultra_tight_5% = 28`).
- **`straddle-long` (`n = 47`, `spd50 = 5.2%`):**
  - Raw annualized `ΔIV > 0` on **`89.4%`** (mean `+15.26 vp`), yet remaining implied move `Δ(σ√T) > 0` on only **`6.4%`** (`3/47`, mean `−1.56%`).
  - Mean entry→exit Taylor attribution (per contract, mid): `Vega = +$280.6`, `Theta = −$284.8`, `Gamma = +$128.1`, `Delta = +$6.5`, `Residual = −$139.1` → **`Mid P&L = −$8.7`** (`44.7%` win rate).
- **6 Concrete Walkthroughs:**
  - Winners (driven by stock moves, not IV): `BURL` (`270→240`, `mid +$925`, `k0.25 +$876`, `dim −0.6%`), `ZG` (`78.9→84.3`, `mid +$75`, `k0.25 +$59`, `dim −0.3%`).
  - Theta traps (`ΔIV > 0` yet lost): `BMY` (`IV 37%→68%`, `58.9→59.0`, `mid −$2`, `k0.25 −$7`), `HMY` (`IV 43%→47%`, `15.0→15.1`, `mid −$5`, `k0.25 −$11`).
  - Losers: `INTU` (`IV 54%→89%`, `654→651`, `mid −$435`, `k0.25 −$574`), `CRWD` (`IV 65%→72%`, `448→467`, `mid −$728`, `k0.25 −$762`).
- **`reverse-cal-call`** (long front / short 30–65 DTE back, `n=26`, `spd50=11.5%`): `+0.21%` / `+$5.3` mid → `−4.08%` / `−$16.6` at `k=0.25`. Only **`1`** `calendar-call-wide` out of 300 events passed `combo_spd <= 15%`.

---

## 5. Discovery Grid (Run 4: FY2025) vs. Blind Out-of-Sample (Run 5: FY2024)

**Setup (identical across both years, zero market-cap filter):**
- Top 100 US optionable stocks by mean annual `dollar_volume` (`price >= $15`), `360` evenly spaced events across Q1–Q4.
  - FY2025 top 10: `TSLA, NVDA, AAPL, META, MSFT, PLTR, AMZN, AMD, GOOGL, AVGO` (`1,944` tight rows).
  - FY2024 top 10: `NVDA, TSLA, AAPL, AMD, MSFT, AMZN, META, SMCI, AVGO, GOOGL` (`2,311` tight rows).
- Exit: exact BMO/AMC `T_last` (`15:45 ET` strictly before earnings release). Entry: `15:45 ET`, `W15/W10/W5/W3` trading days prior.
- Live quote filter: `max_leg_spd <= 6%` and `combo_spd <= 10%` (median combo spread `2.3%–2.8%`).

### 5.1 Unconditional 8-Cell Grid (`k = 0.25` / `k = 1.00`, `+$0.65`/leg-side)

| Cell | FY2025 `n` | FY2025 `k=0.25` (`% / $`) | FY2025 `k=1.00` | FY2024 `n` | FY2024 `k=0.25` (`% / $`) | FY2024 `k=1.00` | FY2024 `t(cl)` |
|---|---:|---:|---:|---:|---:|---:|---:|
| **`W15_front`** | 224 | `−3.01%` / `−$184.6` | `−5.65%` | 272 | `+8.98%` / `+$234.5` | `+6.28%` | `+2.26` |
| **`W15_monthly`** | 216 | `+0.06%` / `−$118.0` | `−2.78%` | 242 | **`+8.99%` / `+$293.1`** | **`+6.46%`** | **`+2.62`** |
| **`W10_front`** | 244 | `+1.12%` / `−$35.3` | `−1.50%` | 283 | `+6.32%` / `+$149.8` | `+3.64%` | `+1.74` |
| **`W10_monthly`** | 214 | **`+2.88%` / `+$1.2`** | `+0.10%` | 264 | **`+6.77%` / `+$93.6`** | **`+3.88%`** | **`+2.49`** |
| **`W5_front`** | 255 | `−3.21%` / `−$102.4` | `−5.63%` | 323 | `+2.75%` / `+$32.4` | `+0.44%` | `+2.39` |
| **`W5_monthly`** | 255 | `−0.41%` / `−$46.6` | `−2.82%` | 295 | `+2.59%` / `+$16.1` | `+0.28%` | `+2.36` |
| **`W3_front`** | 264 | `−3.99%` / `−$103.2` | `−6.31%` | 330 | `+0.92%` / `+$12.8` | `−1.34%` | `+2.56` |
| **`W3_monthly`** | 272 | `−1.42%` / `−$49.7` | `−3.70%` | 302 | `+0.91%` / `+$19.4` | `−1.24%` | `+2.66` |

### 5.2 Frozen FY2025 Rules — Blind Out-of-Sample Check on FY2024 (Zero Re-Fitting)

| Frozen Rule (chosen on FY2025) | FY2025 IS (`k=0.25`) | FY2025 `k=1.00` | **FY2024 OOS (`n`, `win%`)** | **FY2024 `k=0.25` (`% / $`)** | **FY2024 `k=1.00`** | **2024 `pos_q` / `ex_top3`** | OOS Verdict |
|---|---:|---:|---:|---:|---:|---:|---|
| **`R1: W10m + IV/RV<=1.10`** | `+10.98%` / `+$135.9` (`n=72, t=+2.57`) | `+8.07%` / `+$76.9` | `n=45, 37.8%` | **`−0.67%` / `−$334.1`** | `−3.22%` / `−$410.1` | `1/4` / `−5.69%` | **REJECT (overfit)** |
| **`R2: W10f + IV/RV<=1.17`** | `+9.08%` / `+$137.1` (`n=82, t=+1.80`) | `+6.12%` / `+$81.0` | `n=37, 35.1%` | `+1.25%` / `+$64.2` | `−1.90%` / `+$2.1` | `2/4` / `−9.98%` | **REJECT (fragile)** |
| **`R3: W10m + spd<=3%`** | **`+4.48%` / `+$40.6`** (`n=123, t=+1.13`) | `+2.45%` / `−$4.5` | **`n=163, 54.6%`** | **`+7.25%` / `+$153.4`** | **`+4.94%` / `+$110.5`** | **`4/4` / `+5.09%`** | **HOLD / Test 2022–2023** |
| **`R4: W10m + IV/RV<=1.10 & spd<=3%`** | *(not split separately in Run 4)* | — | `n=32, 37.5%` | `−0.43%` / `−$105.6` | `−2.46%` / `−$147.3` | `2/4` / `−6.05%` | **REJECT (overfit)** |
| **`R5: W10m unconditional`** | **`+2.88%` / `+$1.2`** (`n=214, t=+1.12`) | `+0.10%` / `−$66.7` | **`n=264, 52.3%`** | **`+6.77%` / `+$93.6`** | **`+3.88%` / `+$23.7`** | **`3/4` / `+5.35%`** | **HOLD / Test 2022–2023** |

#### FY2024 `IV/RV_20d` Terciles (No Monotonic Slope!)
- **`W10_monthly`:** Low `<=1.27`: `+7.57%` / `+$98.1` (`n=88`) | Mid: `+6.71%` / `−$18.6` (`n=88`) | High `>=1.64`: `+6.03%` / `+$201.3` (`n=88`, `win=59.1%`).
- **`W10_front`:** Low `<=1.39`: `+8.02%` / `+$244.1` (`n=95`) | Mid: `+7.80%` / `+$130.2` (`n=93`) | High `>=1.84`: `+3.16%` / `+$74.6` (`n=95`).

#### FY2024 Quarterly Returns (`k = 0.25`) & Greeks
- **`R3 (W10m + spd<=3%)`:** `2024Q1: +20.5%`, `2024Q2: +1.6%`, `2024Q3: +6.7%`, `2024Q4: +0.1%` (**4/4 positive**, `ex_top3 = +5.09%`) | `Vega=+$486, Theta=−$477, Gamma=+$305, Delta=+$15, Unexp=−$217, mid=+$111`.
- **`R5 (W10m unconditional)`:** `2024Q1: +17.9%`, `2024Q2: +1.2%`, `2024Q3: +8.5%`, `2024Q4: −0.9%` (**3/4 positive**, `ex_top3 = +5.35%`) | `Vega=+$533, Theta=−$565, Gamma=+$336, Delta=+$27, Unexp=−$254, mid=+$76`.
- **`R5` in FY2025 (for comparison):** `2025Q1: +8.0%`, `2025Q2: +14.0%`, `2025Q3: −6.4%`, `2025Q4: −4.5%` (`2/4` positive, `ex_top3 = +0.93%`).

#### `R1` FY2024 Sample Extremes (Why Uncapped Dollar Risk Hurts)
- Top winners: `LRCX` (`2024-01-24`, `+$4,297`, `+67.9%`), `GS` (`2024-04-15`, `+$1,156`, `+53.9%`), `AMAT` (`2024-02-15`, `+$1,145`, `+86.9%`).
- Worst losers: `MSTR` (`2024-04-29`, `$34,240` debit, **`−$13,942`**, `−40.7%`), `NVDA` (`2024-05-22`, `−$2,407`, `−19.4%`), `LRCX` (`2024-07-31`, `−$1,574`, `−15.5%`).

---

## 6. Methodologically Honest Verdict & Recommended Next Step

1. **Drop `IV/RV_20d <= 1.10` (`R1`, `R4`) and `W10_front + IV/RV <= 1.17` (`R2`).** The FY2025 `IV/RV` filter was classic in-sample / 2025-regime overfitting (we scanned 60 slices in 2025, and `R1` returned `−0.67%` / `−$334` blind in 2024 with `ex_top3 = −5.69%`).
2. **Keep `W10_monthly` + `combo_spd <= 3%` (`R3`) alive as the ONLY genuine candidate — not yet promoted to Stage 2.**
   - Across **2024 + 2025 combined (`n = 286` tight-quote trades on Top-100 US liquid stocks, zero overfit signal parameters):**
     - `R3` averaged roughly **`+6.1%` / `+$105` per contract at `k = 0.25`** (`+7.25%` / `+$153.4` in 2024 with `4/4` positive quarters and `ex_top3 = +5.09%`; `+4.48%` / `+$40.6` in 2025), and stayed positive on `%` **even crossing full NBBO (`k = 1.00`: `+4.94%` in 2024, `+2.45%` in 2025)**.
   - **Remaining risk:** Both 2024 (AI momentum/mega-cap rally) and H1 2025 (tariff vol shock) had big directional stock moves (`Gamma = +$305` in 2024 drove essentially ALL of the profit while `Vega +$486` and `Theta −$477` canceled out!), while H2 2025 lost money (`−6.4%` Q3, `−4.5%` Q4).
3. **Exact Next Validation Step:** Run [`qc_pre_earnings_grid.py`](../research/quantconnect/qc_pre_earnings_grid.py) blind on **FY2022 (bear market)** and **FY2023 (recovery)** with `R3` (`W10_monthly + combo_spd <= 3%`) and `R5` (`W10_monthly` unconditional) frozen before building a full `QCAlgorithm` Stage 2 backtest.
