# Status: one execution path (one trade engine)

- **Implements Spec:** [`SPEC-one-execution-path.md`](../../specs/SPEC-one-execution-path.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-one-execution-path.md`](audits/AUDIT-one-execution-path.md)
- **Branch:** `refactor/one-execution-path` (cut from `chore/believable-gates` @ `6e93e12`)

## Sessions

| Session | Scope | Dev | Pro Validator | Commit | Status |
|---|---|---|---|---|---|
| [S01](sessions/S01-delete-campaign-and-dead-execution-paths.md) | Delete `cs campaign`, `TradeSimulator::run`, `execute_trade_lifecycle`, campaign-only `cs-domain` | Done | PASS | *(uncommitted)* | Done (uncommitted, awaiting review) |
| [S02](sessions/S02-unify-trade-model-settlement-and-pricer.md) | Single trade/result/settlement model + `CompositePricer` sole `TradePricer` | — | — | — | Staged (not started) |
| [S03](sessions/S03-port-four-strike-condor-and-iron-condor.md) | Port real 4-strike `Condor` & `IronCondor` onto `StructureKind` / `VehicleBuilder` | — | — | — | Staged (not started) |
| [S04](sessions/S04-single-backtest-config-boundary.md) | Delete `RunInput`/`RunOutput`/`RunBacktestCommand`/`command_to_config`; `BacktestConfig` sole boundary | — | — | — | Staged (not started) |

## Baseline Parity Anchors (Before `S01`)

- **`fixtures/demo_golden.txt`:** Byte-identical anchor pinned by `demo_smoke` (default and `--no-default-features`). Last recorded values in [`CONSTRAINTS.md`](../../../CONSTRAINTS.md): `Total P&L $-99.00`, `Mean Return -6.45%`, `premium`/`capital-required`/`max-loss` `$1536.00`, `bpr-peak`/`bpr-avg` `0/1` `n/a`.
- **`configs/reference.toml` (`2025-07-21..2025-07-25`, `GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM`, `--no-parallel`):** Last recorded baseline from `trustworthy-results` S06 ([`STATUS.md`](../../archived/trustworthy-results/STATUS.md)): `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`, Profit Factor `0.85`, `premium`/`capital-required` `$2131.37` (`8/8`), `max-loss`/`bpr-peak`/`bpr-avg` `0/8` `n/a`.
- **Gate baseline (`believable-gates` S03 @ `8ee867c`):** `40` suites, `888` passed, `0` failed, `15` ignored (ceiling `15`), `experimental-cli` `110` passed, `demo_smoke` `3` passed, `0` warnings across all `14` crates. *(Re-confirm exact counts at `S01` Phase 0 before editing.)*

## S01 Notes (Uncommitted, Awaiting Review)

- **Branch & Base:** `refactor/one-execution-path` cut from `chore/believable-gates` @ `6e93e12` (staging commit). All activation and S01 edits remain uncommitted (`62` tracked files changed, `+1081/-7624`, plus untracked `cs-domain/src/trade/result.rs` and `work/active/one-execution-path/`).
- **Owner decisions honored (2026-12-27):**
  1. Committed staged docs (`6e93e12`) on `chore/believable-gates`, then branched `refactor/one-execution-path`.
  2. Moved 4 legacy `impl TradeResult` blocks + `dom14_tests` from `rollable_impls.rs` → `cs-domain/src/entities/results.rs`; moved `TradeResult` from `trade/rollable.rs` → `cs-domain/src/trade/result.rs`; deleted `rollable_impls.rs` and `rollable.rs`. Expanded rolling-in-backtest quant preservation notes in [`AUDIT-one-execution-path.md`](audits/AUDIT-one-execution-path.md) covering all 6 `RollPolicy` modes and `ExpirationCycle`/`ExpirationPolicy`.
  3. Deleted empty `cs-domain/src/ports/` and `pub mod ports;` from `cs-domain/src/lib.rs`.
  4. Deleted `safe_file_stem` and its unit test from `cs-cli/src/output/mod.rs`.
  5. Added 22 retired-symbol negative checks in `scripts/check_arch.sh` Section 3 and updated `CONSTRAINTS.md` line 20 wording to "experimental CLI tests" (floor command unchanged).
- **Baseline / R6 migration proof (`cs-backtest/tests/read_failures_stay_loud.rs`):**
  - Pre-edit baseline: `7 passed; 0 failed`.
  - Migrated direct checks off `execute_trade_lifecycle` onto `TradeSimulator::prepare` (entry-chain `Storage`, surface-spot `Storage`, entry `NotFound`) and `execute_priced_trade` (`Density` entry `Storage`, `FixedWindow` exit `Storage`, exit `NotFound`, healthy happy path). Verified `7 passed; 0 failed` before deleting `execute_trade_lifecycle`.
- **Verification Gates (all exit `0`):**
  - `rg` retired-symbol sweep across `cs-*/`: `RG_CLEAN` (0 hits across all 24 retired symbols).
  - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo check --locked --workspace --all-features`: exit `0` (all 14 crates, 0 compiler warnings).
  - `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo test --locked --no-default-features -p cs-cli --test demo_smoke`: `3 passed; 0 failed; 0 ignored`.
  - `CARGO_LOCKED=1 CHECK_BASE=6e93e12 bash scripts/check.sh full`: exit `0` — `fmt` clean, `test_check_dependencies.py` `17` OK, `api-purity` `5` passed (`78` files outside `infrastructure/` clean), `check_arch.sh` all passed (incl. 22 new retired-symbol guards, `0` warnings across all `14` crates), workspace tests **`40` suites, `867` passed, `0` failed, `14` ignored** (ceiling `15`; dropped from `15` after deleting `rollable.rs` doc-test), `experimental-cli` **`104` passed (`91+1+5+3+4`), `0` failed, `0` ignored**, `demo_smoke` **`3` passed**, `cs-domain` clippy `-D warnings` clean, `guard: ok`.
  - `fixtures/demo_golden.txt` SHA-256: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (byte-identical).
  - `configs/reference.toml` (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): exact match on every metric — `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Hedge P&L `$0.00`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Avg Winner `$132.94 (57.14%)`, Avg Loser `$-156.69 (-84.69%)`, Profit Factor `0.85`, `premium`/`capital-required` `$2131.37` (`8/8`, `-4.46%` RoB), `max-loss`/`bpr-peak`/`bpr-avg` `0/8` `n/a`, Daily-Normalized Sharpe `-1.86`, Mean Daily Return `-5.4642%`, Std Daily Return `46.7267%`, Avg Trade Duration `2.0 days`, Lost More Than Capital `1`.
- **Follow-ups:**
  - `work/review/2026-12-27/campaign-read-failure-followups.md` (dated historical review note) retains 3 links pointing to the deleted `cs-backtest/src/campaign/*.rs` paths as point-in-time evidence; left untouched to preserve the historical record.
  - Note: `cs-backtest/src/engine/runner.rs` module doc still reads `for pure OptionsStrategy implementations` (minor comment wording; no code/symbol impact).

## Deferred Cross-Initiative Tracker

- **`APP-17` (`sizing-and-allocation-architecture`):** Split out of `one-execution-path` into Initiative #7 in [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) on 2026-12-27. Open question: whether equity/BPR sizing & multi-sleeve allocation (`risk_target.rs`, `portfolio_allocator.rs`) belong inside the backtest engine vs. as one shared offline Parquet replay ledger/report.
