# Status: one definition per concept

- **Implements Spec:** [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-one-definition.md`](audits/AUDIT-one-definition.md)
- **Branch:** `refactor/one-definition` (cut from `refactor/one-execution-path` @ `0917d9c`)

## Sessions

| Session | Content | Numbers move | State |
|---|---|---|---|
| [S01](sessions/S01-delete-dead-second-definitions.md) | Delete dead second definitions | No | Done (`e52f7a9`) |
| [S02](sessions/S02-pricing-constants-and-checked-conversions.md) | One set of pricing constants; no substituted values | No | Done (`4aabfdf`) |
| [S03](sessions/S03-surface-builder-and-total-variance-time-rule.md) | One surface builder and time rule; `price_leg` request | Yes (D2) | Done |
| [S04](sessions/S04-single-structure-definition-and-margin-rules.md) | One definition per structure | No | Done |
| [S05](sessions/S05-per-structure-entry-rules-and-single-timing-owner.md) | One owner for entry rules and timing | Yes (`cs matrix`) | Done |
| [S06](sessions/S06-attribution-pricing-model-and-load-invariants.md) | Hedging/attribution model; load-time invariants | Yes (D3) | Done |

Owner decisions: D1 and D2 approved (`A`, 2026-12-28); D4 and D5 approved (`A`, 2026-12-28); D3 approved (`A`, 2026-12-28).

## Baseline Parity Anchor

- Reference baseline from [`one-execution-path/STATUS.md`](../2026-12-26-01-cleanup-03-one-execution-path/STATUS.md) (`743a982`):
  - **`fixtures/demo_golden.txt`:** SHA-256 `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (byte-identical anchor pinned by `demo_smoke`).
  - **`configs/reference.toml`** (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Daily-Normalized Sharpe `-1.86`, Profit Factor `0.85`, `premium`/`capital-required` `$2131.37` (`8/8`).

## S01 Notes (`e52f7a9`)

- **Owner decisions (2026-12-28):**
  - `D-S01-1 = A`: deleted the `TradeTiming` trait and its 3 forwarding impls now. This settles the `TradeTiming` part of D4; the rest of D4 stays open for S05.
  - `D-S01-2 = A`: replaced the 3 tests of the dead spread attribution with 3 tests of the live `calculate_option_leg_pnl`.
  - `D-S01-3 = A`: `IronButterflyConfig`, `WingSelectionMode` and `MultiLegStrikeSelection` stay for Initiative #6 (`nothing-stale`).
- **Already gone before S01:** `HedgeState` (`1b67bfe`), single-leg `calculate_pnl_attribution` (`1e77fe0`), the `PricingError::NoData` test stub (`c0286c6`). The card's `calculate_pnl_attribution` was taken to mean `calculate_spread_pnl_attribution`.
- **Deleted:** domain `MultiLegStrategyType`, `MultiLegStrategyConfig`, `CenterConfig`, `SymmetricWingConfig`, `SpreadType`, `DistanceSpec`; `cs-domain/src/strategy/` (`TradeStructure`, `FailedTrade`); `TradeTiming`; `SpreadPricer::build_iv_surface`; `PricingError::{NoData, MissingColumn, Polars}`; `calculate_spread_pnl_attribution`, `PnLAttribution`.
- **Red phase:** with the 7 new `check_arch.sh` guards and no code change, 6 failed (domain types, `SpreadType`, `TradeTiming`, `build_iv_surface`, `PricingError` variants, attribution). The `HedgeState` guard passed, as the type was already gone; its regex was checked to match `pub struct HedgeState` and not `GenericHedgeState`.
- **Verification:**
  - `cargo check --locked --workspace --all-targets --all-features`: no warnings.
  - `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full`: exit 0; workspace tests 40 suites, 866 passed, 0 failed, 14 ignored; `guard: ok`.
  - `fixtures/demo_golden.txt` SHA-256 unchanged (`2697015c...0a6c`).
  - `configs/reference.toml` run (10 symbols, `--no-parallel`): every anchor metric matches.

## S02 Notes (`4aabfdf`)

- **Owner decisions (2026-12-28):** `D1 = A` (newtypes deferred to Initiative #6); `D-S02-1 = A` (`MarketTime::MARKET_CLOSE` is the one market close); `D-S02-2 = A` (`Strike::to_f64` replaces `From<Strike> for f64`); `D-S02-3 = A` (Python signatures use the constant).
- **`Strike` conversion:** `Decimal -> f64` cannot fail for any constructible `Strike`, so it has no failing test; the `0.0` substitute is removed all the same.
- **Red phase:** 6 new guards and 6 new `cs-analytics` tests failed before the fix. The sticky-delta zero-spot test did not reproduce.
- **Verification:** `scripts/check.sh full` exit 0 (987 passed, 0 failed, 14 ignored); demo golden hash unchanged; reference run matches every anchor metric.
- **Independent validation:** `PASS`; the one orphaned doc comment it noted was removed before the commit.
- **Detail:** [`S02-plan.md`](sessions/S02-plan.md#implementation-report).

## S03 Notes

- **Owner decisions (2026-12-28):** `D2 = A` (linear total variance and 16:00 ET time on every surface); `D-S03-1 = A` (`chrono-tz` in `cs-analytics`); `D-S03-2 = A` (`LegPriceRequest`).
- **Stage 1 (extraction) parity:** demo golden unchanged; reference run identical to the anchor on every metric.
- **`fixtures/demo_golden.txt`:** unchanged after stage 2 (SHA-256 `2697015c...0a6c`).
- **`configs/reference.toml` moved (`D2`).** The anchor above is the "before" column; the "after" column is the new anchor.

| Metric | Before | After |
|---|---|---|
| Opportunities / entered / dropped | 9 / 8 / 1 | 9 / 8 / 1 |
| Win Rate | 50.00% | 50.00% |
| Option and Total P&L | $-94.96 | $66.55 |
| Avg P&L | $-11.87 | $8.31 |
| Mean Return | -13.77% | -11.00% |
| Std Dev | 91.69% | 93.70% |
| Sharpe (per trade) | -0.15 | -0.12 |
| Daily-Normalized Sharpe | -1.86 | -1.37 |
| Mean / Std Daily Return | -5.4642% / 46.7267% | -4.1027% / 47.4371% |
| Avg Winner | $132.94 (57.14%) | $165.88 (62.67%) |
| Avg Loser | $-156.69 (-84.69%) | $-149.24 (-84.68%) |
| Profit Factor | 0.85 | 1.11 |
| Return on basis | -4.46% | 3.38% |
| `premium` / `capital-required` basis (8/8) | $2131.37 | $1969.85 |

- **Root cause:** two trades carry the whole $161.51. In both, the long 2025-08-08 call had no print at entry and is priced off the surface, and the interpolation across expiries now gives a lower IV, so the calendar is cheaper to enter. The call had no print at entry, so both estimates interpolate between the 2025-08-01 and 2025-08-15 expiries. The change from linear IV in √T to linear total variance accounts for nearly all of it; the time rule adds about 0.05 IV points. TXN's estimate is weak: its 2025-08-15 input is a single print at strike 240.

| Trade | Back-leg entry IV | Back-leg entry price | Trade P&L |
|---|---|---|---|
| TXN 217.5C | 0.3846 → 0.3692 | 8.177 → 7.880 | $-202.27 → $-172.51 |
| NOW 965C | 0.5212 → 0.5054 | 45.787 → 44.470 | $336.96 → $468.71 |

  The other six trades keep their P&L; some of their reported delta-surface features (ATM IV, skew, butterfly) move under the new time rule.
- **Independent validation:** `PASS`; `scripts/check.sh full` exit `0` (`41` workspace suites, `879` passed, `0` failed, `14` ignored; `106` experimental-cli passed; `3` `demo_smoke` passed; `0` warnings across all `14` crates; `guard: ok`), and reference-run metrics independently reproduced.
- **Detail:** [`S03-plan.md`](sessions/S03-plan.md#validation-report).

## S04 Notes

- **Owner decisions (2026-12-28):** `D-S04-1 = A` (`TradingContext::structure_kind: StructureKind`; `TradeType` deleted); `D-S04-2 = A` (`has_entry_static_arb_violation` in `cs-domain/src/payoff.rs`).
- **Red phase:** the 4 new `check_arch.sh` guard groups (5 checks) all failed before the code change.
- **Verification:** `scripts/check.sh full` exit 0 (workspace tests 41 suites, 884 passed, 0 failed, 14 ignored; `guard: ok`); demo golden hash unchanged; reference run matches every post-S03 anchor metric.
- **Independent validation:** `PASS`.
- **Detail:** [`S04-plan.md`](sessions/S04-plan.md#validation-report).

## S05 Notes

- **State:** Done.
- **Independent validation:** `PASS`.
- **Owner decisions (2026-12-28):** `D4 = A`, `D5 = A`, `D-S05-1 = A` (one `ExecutionConfig::new`, floors resolved per trade); `D-S05-2 = A` (the three unused domain timing structs deleted).
- **`cs backtest`:** identical to the post-S03 anchor on every metric; demo golden unchanged.
- **`cs matrix` moved** (`configs/reference.toml`, `2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`). 99 opportunities; executed 94 → 91; dropped 5 → 8. The other eight vehicles are unchanged.

| Vehicle | Trades | Win rate | Total P&L | Mean P&L | Mean return |
|---|---|---|---|---|---|
| `strangle-long` | 9 → 8 | 44.4% → 50.0% | $-1286.37 → $-1268.29 | $-142.93 → $-158.53 | 19.76% → 33.53% |
| `strangle-short` | 9 → 8 | 55.6% → 50.0% | $1286.37 → $1268.29 | $142.93 → $158.53 | -2.05% → -2.52% |
| `calendar-straddle` | 8 → 7 | 62.5% → 71.4% | $1023.43 → $1036.34 | $127.92 → $148.04 | 0.62% → 9.49% |

- **Root cause:** `cs matrix` sets no spread, so every vehicle used the calendar floor ($0.05). Three trades below their own $0.50 floor are now dropped with `ENTRY_VALIDATION_FAILED`: `strangle-long` and `strangle-short` on KO (net $0.20), and `calendar-straddle` on INTC (net $0.21).
- **Detail:** [`S05-plan.md`](sessions/S05-plan.md#implementation-report).

## S06 Notes

- **State:** Done.
- **Independent validation:** `PASS`.
- **Owner decisions (2026-12-28):** `D3 = A`, `D-S06-1 = A` (both `TimingConfig` structs validate on load), `D-S06-2 = A` (`ValidationError::NoLegs`).
- **Attribution moved (`D3`)** on runs with `--attribution` and a model other than sticky moneyness. Real data, `cs backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel --pricing-model sticky-strike --attribution`; before is the binary built at `8706874`. 8 of 8 trades moved in attribution only; every other trade field is identical.

| Attribution total, 8 trades | Before (`StickyMoneyness`) | After (run's `StickyStrike`) |
|---|---|---|
| Gross and net delta P&L | $207.73 | $103.80 |
| Gamma P&L | $-24.32 | $-25.50 |
| Theta P&L | $2637.95 | $2597.98 |
| Vega P&L | $-1446.74 | $-1043.66 |
| Unexplained | $-1313.79 | $-1571.79 |

  Most of the vega, delta and unexplained change is the NOW trade. The unexplained residual grew; this session does not claim the new attribution explains more of the P&L, only that it uses the run's model.
- **Parity:** demo golden hash unchanged; default `configs/reference.toml` run (`sticky_moneyness`, no attribution) matches the current anchor (9 / 8 / 1, $66.55, mean return -11.00%, Sharpe -0.12, basis $1969.85).
- **Verification:** `CARGO_LOCKED=1 CHECK_BASE=0917d9c bash scripts/check.sh full` exit 0 (41 suites, 874 passed, 0 failed, 14 ignored; `guard: ok`).
- **Detail:** [`S06-plan.md`](sessions/S06-plan.md#implementation-report).

## Final `R1`–`R8` audit (checked by the validator: `PASS`)

This rests on the `check_arch.sh` guards and tests passing today, plus the earlier sessions' validation reports. The earlier code was not re-read line by line.

| Rule | Result | Evidence |
|---|---|---|
| R1 no dead second definitions | Holds | S01 guards pass |
| R2 one set of pricing constants | Holds | S02 guards pass |
| R3 one surface builder and time rule | Holds | S03 guards pass |
| R4 one definition per structure | Holds | S04 guards pass |
| R5 one owner for entry rules and timing | Holds | S05 guards pass |
| R6 attribution uses the run's model | Holds | S06 guard; tests in `cs-position` and `cs-backtest` |
| R7 invalid values cannot load | Holds for the spec's three cases | S06 tests; see the `StructuredTrade` note in the S06 report |
| R8 parity and clean gates | Holds | parity and full gate above |
