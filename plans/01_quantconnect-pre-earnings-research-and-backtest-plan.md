# QuantConnect-Native Pre-Earnings IV Ramp Research & Backtesting Plan

- **Status:** Stage 1 Implemented (QuantConnect Cloud Ready)
- **Code Location:** [`research/quantconnect/`](../research/quantconnect/)
- **Independence Invariant:** 100% pure Python + native QuantConnect/LEAN APIs (`QuantBook` / `QCAlgorithm`). Zero dependency on Rust (`cs_rust`) and zero local `.parquet` exports.

---

## 1. Purpose & Design Choice: Research First, Full Backtest Second

Prior local trade-bar analysis (`notebooks/hypothesis_mechanism/01_h1_pre_earnings_iv_ramp_v2.py`) left two critical questions unresolved:

1. **Mark integrity (90%+ non-prints on calendars):** Most pre-earnings calendar rows relied on surface-interpolated marks rather than simultaneous two-sided option trades, and corporate actions (splits/spin-offs such as `DD`) contaminated extreme winners.
2. **Real NBBO spreads & combo fill quality:** Pre-cost calendar returns appear sensitive to half-spreads of roughly `0.13%–0.39%` of gross leg premium (~`1.1¢–2.8¢`/share/leg-side including `$0.65` commission). Parametric spread assumptions cannot substitute for actual OPRA `QuoteBar` bid/ask widths.

Running **Stage 1 (`QuantBook` Research)** natively in Python on QuantConnect isolates mark parity, real NBBO spreads, and combo execution economics before building **Stage 2 (`QCAlgorithm` multi-year backtesting)**. It also avoids imposing Rust/Polygon conventions onto QuantConnect's Python/OPRA ecosystem.

---

## 2. Stage 1 — QuantConnect Research (`QuantBook`) [Active]

### 2.1 Native QuantConnect Data Pipeline

| Component | Primary Source | Fallback / Alternative | Critical Hygiene Rules |
|---|---|---|---|
| **Trading Calendar** | `qb.history(SPY, start, end, Resolution.DAILY)` | Synthetic NYSE weekday/holiday calendar (local dry run) | Exact exchange trading days; non-trading earnings anchor rolls forward before stepping back. |
| **Earnings Calendar** | `EODHDUpcomingEarnings` (`qb.add_universe` + `qb.universe_history`) | Free built-in Morningstar `Fundamentals` (`EarningReports.FileDate`) **or** custom in-memory event list | **Caveat:** `EarningReports.FileDate` is the EDGAR 10-Q/10-K filing date, not guaranteed press-release date — treat it as a free fallback only. |
| **Universe Liquidity** | Morningstar `Fundamentals` (`MarketCap >= $10B`) | Explicit `universe_tickers` list for mega-cap spot checks | Applied point-in-time at event discovery. |
| **Underlying Spot** | `qb.add_equity(sym, Resolution.MINUTE, data_normalization_mode=DataNormalizationMode.RAW)` | — | `RAW` is **mandatory** for strike alignment. Pair with `ADJUSTED` return check (`|raw_ret - adj_ret| > 2%`) to auto-flag splits/spin-offs (e.g., `DD`). |
| **Option Chains** | `qb.option_chain_provider.get_option_contract_list(raw_symbol, as_of_dt)` | `qb.set_start_date(...)` + `qb.option_chain(raw_symbol, flatten=True)` | Filter standard American options with `expiry > as_of_date`. |
| **Option Quotes & Trades** | `qb.history(QuoteBar, ...)` and `qb.history(TradeBar, ...)` | — | Pass **tz-naive `America/New_York` datetimes** over `[t - 15m, t]`. Require two-sided quote (`bid > 0` and `ask > bid`). |

### 2.2 Strategy Window & Vehicles

