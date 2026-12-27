# QuantConnect Small-Account ($1,000) Pre-Earnings Long-Volatility Viability Results (FY2022–FY2025)

- **Status:** Complete (4-year real OPRA distributions-first study; no Stage 2 build promoted at $1,000)
- **Project:** `Pre-Earnings IV Ramp Research` (`projectId = 41523834`) — https://www.quantconnect.com/terminal/41523834
- **Prior Docs:** [`01_quantconnect-pre-earnings-research-and-backtest-plan.md`](01_quantconnect-pre-earnings-research-and-backtest-plan.md) · [`02_quantconnect-stage1-results.md`](02_quantconnect-stage1-results.md) · [`03_distributions-first-research-methodology.md`](03_distributions-first-research-methodology.md)

---

## 1. Executive Verdict

**No — the pre-earnings long-volatility strategy is not viably tradable with $1,000 total starting capital.**

Across **FY2022–FY2025** on real QuantConnect OPRA minute `QuoteBar`s (11,105 valid trade rows, 2,425 events, zero upfront debit/spread/IV-RV cutoffs):

1. **The underlying edge held up in all 4 years — but lives in larger tickets.** `R3_W10m_spd<=3%` (n = 565, median debit $1,485) returned +3.69% at k = 0.25 (+2.70% / +1.26% / +7.29% / +2.74% across 2022–2025, t = +1.86). `R5_W10m_tight10` (n = 1,048, median debit $1,344) returned +3.14% (+3.59% / +0.18% / +6.43% / +2.77%, t = +2.13).
2. **Restricting to $1,000-affordable tickets selects into the worst tail.** Only 13.7% of tight `top100_px15` `W10_monthly` straddles cost <= $500 (3.1% <= $250). Small-ticket slices (<= $500) lose money or collapse to noise:
   - `CAND_SM_spd5_le500` (n = 427): −0.88% (k = 0.25, t = −0.61, 3/4 years negative).
   - `CAND_ST5m_spd5_le500` (n = 378): +1.51% (t = +0.41, ex-top-3 = −0.70%, 2/4 years negative), whereas > $500 (n = 434) earned **+7.02%** (4/4 years positive, t = +1.96).
3. **$2.60 round-trip commission + real OPRA spreads destroy small debits.** Even restricted to tight <= 10% quotes, $100–$200 tickets lose −4.15% to −6.36% at k = 0.25, and $300–$500 ATM straddles still lose −1.68% (monthly) / −1.99% (front).
4. **Portfolio survival at $1,000 is dominated by ruin risk and path luck.** Under exact cash-account T+1 settlement, every candidate shows **48%–90%** weekly-block bootstrap P(Max DD >= 50%), **31%–72%** P(Equity < $500), and **11–16** trade 95th-pct losing streaks.
5. **Minimum viable capital:** **~$25,000** under a conservative 10%-per-trade / 50%-max-deployed cap on `R3_W10m_spd<=3%` (73.8% of trades fit in $2,500/slot; +$10,258/yr, 27.5% CAGR, 22.3% max DD, 0.6% bootstrap P(DD >= 50%) at k = 0.25; +$8,433/yr, 23.8% CAGR at k = 0.50). **$10,000** is the bare-minimum proof-of-concept tier (31.5% reachability, +$473–$794/yr, 0.0% bootstrap P(DD >= 50%)).

---

## 2. Exact Study Period, Data Sources & Code Provenance

### Period, Timing & Modeling Assumptions
- **Study Period:** 2022-01-01 through 2025-12-31 (full calendar years FY2022, FY2023, FY2024, FY2025).
- **Entry / Exit Window:** `W10` — entry 10 NYSE trading days strictly before `T_last` at 15:45 ET; exit at `T_last` (`ed` if AMC on a trading day, else prior NYSE trading day) at 15:45 ET.
- **Expiration Selection:** `front` (earliest expiry > `earnings_date`, exit DTE >= 1, entry DTE <= 35); `monthly` (earliest expiry > `front` if `front` exists, 25 <= entry DTE <= 65).
- **5 Structures Evaluated per Event:** `straddle_monthly` (ATM C+P), `straddle_front` (ATM C+P), `strangle_5pct_monthly` (±5% OTM P+C, `k_put < k_call`), `strangle_10pct_monthly` (±10% OTM P+C, `k_put < k_call`), `strangle_5pct_front` (±5% OTM P+C, `k_put < k_call`).
- **Universe Tiers (no market-cap filter, price >= $5.00, >= 20 coarse daily obs/yr):**
  - `top100_px15`: Top 100 earnings tickers by mean annual dollar volume with median weekly-sampled price >= $15.00 (100% of valid events kept).
  - `top100_lowpx`: Top 100 overall dollar-volume tickers with median price in [$5.00, $15.00) (100% kept).
  - `rank101_300_lowpx`: Tickers ranked #101–#300 by dollar volume with median price in [$5.00, $60.00] (cap 260/yr; actual counts 186–231, so zero downsampling).
