# Status: one definition per concept

- **Implements Spec:** [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-one-definition.md`](audits/AUDIT-one-definition.md)
- **Branch:** `refactor/one-definition` (cut from `refactor/one-execution-path` @ `0917d9c`)

## Sessions

| Session | Content | Numbers move | State |
|---|---|---|---|
| [S01](sessions/S01-delete-dead-second-definitions.md) | Delete dead second definitions | No | Done (`e52f7a9`) |
| [S02](sessions/S02-pricing-constants-and-checked-conversions.md) | One set of pricing constants; no substituted values | No | Done (`4aabfdf`) |
| [S03](sessions/S03-surface-builder-and-total-variance-time-rule.md) | One surface builder and time rule; `price_leg` request | Yes (D2) | Not started |
| [S04](sessions/S04-single-structure-definition-and-margin-rules.md) | One definition per structure | No | Not started |
| [S05](sessions/S05-per-structure-entry-rules-and-single-timing-owner.md) | One owner for entry rules and timing | Yes (`cs matrix`) | Not started |
| [S06](sessions/S06-attribution-pricing-model-and-load-invariants.md) | Hedging/attribution model; load-time invariants | Yes (D3) | Not started |

Owner decisions: D1 approved (`A`, 2026-12-28); D2–D5 open.

## Baseline Parity Anchor

- Reference baseline from [`one-execution-path/STATUS.md`](../../archived/one-execution-path/STATUS.md) (`743a982`):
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
