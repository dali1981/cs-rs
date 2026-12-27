# Status: one execution path (one trade engine)

- **Implements Spec:** [`SPEC-one-execution-path.md`](../../specs/SPEC-one-execution-path.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-one-execution-path.md`](audits/AUDIT-one-execution-path.md)
- **Branch:** *(not cut yet — staged in `work/input/`; planned cut `refactor/one-execution-path` from `chore/believable-gates` @ `8ee867c` or `main` once merged)*

## Sessions

| Session | Scope | Dev | Pro Validator | Commit | Status |
|---|---|---|---|---|---|
| [S01](sessions/S01-delete-campaign-and-dead-execution-paths.md) | Delete `cs campaign`, `TradeSimulator::run`, `execute_trade_lifecycle`, campaign-only `cs-domain` | — | — | — | Staged (not started) |
| [S02](sessions/S02-unify-trade-model-settlement-and-pricer.md) | Single trade/result/settlement model + `CompositePricer` sole `TradePricer` | — | — | — | Staged (not started) |
| [S03](sessions/S03-port-four-strike-condor-and-iron-condor.md) | Port real 4-strike `Condor` & `IronCondor` onto `StructureKind` / `VehicleBuilder` | — | — | — | Staged (not started) |
| [S04](sessions/S04-single-backtest-config-boundary.md) | Delete `RunInput`/`RunOutput`/`RunBacktestCommand`/`command_to_config`; `BacktestConfig` sole boundary | — | — | — | Staged (not started) |

## Baseline Parity Anchors (Before `S01`)

- **`fixtures/demo_golden.txt`:** Byte-identical anchor pinned by `demo_smoke` (default and `--no-default-features`). Last recorded values in [`CONSTRAINTS.md`](../../../CONSTRAINTS.md): `Total P&L $-99.00`, `Mean Return -6.45%`, `premium`/`capital-required`/`max-loss` `$1536.00`, `bpr-peak`/`bpr-avg` `0/1` `n/a`.
- **`configs/reference.toml` (`2025-07-21..2025-07-25`, `GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM`, `--no-parallel`):** Last recorded baseline from `trustworthy-results` S06 ([`STATUS.md`](../../archived/trustworthy-results/STATUS.md)): `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`, Profit Factor `0.85`, `premium`/`capital-required` `$2131.37` (`8/8`), `max-loss`/`bpr-peak`/`bpr-avg` `0/8` `n/a`.
- **Gate baseline (`believable-gates` S03 @ `8ee867c`):** `40` suites, `888` passed, `0` failed, `15` ignored (ceiling `15`), `experimental-cli` `110` passed, `demo_smoke` `3` passed, `0` warnings across all `14` crates. *(Re-confirm exact counts at `S01` Phase 0 before editing.)*

## Deferred Cross-Initiative Tracker

- **`APP-17` (`sizing-and-allocation-architecture`):** Split out of `one-execution-path` into Initiative #7 in [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) on 2026-12-27. Open question: whether equity/BPR sizing & multi-sleeve allocation (`risk_target.rs`, `portfolio_allocator.rs`) belong inside the backtest engine vs. as one shared offline Parquet replay ledger/report.
