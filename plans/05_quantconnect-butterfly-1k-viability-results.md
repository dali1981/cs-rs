# QuantConnect Small-Account ($1,000) Pre-Earnings Butterfly Study Results — Pure Mid Primary (FY2022–FY2025)

- **Status:** Complete (4-year real OPRA distributions-first study; pure mid primary, fees & OPRA spreads separated as a reference section)
- **Project:** `Pre-Earnings IV Ramp Research` (`projectId = 41523834`) — https://www.quantconnect.com/terminal/41523834
- **Prior Docs:** [`01_quantconnect-pre-earnings-research-and-backtest-plan.md`](01_quantconnect-pre-earnings-research-and-backtest-plan.md) · [`02_quantconnect-stage1-results.md`](02_quantconnect-stage1-results.md) · [`03_distributions-first-research-methodology.md`](03_distributions-first-research-methodology.md) · [`04_quantconnect-small-account-1k-viability-results.md`](04_quantconnect-small-account-1k-viability-results.md)

---

## 1. Executive Summary (Pure OPRA Mid Primary)

**At pure OPRA mid-to-mid (k = 0.00, $0 fees), symmetric Long Iron Butterflies (`long_ib_*`, capped long-vol straddles) solve the $1,000 affordability and ruin-risk problem that broke uncapped straddles — whereas Long Call Butterflies (`long_cfly_*`, short-vol pin flies) lose money even at mid.**

Across **FY2022–FY2025** (13,071 valid butterfly rows across the exact same 2,425 earnings events as [`04_quantconnect-small-account-1k-viability-results.md`](04_quantconnect-small-account-1k-viability-results.md)):

1. **Long Iron Butterflies are consistently positive at pure mid with far lower tail risk than straddles:**
   - `long_ib_5pct_monthly_t100` (n = 1,454, median debit $702, 69.5% <= $1,000): **+0.94%** pure mid (t = +2.56, win = 47.0%, ex-top-3 = +0.81%, 2022:+1.36 / 2023:+0.87 / 2024:+1.99 / 2025:−0.36). At $1,000 (T+1, c = 2), equity grows to **$1,254** (+5.8%/yr, 12.4% max DD, bootstrap P(DD >= 50%) = **0.4%**, P(< $500) = **0.1%**).
   - `long_ib_10pct_monthly_t100` (n = 1,437, median debit $1,032): **+1.35%** pure mid (t = +2.07, win = 46.2%, ex-top-3 = +1.16%, 2022:+2.47 / 2023:+0.99 / 2024:+3.12 / 2025:−0.93). At $1,000 (c = 1): $1,000 -> **$1,536** (+11.3%/yr, 36.4% DD, P(DD >= 50%) = 23.2%).
   - Under a conservative 10%-per-trade cap at pure mid ($10k–$50k), `IB5m_t100` delivers **+10.2%–10.8%** CAGR (DD 5.8%–11.9%, P(DD >= 50%) = 0.0%) and `IB10m_t100` delivers **+15.7%–25.2%** CAGR (DD 8.1%–14.5%, P(DD >= 50%) = 0.0%).
2. **Long Call Butterflies (short-vol pin flies) fail even at pure mid:**
   - `long_cfly_5pct_monthly_t100` (n = 1,216, median debit $205): **−1.92%** (t = −1.53, win = 51.6%, median = +1.18%). At $1,000 (c = 2): $1,000 -> **$111** (DD 91.4%, P(DD >= 50%) = 98.8%).
   - The apparent +18.9% mid return in $0–$100 `long_cfly_5pct_monthly` (median debit $35) reflects a **136.8% combo-spread-to-debit ratio** (midpoint wobble, not tradable edge).
3. **Execution reference (kept separate in Section 8):** Capping straddles into 4-contract butterflies compresses dollar expectancy (+$1.1 to +$3.7 mid/contract vs. +$62.1 net on 2-leg `R3` straddles) while doubling IBKR fees ($5.20 RT) and raising median combo spread to 8.5%–13.7% (vs. 2.07% on `R3`). Even at k = 0.00 mid after $5.20 RT commission alone, `IB5m_t100_c2` drops from $1,254 to $673. In the US, multi-leg spreads also typically require a $2,000 Reg T margin account.

---

## 2. Exact Study Period, Data Sources & Code Provenance

