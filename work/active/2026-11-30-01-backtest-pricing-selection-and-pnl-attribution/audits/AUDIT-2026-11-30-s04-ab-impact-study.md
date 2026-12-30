# S04 — Polygon Data Audit, Condition-Tagged Pricing Policies, and Q3 2025 A/B Impact Study

- **Implements Spec:** [`SPEC-backtest-pricing-selection-and-attribution.md`](../../../specs/SPEC-backtest-pricing-selection-and-attribution.md) (§2, §3, §8 Group D)
- **Session:** [`S04`](../sessions/S04-condition-tagged-pricing-and-impact-studies.md) (Parts 2–3)
- **Companion:** [`AUDIT-2026-11-30-s04-polygon-missing-quote-and-deep-itm-probe.md`](AUDIT-2026-11-30-s04-polygon-missing-quote-and-deep-itm-probe.md) (orchestrator's Part 1 probe; §1 below is the worker's independent probe and additionally covers `BAX`)
- **Raw run outputs:** `results/s04-ab-studies/` (gitignored, not committed)
- **Provenance:** numbers in §3 are worker-reported from `results/s04-ab-studies/analysis_summary.txt`; not independently re-run by the orchestrator.

**Date:** 2026-11-30
**Scope:** Empirical ground-truth audit of Q3 2025 Polygon data anomalies, opt-in condition-tagged pricing architecture (`cs-domain`, `cs-pricing`, `cs-position`, `cs-backtest`, `cs-cli`), and controlled 12-run Q3 2025 A/B impact study (`pre-calendar` and `cross-calendar`).

---

## 1. Ground-Truth Polygon Data Audit (Part 1)

### 1.1 Missing Same-Type Quotes in 15-Minute Window (6 Pre-Calendar Cases)

Direct inspection of raw Polygon minute-bar parquet files at `/Users/mohamedali/polygon/data/flatfiles/options/minute_aggs/<YYYY>/<YYYY-MM-DD>/<SYM>.parquet` across the 6 Q3 2025 pre-earnings calendar `PRICING_FAILED (Invalid IV)` cases revealed that **none** of the 6 represented a missing parquet file or broken parser. In 5 of 6 cases, same-type calls printed earlier on the same day (17–349 minutes earlier), while only puts printed inside the 15-minute `fixed_window` lookback:

| Symbol | Pricing Time (UTC) | Phase | Target Leg | In-15m Same-Type Calls | In-15m Opposite-Type Puts | Earlier Same-Day Same-Type Call Prints (`<= t`) |
|---|---|---|---|---:|---:|---|
| `HCA` | `2025-07-23 19:55Z` | Exit | `08-15 360C` | 0 | 1 (`08-15 335P`) | 9 prints of `08-15 360C`; 63 same-expiry calls (last `-27m`) |
| `CVE` | `2025-07-22 13:35Z` | Entry | `09-19 14C` | 0 | 3 (`14P`, `10P`, `13P`) | No valid `09-19` calls in `[09:30, 09:35]` ET |
| `BAX` | `2025-07-29 19:55Z` | Exit | `08-01 27.5C` | 0 | 3 (`08-01` puts) | Earlier same-day `08-01` & `08-15` calls |
| `JLL` | `2025-08-04 19:55Z` | Exit | `08-15 230C` | 0 | 1 (`08-15 250P`) | 2 earlier `08-15` calls (`280C`, `290C`) |
| `SRE` | `2025-08-05 19:55Z` | Exit | `08-15 80C` | 0 | 1 (`08-15` put) | 4 prints of `08-15 80C` (last `-43m`); 12 same-expiry calls |
| `ESLT` | `2025-08-11 19:55Z` | Exit | `08-15 480C` | 0 | 1 (`08-15` put) | 7 prints of `08-15 480C`; 54 same-expiry calls (last `-37m`) |

### 1.2 Barrick Gold (`B`) Negative Calendar Exit Value (`2025-08-07 19:55Z`)