- **No Upfront Filters:** Collected every valid two-sided OPRA quote pair (`bid > 0` and `ask > bid` on both legs at entry and exit) with `debit > 0`. Corporate actions excluded where `|(spot_x/spot_e - 1) - (adj_x/adj_e - 1)| > 2%`.
- **Fees & Fill Model:** Flat $0.65/leg-side ($1.30 entry + $1.30 exit = **$2.60 RT** for 2-leg structures); fill fractions `k in {0.00, 0.25, 0.50, 1.00}`; Black-Scholes IV/Greeks at `RATE = 0.05`.
- **Cash-Account Settlement (T+1):** Exact NYSE next-trading-day settlement from `SPY` daily history (2021-12-15 to 2026-01-15), zero Good Faith Violations, no PDT constraint, integer lots (1 lot fixed at $1,000; `floor(budget / entry_cost)` above $1,000).

### Data Sources (Retained Inside QC Cloud — Zero Local Raw OPRA Export)
- **Option Quotes:** QuantConnect OPRA minute `QuoteBar`s (`bidclose` / `askclose` over `[t - 15m, t]`, tz-naive `America/New_York`).
- **Earnings Calendar:** `EODHDUpcomingEarnings` (`BMO` / `AMC` / `UNKNOWN`).
- **Equity Prices & Corporate Actions:** `TradeBar` daily closes in `DataNormalizationMode.RAW` and `ADJUSTED`.
- **Trading Calendar & Settlement:** `SPY` daily bars.
- **ObjectStore Keys:** `pre_earnings_1k/trades_2022.csv` (836,119 B), `trades_2023.csv` (859,584 B), `trades_2024.csv` (827,599 B), `trades_2025.csv` (903,221 B), plus matching `funnel_{year}.json`.

### Scripts & Output Artifacts

| File                                                                                                                        | Role                                                            |
| :-------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------- |
| [`qc_small_account_1k_study.py`](../research/quantconnect/qc_small_account_1k_study.py)                                     | QC Cloud `QCAlgorithm` (`collect` / `analyze`, plain-text JSON) |
| [`run_qc_small_account_1k.py`](../research/quantconnect/run_qc_small_account_1k.py)                                         | API v2 runner; restores canonical `main.py` (25,004 B)          |
| [`13_small_account_1k_pre_earnings_study.py`](../notebooks/13_small_account_1k_pre_earnings_study.py)                       | Dual-mode (`QuantBook` / local) `# %%` notebook                 |
| [`qc_summary_2022_2025.json`](../notebooks/output/small_account_1k/qc_summary_2022_2025.json)                               | Aggregated statistics JSON (317,682 B unpacked)                 |
| [`01_affordability_and_debit_bins.png`](../notebooks/output/small_account_1k/01_affordability_and_debit_bins.png)           | Affordability CDFs + debit-bin returns                          |
| [`02_conditional_distributions_by_year.png`](../notebooks/output/small_account_1k/02_conditional_distributions_by_year.png) | Multi-year conditional feature curves                           |
| [`03_small_ticket_fee_spread_drag.png`](../notebooks/output/small_account_1k/03_small_ticket_fee_spread_drag.png)           | Fee ($2.60 RT) + OPRA spread drag waterfall                     |
| [`04_1k_portfolio_survival_and_equity.png`](../notebooks/output/small_account_1k/04_1k_portfolio_survival_and_equity.png)   | $1,000 T+1 equity curves & bootstrap ruin risk                  |
| [`05_minimum_capital_scaling.png`](../notebooks/output/small_account_1k/05_minimum_capital_scaling.png)                     | Capital scaling ($500 to $50,000)                               |

*(Reproduce locally via `python notebooks/13_small_account_1k_pre_earnings_study.py`; reproduce on QC Cloud via `run_qc_small_account_1k.py` or `--analyze-only`.)*

---

## 3. QuantConnect Cloud Runs (Project `41523834`)