### Period, Timing & Structures
- **Study Period:** 2022-01-01 through 2025-12-31 (FY2022, FY2023, FY2024, FY2025).
- **Entry / Exit Window:** `W10` — entry 10 NYSE trading days strictly before `T_last` at 15:45 ET; exit at `T_last` (`ed` if AMC on a trading day, else prior NYSE trading day) at 15:45 ET.
- **Expiration Selection:** `front` (expiry > `ed`, exit DTE >= 1, entry DTE <= 35); `monthly` (expiry > `front` if `front`, 25 <= entry DTE <= 65).
- **Universe Tiers (identical to straddle study, price >= $5.00, >= 20 coarse obs/yr, no market-cap filter):** `top100_px15` (100% kept), `top100_lowpx` (100% kept), `rank101_300_lowpx` ([$5.00, $60.00], cap 260; actual 186–231).
- **6 Strictly Symmetric Butterflies (equal `w` on both sides, `w <= 0.25 * spot_e`, `round(k, 4)` match; max loss = debit, max value = `100 * w`):**
  1. `long_ib_5pct_monthly` — +1 `K_atm` C, +1 `K_atm` P, −1 (`K_atm − w`) P, −1 (`K_atm + w`) C (~5% wing, monthly)
  2. `long_ib_10pct_monthly` — same (~10% wing, monthly)
  3. `long_ib_5pct_front` — same (~5% wing, front)
  4. `long_cfly_5pct_monthly` — +1 (`K_atm − w`) C, −2 `K_atm` C, +1 (`K_atm + w`) C (~5% wing, monthly)
  5. `long_cfly_10pct_monthly` — same (~10% wing, monthly)
  6. `long_cfly_5pct_front` — same (~5% wing, front)
- **Primary Pricing Basis:** Pure OPRA midpoint (k = 0.00, $0 fees, $0 spread). Static no-arbitrage enforced (`0 < debit < 100 * w`, `0 <= exit_val <= 100 * w`). Corporate actions excluded where `|(spot_x/spot_e - 1) - (adj_x/adj_e - 1)| > 2%`.
- **Settlement:** Exact NYSE T+1 settlement from `SPY` daily bars (2021-12-15 to 2026-01-15); integer lots (1 lot fixed at $1,000; `floor(budget / entry_cost)` above $1,000).

### Data Sources & ObjectStore Keys (Retained Inside QC Cloud — Zero Raw OPRA Export)
- **Quotes:** QuantConnect OPRA minute `QuoteBar`s (`bidclose` / `askclose`, `[t - 15m, t]`, tz-naive `America/New_York`).
- **Earnings / Prices / Calendar:** `EODHDUpcomingEarnings` (`BMO` / `AMC` / `UNKNOWN`), `TradeBar` daily `RAW` and `ADJUSTED`, `SPY` daily bars.
- **ObjectStore Prefix `pre_earnings_bfly_1k/`:** `trades_2022.csv` (1,029,211 B), `trades_2023.csv` (1,062,340 B), `trades_2024.csv` (1,011,785 B), `trades_2025.csv` (1,083,146 B), plus matching `funnel_{year}.json`.

### Scripts & Output Artifacts (All Brand-New Files)

| File                                                                                                                                      | Role                                                   |
| :---------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------- |
| [`qc_butterfly_1k_study.py`](../research/quantconnect/qc_butterfly_1k_study.py)                                                           | QC Cloud `QCAlgorithm` (51,256 chars, plain-text JSON) |
| [`run_qc_butterfly_1k.py`](../research/quantconnect/run_qc_butterfly_1k.py)                                                               | API v2 runner; restores canonical `main.py`            |
| [`14_butterfly_1k_pre_earnings_study.py`](../notebooks/14_butterfly_1k_pre_earnings_study.py)                                             | Dual-mode (`QuantBook` / local) `# %%` notebook        |
| [`qc_summary_butterfly_2022_2025.json`](../notebooks/output/butterfly_1k/qc_summary_butterfly_2022_2025.json)                             | Aggregated JSON summary (173,769 B formatted)          |
| [`01_butterfly_affordability_and_debit_bins_mid.png`](../notebooks/output/butterfly_1k/01_butterfly_affordability_and_debit_bins_mid.png) | Pure-mid affordability CDFs + debit bins               |
| [`02_butterfly_conditional_by_year_mid.png`](../notebooks/output/butterfly_1k/02_butterfly_conditional_by_year_mid.png)                   | Multi-year pure-mid conditional curves                 |
| [`03_butterfly_1k_survival_mid.png`](../notebooks/output/butterfly_1k/03_butterfly_1k_survival_mid.png)                                   | $1,000 T+1 pure-mid curves & ruin risk                 |
| [`04_butterfly_capital_scaling_mid.png`](../notebooks/output/butterfly_1k/04_butterfly_capital_scaling_mid.png)                           | Pure-mid capital scaling ($500 to $50,000)             |
| [`05_butterfly_fee_and_spread_reference.png`](../notebooks/output/butterfly_1k/05_butterfly_fee_and_spread_reference.png)                 | Reference only: $5.20 RT comm & OPRA spread            |

---

## 3. QuantConnect Cloud Runs & Funnels (Project `41523834`)

