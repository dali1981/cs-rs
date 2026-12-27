# Audit Addendum: S04 Part 1 — Raw Polygon Option Minute Probe (Missing Quotes & Deep-ITM `B`)

- **Date:** 2026-11-30
- **Implements Spec:** [`SPEC-backtest-pricing-selection-and-attribution.md`](../../../specs/SPEC-backtest-pricing-selection-and-attribution.md) (§2, §3, §8 Group D)
- **Session:** [`S04-condition-tagged-pricing-and-impact-studies.md`](../sessions/S04-condition-tagged-pricing-and-impact-studies.md) (Part 1)
- **Data Source:** `/Users/mohamedali/polygon/data/flatfiles/options/minute_aggs/2025/<YYYY-MM-DD>/<SYM>.parquet` and `results/post-refactor-baseline-2026-11-28/runs/pre-fix-backup/pre-calendar.log`

---

## 1. Key Empirical Finding

**None of the 6 Q3 2025 `IV surface interpolation failed` symbols had zero call volume for the day.**
Every single symbol traded calls on that trading day; the failures arose from two distinct market-microstructure patterns under `StickyMoneynessPricing` (which strictly filters `p.is_call == is_call` inside the 15-minute `fixed_window`):

1. **Exit-window sparseness (`HCA`, `SRE`, `ESLT`, `JLL` — 4/6 events at `15:55 ET` / `19:55 UTC`):**
   - On `HCA`, `SRE`, and `ESLT`, calls traded actively all day (`42–147` call minute bars, `199–648` contracts), including **multiple prints of the exact target contract** earlier in the day (`HCA`: 9 prints; `SRE`: 4 prints, last at `-43m`; `ESLT`: 7 prints), plus same-expiry calls `19–37` minutes before `15:55 ET` — just outside the 15-minute `fixed_window`!
   - On `JLL`, the entire option chain was thin (`7` total rows all day: `6` calls, `1` put). The exact `230C` leg (deep ITM at `S = 270.26`) never printed all day, while two `08-15` OTM calls (`290C`, `280C`) printed earlier in the session (`-384m`, `-275m`) and only `1` Put (`250P`) printed inside the 15-minute exit window.
2. **Early-open sparseness (`UNP`, `CVE` — 2/6 events at `09:35 ET` / `13:35 UTC`):**
   - Only 5 minutes after market open, very few calls had printed yet (`1–2` call rows <= `13:35Z`); the exact target contracts printed 10–12 minutes *later* (`UNP 07-18 230C` at `13:47Z`; `CVE 09-19 14C` at `13:45Z`).
   - Additionally, `UNP`'s `2025-07-18` expiry was an expired-short-leg selection (`exit = 2025-07-22`), already eliminated by **S02** (`min_exit_dte >= 0`).

---

## 2. Full Event Table (Raw Polygon Flatfiles)

| Symbol | Phase & Target UTC | Needed Leg | All-Day Calls (Bars / Vol) | Calls `<= target` (15m / 30m) | Target Exp Calls `<= target` | Exact Leg `<= target` (All-Day) | Notable Earlier Same-Day Call Prints | Surface Points in Window (`matching=0`, all Puts) |
|---|---|---|---|---|---|---|---|---|
| **UNP** | Entry `2025-07-15 13:35Z` | `07-18 230C`\* | `175` / `727` | `2` (`2` / `2`) | `1` | `0` (`2`, first `13:47Z`) | `13:30Z (-5m)`: `07-18 225C` (`$8.65`), `09-19 230C` (`$10.75`) | `n=2`: `07-18 220P` (IV 0.52), `08-15 230P` (IV 0.26) |
| **CVE** | Entry `2025-07-22 13:35Z` | `09-19 14C` | `63` / `771` | `1` (`1` / `1`) | `0` | `0` (`2`, first `13:45Z`) | `13:30Z (-5m)`: `08-15 15C` (`$0.15`) | `n=3`: `08-15 14P` (0.37), `09-19 10P` (0.63), `09-19 13P` (0.41) |
| **HCA** | Exit `2025-07-23 19:55Z` | `08-15 360C` | `147` / `648` | `142` (`0` / `2`) | `63` | `9` (`9`) | `19:28Z (-27m)`: `08-15 370C` (`$7.20`); `19:30Z (-25m)`: `08-15 405C` (`$1.20`) | `n=1`: `08-15 335P` (IV 0.40) |
| **JLL** | Exit `2025-08-04 19:55Z` | `08-15 230C` | `6` / `10` | `6` (`0` / `0`) | `2` | `0` (`0`) | `15:20Z (-275m)`: `08-15 280C` (`$3.50`); `13:31Z (-384m)`: `08-15 290C` (`$1.35`) | `n=1`: `08-15 250P` (IV 0.44) |
| **SRE** | Exit `2025-08-05 19:55Z` | `08-15 80C` | `42` / `199` | `42` (`0` / `2`) | `12` | `4` (`4`) | `19:12Z (-43m)`: exact `08-15 80C` (`$3.50`); `19:33Z (-22m)`: `08-15 85C` (`$0.80`) | `n=1`: `10-17 80P` (IV 0.27) |
| **ESLT** | Exit `2025-08-11 19:55Z` | `08-15 480C` | `91` / `215` | `91` (`2` / `6`) | `54` | `7` (`7`) | `19:18Z (-37m)`: `08-15 490C` (`$2.20`); `19:22Z (-33m)`: `08-15 430C` (`$22.70`); `19:55Z` bar (closes `19:56Z`): `09-19 450C`/`490C` | `n=4`: `08-15 370P/430P`, `09-19 380P/420P` |