- **Trade:** Call calendar `K = 21.5`, short `2025-08-08` (1 DTE at exit), long `2025-08-15` (8 DTE at exit). Entry `2025-07-31` at `S = 21.2703`, `entry_cost = $17.00/ctr`.
- **Exit (`2025-08-07 19:55Z`):** Spot rallied `+8.91%` to `S = 23.165` (`K/S = 0.9281`).
  - Both legs last printed earlier in the session (`08-08 21.5C` at `$1.71`, `08-15 21.5C` at `$1.81` -> raw print spread `+$10.00/ctr`). Neither printed inside `[15:40, 15:55]` ET, so both fell back to surface interpolation.
  - Because deep-ITM 1-DTE call prints (`18.5C`, `20.5C`, etc.) carry bid-ask noise of `$0.05–$0.10` against near-zero BS vega, BS IV inversion exploded to **`iv_short_exit = 131.54%`** (vs `iv_long_exit = 39.56%`).
  - Total variance inverted: $\sigma_1^2 T_1 = 1.3154^2 \times (1/365) = 0.00474 > \sigma_2^2 T_2 = 0.3956^2 \times (8/365) = 0.00343$, yielding modeled `short_exit = $177.70` > `long_exit = $174.90`, i.e. **`exit_value = -$2.80/ctr`** (`pnl = -$19.80`).
  - At clean OTM/ATM vol (`~40%`), the 1-DTE `21.5C` has BS delta `N(d1) = 0.9998` (delta-1 intrinsic `$166.79/ctr`), whereas the 8-DTE `21.5C` has BS delta `0.907` (genuine time value `$174.90/ctr` -> spread `+$8.11/ctr`).

---

## 2. Condition-Tagged Pricing Architecture (Part 2)

All non-standard pricing behavior is isolated outside `cs-pricing/src/iv_surface_builder.rs` (untouched) and defaults to strictly fail-loud / diagnostic-only:

- **Domain types (`cs-domain/src/value_objects/pricing_conditions.rs`):**
  - `PricingConditionTag`: `OppositeTypeIvFallback`, `SameDaySameTypeFallback`, `DeepItmIntrinsic`, `CalendarStaticArbDetected`, `CalendarStaticArbClamped` (snake_case serde).
  - `MissingQuotePolicy`: `Error` *(default)* | `OppositeTypeParity` | `SameDaySameTypePrint`.
  - `DeepItmPolicy`: `Off` *(default)* | `IntrinsicDeltaOne`.
  - `CalendarArbPolicy`: `Allow` *(default, diagnostic tag only, zero price mutation)* | `Reject` | `Clamp`.
  - `ConditionPricingConfig` bundling all three with `Default` = `Error / Off / Allow`.