| Step              | Backtest ID (QC Link)                                                                                 | Period    | Status            | Output                          |
| :---------------- | :---------------------------------------------------------------------------------------------------- | :-------- | :---------------- | :------------------------------ |
| Collect FY2022    | [`615dc66e...`](https://www.quantconnect.com/terminal/41523834#open/615dc66e91c14ef0913ce2507a909d40) | 2022      | Completed (err=0) | 2,705 rows / 619 ev (836,119 B) |
| Collect FY2023    | [`a87dcddd...`](https://www.quantconnect.com/terminal/41523834#open/a87dcddd9885fb43a202899e07b547b7) | 2023      | Completed (err=0) | 2,805 rows / 605 ev (859,584 B) |
| Collect FY2024    | [`d470a86d...`](https://www.quantconnect.com/terminal/41523834#open/d470a86d4e3f7dcac85ecb6487c41a4c) | 2024      | Completed (err=0) | 2,686 rows / 576 ev (827,599 B) |
| Collect FY2025    | [`83085df9...`](https://www.quantconnect.com/terminal/41523834#open/83085df9438067c460c475f3ab3fedad) | 2025      | Completed (err=0) | 2,909 rows / 625 ev (903,221 B) |
| Analyze 2022–2025 | [`4b9d0335...`](https://www.quantconnect.com/terminal/41523834#open/4b9d0335d6eb10dd6b978107a8a6984b) | 2022–2025 | Completed (err=0) | 11,105 rows, 96,195-char JSON   |

Full IDs: FY2022 `615dc66e91c14ef0913ce2507a909d40`, FY2023 `a87dcddd9885fb43a202899e07b547b7`, FY2024 `d470a86d4e3f7dcac85ecb6487c41a4c`, FY2025 `83085df9438067c460c475f3ab3fedad`, Analyze `4b9d0335d6eb10dd6b978107a8a6984b` (superseding earlier truncated run `7420031e63eed9dfe79829e7377d7102`). Project `main.py` restored verbatim from [`qc_pre_earnings_grid.py`](../research/quantconnect/qc_pre_earnings_grid.py) (25,004 B, SHA-256 `5927ecf000d0c57c`).

---

## 4. Collection Funnels & 4-Year Baseline (2022–2025)

### 4.1 Annual Collection Funnel

*Retained rows include 538 trades with debit < $50 (`fb_meta_overlap_2022 = 0`). Runtime errors: 0 in all 4 years.*

| Year | EODHD Raw | Events |     Q1/Q2/Q3/Q4 | Top100 >=$15 | Low-Px Pool |  Rows | Corp Act |
| :--- | --------: | -----: | --------------: | -----------: | ----------: | ----: | -------: |
| 2022 |    24,089 |    619 | 153/159/154/153 |          372 |    16 + 231 | 2,705 |        3 |
| 2023 |    21,030 |    605 | 142/155/154/154 |          379 |     8 + 218 | 2,805 |        0 |
| 2024 |    18,801 |    576 | 136/147/146/147 |          379 |    11 + 186 | 2,686 |        0 |
| 2025 |    20,373 |    625 | 136/191/149/149 |          411 |    13 + 201 | 2,909 |        1 |

- **Top-10 tickers:** 2022 `TSLA, AAPL, NVDA, AMZN, AMD, MSFT, FB, META, GOOGL, GOOG` (0 overlapping `FB`/`META` dates); 2025 `TSLA, NVDA, AAPL, META, MSFT, PLTR, AMZN, AMD, GOOGL, AVGO`.
- **Sample lower-priced tickers (< $25):** `F, T, SNAP, AMC, CCL, VALE, AAL, LCID, PLUG, PLTR, SOFI, GOLD, DKNG, RIVN, MARA, NU, HOOD, INTC, OPEN, WBD`.
- **Valid rows (`sm / st5m`):** 2022 `568 / 557`, 2023 `588 / 579`, 2024 `556 / 547`, 2025 `611 / 595`.

### 4.2 Frozen Rules & Small-Ticket Slices — 4-Year Pooled (`+$2.60` RT)

| Rule                     |     n | Med Debit | Med Spd | Win % | k=0.25 % | k=0.50 % | k=1.00 % |
| :----------------------- | ----: | --------: | ------: | ----: | -------: | -------: | -------: |
| **R3_W10m_spd<=3%**      |   565 |    $1,485 |   2.07% | 42.8% |   +3.69% |   +3.03% |   +1.72% |
| **R5_W10m_tight10**      | 1,048 |    $1,344 |   2.88% | 41.2% |   +3.14% |   +2.26% |   +0.50% |
| R1_W10m_IVRV<=1.10       |   256 |    $1,564 |   2.93% | 36.7% |   +3.43% |   +2.53% |   +0.74% |
| CAND_ST5m_spd5_all       |   812 |      $540 |   3.11% | 40.6% |   +4.45% |   +3.58% |   +1.85% |
| CAND_ST5m_spd5_le500     |   378 |      $264 |   3.31% | 36.8% |   +1.51% |   +0.62% |   −1.15% |
| **CAND_ST5m_spd5_gt500** |   434 |    $1,068 |   2.95% | 44.0% |   +7.02% |   +6.16% |   +4.46% |
| CAND_SM_spd5_le500       |   427 |      $303 |   3.24% | 36.3% |   −0.88% |   −1.77% |   −3.55% |
| CAND_SM_spd5_le1000      |   740 |      $432 |   3.17% | 37.3% |   +0.11% |   −0.80% |   −2.60% |

### 4.3 Frozen Rules — Stability & Per-Year Returns (`k = 0.25`)

| Rule                     | Mean $ | Median % | t(cl) | Ex-Top3 | be_k |      2022 / 2023 / 2024 / 2025 |
| :----------------------- | -----: | -------: | ----: | ------: | ---: | -----------------------------: |
| **R3_W10m_spd<=3%**      | +$62.1 |   −3.38% | +1.86 |  +2.75% | 1.66 |  +2.70 / +1.26 / +7.29 / +2.74 |
| **R5_W10m_tight10**      | +$33.9 |   −4.67% | +2.13 |  +2.63% | 1.14 |  +3.59 / +0.18 / +6.43 / +2.77 |
| R1_W10m_IVRV<=1.10       | −$25.1 |   −7.45% | +1.11 |  +1.78% | 1.21 | +2.63 / −3.75 / −0.24 / +11.92 |
| CAND_ST5m_spd5_all       | +$41.7 |   −7.50% | +1.39 |  +3.08% | 1.53 |  +2.12 / +4.05 / +9.21 / +1.94 |
| CAND_ST5m_spd5_le500     |  +$6.2 |   −9.54% | +0.41 |  −0.70% | 0.67 |  −0.36 / +2.90 / +4.02 / −2.91 |
| **CAND_ST5m_spd5_gt500** | +$72.5 |   −5.41% | +1.96 |  +4.82% | 2.31 | +3.99 / +5.53 / +13.91 / +4.64 |
| CAND_SM_spd5_le500       |  −$1.9 |   −6.57% | −0.61 |  −1.94% | 0.00 |  −0.89 / −2.94 / +2.65 / −2.27 |
| CAND_SM_spd5_le1000      |  +$3.7 |   −6.44% | +0.08 |  −0.54% | 0.28 |  −0.82 / −2.32 / +4.05 / −0.28 |

### 4.4 Greek Attribution ($/contract, entry to exit mid)

| Rule                 |     n |  Vega $ | Theta $ | Gamma $ | Gross Mid % | Net k=0.25 $ |
| :------------------- | ----: | ------: | ------: | ------: | ----------: | -----------: |
| R3_W10m_spd<=3%      |   565 | +$423.8 | −$507.2 | +$321.6 |      +4.60% |       +$62.1 |
| R5_W10m_tight10      | 1,048 | +$427.8 | −$524.2 | +$330.7 |      +4.31% |       +$33.9 |
| CAND_ST5m_spd5_all   |   812 | +$328.1 | −$391.5 | +$246.6 |      +6.05% |       +$41.7 |
| CAND_ST5m_spd5_le500 |   378 | +$113.0 | −$116.9 |  +$62.1 |      +3.67% |        +$6.2 |
| CAND_ST5m_spd5_gt500 |   434 | +$515.8 | −$631.2 | +$407.6 |      +8.12% |       +$72.5 |
| CAND_SM_spd5_le500   |   427 |  +$63.1 |  −$74.8 |  +$39.5 |      +1.00% |        −$1.9 |

In every positive rule, **Vega + Theta is negative** (−$83.4 on `R3`, −$96.4 on `R5`, −$115.4 on `CAND_ST5m_spd5_gt500`). **Long Gamma supplies >100% of the profit.**

---

## 5. Q1 — Affordability & Debit-Size Selection Bias

### 5.1 Affordability CDF — `top100_px15` (1-Contract Debit <= Cap)

| Quotes  | Vehicle                |     n | <= $250 | <= $500 | <= $1,000 |        p25 / p50 / p90 |
| :------ | :--------------------- | ----: | ------: | ------: | --------: | ---------------------: |
| all     | straddle_monthly       | 1,500 |    3.9% |   14.3% |     37.0% | $726 / $1,434 / $5,146 |
| all     | straddle_front         | 1,478 |    5.3% |   17.7% |     43.3% | $618 / $1,186 / $4,279 |
| all     | strangle_5pct_monthly  | 1,491 |   22.6% |   42.0% |     64.9% |   $274 / $642 / $3,030 |
| all     | strangle_10pct_monthly | 1,407 |   41.6% |   62.0% |     79.2% |   $128 / $320 / $1,832 |
| all     | strangle_5pct_front    | 1,438 |   28.9% |   49.9% |     72.9% |   $211 / $503 / $2,250 |
| tight10 | straddle_monthly       | 1,048 |    3.1% |   13.7% |     37.5% | $745 / $1,344 / $4,586 |
| tight10 | straddle_front         | 1,124 |    5.1% |   19.3% |     46.7% | $600 / $1,079 / $3,546 |
| tight10 | strangle_5pct_monthly  |   642 |   12.3% |   33.8% |     63.2% |   $386 / $764 / $2,740 |
| tight10 | strangle_10pct_monthly |   390 |   24.4% |   47.9% |     75.4% |   $254 / $522 / $1,791 |
| tight10 | strangle_5pct_front    |   670 |   19.4% |   43.9% |     70.9% |   $300 / $602 / $2,155 |

### 5.2 Affordability CDF — `all_liquid` (Incl. Rank 101–300 Lower-Priced)

| Quotes  | Vehicle                |     n | <= $250 | <= $500 | <= $1,000 |      p25 / p50 / p90 |
| :------ | :--------------------- | ----: | ------: | ------: | --------: | -------------------: |
| all     | straddle_monthly       | 2,323 |   14.5% |   36.8% |     57.5% | $350 / $772 / $4,038 |
| all     | straddle_front         | 2,264 |   19.2% |   40.8% |     61.7% | $296 / $663 / $3,308 |
| all     | strangle_5pct_monthly  | 2,278 |   39.2% |   58.7% |     76.0% | $154 / $361 / $2,213 |
| all     | strangle_10pct_monthly | 2,107 |   54.9% |   72.1% |     85.5% |  $86 / $209 / $1,371 |
| all     | strangle_5pct_front    | 2,133 |   44.6% |   63.5% |     81.2% | $122 / $300 / $1,746 |
| tight10 | straddle_monthly       | 1,445 |   10.4% |   30.4% |     53.2% | $420 / $885 / $3,708 |
| tight10 | straddle_front         | 1,542 |   15.1% |   36.4% |     60.2% | $341 / $733 / $2,944 |
| tight10 | strangle_5pct_monthly  |   858 |   23.4% |   47.1% |     71.9% | $272 / $536 / $2,306 |
| tight10 | strangle_10pct_monthly |   511 |   33.9% |   57.7% |     80.8% | $194 / $388 / $1,560 |
| tight10 | strangle_5pct_front    |   885 |   30.2% |   54.0% |     77.5% | $216 / $442 / $1,917 |

### 5.3 Debit-Size Bin Returns (`all_liquid`, 2022–2025 Pooled, `+$2.60` RT)

| Vehicle                | Debit Bin |   n (Share) | Med Spd | Gross % | k=0.25 % | k=0.50 % | t(cl) |
| :--------------------- | :-------- | ----------: | ------: | ------: | -------: | -------: | ----: |
| straddle_monthly       | $0–100    |   27 (1.2%) |   11.4% |  +9.89% |   +1.22% |   −4.11% | +0.19 |
| straddle_monthly       | $100–250  | 308 (13.3%) |    5.2% |  +4.56% |   +0.74% |   −1.54% | +0.39 |
| straddle_monthly       | $250–500  | 519 (22.3%) |    4.6% |  −0.46% |   −2.82% |   −4.44% | −1.71 |
| straddle_monthly       | $500–1k   | 479 (20.6%) |    3.9% |  +2.39% |   +0.56% |   −0.89% | +0.29 |
| straddle_monthly       | $1k–2.5k  | 551 (23.7%) |    3.3% |  +3.74% |   +2.38% |   +1.20% | +1.61 |
| straddle_monthly       | $2.5k+    | 439 (18.9%) |    4.5% |  +4.48% |   +2.90% |   +1.38% | +1.23 |
| strangle_5pct_monthly  | $0–100    | 307 (13.5%) |   12.3% |  +6.42% |   −4.37% |   −9.98% | −0.93 |
| strangle_5pct_monthly  | $100–250  | 585 (25.7%) |    7.4% |  −0.37% |   −4.64% |   −7.24% | −1.29 |
| strangle_5pct_monthly  | $250–500  | 445 (19.5%) |    5.8% |  +1.94% |   −0.96% |   −3.10% | −0.29 |
| strangle_5pct_monthly  | $500–1k   | 394 (17.3%) |    4.9% |  +8.66% |   +6.38% |   +4.48% | +1.87 |
| strangle_5pct_monthly  | $1k–2.5k  | 357 (15.7%) |    5.5% |  +7.03% |   +4.90% |   +2.94% | +1.55 |
| strangle_5pct_monthly  | $2.5k+    |  190 (8.3%) |    6.8% |  +1.58% |   −0.58% |   −2.69% | −0.13 |
| strangle_10pct_monthly | $0–100    | 601 (28.5%) |   16.4% |  −1.33% |  −16.29% |  −24.54% | −3.97 |
| strangle_10pct_monthly | $100–250  | 555 (26.3%) |    8.7% |  +4.35% |   −0.89% |   −4.41% | −0.19 |
| straddle_front         | $100–250  | 365 (16.1%) |    4.8% |  −0.31% |   −3.40% |   −4.97% | −1.59 |
| straddle_front         | $250–500  | 490 (21.6%) |    4.0% |  −1.84% |   −4.02% |   −5.43% | −1.74 |
| strangle_5pct_front    | $0–100    | 414 (19.4%) |   10.1% |  −5.36% |  −14.10% |  −17.36% | −2.31 |
| strangle_5pct_front    | $100–250  | 537 (25.2%) |    6.3% |  −6.49% |  −10.05% |  −11.91% | −2.58 |

### 5.4 Conditional Feature Plateaus (`straddle_monthly`, `k = 0.25`)

- **Combo spread % (only consistent multi-year pattern):** 0–2% (n=311, deb p50 $1,520): **+3.84%** (+4.47 / +1.26 / +6.04 / +4.59, 4/4 yrs positive) · 2–3%: +2.16% · 3–5%: +1.02% · 5–8%: −0.35% · 8–12%: −0.99% · 12–20%: −0.84% · 20%+: −8.98%.
- **Underlying spot price:** $5–20: −0.65% · $20–40: −1.11% · $40–75: +0.48% · $75–150: +1.55% · $150–300: −0.30% · $300+: **+4.21%** (median debit $4,405).
- **Entry IV / RV_20d:** No monotonic slope across years (<0.9: −0.96/−8.44/−5.16/+10.54; 0.9–1.1: +2.26/−1.68/+0.85/−2.01; 1.1–1.3: +0.68/−0.06/+11.32/−4.42; 1.3–1.6: +2.80/+1.76/+3.72/−3.13; 2.0+: −3.15%).

---

## 6. Q2 — Exact Fee ($2.60 RT) & OPRA Spread Drag Waterfall

### 6.1 `straddle_monthly` (`all_quotes` vs. `tight10`)

| Quotes  | Debit Bin |   n | Gross % | Comm % | k=0.25 Net | k=0.50 Net |  be_k |
| :------ | :-------- | --: | ------: | -----: | ---------: | ---------: | ----: |
| all     | $50–100   |  26 | +11.05% | −3.19% |     +2.49% |     −2.88% |  0.37 |
| all     | $100–200  | 181 |  +5.67% | −1.78% |     +1.11% |     −1.66% |  0.35 |
| all     | $200–300  | 240 |  +1.95% | −1.07% |     −0.72% |     −2.32% |  0.14 |
| all     | $300–500  | 406 |  −0.81% | −0.68% |     −3.11% |     −4.72% | −0.23 |
| all     | $500–1k   | 479 |  +2.39% | −0.37% |     +0.56% |     −0.89% |  0.35 |
| all     | $1k+      | 990 |  +4.07% | −0.12% |     +2.61% |     +1.28% |  0.74 |
| tight10 | $100–200  |  86 |  −2.68% | −1.71% |     −5.33% |     −6.28% | −1.15 |
| tight10 | $200–300  | 129 |  +2.25% | −1.05% |     +0.27% |     −0.65% |  0.32 |
| tight10 | $300–500  | 223 |  −0.12% | −0.69% |     −1.68% |     −2.55% | −0.23 |
| tight10 | $500–1k   | 328 |  +2.53% | −0.37% |     +1.22% |     +0.28% |  0.57 |
| tight10 | $1k+      | 678 |  +5.11% | −0.13% |     +4.11% |     +3.24% |  1.43 |

### 6.2 `strangle_5pct_monthly` (`tight10` Only)

| Debit Bin |   n | Gross % | Comm % | Spd k=0.25 | k=0.25 Net | k=1.00 Net |  be_k |
| :-------- | --: | ------: | -----: | ---------: | ---------: | ---------: | ----: |
| $50–100   |  20 |  −0.77% | −3.94% |     −1.03% |     −5.74% |     −8.81% | −1.15 |
| $100–200  | 118 |  −1.41% | −1.75% |     −0.99% |     −4.15% |     −7.13% | −0.80 |
| $200–300  | 100 |  +5.15% | −1.08% |     −0.89% |     +3.19% |     +0.51% |  1.14 |
| $300–500  | 163 |  +5.47% | −0.69% |     −0.86% |     +3.92% |     +1.34% |  1.39 |
| $500–1k   | 213 |  +9.68% | −0.37% |     −0.91% |     +8.40% |     +5.67% |  2.56 |
| $1k+      | 241 |  +8.45% | −0.15% |     −0.85% |     +7.45% |     +4.92% |  2.45 |

---

## 7. Q3 — $1,000 Cash-Account (T+1 Settlement) Survival (2022–2025, `k = 0.25`)

### 7.1 Equity, Drawdown & Annual P&L

| Strategy               | Slots | Taken | Miss $ |  End $ | Max DD | Streak |          22 / 23 / 24 / 25 ($) |
| :--------------------- | ----: | ----: | -----: | -----: | -----: | -----: | -----------------------------: |
| SM_t100_spd3_c1        |     1 |    54 |     99 | $3,609 |  47.3% |      9 |     −38 / +117 / +459 / +2,070 |
| SM_t100_spd5_c1        |     1 |    70 |     84 | $4,123 |  59.1% |     10 |  −500 / +727 / +1,221 / +1,675 |
| SM_t100_spd5_c2        |     2 |    70 |    495 | $1,469 |  39.5% |      9 |       −194 / −52 / +448 / +267 |
| SM_all_spd5_c2         |     2 |    54 |    752 |   $291 |  71.1% |      5 |       −409 / −104 / −115 / −82 |
| SM_all_spd5_c3         |     3 |   110 |    683 | $1,657 |  48.0% |     10 |       −163 / −95 / +418 / +496 |
| ST5m_all_spd5_c1       |     1 |    32 |    415 |    $58 |  95.4% |     16 |        −600 / −286 / −21 / −36 |
| ST5m_all_spd5_c2       |     2 |   137 |     62 | $5,870 |  68.4% |     11 | +63 / +1,349 / +1,942 / +1,517 |
| ST5m_all_spd5_le500_c2 |     2 |   105 |      3 | $2,130 |  71.7% |     13 |    −155 / +610 / +1,361 / −687 |
| ST5m_all_spd10_c2      |     2 |   143 |    231 | $4,345 |  78.5% |      8 |  −405 / +197 / +1,131 / +2,423 |
| SF_all_spd10_c2        |     2 |    91 |    912 |   $242 |  89.3% |     10 |      −270 / −397 / +188 / −280 |
| ST10m_all_spd10_c3     |     3 |    53 |    785 |   $138 |  91.4% |     19 |            −466 / −396 / 0 / 0 |
| ST5f_all_spd10_c3      |     3 |    59 |  1,168 |   $122 |  90.0% |      9 |            −570 / −308 / 0 / 0 |

### 7.2 Costs, Monte Carlo & Weekly-Block Bootstrap Risk (1,000 Paths)

| Strategy               | Comm $ | Spread $ | MC p50 |    MC p10 / p90 | P(DD >= 50%) | P(< $500) | st95 |
| :--------------------- | -----: | -------: | -----: | --------------: | -----------: | --------: | ---: |
| SM_t100_spd3_c1        |   $140 |     $307 | $3,010 |   $892 / $3,609 |        55.6% |     31.0% |   11 |
| SM_t100_spd5_c1        |   $182 |     $450 | $1,248 |   $727 / $5,169 |        66.7% |     47.2% |   11 |
| SM_t100_spd5_c2        |   $182 |     $262 | $1,625 | $1,267 / $1,963 |        65.8% |     40.7% |   13 |
| SM_all_spd5_c2         |   $140 |      $99 |   $305 |   $239 / $1,532 |        78.8% |     67.4% |   14 |
| SM_all_spd5_c3         |   $286 |     $280 | $1,245 |   $371 / $1,656 |        87.1% |     68.9% |   13 |
| ST5m_all_spd5_c1       |    $83 |      $59 | $2,565 |    $59 / $3,506 |        85.5% |     54.5% |   12 |
| ST5m_all_spd5_c2       |   $356 |     $657 | $5,820 | $2,530 / $7,336 |        70.0% |     40.1% |   13 |
| ST5m_all_spd5_le500_c2 |   $273 |     $243 | $2,108 |   $314 / $3,456 |        48.2% |     35.2% |   13 |
| ST5m_all_spd10_c2      |   $372 |     $581 |   $233 |   $100 / $3,784 |        85.3% |     65.5% |   14 |
| SF_all_spd10_c2        |   $237 |     $180 |   $392 |   $223 / $6,554 |        89.6% |     71.7% |   14 |
| ST10m_all_spd10_c3     |   $138 |     $115 |   $129 |     $112 / $145 |        77.8% |     58.1% |   16 |
| ST5f_all_spd10_c3      |   $153 |      $90 |   $114 |      $90 / $141 |        92.2% |     74.3% |   15 |

**Stress check (k = 0.50 / k = 1.00):**
- `SM_t100_spd3_c1`: $3,433 (k=0.50, DD 50.0%, 22–23: −$65, P(DD>=50%) 65.0%) -> **$892** (k=1.00, −2.8%/yr).
- `ST5m_all_spd5_le500_c2`: **$215** (k=0.50, −31.9%/yr, DD 87.1%) -> **$216** (k=1.00).
- `SM_all_spd5_c2`: **$241** (k=0.50) -> **$211** (k=1.00).
- **Path-dependency proof:** `SM_t100_spd3` earned 79% of its $1k profit in 2025 alone (2022–2023 = +$79), and at $2,000 (c = 2) actually lost money ($1,809, DD 51.9%, P(DD>=50%) 78.0%). `ST5m_all_spd5_c2` only grew because early variance lifted it past $500 tickets into the >$500 bin; capped to <= $500 at k = 0.50, it collapsed to $215.

---

## 8. Q4 — Minimum Capital Scaling ($500 to $50,000, 2022–2025)

### 8.1 Conservative 10%-per-Trade Cap (c = 5, max 50% deployed)

| Strategy         |    k | Capital | Aff % | Taken |  Final $ |    Ann $ |   CAGR |
| :--------------- | ---: | ------: | ----: | ----: | -------: | -------: | -----: |
| SM_t100_spd3     | 0.25 |  $5,000 | 12.2% |    75 |   $6,175 |    +$294 |  +5.4% |
| SM_t100_spd3     | 0.50 |  $5,000 | 12.2% |    72 |   $6,008 |    +$252 |  +4.7% |
| SM_t100_spd3     | 0.25 | $10,000 | 31.5% |   149 |  $13,176 |    +$794 |  +7.1% |
| SM_t100_spd3     | 0.50 | $10,000 | 31.5% |   144 |  $11,890 |    +$473 |  +4.4% |
| **SM_t100_spd3** | 0.25 | $25,000 | 73.8% |   245 |  $66,032 | +$10,258 | +27.5% |
| **SM_t100_spd3** | 0.50 | $25,000 | 73.8% |   244 |  $58,731 |  +$8,433 | +23.8% |
| SM_t100_spd3     | 0.25 | $50,000 | 92.4% |   264 | $159,114 | +$27,279 | +33.6% |
| SM_t100_spd3     | 0.50 | $50,000 | 92.4% |   262 | $126,072 | +$19,018 | +26.0% |
| ST5m_all_spd5    | 0.25 |  $5,000 | 46.6% |   185 |   $4,092 |    −$227 |  −4.9% |
| ST5m_all_spd5    | 0.25 | $10,000 | 71.2% |   270 |  $21,161 |  +$2,790 | +20.6% |
| ST5m_all_spd5    | 0.25 | $25,000 | 91.6% |   306 |  $81,490 | +$14,123 | +34.4% |
| ST5m_all_spd5    | 0.25 | $50,000 | 97.4% |   309 | $202,464 | +$38,116 | +41.9% |

*Drawdown, regime split & bootstrap check for Table 8.1:*

| Strategy         |    k | Capital | Max DD | 2022–23 $ | 2024–25 $ | P(DD >= 50%) |   MC p50 |
| :--------------- | ---: | ------: | -----: | --------: | --------: | -----------: | -------: |
| SM_t100_spd3     | 0.25 |  $5,000 |   7.6% |     +$126 |   +$1,048 |         0.0% |   $6,093 |
| SM_t100_spd3     | 0.50 |  $5,000 |   7.9% |      −$42 |   +$1,050 |            — |   $5,696 |
| SM_t100_spd3     | 0.25 | $10,000 |  21.6% |     +$204 |   +$2,972 |         0.0% |  $12,658 |
| SM_t100_spd3     | 0.50 | $10,000 |  17.8% |      −$11 |   +$1,901 |            — |  $11,426 |
| **SM_t100_spd3** | 0.25 | $25,000 |  22.3% |   +$8,169 |  +$32,863 |         0.6% |  $51,082 |
| **SM_t100_spd3** | 0.50 | $25,000 |  23.0% |   +$7,485 |  +$26,246 |            — |  $45,939 |
| SM_t100_spd3     | 0.25 | $50,000 |  25.0% |  +$33,675 |  +$75,440 |         0.4% | $128,862 |
| SM_t100_spd3     | 0.50 | $50,000 |  25.2% |  +$24,856 |  +$51,216 |            — | $103,920 |
| ST5m_all_spd5    | 0.25 |  $5,000 |  48.1% |   −$1,447 |     +$539 |        39.6% |   $5,752 |
| ST5m_all_spd5    | 0.25 | $10,000 |  57.3% |   −$1,392 |  +$12,553 |        39.5% |  $25,481 |
| ST5m_all_spd5    | 0.25 | $25,000 |  54.2% |   +$8,653 |  +$47,836 |        46.2% |  $80,913 |
| ST5m_all_spd5    | 0.25 | $50,000 |  43.0% |  +$34,282 | +$118,182 |        49.0% | $185,135 |

### 8.2 Dynamic 1–5 Slot Sweep (`SM_t100_spd3`, `k = 0.25`, 20%–100% per slot)

| Capital | Slots (Cap) | Aff % | Taken |  Final $ |   CAGR | Max DD | P(DD >= 50%) |
| ------: | :---------- | ----: | ----: | -------: | -----: | -----: | -----------: |
|    $500 | 1 (100%)    | 12.2% |    21 |     $320 | −10.6% |  54.4% |        63.8% |
|  $1,000 | 1 (100%)    | 31.5% |    54 |   $3,609 | +37.8% |  47.3% |        55.6% |
|  $2,000 | 2 (50%)     | 31.5% |    76 |   $1,809 |  −2.5% |  51.9% |        78.0% |
|  $3,000 | 3 (33%)     | 31.5% |   117 |   $3,742 |  +5.7% |  48.7% |        45.8% |
|  $5,000 | 5 (20%)     | 31.5% |   157 |   $7,731 | +11.5% |  33.2% |         9.3% |
| $10,000 | 5 (20%)     | 66.7% |   235 |  $41,599 | +42.8% |  40.9% |        22.5% |
| $25,000 | 5 (20%)     | 92.4% |   262 | $177,631 | +63.3% |  40.1% |        30.7% |
| $50,000 | 5 (20%)     | 97.9% |   263 | $361,568 | +64.0% |  43.0% |        36.1% |

---

## 9. Caveats & Recommended Next Steps

1. **Statistical modesty:** `R3` (t = +1.86) and `R5` (t = +2.13) across 2022–2025 are consistent (4/4 years positive), yet 2024–2025 generated most of the compounded profit and both rely on Gamma (pre-earnings stock moves), not riskless IV ramp. Live fill quality must be calibrated via IB paper trading (k_live < 1.66 on `R3`).
2. **Do not deploy $1,000 on uncapped ATM straddles or OTM strangles.** Both fail after costs and carry severe ruin risk.
3. **Viable paths forward:**
   - **Path A ($25k+ capital, $10k minimum POC):** Advance `R3_W10m_spd<=3%` (`top100_px15`, `W10_monthly`) to a full `QCAlgorithm` Stage 2 backtest (`InteractiveBrokersFeeModel`, stepped `combo_limit_order`) and forward IB paper calibration.
   - **Path B ($1,000 capital constraint):** See [`05_quantconnect-butterfly-1k-viability-results.md`](05_quantconnect-butterfly-1k-viability-results.md) for the pure-mid symmetric butterfly follow-up.
