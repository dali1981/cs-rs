# Triage Review: Hardening, Surgical Bug Fixes, and Dead-Code Cleanup

- **Date:** 2026-12-29
- **Origin:** `/session-execution triage` across `work/review/2026-12-26/01-cleanup/REVIEW-POINTS.md` and loose notes in `work/review/2026-12-27..29/`
- **Sequencing:** Targeted as a small, high-leverage pass **before** Initiative 7 ([sizing-and-allocation-architecture](../../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/README.md)) and Initiative 8 ([python-research-backtest-api.md](../python-research-backtest-api.md)).

Every item below was verified against the live codebase on 2026-12-29.

---

## 1. Silent Bugs & Result Semantics

### `TRG-01`: `RegTOptionEngine::iron_butterfly_margin` double-scales `qty > 1`
- **Where noted:** [regt-iron-butterfly-multi-contract-qty.md](../../2026-12-27/regt-iron-butterfly-multi-contract-qty.md)
- **Evidence:** `cs-domain/src/accounting/bpr/mod.rs:394-413` folds `acc + (Decimal::from(leg.qty) * leg.mark_premium.value())` (line 404) instead of `leg.qty.signum()`, then multiplies `per_contract.value() * qty` (line 413). Other spread margin methods use `leg.qty.signum()` (lines 515, 570, 637, 741). For `|qty| > 1`, `net_credit` is over-subtracted against `wing_width`, silently understating Reg-T margin.

### `TRG-02`: `build_bpr_contexts` silently substitutes entry spot when exit spot fails `Decimal::try_from`
- **Where noted:** [bpr-exit-spot-falls-back-to-entry-spot.md](../bpr-exit-spot-falls-back-to-entry-spot.md)
- **Evidence:** `cs-backtest/src/engine/runner/mod.rs:69-70` computes `let exit_spot = Decimal::try_from(sim.exit_spot).unwrap_or(fallback_spot);` where `fallback_spot = contexts[0].spot` (entry spot), silently reusing entry spot instead of failing or recording BPR degradation.

