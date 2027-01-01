# SPEC — Backtest Pricing Provenance, Contract Selection Horizon, Condition-Tagged Pricing & Mechanical P&L Attribution

- **Status:** Implemented (archived 2027-01-01), was staged for Groups A–D in [`work/archived/2026-11-30-01-backtest-pricing-selection-and-pnl-attribution/`](../archived/2026-11-30-01-backtest-pricing-selection-and-pnl-attribution/README.md) (Group E deferred to its own spec; §7 policy decisions deferred)
- **Interactive HTML Companion:** [SPEC-backtest-pricing-selection-and-attribution.html](SPEC-backtest-pricing-selection-and-attribution.html)
- **Related Diagnostic Notebooks:**
  - [01_pre_earnings_calendar_audit_v2.py](../../notebooks/legacy/01_pre_earnings_calendar_audit_v2.py)
  - [02_cross_earnings_calendar_audit.py](../../notebooks/legacy/02_cross_earnings_calendar_audit.py)
  - [03_pre_earnings_straddle_audit.py](../../notebooks/legacy/03_pre_earnings_straddle_audit.py)
  - [04_pre_earnings_iron_butterfly_audit.py](../../notebooks/legacy/04_pre_earnings_iron_butterfly_audit.py)
  - [05_iron_butterfly_max_loss_study.py](../../notebooks/legacy/05_iron_butterfly_max_loss_study.py) *(dedicated standalone study for iron butterfly wing selection & `max_loss`)*

---

## Core Design Principles

1. **Fail Loud, Never Silent Fallback:** Every fallback, filter, or alternative pricing method must be explicitly named, documented, opt-in/configurable (never silently enabled by default), and tagged on every affected price/leg/trade so its frequency and P&L impact can be studied independently.
2. **Decouple Provenance from P&L:** P&L is a pure, uncoupled calculation. Price/IV provenance (`Print`, `Parity`, `Surface`, or named condition-specific pricing strategy) is first-class metadata on prices/legs/trades—usable for post-trade filtering, slicing, and even signal construction—never conflated into artificial engine P&L variants.
3. **Single Owner for Shared Invariants:** Common constraints (such as ensuring selected contracts remain alive with required maturity through the planned exit date) must be factored into **one** shared place—never duplicated across individual strategy files.
4. **Separate Edge-Case Pricing from Core Surface Construction:** Deep-ITM contracts (nearly delta-1, intrinsic-dominated) should not alter how the core volatility surface is built for everything else; they are a distinct pricing condition handled outside the core surface builder.
5. **Separate IT/Data Infrastructure Bugs from Trading Logic:** Bar-timestamp mismatches (e.g., `09:30:00 ET` vs. first closed 1-minute bar) are data/IT bugs fixed at the clock/config layer—never masked with silent trading-time fallbacks.

---

## 0. Common Glossary & Provenance Architecture

| Term | Definition | Architectural Role |
|---|---|---|
| **Price / IV `source`** | Provenance attached to every priced leg: `Print` (observed trade bar), `Parity` (derived from call/put twin via put–call parity), `Surface` (BS price from interpolated IV surface), or an explicit **condition-pricing tag** (Section 2–3). | First-class property on priced legs & trades. Enables filtering, slicing, and signal integration (*"trade only on prints"* or *"target unprinted contracts where valuation sees an edge"*). |
| **P&L** | Pure realized gain/loss computation (`exit_value - entry_cost` or credit equivalent). | Completely **independent and uncoupled** from provenance—no engine-level "pure-print P&L" vs "total P&L" constructs. |
| **DTE / Remaining Maturity at Exit** | Calendar days remaining on a contract at entry (`entry_dte`) and at planned exit (`exit_dte = expiry - exit_date`). | Explicit contract-selection requirement (Section 1). |
| **Daily P&L Attribution** (`PositionAttribution` struct) | Day-by-day Greek P&L decomposition (Delta, Hedge Delta, Gamma, Theta, Vega, Unexplained) over the holding period (`--attribution`). | Mechanical P&L accounting for **every** trade when enabled, hedged or unhedged (Section 4). |
| **Weighted Vega** | Term-structure adjusted vega weighting each expiry by $\sqrt{30/\text{DTE}}$ (Sinclair, *Option Trading*, Ch. 13). | Analytical metric for multi-expiry spreads (calendars). |
| **Static Calendar No-Arbitrage** | Longer-dated same-strike option cannot have lower total variance than shorter-dated ($\sigma_1^2 T_1 \le \sigma_2^2 T_2$; Gatheral, *The Volatility Surface*, Ch. 3). | Diagnostic / explicit selectable policy—never a silent default clamp (Section 3). |