- **Primary Window:** Pre-earnings `7 → 2` trading days (`entry_time_et = "10:00"`, `exit_time_et = "15:45"`).
- **Live-Compatible Window:** `5 → 1` trading days (aligns with `EODHDUpcomingEarnings`'s 7-calendar-day forward horizon).
- **Expiration Selection:**
  - `front_expiry`: earliest expiry strictly after `earnings_date`, with entry DTE in `[3, 45]` and exit DTE `>= 1`.
  - `back_expiry`: earliest expiry strictly after `front_expiry`, with entry DTE in `[14, 90]`.
- **Vehicles Tested:**
  - `straddle-long` (ATM front C + P)
  - `strangle-long` (`±5%` spot-relative OTM front P + C, `lower < upper`)
  - `calendar-call` (short front ATM C, long back ATM C)
  - `calendar-put` (short front ATM P, long back ATM P)
  - `calendar-straddle` (short front ATM C+P, long back ATM C+P)
- **Optional Future Extension:** Cross-earnings H3 (`straddle-short`, `strangle-short`, `-1 → +1` trading day) fits cleanly inside the same `MarketDataProvider` interface and `EODHDUpcomingEarnings` 7-day horizon.

### 2.3 Core Stage 1 Analyses

1. **Mechanism Check (`ΔIV` vs. `Δ(σ√T)`):**
   - Compare raw annualized `ΔIV = iv_exit - iv_entry` (rises mechanically as $T$ shrinks under $\sigma^2 T = \sigma_{\text{diff}}^2 T + \sigma_{\text{event}}^2$) against remaining 1-sigma implied move `Δ(σ√T)` (`%` of spot), which strips out the $1/\sqrt{T}$ calendar artifact.
2. **Real OPRA NBBO Spread Anatomy:**
   - Leg half-spreads at entry & exit in **cents/share** (`p25 / p50 / p75 / p90`), **ticks** (`$0.01` below `$3.00`, `$0.05` at/above `$3.00`), and **`%` of leg mid**.
   - Natural combo spread (`sum(ask - bid) * 100`) in `$` and `%` of entry mid debit.
   - Two-sided quote validity rate (`%` of events with valid `bid > 0 and ask > bid` on every leg at both entry and exit).
3. **Combo Fill-Fraction Ladder (Both `%` and `$`):**
   - For each fill fraction $k \in \{0.00, 0.15, 0.25, 0.50, 0.75, 1.00\}$ (`k = 0.00` = mid, `k = 1.00` = full natural leg crossing):
     - $\text{fill}_{\text{entry}}(k) = 100 \sum \text{side}_i \cdot \bigl(\text{mid}_i + \text{side}_i \cdot k \cdot \frac{\text{ask}_i - \text{bid}_i}{2}\bigr)$
     - $\text{fill}_{\text{exit}}(k) = 100 \sum \text{side}_i \cdot \bigl(\text{mid}_i - \text{side}_i \cdot k \cdot \frac{\text{ask}_i - \text{bid}_i}{2}\bigr)$
     - $\text{net\_pnl}(k) = \text{fill}_{\text{exit}}(k) - \text{fill}_{\text{entry}}(k) - 2 \cdot n_{\text{legs}} \cdot c$ (with $c = \$0.65$/leg-side).
     - $\text{unit\_ret}(k) = \text{net\_pnl}(k) / C_{\min}$ (`min_capital_floor`).
   - Report **equal-capital `%` return** AND **1-contract `$` P&L** side-by-side (exposes small-denominator distortions), overlap-aware date-clustered `t`-stat (Cameron-Gelbach-Miller overlap kernel), Bailey–López de Prado (2014) multi-trial DSR, closed-form **breakeven $k^*$**, and **breakeven `¢/leg-side`**.
4. **Strictly Ex-Ante Entry Filters & Stability (Zero Exit-IV Look-Ahead):**
   - Entry-only buckets: `combo_spread_pct`, `min_entry_debit` (`entry_mid_100x`), `iv_term_ratio` tertiles (`atm_iv_front / atm_iv_back`), and `dte_front`.
   - Stability: Q1–Q4 quarterly breakdown and top-3 outlier removal.

### 2.4 Stage 1 Hard Go / No-Go Gates

Every vehicle is scored independently:

| Gate | Criterion | Action If Failed |
|---|---|---|
| **G1. OPRA-Mid Edge** | Clean mid-to-mid gross mean `> 0%` **AND** dollar mean `> $0`, with overlap-clustered `t >= 2.0` (after dropping splits/spin-offs, invalid quotes, and `< $50` capital floor) | **Stop H1** for that vehicle — prior signal was a mark/small-debit artifact. |
| **G2. Real Spread Survival** | Net `%` mean `> 0%` **AND** net `$` mean `> $0` at **`k = 0.25` + `$0.65`/leg-side** on `n >= 150` tradable trades (also report `k = 0.50` stress) | **Stop or pivot** — test stricter ex-ante liquidity/term-structure filters in Research or pivot to H3 cross-earnings short vol. |
| **G3. Stability** | Positive mean net return at `k = 0.25` in `>= 3/4` quarters **AND** positive after removing the top 3 winning trades | Do not advance to Stage 2; diagnose regime or outlier dependence first. |

---

## 3. Stage 2 — Independent Multi-Year Backtest (`QCAlgorithm`) [Gated on G1–G3]

Build a standalone Python `QCAlgorithm` only after at least one vehicle clears **G1–G3** on real OPRA data:

- **Horizon:** `2022-01-01` to `2025-12-31` (2022–2024 OOS vs. 2025 IS reported separately).
- **Point-in-Time Earnings Horizon Constraint:**
  - `EODHDUpcomingEarnings` provides a **7-calendar-day** forward horizon (~5 trading days).
  - **Option A (100% Native QC / Live-Ready):** Use `5 → 1` (or `4 → 1`) trading-day pre-earnings window (or `-1 → +1` for H3 cross-earnings).
  - **Option B (Exact `7 → 2` Window):** Supply a historical point-in-time earnings calendar CSV via QC ObjectStore and schedule entries/exits on NYSE trading days.
- **Dynamic Subscription Hygiene:**
  - Resolve contracts via `self.option_chain(symbol)`, subscribe selected legs only with `self.add_option_contract(sym, Resolution.MINUTE)`, and call `self.remove_security(sym)` on exit to control RAM/runtime.
- **Fees & 3 Controlled Execution Sweeps:**
  - Use `InteractiveBrokersFeeModel` (and compare against flat `$0.65`/leg-side).
  1. **Run 1 (Pessimistic Baseline):** `self.combo_market_order(legs, qty)` (buys fill at ask, sells fill at bid: `k = 1.0`).
  2. **Run 2 (Custom COB Fill Model):** Subclass `FillModel.ComboMarketFill` filling each leg at `mid ± k * half_spread` (`k = 0.0, 0.25, 0.50`, rounded to legal `$0.01`/`$0.05` option tick).
  3. **Run 3 (Stepped Combo Limit):** `self.combo_limit_order(legs, qty, limit_price)` starting at mid and stepping toward natural over 15–30 minutes to measure real **unfilled / adverse-selection rates**.
- **Risk & Corporate-Action Controls:**
  - Fixed-fractional / risk-capped sizing with concurrent earnings-week portfolio exposure limits.
  - Ex-dividend & early-assignment handling (`on_assignment_order_event`) for short front calls.

---

## 4. Stage 3 — Interactive Brokers Live Paper Calibration [Gated on Stage 2 OOS]

- Forward paper-trade the surviving Stage 2 configuration using native IB `BAG` combo limit orders during the next earnings season.
- Log actual fill prices against contemporaneous NBBO mid to measure empirical $k_{\text{live}}$ and verify $k_{\text{live}} < k^*$ from Stage 1/2.

---

## 5. Module Layout & Architecture

Results from Stage 1 Cloud runs (FY2024–FY2025, including blind OOS checks) are documented in [`02_quantconnect-stage1-results.md`](02_quantconnect-stage1-results.md), and the next-phase distributions-first methodology note is in [`03_distributions-first-research-methodology.md`](03_distributions-first-research-methodology.md).

```text
research/quantconnect/
├── 01_pre_earnings_iv_ramp_research.py   # Single standalone QuantBook # %% script (synced to QC research.ipynb)
├── qc_stage1_cloud_runner.py             # Baseline 7->2d $10B+ 5-vehicle QCAlgorithm runner
└── qc_pre_earnings_grid.py               # Parameterized Top-100 grid & blind OOS validator (STUDY_YEAR = 2024 | 2025)
```

Everything uses QuantConnect's native APIs directly — no synthetic market simulator, no custom Black-Scholes solver, no multi-file provider abstraction, and zero Rust (`cs_rust`) or `.parquet` coupling:
- Option chains via `qb.option_chain_provider.get_option_contract_list(...)`
- Real OPRA NBBO bid/ask quotes via `qb.history(QuoteBar, ...)`
- Native pre-calculated implied volatility via `qb.history[OptionUniverse](...)`
- Split/spin-off detection via `data_normalization_mode=DataNormalizationMode.RAW` vs. `ADJUSTED` on `qb.history(TradeBar, ...)`

---

## 6. How to Run on QuantConnect Cloud

1. **Create a QuantConnect Cloud Python project** and push/paste [`research/quantconnect/01_pre_earnings_iv_ramp_research.py`](../research/quantconnect/01_pre_earnings_iv_ramp_research.py) into `research.ipynb`.
2. **Choose `EARNINGS_SOURCE`:**
   - `"eodhd"` — requires `EODHDUpcomingEarnings` dataset subscription.
   - `"morningstar_filedate"` — free built-in fallback (note: EDGAR 10-Q/10-K filing date, not guaranteed press-release date).
   - `"custom"` — inline `CUSTOM_EVENTS = [("AAPL", "2025-01-30"), ...]` list for quick sanity checks.
3. **Smoke test first:** Keep `MAX_EVENTS = 50` for the first run to confirm quote coverage, split detection, and runtime, then set `MAX_EVENTS = None` for full FY2025.
4. **Automated Cloud Upload:** Provide `QC_USER_ID` and `QC_API_TOKEN` (from `https://www.quantconnect.com/settings/`, or in `.env`) to create the project and upload `research.ipynb` directly via QuantConnect REST API v2 (or install/login via `lean cloud push`).
