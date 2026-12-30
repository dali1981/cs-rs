# SPEC: one definition per concept

- **Status:** Implemented (2026-12-28, S01–S06; D1–D5 approved)
- **Initiative:** [`work/archived/2026-12-26-01-cleanup-04-one-definition/`](../archived/2026-12-26-01-cleanup-04-one-definition/README.md)
- **Program:** [`PROGRAM-review-remediation.md`](PROGRAM-review-remediation.md), initiative 4
- **Sources:** reports [`02`](../review/2026-12-26/01-cleanup/02-domain-model.md), [`03`](../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md), [`04`](../review/2026-12-26/01-cleanup/04-strategy-and-position.md); [`pricing-data-calibration-decoupling.md`](../review/2026-12-27/pricing-data-calibration-decoupling.md) (provisional)
- **Findings:** `PRC-08, 09, 11, 13` · `STR-06–09` · `DOM-04, 06, 07, 09`

Each concept below is defined in one place, and every user reads it from there.

## Rules

- **R1. No dead second definitions** (`DOM-09`, `DOM-07`, `STR-09`, `PRC-08`, `PRC-13`). Types and functions that define a concept a second time and have no production user are deleted, and `check_arch.sh` keeps them out.
- **R2. One set of pricing constants** (`PRC-13`, `STR-08`). The risk-free rate, the IV solver bounds, the IV surface acceptance bounds and the market close are each written once. A failed numeric conversion is `None`, never `0.0`, `0.5` or `1.0`.
- **R3. One surface builder and one time rule** (`PRC-08`, `PRC-09`, `PRC-11`). One function turns an option bar into a surface point. Interpolation across expiries is linear in total variance everywhere (D2). `SpreadPricer` prices legs from a named request and nothing else.
- **R4. One definition per structure** (`STR-06`, `DOM-09`, `DOM-04`, `STR-09`). One table maps vehicle ID to `(StructureKind, TradeDirection, CallPut)`. Capital, bounded-risk and static-arb rules match `StructureKind` exhaustively, without `_`, and each formula is written once. `StructureKind` is the only structure identity.
- **R5. Entry rules and timing have one owner** (`STR-07`). The entry-cost floor and IV cap come from the trade's `StructureKind`, not from `BacktestConfig::spread`. Timing comes from `TradingPeriodSpec` only.
- **R6. Hedging and attribution use the run's definitions** (`STR-08`). They read the rate from R2 and price with the run's configured pricing model (D3).
- **R7. Invalid values cannot load** (`DOM-04`). `Strike` and `TimingConfig` reject invalid input on deserialization. A trade with no legs reports that, not `InvalidOptionType`.
- **R8. Parity and clean gates.** `fixtures/demo_golden.txt` and the `configs/reference.toml` baseline are unchanged by every session that does not implement D2 or D3 or R5. A session that moves numbers records before and after in `STATUS.md` with the reason. `scripts/check.sh full` passes with no new warning, `#[ignore]` or `#[allow]`.

## Decisions for the owner

| ID | Question | Recommendation |
|---|---|---|
| D1 | `DOM-06` money and unit newtypes (`PerShare`, `PerContract`, …) is a large change across 7 crates. In scope? | No. Do only R2's "no substituted zero" here; move the newtypes to `nothing-stale` (#6). They rename units, they do not remove a second definition. **Approved (`A`, 2026-12-28):** tracked in [`PROGRAM-review-remediation.md`](PROGRAM-review-remediation.md) (#6) and [`s02-deferred-conversions-and-newtypes.md`](../review/2026-12-28/s02-deferred-conversions-and-newtypes.md). |
| D2 | One time rule moves strike- and moneyness-surface IVs (today linear IV in √T). Accept, and also count time to the market close instead of whole days in the delta surface and sticky delta? | Accept both, one re-baseline in S03. **Approved (`A`, 2026-12-28).** |
| D3 | Attribution hard-codes `StickyMoneyness` whatever the run uses. Follow the run's model? | Yes. Attribution numbers move for runs on another model. **Approved (`A`, 2026-12-28).** |
| D4 | `DOM-07`: splitting `OptionsDataRepository` and the `TradeResult` mutation method is interface hygiene, not a duplicate definition. | Move both to `layers-hold` (#5). Delete `TradeTiming` here (`TradeFactory`, `RollableTrade` already gone). **Approved (`A`, 2026-12-28):** `TradeTiming` deleted in S01 (`e52f7a9`); remaining two items anchored in [`PROGRAM-review-remediation.md`](PROGRAM-review-remediation.md) (#5) and [`s05-deferred-dom07-interface-hygiene.md`](../review/2026-12-28/s05-deferred-dom07-interface-hygiene.md). |
| D5 | Entry floors for structures with no `MinEntryCost` key. | Strangle uses `straddle`; butterfly, condor, iron condor and vertical use `iron_butterfly`. No new keys. **Approved (`A`, 2026-12-28).** |

## Out of scope

- The quote / calibration / model-pricing separation and a typed option right in `cs-analytics` (provisional note of 2026-12-27): a redesign, needs its own spec.
- Injecting a configurable pricing config. Nothing sets these values today, so constants are enough.
- A `DeltaProviderFactory` and configurable rehedge schedule (`STR-08`): `engine.rs` already builds providers in one `match`.
- Private fields and getters on `StructuredTrade` (`DOM-04`): every construction already goes through `new`.
- Layer cleanup (#5), dead code unrelated to a duplicate definition and god-file splits (#6).