---

## 1. Contract Selection Horizon & Remaining Maturity at Exit

### Problem
On Q3 2025 `pre-calendar` (`7 -> 2` days before earnings), `191` trades entered contracts whose `short_expiry < exit_date` (e.g. entering Tue Jul 8 with scheduled exit Mon Jul 14, picking Fri Jul 11 weekly because `3 DTE >= min_short_dte(1)`). At exit, the engine correctly errored (`FATAL: Attempted to price expired option`) because an expired option cannot be exited.

### Normative Specification
- **Pricing invariant preserved:** Attempting to price an expired option (`ttm <= 0`) MUST remain a hard error.
- **Explicit remaining-maturity contract:** Contract selection MUST know the trade's planned `exit_time` and enforce a clearly named, configurable requirement:
  $$\text{expiry} - \text{exit\_date} \ge \text{min\_exit\_dte}$$
  - `min_exit_dte = 0`: contract must at least be alive on `exit_date` (eliminates expired-option selection).
  - `min_exit_dte >= 1` (e.g., `1` or `2`): guarantees remaining maturity (and tradable volatility) at exit, avoiding expiration-day `0-DTE` pin risk when the strategy requires remaining vol at exit.
- **Single factored location (Zero duplication across strategy files):**
  - The current prototype duplicated `ctx.effective_criteria()` / `.max(ctx.min_expiration_for_exit())` across 4 strategy files (`calendar_spread.rs`, `calendar_straddle.rs`, `straddle.rs`, `iron_butterfly.rs`).
  - Target architecture: tighten `ExpirationCriteria` (or filter eligible expirations) **once** at the shared selection boundary (`StrategyContext` construction / shared `ExpirationSelector`) before strategies run, so individual strategy files cannot forget the invariant.

---

## 2. Missing-Quote / Moved-Market Pricing: Condition-Driven Policy + Mandatory Tagging

### Problem
In Q3 2025 `pre-calendar`, `6` trades failed IV surface interpolation (`HCA`, `JLL`, `SRE`, `UNP`, `CVE`) because `matching_type_points = 0` in the 30-minute window (e.g., `HCA` needed `K=360 Call` at `2025-07-23 19:55 UTC`, while only `K=335 Put` had printed in that window).

### Normative Specification
1. **Investigate the data anomaly first:** Before choosing a pricing rule, verify in data *why* `HCA`, `JLL`, `SRE`, `UNP`, `CVE` had zero same-type prints in the window (e.g., were calls trading earlier in the day, or truly zero call volume all day?).
2. **No silent default fallback:** Hardcoding opposite-type IV fallback as default behavior in `spread_pricer.rs` is **rejected**. Default behavior when the configured pricing method has no valid input MUST remain an explicit error/drop.
3. **Named condition-specific pricing strategies (opt-in):** Any alternative pricing method for missing same-type quotes (e.g., same-day traded same-type contract adjusted for strike difference, or opposite-type surface parity) MUST be:
   - Explicitly defined with exact triggering conditions,
   - Opt-in via configuration (enabling A/B impact studies *with* vs. *without*),
   - **Tagged directly on the leg and trade** (`pricing_condition` + `pricing_method`) so affected trades are searchable, countable, and sliceable in notebooks to inspect whether they produce spurious positive or negative P&L.

---

## 3. Deep-ITM Pricing & Volatility Surface Separation

### Problem
When a stock moves sharply ITM (e.g., `B` — Barrick Gold, `K=21.5` Call with `S=23.17` at exit, 1 DTE), a tiny quote noise on a deep-ITM print explodes into extreme IV (`131.5%`), distorting the interpolated surface and even inverting a calendar spread (`short_exit = $177.70 > long_exit = $174.90`, `exit_value = -$2.80`).