### `TRG-03`: `BacktestResult::total_pnl()` / `avg_pnl()` sum option-leg P&L only while `win_rate()` uses hedge-included P&L
- **Where noted:** [s05-python-and-serde-observations.md](../s05-python-and-serde-observations.md) (#2)
- **Evidence:** `cs-backtest/src/engine/backtest_use_case/results.rs:102-127, 140-145`. `win_rate()` counts `r.net_total_pnl() > Decimal::ZERO` (hedge-included), while `total_pnl()` and `avg_pnl()` sum `r.pnl()` (option-leg only; `total_pnl_with_hedge()` is separate). Needs explicit alignment before Initiative 8 exposes hedging in Python.

---

## 2. Quality Gates, CI, and Test Isolation

### `TRG-04`: Online CI check (`LAY-05`) has no recorded live run and compares only `HEAD~1` on push
- **Where noted:** [REVIEW-POINTS.md](../../2026-12-26/01-cleanup/REVIEW-POINTS.md) (`LAY-05`), [believable-gates-and-read-failures-known-gaps.md](../../2026-12-27/believable-gates-and-read-failures-known-gaps.md) (bullet 2)
- **Evidence:** `.github/workflows/architecture-fitness.yml:55-63` falls back to `git rev-parse --verify HEAD~1` on push (missing earlier commits in multi-commit pushes). Live CI run and `SIBLING_REPOS_TOKEN` remain unrecorded in `work/archived/2026-12-26-01-cleanup-02-believable-gates/STATUS.md:40-48`.

### `TRG-05`: `scripts/check.sh guard` misses deleted warning-baseline entries and crate-wide `#![allow(warnings)]`
- **Where noted:** [believable-gates-and-read-failures-known-gaps.md](../../2026-12-27/believable-gates-and-read-failures-known-gaps.md) (bullet 1)
- **Evidence:** `scripts/check.sh:271-278` iterates only over `cur_crates` and ignores keys deleted from `scripts/warning_baseline.json`. `scripts/check.sh:226` checks `#\[allow\(` (outer attributes) and misses inner crate-wide `#![allow(`.

### `TRG-06`: Demo mode reads `EARNINGS_DATA_DIR` from env; `read_failures_stay_loud` test reads user's `system.toml`
- **Where noted:** [believable-gates-and-read-failures-known-gaps.md](../../2026-12-27/believable-gates-and-read-failures-known-gaps.md) (bullet 3), [campaign-read-failure-followups.md](../../2026-12-27/campaign-read-failure-followups.md) (#2)
- **Evidence:** `cs-cli/src/args/common_run.rs:33` binds `env = "EARNINGS_DATA_DIR"`, causing `cs-cli/src/config/builder.rs:180-185` to bypass `EarningsSourceConfig::Demo` when `EARNINGS_DATA_DIR` is set. `cs-cli/tests/read_failures_stay_loud.rs:67,99,131,151,191` does not isolate `HOME`/`XDG_CONFIG_HOME` or pass `--no-system-config`.

### `TRG-07`: `.gitignore` rules `data/` and `results/` are unanchored and match nested source folders
- **Where noted:** [believable-gates-and-read-failures-known-gaps.md](../../2026-12-27/believable-gates-and-read-failures-known-gaps.md) (bullet 4)
- **Evidence:** `.gitignore:37-38` lists `results/` and `data/` without leading `/` anchors.

### `TRG-08`: 27 pre-existing production `.unwrap()` calls remain (`PROD_MAX=27`)
- **Where noted:** [s02-remaining-prod-unwraps.md](../../2026-12-28/s02-remaining-prod-unwraps.md)
- **Evidence:** `scripts/check_arch.sh:267` (`PROD_MAX=27`) and `CONSTRAINTS.md:24`. Audit remaining production `.unwrap()` sites, replace input-reachable ones with typed errors, and lower `PROD_MAX` in lockstep.

### `TRG-09`: Machine-enforced `clean-design` checks (first four)
- **Where noted:** [clean-design-enforcement.md](../clean-design-enforcement.md)
- **Evidence:** None of the four suggested checks are implemented in `scripts/check_arch.sh` or `scripts/check.sh`: (1) falling caps for `unwrap_or(0.0)` and `Result<_, String>` across production code, (2) no `env::var` / `home_dir` outside `cs-app` and `cs-cli`, (3) `cargo machete` in `full`, (4) maths check across all of `cs-cli/src` and `cs-python/src`.

---

## 3. Dead / Redundant Code & CLI Polish

### `TRG-10`: Unused `simulate_with_hedging` and test-only `execute_priced_trade`
- **Where noted:** [s04-unused-simulate-with-hedging-and-test-only-execute-priced-trade.md](../s04-unused-simulate-with-hedging-and-test-only-execute-priced-trade.md)
- **Evidence:** `cs-position/src/hedging/engine.rs:285` (`simulate_with_hedging`, 0 callers); `cs-backtest/src/engine/runner/mod.rs:228` (`execute_priced_trade`, called only from `lifecycle_tests.rs:280` and `read_failures_stay_loud.rs:357,431,730,762`).

### `TRG-11`: Unused `BacktestResult` accounting helper methods
- **Where noted:** [s06-accounting-and-result-followups.md](../../2026-12-27/s06-accounting-and-result-followups.md) (#3)
- **Evidence:** `cs-backtest/src/engine/backtest_use_case/results.rs:264,301,315,393` (`capital_weighted_return`, `total_capital_deployed`, `return_on_capital`, `return_basis_coverage`) have zero callers in the workspace.

### `TRG-12`: Duplicate discarded `compute_atm_ivs` call in `GenerateIvTimeSeriesUseCase`
- **Where noted:** [data-adapter-and-study-followups.md](../../2026-12-27/data-adapter-and-study-followups.md) (#2)
- **Evidence:** `cs-studies/src/atm_iv_use_case.rs:194-201` runs `let _results = self.atm_computer.compute_atm_ivs(...)` and discards the output before `compute_rolling_ivs` / `compute_constant_maturity_ivs` compute it again at lines 268 and 354.

### `TRG-13`: `cs --help` still describes the CLI as `"Calendar Spread Backtest CLI"`
- **Where noted:** [cli-help-still-says-calendar-spread.md](../cli-help-still-says-calendar-spread.md)
- **Evidence:** `cs-cli/src/cli.rs:11,14` still reads `"Calendar Spread Backtest CLI"`.