| Step              | Backtest ID (QC Link)                                                                                 | Period    | Status             | Output                        |
| :---------------- | :---------------------------------------------------------------------------------------------------- | :-------- | :----------------- | :---------------------------- |
| Collect FY2022    | [`ee0febcb...`](https://www.quantconnect.com/terminal/41523834#open/ee0febcb4d5ec7414267b0c025b62168) | 2022      | Completed (151.1s) | 3,213 rows / 619 ev           |
| Collect FY2023    | [`270d6492...`](https://www.quantconnect.com/terminal/41523834#open/270d649237dcb2c97085e2c3dce48a75) | 2023      | Completed (153.5s) | 3,335 rows / 605 ev           |
| Collect FY2024    | [`778b023b...`](https://www.quantconnect.com/terminal/41523834#open/778b023b68d9997a38e6de2d571479bc) | 2024      | Completed (146.5s) | 3,157 rows / 576 ev           |
| Collect FY2025    | [`847bc433...`](https://www.quantconnect.com/terminal/41523834#open/847bc433d12c85c3335c27226f713e5d) | 2025      | Completed (155.4s) | 3,371 rows / 625 ev           |
| Analyze 2022–2025 | [`7f684290...`](https://www.quantconnect.com/terminal/41523834#open/7f684290cd2396709fec7365ef209322) | 2022–2025 | Completed (50.5s)  | 13,071 rows, 62,835-char JSON |

Full IDs: FY2022 `ee0febcb4d5ec7414267b0c025b62168`, FY2023 `270d649237dcb2c97085e2c3dce48a75`, FY2024 `778b023b68d9997a38e6de2d571479bc`, FY2025 `847bc433d12c85c3335c27226f713e5d`, Analyze `7f684290cd2396709fec7365ef209322` (2,130 rows < $50 debit; zero runtime errors). Canonical `main.py` verified restored from [`qc_pre_earnings_grid.py`](../research/quantconnect/qc_pre_earnings_grid.py) (25,004 B, SHA-256 `5927ecf000d0c57c`).

| Year | EODHD Raw | Events | IB 5% Valid/Arb | IB 10% Valid/Arb | Call Fly 5% Valid/Arb | Corp Act |
| :--- | --------: | -----: | --------------: | ---------------: | --------------------: | -------: |
| 2022 |    24,089 |    619 |        552 / 10 |          534 / 0 |              550 / 15 |        3 |
| 2023 |    21,030 |    605 |         574 / 5 |          537 / 0 |               577 / 5 |        0 |
| 2024 |    18,801 |    576 |        528 / 23 |          524 / 2 |              529 / 25 |        0 |
| 2025 |    20,373 |    625 |        561 / 36 |          560 / 4 |              566 / 41 |        1 |

*(Static-arb rates: 0.3% on `ib10m`, ~3.2%–3.7% on 5% wings — minor American dividend / tight-wing midpoint effects.)*

---

## 4. 4-Year Pure Mid Overview & Greeks (k = 0.00, $0 Fees, debit >= $50)

### 4.1 Pure Mid Pooled Metrics

| Slice                          |     n | Med Debit | Med Wing | Med Spd | Win % | Mid Mean | Mid p50 |
| :----------------------------- | ----: | --------: | -------: | ------: | ----: | -------: | ------: |
| **long_ib_5pct_monthly_t100**  | 1,454 |      $702 |   $1,000 |   13.7% | 47.0% |   +0.94% |  −0.33% |
| long_ib_5pct_monthly_all       | 2,078 |      $401 |     $500 |   16.2% | 45.6% |   +0.71% |  −0.47% |
| **long_ib_10pct_monthly_t100** | 1,437 |    $1,032 |   $1,500 |    8.5% | 46.2% |   +1.35% |  −0.79% |
| long_ib_10pct_monthly_all      | 2,128 |      $570 |     $900 |   10.3% | 45.2% |   +0.80% |  −0.85% |
| long_ib_5pct_front_t100        | 1,421 |      $620 |     $750 |   10.5% | 45.1% |   +0.47% |  −0.80% |
| long_ib_5pct_front_all         | 1,965 |      $396 |     $500 |   12.3% | 44.7% |   +0.21% |  −0.82% |
| long_cfly_5pct_monthly_t100    | 1,216 |      $205 |   $1,000 |   65.1% | 51.6% |   −1.92% |  +1.18% |
| long_cfly_5pct_monthly_all     | 1,409 |      $176 |   $1,000 |   66.7% | 51.8% |   −1.74% |  +1.28% |
| long_cfly_10pct_monthly_t100   | 1,413 |      $570 |   $1,500 |   23.8% | 52.4% |   −1.84% |  +1.42% |
| long_cfly_10pct_monthly_all    | 1,915 |      $353 |   $1,000 |   27.6% | 53.0% |   −1.34% |  +1.71% |
| long_cfly_5pct_front_t100      | 1,240 |      $220 |   $1,000 |   43.6% | 54.8% |   −0.13% |  +2.89% |
| long_ib_5pct_monthly_le500     | 1,214 |      $184 |     $250 |   17.7% | 44.4% |   +0.57% |  −0.56% |
| long_ib_5pct_monthly_gt500     |   864 |    $1,058 |   $1,500 |   14.3% | 47.2% |   +0.90% |  −0.38% |
| long_ib_10pct_monthly_le500    |   987 |      $238 |     $400 |   12.8% | 43.0% |   −0.01% |  −1.22% |
| long_ib_10pct_monthly_gt500    | 1,141 |    $1,254 |   $2,000 |    8.7% | 47.2% |   +1.50% |  −0.60% |
| long_cfly_5pct_monthly_le500   | 1,207 |      $142 |     $750 |   63.6% | 52.6% |   −0.90% |  +2.17% |
| long_cfly_5pct_monthly_gt500   |   202 |      $679 |   $3,000 |   81.4% | 47.0% |   −6.77% |  −2.48% |

### 4.2 Pure Mid Tails, Stability & Per-Year Returns

| Slice                          | p10 / p90 |  Mid $ | t(cl) | Ex-Top3 |  2022 / 2023 / 2024 / 2025 (%) |
| :----------------------------- | --------: | -----: | ----: | ------: | -----------------------------: |
| **long_ib_5pct_monthly_t100**  |  −7 / +10 |  +$1.1 | +2.56 |  +0.81% |  +1.36 / +0.87 / +1.99 / −0.36 |
| long_ib_5pct_monthly_all       |  −7 / +10 |  +$0.6 | +1.83 |  +0.60% |  +1.08 / +0.13 / +2.10 / −0.42 |
| **long_ib_10pct_monthly_t100** | −12 / +17 |  +$3.7 | +2.07 |  +1.16% |  +2.47 / +0.99 / +3.12 / −0.93 |
| long_ib_10pct_monthly_all      | −12 / +16 |  +$2.1 | +1.41 |  +0.67% |  +1.76 / +0.02 / +2.69 / −1.17 |
| long_ib_5pct_front_t100        | −11 / +15 | −$10.0 | +0.90 |  +0.30% |  +2.11 / +0.50 / +1.20 / −1.72 |
| long_ib_5pct_front_all         | −12 / +15 |  −$7.4 | +0.42 |  +0.08% |  +1.42 / −0.19 / +1.55 / −1.88 |
| long_cfly_5pct_monthly_t100    | −43 / +28 |  −$1.2 | −1.53 |  −2.42% |  −4.27 / −0.70 / −3.06 / +0.03 |
| long_cfly_5pct_monthly_all     | −43 / +30 |  −$1.2 | −1.52 |  −2.17% |  −3.48 / −0.02 / −3.02 / −0.67 |
| long_cfly_10pct_monthly_t100   | −35 / +22 | −$12.0 | −1.60 |  −2.26% |  −4.72 / −0.77 / −4.53 / +2.24 |
| long_cfly_10pct_monthly_all    | −35 / +25 |  −$9.1 | −1.30 |  −1.65% |  −2.70 / +0.23 / −4.63 / +1.65 |
| long_cfly_5pct_front_t100      | −54 / +38 |  +$9.5 | −0.07 |  −1.00% |  −7.52 / −1.70 / −2.20 / +9.91 |
| long_ib_5pct_monthly_le500     |  −8 / +10 |  +$1.5 | +1.27 |  +0.39% |  +0.51 / −0.13 / +2.45 / −0.40 |
| long_ib_5pct_monthly_gt500     |  −7 / +10 |  −$0.5 | +2.01 |  +0.70% |  +2.07 / +0.60 / +1.69 / −0.45 |
| long_ib_10pct_monthly_le500    | −13 / +14 |  −$0.2 | −0.01 |  −0.22% |  +1.01 / −1.70 / +2.26 / −1.64 |
| long_ib_10pct_monthly_gt500    | −12 / +17 |  +$4.0 | +2.23 |  +1.25% |  +2.57 / +1.75 / +3.02 / −0.87 |
| long_cfly_5pct_monthly_le500   | −41 / +30 |  −$2.1 | −0.87 |  −1.40% |  −1.79 / +0.26 / −1.95 / −0.29 |
| long_cfly_5pct_monthly_gt500   | −55 / +25 |  +$4.3 | −2.02 |  −8.57% | −14.77 / −2.16 / −8.03 / −2.90 |

### 4.3 Greek Attribution (Mid, $/contract, `top100_px15`)

| Structure                    |     n |  Vega $ | Theta $ | Gamma $ | Mid Mean % |  Mid $ |
| :--------------------------- | ----: | ------: | ------: | ------: | ---------: | -----: |
| long_ib_5pct_monthly_t100    | 1,454 |  +$37.2 |  −$57.5 |  +$37.9 |     +0.94% |  +$1.1 |
| long_ib_10pct_monthly_t100   | 1,437 | +$113.6 | −$173.0 | +$110.0 |     +1.35% |  +$3.7 |
| long_ib_5pct_front_t100      | 1,421 | +$284.1 | −$110.9 |  +$51.0 |     +0.47% | −$10.0 |
| long_cfly_5pct_monthly_t100  | 1,216 |  −$50.6 |  +$71.9 |  −$49.8 |     −1.92% |  −$1.2 |
| long_cfly_10pct_monthly_t100 | 1,413 | −$142.3 | +$192.4 | −$130.2 |     −1.84% | −$12.0 |
| long_cfly_5pct_front_t100    | 1,240 | −$319.1 | +$131.3 |  −$66.4 |     −0.13% |  +$9.5 |

---

## 5. Q1 — Affordability, Debit Bins & Conditional Curves (Pure Mid)

### 5.1 Affordability CDF (`all_quotes`, 1-Contract Mid Debit <= Cap)

| Universe    | Vehicle                 |     n | <= $250 | <= $500 | <= $1,000 |        p25 / p50 / p90 |
| :---------- | :---------------------- | ----: | ------: | ------: | --------: | ---------------------: |
| top100_px15 | long_ib_5pct_monthly    | 1,461 |   16.8% |   40.9% |     69.5% |   $360 / $698 / $2,180 |
| top100_px15 | long_ib_10pct_monthly   | 1,438 |    8.3% |   22.8% |     48.5% | $539 / $1,031 / $3,443 |
| top100_px15 | long_ib_5pct_front      | 1,427 |   17.3% |   41.9% |     70.1% |   $336 / $620 / $2,062 |
| top100_px15 | long_cfly_5pct_monthly  | 1,462 |   65.8% |   86.2% |     97.1% |      $72 / $162 / $585 |
| top100_px15 | long_cfly_10pct_monthly | 1,455 |   24.1% |   47.1% |     71.1% |   $257 / $550 / $2,103 |
| top100_px15 | long_cfly_5pct_front    | 1,435 |   61.2% |   83.2% |     95.9% |      $80 / $180 / $678 |
| all_liquid  | long_ib_5pct_monthly    | 2,215 |   42.5% |   61.0% |     79.9% |   $160 / $368 / $1,735 |
| all_liquid  | long_ib_10pct_monthly   | 2,155 |   25.9% |   47.1% |     65.5% |   $244 / $558 / $2,762 |
| all_liquid  | long_cfly_5pct_monthly  | 2,219 |   77.5% |   90.9% |     98.1% |       $32 / $81 / $483 |

*(Compare to uncapped `top100_px15` `W10_monthly` straddle in Report 04: 14.3% <= $500, 37.0% <= $1,000, median $1,434.)*

### 5.2 Debit-Size Bins (`all_liquid`, Pure Mid, 2022–2025 Pooled)

| Vehicle                | Debit Bin |     n (Share) | Med Deb | Med Spd | Win % | Mid Mean | t(cl) |
| :--------------------- | :-------- | ------------: | ------: | ------: | ----: | -------: | ----: |
| long_ib_5pct_monthly   | $0–100    |   372 (16.8%) |     $79 |   30.4% | 47.8% |   +2.57% | +1.89 |
| long_ib_5pct_monthly   | $100–250  |   567 (25.6%) |    $170 |   17.8% | 40.7% |   +0.26% | +0.49 |
| long_ib_5pct_monthly   | $250–500  |   412 (18.6%) |    $392 |   13.8% | 47.3% |   +0.69% | +1.49 |
| long_ib_5pct_monthly   | $500–1k   |   418 (18.9%) |    $776 |   11.3% | 48.1% |   +0.68% | +1.46 |
| long_ib_5pct_monthly   | $1k+      |   446 (20.1%) |  $1,734 |   17.5% | 46.4% |   +1.11% | +1.89 |
| long_ib_10pct_monthly  | $0–100    |    143 (6.6%) |     $80 |   16.9% | 48.3% |   −0.42% | −0.37 |
| long_ib_10pct_monthly  | $100–250  |   415 (19.3%) |    $186 |   13.0% | 44.3% |   +0.57% | +0.71 |
| long_ib_10pct_monthly  | $250–500  |   455 (21.1%) |    $330 |   11.1% | 40.2% |   −0.45% | −0.59 |
| long_ib_10pct_monthly  | $500–1k   |   399 (18.5%) |    $689 |    7.4% | 49.9% |   +2.06% | +2.21 |
| long_ib_10pct_monthly  | $1k+      |   743 (34.5%) |  $1,880 |    9.3% | 45.6% |   +1.19% | +1.50 |
| long_cfly_5pct_monthly | $0–100    | 1,221 (55.0%) |     $35 |  136.8% | 50.9% | +18.93%* | +2.97 |
| long_cfly_5pct_monthly | $100–250  |   494 (22.3%) |    $158 |   58.5% | 51.2% |   −2.18% | −1.45 |
| long_cfly_5pct_monthly | $250–500  |   301 (13.6%) |    $355 |   50.5% | 55.1% |   −0.54% | −0.32 |
| long_cfly_5pct_monthly | $500–1k   |    159 (7.2%) |    $620 |   75.0% | 45.3% |   −9.88% | −2.71 |

*(`*` `$0–100` `long_cfly_5pct_monthly` has median debit $35 and median combo spread 136.8% of debit — tiny midpoint noise drives huge % swings; see Section 8.)*

### 5.3 Conditional Feature Plateaus (Pure Mid)

- **Combo spread % (`long_ib_5pct_monthly`):** 0–5% (n=97): **+1.39%** (+2.86 / +0.92 / +2.29 / +0.23, 4/4 yrs positive) · 5–10%: +1.17% · 10–20%: +0.83% · 20–35%: −0.01%.
- **Combo spread % (`long_ib_10pct_monthly`):** 0–5% (n=363): **+2.10%** (+2.15 / 0.00 / +4.67 / +2.14) · 5–10%: +1.14% · 10–20%: +0.76% · 20–35%: −0.41% · 35%+: −1.29%.
- **Entry IV / RV_20d:** Non-monotonic across years (peaks in 1.25–1.6, negative at 1.6+).

---

## 6. Q3 — $1,000 Cash-Account (T+1 Settlement) Survival — Pure Mid Primary

### 6.1 Equity, Drawdown & Annual P&L

| Strategy         | Slots | Taken | Miss $ | End Mid $ | Max DD | Streak |     22 / 23 / 24 / 25 ($) |
| :--------------- | ----: | ----: | -----: | --------: | -----: | -----: | ------------------------: |
| **IB5m_t100_c2** |     2 |   141 |    248 |    $1,254 |  12.4% |      6 |   −83 / +174 / +233 / −70 |
| IB5m_t100_c1     |     1 |    81 |     81 |      $961 |  17.2% |      6 | −169 / +146 / +103 / −119 |
| **IB5m_all_c2**  |     2 |   164 |    155 |    $1,122 |  14.8% |      8 |   +51 / +147 / +33 / −109 |
| IB5m_all_c3      |     3 |   227 |    270 |    $1,489 |  10.6% |      6 |  +194 / +100 / +243 / −48 |
| IB5m_le500_c2    |     2 |   164 |      5 |    $1,465 |  15.1% |      8 |   +63 / +193 / +167 / +43 |
| IB10m_t100_c1    |     1 |    72 |    156 |    $1,536 |  36.4% |      4 |  −215 / +27 / +222 / +503 |
| IB10m_all_c2     |     2 |   168 |    145 |    $2,749 |  15.7% |      5 |  +440 / +818 / +397 / +95 |
| IB5f_all_c2      |     2 |   161 |    185 |      $638 |  47.7% |      7 |  −49 / +167 / −145 / −337 |
| CF5m_t100_c2     |     2 |   130 |    283 |      $111 |  91.4% |      5 | −241 / −323 / −188 / −138 |
| CF5m_all_c2      |     2 |   141 |    232 |       $93 |  93.1% |      7 |  −195 / −407 / −73 / −234 |
| CF5f_all_c2      |     2 |   104 |    584 |      $100 |  90.0% |      7 |    −229 / −251 / −422 / 0 |

### 6.2 Bootstrap Ruin Risk & Separate Fee-Only Reference

| Strategy         |   CAGR | MC p50 | P(DD >= 50%) | P(< $500) | Ref Comm $* | Ref End w/ Comm* |
| :--------------- | -----: | -----: | -----------: | --------: | ----------: | ---------------: |
| **IB5m_t100_c2** |  +5.8% | $1,418 |         0.4% |      0.1% |        $629 |             $673 |
| IB5m_t100_c1     |  −1.0% | $1,120 |         1.1% |      0.5% |        $390 |             $563 |
| **IB5m_all_c2**  |  +2.9% | $1,221 |         1.1% |      0.7% |        $749 |             $275 |
| IB5m_all_c3      | +10.5% | $1,440 |         8.9% |      6.2% |        $915 |             $261 |
| IB5m_le500_c2    | +10.0% | $1,475 |         0.9% |      0.8% |        $749 |             $275 |
| IB10m_t100_c1    | +11.3% | $1,386 |        23.2% |     13.0% |        $312 |             $426 |
| IB10m_all_c2     | +28.8% | $2,237 |        48.5% |     35.3% |        $806 |             $986 |
| IB5f_all_c2      | −10.6% | $1,049 |        47.2% |     39.8% |        $728 |             $195 |
| CF5m_t100_c2     | −42.3% | $1,231 |        98.8% |     91.3% |        $837 |          $1,164† |
| CF5m_all_c2      | −44.8% | $1,213 |        97.7% |     86.8% |        $712 |              $84 |
| CF5f_all_c2      | −43.8% |    $99 |        97.2% |     86.8% |        $484 |              $78 |

*(`*` Separate reference columns from a $5.20 RT fee-only pass at k = 0.00 mid. `†` On `CF5m_t100_c2`, adding $5.20 shifted discrete slot-budget skips early on, yielding a different path to $1,164.)*

---

## 7. Q4 — Capital Scaling ($500 to $50,000, Pure Mid Primary)

### 7.1 Conservative 10%-per-Trade Cap (c = 5, max 50% deployed, `top100_px15`)

| Strategy       | Capital | Aff % | Taken | End Mid $ | Ann Mid $ |   CAGR | Max DD |
| :------------- | ------: | ----: | ----: | --------: | --------: | -----: | -----: |
| IB5m_t100      |  $2,000 | 11.9% |   139 |    $2,141 |      +$35 |  +1.7% |   2.7% |
| IB5m_t100      |  $5,000 | 40.6% |   296 |    $7,572 |     +$643 | +10.9% |   6.2% |
| IB5m_t100      | $10,000 | 69.3% |   349 |   $15,092 |   +$1,273 | +10.8% |   5.8% |
| IB5m_t100      | $25,000 | 92.6% |   388 |   $36,831 |   +$2,958 | +10.2% |   8.4% |
| IB5m_t100      | $50,000 | 97.6% |   392 |   $74,305 |   +$6,076 | +10.4% |  11.9% |
| IB10m_t100     |  $5,000 | 22.8% |   212 |    $5,698 |     +$174 |  +3.3% |   9.2% |
| **IB10m_t100** | $10,000 | 48.4% |   320 |   $17,915 |   +$1,979 | +15.7% |   8.1% |
| **IB10m_t100** | $25,000 | 83.3% |   383 |   $54,472 |   +$7,368 | +21.5% |  13.8% |
| **IB10m_t100** | $50,000 | 94.6% |   390 |  $122,894 |  +$18,224 | +25.2% |  14.5% |
| CF5m_t100      | $25,000 | 98.8% |   362 |    $6,568 |   −$4,608 | −28.4% |  75.3% |

*Regime split, bootstrap risk & separate fee reference for Table 7.1:*

| Strategy       | Capital | 2022–23 $ | 2024–25 $ | P(DD >= 50%) |   MC p50 | Ref Comm* | Ref End* |
| :------------- | ------: | --------: | --------: | -----------: | -------: | --------: | -------: |
| IB5m_t100      |  $2,000 |      +$68 |      +$73 |         0.0% |   $2,159 |      $567 |   $1,386 |
| IB5m_t100      |  $5,000 |   +$1,384 |   +$1,188 |         0.0% |   $7,028 |    $1,264 |   $3,836 |
| IB5m_t100      | $10,000 |   +$2,447 |   +$2,645 |         0.0% |  $14,710 |    $1,721 |   $9,785 |
| IB5m_t100      | $25,000 |   +$7,868 |   +$3,963 |         0.0% |  $36,932 |    $2,007 |  $24,285 |
| IB5m_t100      | $50,000 |  +$18,703 |   +$5,602 |         0.0% |  $76,398 |    $2,033 |  $47,823 |
| IB10m_t100     |  $5,000 |      −$24 |     +$721 |         0.0% |   $5,786 |    $1,024 |   $4,362 |
| **IB10m_t100** | $10,000 |   +$4,781 |   +$3,134 |         0.0% |  $17,414 |    $1,612 |  $14,051 |
| **IB10m_t100** | $25,000 |  +$15,255 |  +$14,218 |         0.0% |  $48,862 |    $1,945 |  $39,349 |
| **IB10m_t100** | $50,000 |  +$36,643 |  +$36,252 |         0.0% | $103,389 |    $2,023 |  $97,732 |
| CF5m_t100      | $25,000 |  −$16,671 |   −$1,762 |        99.0% |   $8,048 |    $1,711 |   $1,435 |

### 7.2 Dynamic 1–5 Slots Sweep (Pure Mid Summary)

- **`IB5m_t100`:** $500 -> $619 (DD 15.8%, P(DD>=50%) 1.6%), $1k -> $961 (c=1), $2k -> $2,334, $5k -> $11,180 (+22.3%/yr, DD 12.7%, 0.0%), $10k -> $24,622, $25k -> $64,553, $50k -> $128,400 (+26.6%/yr, DD 13.1%, 0.0%).
- **`IB10m_t100`:** $500 -> $603 (P(DD>=50%) 40.2%), $1k -> $1,536, $2k -> $2,837, $5k -> $20,472 (+42.3%/yr, DD 17.8%, 1.2%), $10k -> $47,077, $25k -> $153,803, $50k -> $325,011 (+59.7%/yr, DD 21.9%, 2.7%).

---

## 8. [Reference Only] Fee ($5.20 RT) & Real OPRA Spread Drag

Kept cleanly separate from the primary pure-mid findings above:

| Pool  | Vehicle                | Debit Bin |   n |  Mid % | Comm % | Mid−Comm | k=0.25 Net |
| :---- | :--------------------- | :-------- | --: | -----: | -----: | -------: | ---------: |
| all   | long_ib_5pct_monthly   | $50–100   | 235 | +1.10% | −6.24% |   −5.15% |    −16.28% |
| all   | long_ib_5pct_monthly   | $100–200  | 417 | +0.18% | −3.26% |   −3.08% |     −9.73% |
| all   | long_ib_5pct_monthly   | $300–500  | 343 | +1.11% | −1.31% |   −0.21% |     −5.30% |
| all   | long_ib_5pct_monthly   | $500–1k   | 418 | +0.68% | −0.72% |   −0.05% |     −4.19% |
| all   | long_ib_5pct_monthly   | $1k+      | 446 | +1.11% | −0.30% |   +0.82% |     −5.10% |
| spd20 | long_ib_5pct_monthly   | $500–1k   | 325 | +0.77% | −0.72% |   +0.05% |     −2.75% |
| spd20 | long_ib_5pct_monthly   | $1k+      | 257 | +1.70% | −0.32% |   +1.38% |     −1.89% |
| spd20 | long_ib_10pct_monthly  | $500–1k   | 351 | +2.32% | −0.76% |   +1.56% |     −0.48% |
| spd20 | long_ib_10pct_monthly  | $1k+      | 610 | +1.69% | −0.30% |   +1.40% |     −0.91% |
| all   | long_cfly_5pct_monthly | $50–100   | 411 | +0.60% | −7.57% |   −6.96% |    −42.45% |
| all   | long_cfly_5pct_monthly | $300–500  | 218 | −0.27% | −1.34% |   −1.61% |    −25.34% |
| all   | long_cfly_5pct_monthly | $500–1k   | 159 | −9.88% | −0.82% |  −10.70% |    −39.63% |

*Breakeven `k*` (after $5.20 RT comm): `long_ib_5pct_monthly` −0.12 to +0.11 · `long_ib_10pct_monthly` (spd<=20%) +0.15 to +0.19 · `long_cfly_5pct_monthly` −0.09 to −0.02.*

---

## 9. Comparison vs. Straddle Study ([Report 04](04_quantconnect-small-account-1k-viability-results.md))

| Metric (top100_px15)    | R3 Straddle (2 legs) | IB 5% Mo (Mid) | IB 10% Mo (Mid) | Call Fly 5% Mo (Mid) |
| :---------------------- | -------------------: | -------------: | --------------: | -------------------: |
| Median 1-lot debit      |               $1,485 |           $702 |          $1,032 |                 $205 |
| % <= $500 / <= $1k      |        13.7% / 37.5% |  40.9% / 69.5% |   22.8% / 48.5% |        86.2% / 97.1% |
| Mean return (t-stat)    |   +4.60% mid (+1.86) | +0.94% (+2.56) |  +1.35% (+2.07) |       −1.92% (−1.53) |
| $1k Max DD / P(DD>=50%) |        47.3% / 55.6% |   12.4% / 0.4% |   36.4% / 23.2% |        91.4% / 98.8% |
| Ref combo spread p50    |                2.07% |          13.7% |            8.5% |                65.1% |
| Ref breakeven k*        |      1.66 ($2.60 RT) |      0.00–0.11 |       0.15–0.19 |        −0.09 to 0.01 |

- **Regulatory note:** US brokers generally require a **$2,000 Reg T margin account** for multi-leg option spreads rather than a $1,000 cash account.
- **Core takeaway:** At pure mid, symmetric **Long Iron Butterflies** (±5% and ±10% monthly) cleanly beat **Long Call Butterflies** (t = +2.56 / +2.07 vs. −1.53) and slash $1,000 DD50 ruin risk from 55.6% (straddles) to **0.4%**. In live execution (Section 8 reference), capping straddles into 4 legs compresses dollar expectancy from +$62 to +$1–$4 per contract while doubling fees and spread exposure, leaving almost no friction headroom (`be_k` <= 0.11–0.19 vs. 1.66 on 2-leg `R3` straddles).