### Normative Specification
1. **Do NOT reshape the core IV surface builder around deep-ITM edge cases:**
   - The current prototype modified `cs-pricing/src/iv_surface_builder.rs` (`filter_deep_itm_by_expiry`) globally for all surface construction and added a silent Gatheral variance clamp in `spread_pricer.rs`. Both are **rejected as unconfigurable global defaults**.
2. **Handle deep-ITM as a separate pricing condition outside the core surface:**
   - Deep-ITM options are nearly delta-1; almost all of their value is intrinsic value (`S - K·e^{-rT}` for calls) with negligible vega sensitivity.
   - Deep-ITM contracts should be identified as a distinct pricing condition and priced/handled **outside** the core volatility surface builder—with explicit opt-in configuration and mandatory trade/leg **tags** so they can be audited separately.
3. **Static calendar no-arbitrage policy (explicit, never silent clamp):**
   - Calendar variance inversions ($\sigma_1^2 T_1 > \sigma_2^2 T_2$) on modeled exits should be controlled by an explicit policy (`Allow` [default, flagged in diagnostics] | `Reject` | `Clamp`), tagged when triggered, and evaluated via A/B impact study.

---

## 4. Mechanical Daily P&L Attribution for All Trades

### Problem
`runner.rs` and `trade_executor.rs` gated daily P&L attribution (stored in `PositionAttribution`) behind `&& !pos.hedges.is_empty()`, silently skipping P&L attribution on `100%` of pre-earnings calendars (`0 / 144`) when `--attribution` was requested but `0` hedges triggered.

### Normative Specification
- When attribution is enabled, daily P&L attribution MUST run **mechanically for every trade**—both hedged (`rehedge_count > 0`, including hedge delta P&L) and unhedged (`rehedge_count == 0`, hedge shares = `0`).
- Running mechanically across all trades keeps accounting consistent and doubles as an ongoing correctness test of the attribution engine itself.

---

## 5. `09:30:00 ET` P&L Attribution Snapshot Failure (IT / Data-Clock Bug)

### Problem
`SnapshotCollector` hardcodes `SnapshotTimes::OpenClose = (09:30:00 ET, 16:00:00 ET)`. Because Polygon's first regular-session 1-minute bar covers `[09:30:00, 09:31:00)`, querying `09:30:00 ET` fails on every trading day (all `312` trades received `0` snapshots).

### Normative Specification
- **Classify correctly:** This is an **IT / data-clock convention bug**, not a trading-logic fallback problem.
- **Reject silent clock substitution:** The prototype's silent `09:30 → 09:35 → 09:45` and `16:00 → 15:55` fallback chain (and silent opposite-type IV fallback in `greeks_computer.rs`) MUST be removed.
- **Explicit configuration & loud failure:**
  1. Document the exact bar-close timestamp convention in the data layer.
  2. Make attribution snapshot times explicit in `AttributionConfig` (e.g., default `09:35 ET` / `15:55 ET`, matching `configs/reference.toml` and Polygon bar availability).
  3. If a configured snapshot timestamp has missing data, **fail/record it explicitly** (never silently substitute another time).

---

## 6. Iron Butterfly `max_loss` & Wing Selection (Separate Dedicated Track)

### Problem
On `pre-iron-butterfly`, `125 / 203` trades snapped to asymmetric wings, the old upper-wing-only formula yielded negative `max_loss` (`NOW: -$841.69`, `RBRK: -$202.17`), and `5` trades had `entry_credit > wider_wing * 100` (`COIN`, `COST`, `ASML`, `FUTU`, `SNOW`).

### Key Evidence Uncovered in Dedicated Study Notebook
See **[notebooks/05_iron_butterfly_max_loss_study.py](../../notebooks/legacy/05_iron_butterfly_max_loss_study.py)** (executed cleanly with raw unclamped numbers and Polygon leg traces):
- On **`RBRK`** (`center=90`, requested `w=10`), `80.0` Put **had already traded by `09:35 ET`**, yet the selector still picked `lo=65` (`-$25` wing)!
- On **`NOW`** (`center=940`, requested `w=10`), `910` Put **never even traded all day** (while `930` Put traded later in the day), yet the selector picked `lo=910` (`-$30` wing)!
- On **`COIN`**, **`COST`**, and **`MSTR`**, even `4/4` real Polygon `Print`s traded at different minutes inside the 30-minute window while spot moved, causing `entry_credit > wing_width` or `exit_cost > wing_width`.