*\*`UNP` `2025-07-18` was also an expired-short-leg selection eliminated by S02.*

---

## 3. Deep-ITM Calendar Inversion Probe: `B` (Barrick Gold, `2025-08-07 19:55Z`)

- **Contract:** Call Calendar `K = 21.5`, short `2025-08-08` (1 DTE at exit), long `2025-08-15` (8 DTE at exit).
- **Spot Move:** Entry `S = 21.2703` (`K/S = 1.0108`) → Exit `S = 23.165` (`+8.91%`, `K/S = 0.9281`, intrinsic `$1.665/sh`, short 1-DTE delta `≈ 0.999`).
- **Raw Polygon Chain at `19:55Z` (`2,584` rows all day; `273` calls on `08-08` `<= 19:55Z`; `10` prints of exact `08-08 21.5C`, last at `14:33 ET` = `$1.71/sh`):**
  - Inside the 15-minute window before `19:55Z`, multiple deep-ITM 1-DTE calls printed with wide bid-ask/timing spread above intrinsic:
    - `19:53Z (-2m)`: `08-08 17.5C` at `$6.09` (intrinsic `$5.665`, `$0.425` excess time value at 1 DTE)
    - `19:54Z (-1m)`: `08-08 18.0C` at `$5.43` (intrinsic `$5.165`, `$0.265` excess time value)
    - `19:54Z (-1m)`: `08-08 18.5C` at `$4.95` (intrinsic `$4.665`, `$0.285` excess time value)
  - Those noisy deep-ITM 1-DTE prints produced extreme implied volatilities (`>130%`) on the `08-08` expiry smile, causing surface interpolation for `08-08 21.5C` to price at `$1.777/sh` (`iv_short_exit = 131.54%`) vs. `08-15 21.5C` at `$1.749/sh` (`iv_long_exit = 39.56%`) — an artificial calendar inversion (`exit_value = -$2.80/ctr`) even though actual raw prints were `$1.71` vs. `$1.81` (`+$10.00/ctr`).

---

## 4. Design Implications for S04 Part 2

1. **Missing same-type quotes (`MissingQuotePolicy`, default `Error`):**
   - Supports two opt-in, explicitly tagged strategies:
     - `OppositeTypeParity` (opposite-type surface IV fallback — directly handles all cases where puts printed in-window, including thin `JLL` and early-open `CVE`).
     - `SameDaySameTypePrint` (or same-day wider-window same-type pricing — grounded in the finding that `HCA`, `SRE`, and `ESLT` actively traded same-type calls earlier in the same session, including exact-leg prints).
2. **Deep-ITM pricing *outside* `iv_surface_builder.rs` (`DeepItmPolicy`, default `Off`):**
   - `cs-pricing/src/iv_surface_builder.rs` stays completely untouched.
   - Deep-ITM delta-1 / intrinsic-dominated contracts (like `B` 1-DTE `K/S = 0.9281`, `|Δ| >= 0.95` or deep-ITM intrinsic threshold) are routed to a dedicated opt-in condition pricer outside `iv_surface_builder.rs` (using discounted intrinsic / OTM-anchored valuation) and tagged on leg & trade.
3. **Calendar static no-arbitrage (`CalendarArbPolicy`, default `Allow`):**
   - `Allow` (default): diagnostic-only tagging when $\sigma_1^2 T_1 > \sigma_2^2 T_2$ or `exit_value < 0`, zero price mutation.
   - `Reject` (opt-in): fail loudly with explicit `PricingError`.
   - `Clamp` (opt-in): Gatheral variance clamp ($\sigma_1^2 T_1 \le \sigma_2^2 T_2$), repricing short leg and tagging the trade.