- **Provenance metadata:**
  - `LegPricing.conditions`, `SpreadPricing.conditions`, `CompositePricing.conditions` (deterministically sorted & deduplicated).
  - `entry_pricing_conditions` and `exit_pricing_conditions` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`) on `CalendarSpreadResult`, `IronButterflyResult`, `StraddleResult`, `CalendarStraddleResult`.
- **Pricing module (`cs-pricing/src/condition_pricer.rs`):**
  - `try_price_deep_itm`: extracts OTM/ATM median reference vol from the existing `IVSurface` (immune to deep-ITM noise), triggers only for strictly ITM modeled legs with `|Δ_ref| >= 0.95`, prices at discounted intrinsic (`S - K e^{-rT}` for calls, `K e^{-rT} - S` for puts) with exact BS limit Greeks (`|Δ| = 1, Γ = 0, ν = 0`), sets `iv = None`, and tags `deep_itm_intrinsic`.
  - `try_opposite_type_iv_fallback`: queries opposite-type surface IV via `PricingIVProvider` and tags `opposite_type_iv_fallback`.
  - `price_trade_with_same_day_fallback`: zero extra I/O unless primary pricing fails with `PricingError::InvalidIV` under `MissingQuotePolicy::SameDaySameTypePrint`; fetches strictly same-day prints from `[09:30 ET, pricing_time]` (zero look-ahead, zero prior-day bleed), builds a minute-aligned surface, prices only missing legs with same-type IVs, and tags `same_day_same_type_fallback`.
  - `apply_calendar_arb_pair` / `apply_calendar_arb_to_composite`: detects $\sigma_1^2 T_1 > \sigma_2^2 T_2$ or `long_price < short_price` on same-strike, same-type modeled calendars; `Allow` tags `calendar_static_arb_detected` with zero price mutation, `Reject` returns `PricingError::CalendarStaticArbitrage`, `Clamp` applies Gatheral's total-variance bound $\sigma_1 = \sqrt{\sigma_2^2 T_2 / T_1}$ and tags `calendar_static_arb_clamped`.
- **CLI & TOML wiring (`cs-cli`, `cs-backtest`, `cs-position`):**
  - CLI flags: `--missing-quote-policy`, `--deep-itm-policy`, `--calendar-arb-policy`.
  - TOML keys under `[pricing]`: `missing_quote_policy`, `deep_itm_policy`, `calendar_arb_policy`.

---

## 3. Controlled Q3 2025 A/B Impact Studies (Part 3)

All 12 JSON outputs and logs are archived under `results/s04-ab-studies/` using `configs/reference.toml` (`2025-07-01` to `2025-09-30`, `--min-market-cap 10000000000`).

### 3.1 S02 & S03 End-to-End Verification (Baseline Runs)

- **S02 (Expiration Selection / No Expired Options):**
  - `pre-calendar` Baseline: **0 / 600** expired-option drops.
  - `cross-calendar` Baseline: **0 / 585** expired-option drops.
- **S03 (Unhedged Daily Attribution):**
  - `pre-calendar` Baseline (`--attribution`): **303 / 303** successful trades had 0 stock hedges triggered under `delta_drift = 0.10`, and **303 / 303 (100%)** produced populated `position_attribution` with **1,759 total daily snapshots** (every trade having `>= 1` daily snapshot; `59` explicit `missing_days` across `39` trades, zero silent fallback).

### 3.2 Pre-Earnings Calendar (`7 -> 2d`, `--attribution`) A/B Matrix

| Variant | Trades | Drops | Total P&L ($) | Δ P&L vs Base ($) | Tagged Trades | Tagged P&L ($) | Untagged P&L ($) |
|---|---:|---:|---:|---:|---:|---:|---:|
| **Baseline (`Error / Off / Allow`)** | 303 | 600 | 5,951.11 | 0.00 | 3 | -79.34 | 6,030.44 |
| `MissingQuote: OppositeTypeParity` | 308 | 595 | 6,667.20 | **+716.10** | 8 | +636.76 | 6,030.44 |
| `MissingQuote: SameDaySameTypePrint` | 307 | 596 | 6,024.09 | **+72.98** | 7 | -6.36 | 6,030.44 |
| `DeepItm: IntrinsicDeltaOne` | 303 | 600 | 5,834.61 | **-116.50** | 19 | -399.92 | 6,234.53 |
| `CalendarArb: Reject` | 300 | 603 | 6,030.44 | **+79.34** | 0 | 0.00 | 6,030.44 |
| `CalendarArb: Clamp` | 308 | 595 | 6,279.77 | **+328.66** | 8 | +249.33 | 6,030.44 |

#### Key Pre-Calendar Trade-Level Findings

1. **`OppositeTypeParity` vs `SameDaySameTypePrint` (Critical Bias Discovery):**
   - Both rescued the same 4 exit-missing-quote trades (`HCA`, `BAX`, `JLL`, `SRE`); `OppositeTypeParity` also rescued `CVE` at entry (`-$18.44`).
   - On all 4 exit rescues, only **one expiration** of puts printed inside the 15-minute exit window. `OppositeTypeParity` therefore assigned identical flat IV to both calendar legs (`iv_short_exit == iv_long_exit`), erasing pre-earnings term-structure backwardation and manufacturing **+$661.55 of spurious P&L** relative to `SameDaySameTypePrint`:
     - `HCA`: `OppositeTypeParity` gave `iv_s = iv_l = 39.89%` -> **+$372.39** vs `SameDaySameTypePrint` `iv_s = 38.29%, iv_l = 30.88%` -> **-$77.73** (bias: **+$450.12**).
     - `JLL`: `OppositeTypeParity` gave `iv_s = iv_l = 43.70%` -> **+$280.63** vs `SameDaySameTypePrint` `iv_s = 37.36%, iv_l = 34.53%` -> **+$133.55** (bias: **+$147.08**).
     - `SRE`: `OppositeTypeParity` gave `iv_s = iv_l = 27.30%` -> **+$67.26** vs `SameDaySameTypePrint` `iv_s = 36.16%, iv_l = 26.93%` -> **+$23.58** (bias: **+$43.68**).
     - `BAX`: `OppositeTypeParity` gave `iv_s = iv_l = 38.89%` -> **+$14.25** vs `SameDaySameTypePrint` `iv_s = 81.13%, iv_l = 42.36%` -> **-$6.42** (bias: **+$20.67**).
   - `ESLT` remained dropped under both policies (no valid surface point in the chain/same-day window at exit).
2. **`DeepItm: IntrinsicDeltaOne` on `B` (Barrick Gold):**
   - `B` exit moved from **`-$2.80` -> `+$8.11`** (`Δ +$10.91`, P&L `-$19.80 -> -$8.89`), closely matching the raw Polygon print spread (`+$10.00/ctr`) and resolving `B`'s `calendar_static_arb_detected` flag.
   - Across the full quarter, 16 exit legs and 1 entry leg (`SN`, `Δ -$145.60`, where an entry leg was deep ITM) triggered `deep_itm_intrinsic` (11 repriced trades, net `-$116.50`).
3. **`CalendarArb: Reject` vs `Clamp`:**
   - Baseline flagged exactly **3** exit inversions (`PINS -$4.06`, `B -$2.80`, `DOCU -$1.02`; combined P&L `-$79.34`). `Reject` dropped those exact 3 trades (`Δ +$79.34`).
   - `Clamp` fixed all 3 exits (`PINS -> +$1.88`, `B -> +$1.84`, `DOCU -> +$3.33`, exit `Δ +$14.93`), **but also clamped 5 inverted entries** (`RBLX`, `CBOE`, `ABNB`, `DDOG`, `LEN`) that Baseline rightly dropped via `ENTRY_VALIDATION_FAILED (Entry cost too small)`. Clamping turned those negative/tiny modeled entries into artificial `$5.52–$10.95` debits that booked **+$313.73** of synthetic P&L!

### 3.3 Cross-Earnings Calendar (`1 -> +1d`) A/B Matrix

| Variant | Trades | Drops | Total P&L ($) | Δ P&L vs Base ($) | Tagged Trades | Tagged P&L ($) | Untagged P&L ($) |
|---|---:|---:|---:|---:|---:|---:|---:|
| **Baseline (`Error / Off / Allow`)** | 315 | 585 | -7,507.48 | 0.00 | 14 | -1,171.88 | -6,335.60 |
| `MissingQuote: OppositeTypeParity` | 319 | 581 | -7,454.23 | **+53.25** | 18 | -1,118.64 | -6,335.60 |
| `MissingQuote: SameDaySameTypePrint` | 317 | 583 | -7,342.51 | **+164.97** | 16 | -1,006.92 | -6,335.60 |
| `DeepItm: IntrinsicDeltaOne` | 315 | 585 | -7,300.43 | **+207.05** | 41 | -6,309.29 | -991.14 |
| `CalendarArb: Reject` | 301 | 599 | -6,335.60 | **+1,171.88** | 0 | 0.00 | -6,335.60 |
| `CalendarArb: Clamp` | 318 | 582 | -6,200.14 | **+1,307.34** | 17 | +135.46 | -6,335.60 |

#### Key Cross-Earnings Trade-Level Findings

1. **Missing Quotes:** `OppositeTypeParity` again flattened term structure on both exit rescues (`ECL`: `iv_s = iv_l = 18.84%`, `+$230.83` vs `SameDaySameTypePrint` `19.51% / 17.72%`, `+$175.00`; `PPL`: `23.24% / 23.24%`, `+$21.63` vs `21.38% / 16.18%`, `-$10.03`).
2. **Deep-ITM Mixed-Source Asymmetry (`ORCL`):** On `ORCL (2025-09-09)`, post-earnings surge left the short leg (`09-12`) with a noisy direct print (`331% IV`) while the unprinted long leg (`09-26`) triggered `deep_itm_intrinsic` (zero time value), worsening exit value from `-$189.68 -> -$249.99` (`Δ -$60.31`). Meanwhile on 32 other large post-earnings moves (`FERG +$236.59`, `GEV +$55.96`, `AXON +$44.48`, `CCI +$43.76`, `DHI +$29.30`, `EBAY +$15.54`), `DeepItmIntrinsic` removed short-leg IV blowups for a net `+$207.05`.
3. **Calendar Static Arb (`Allow` / `Reject` / `Clamp`):** Baseline flagged **14** inversions (3 entry, 11 exit; 7 of 11 exits had negative exit values including `ORCL -$189.68` and `IBM -$93.49`). `Clamp` again rescued **3** entry-rejected trades (`FSLR +$218.54`, `MPLX +$4.58`, `TLN +$761.88` -> **+$985.00** synthetic entry P&L) alongside `+$322.34` on the 14 existing trades.

---

## 4. Recommendations

Based on the controlled Q3 2025 A/B evidence, **all three policies must remain at their conservative defaults (`Error`, `Off`, `Allow`)**:

1. **`MissingQuotePolicy` -> Keep default `Error`; prefer `SameDaySameTypePrint` over `OppositeTypeParity` when opt-in recovery is desired.**
   - `OppositeTypeParity` introduces severe positive P&L bias on calendar spreads (`+$661.55` across just 4 exit trades) whenever only a single expiration of opposite-type options printed, because flattening `iv_short == iv_long` destroys earnings backwardation.
   - `SameDaySameTypePrint` preserves real same-type term structure with zero look-ahead and produces realistic, unbiased P&L (`+$18.25` mean vs `$20.10` untagged mean on `pre-calendar`), making it the recommended opt-in policy when higher fill coverage is required.
2. **`DeepItmPolicy` -> Keep default `Off`; use `IntrinsicDeltaOne` as an opt-in diagnostic/sensitivity mode.**
   - Accurately resolves deep-ITM 1-DTE surface blowups like `B` (`-$2.80 -> +$8.11` vs `+$10.00` raw prints) and `EBAY` (`-$0.40 -> +$15.13`), but can create asymmetry when only the long leg is modeled while the short leg is a noisy direct print (`ORCL`) or when an entry leg is deep ITM (`SN`).
3. **`CalendarArbPolicy` -> Keep default `Allow` (diagnostic tag `calendar_static_arb_detected` with zero price mutation).**
   - `Clamp` must **never** be enabled silently: clamping inverted entries rescues trades that fail `ENTRY_VALIDATION_FAILED`, injecting `+$313.73` (`pre-calendar`) to `+$985.00` (`cross-calendar`) of synthetic profit.
   - Keeping `Allow` as default surfaces every modeled inversion in JSON output (`entry_pricing_conditions` / `exit_pricing_conditions`) so downstream analyses can filter or audit them cleanly without mutating prices.