### Normative Disposition
- **Do not clamp or bury this inside a multi-topic thread.** Treat iron butterfly wing selection + `max_loss` computation as its **own dedicated investigation & task** after reviewing [05_iron_butterfly_max_loss_study.py](../../notebooks/legacy/05_iron_butterfly_max_loss_study.py).

---

## 7. Open Strategy & Risk Policy Decisions (Deferred — Out of Current Initiative Scope)

| ID | Topic | Q3 2025 Evidence | Options to Evaluate |
|---|---|---|---|
| **D1** | **Calendar Hedging Trigger (`ADR-0006`)** | `strategy = "gamma"` (`0.10`) fired on `0/312` pre-calendars (`max = 0.0936`) and `1/322` cross-calendars (`URI`, `+$4,024` hedge P&L). | (A) Keep & document inactive; (B) Delta-band trigger (`strategy = "delta"`); (C) Controlled 3-way impact study. |
| **D2** | **Entry Liquidity & Multi-Leg Package Bounds** | `87.5%` of pre-calendar P&L involves at least one `Surface` leg; `5` iron butterflies have `entry_credit > wing_width` from asynchronous 4-leg prints. | (A) Optional signal/filter on leg `source` (`Print` vs `Surface`); (B) Optional package static-bound validation; (C) Tag-only analysis. |
| **D3** | **Remaining Maturity at Exit (`min_exit_dte`)** | `65` pre-calendars (`+44%` of P&L), `73` pre-straddles, `49` pre-iron-butterflies exit 5 min before expiry (`0-DTE`). | Configurable `min_exit_dte` in shared selection layer (Section 1) — compare `0` vs `1` vs `2` DTE. |
| **D4** | **Iron Butterfly Wing Width Scaling** | Fixed `$10` wings are `25%` wide on `$40` stocks vs `0.42%` wide on `MELI` (`$2,395`, `-1438%` of credit). | (A) Percentage wing width (`--wing-width-pct`); (B) Delta-based wings (`20Δ–25Δ`); (C) Keep fixed `$` + symmetry guard. |

---

## 8. Working-Tree Reconciliation Plan (Once Approved into `work/input/`)

Before executing new features, the current uncommitted working-tree prototype should be reconciled cleanly into scoped task groups in `work/input/`:

1. **Task Group A — Revert Silent Fallbacks & Unapproved Global Policies:**
   - Remove hardcoded opposite-type IV fallback (`spread_pricer.rs`, `greeks_computer.rs`), hardcoded global deep-ITM filter (`iv_surface_builder.rs`), silent calendar no-arbitrage clamp (`spread_pricer.rs`, `composite_pricer.rs`), and silent `09:30→09:35→09:45` snapshot fallback (`snapshot_collector.rs`).
2. **Task Group B — Single-Place Selection Horizon (`min_exit_dte`):**
   - Factor remaining-maturity validation out of the 4 individual strategy files into one shared boundary, with explicit `min_exit_dte` config.
3. **Task Group C — Mechanical Attribution & Explicit Snapshot Clock (IT Fix):**
   - Keep mechanical attribution for hedged & unhedged trades; fix `SnapshotTimes` / `AttributionConfig` explicitly to match Polygon bar-close timestamps and fail loudly when missing.
4. **Task Group D — Condition-Tagged Pricing Framework & Impact Studies (Points 2 & 3):**
   - Investigate zero-call-volume exit cases (`HCA`, `JLL`, `SRE`, `UNP`, `CVE`), define explicit opt-in condition pricing strategies (including deep-ITM outside core IV surface) with mandatory leg/trade tags, and run clean with-vs-without impact studies.
5. **Task Group E — Deferred to Its Own Dedicated Spec & Session (Point 6):**
   - Out of scope for `work/archived/2026-11-30-01-backtest-pricing-selection-and-pnl-attribution/`; will receive its own dedicated spec and session starting from [05_iron_butterfly_max_loss_study.py](../../notebooks/legacy/05_iron_butterfly_max_loss_study.py).
