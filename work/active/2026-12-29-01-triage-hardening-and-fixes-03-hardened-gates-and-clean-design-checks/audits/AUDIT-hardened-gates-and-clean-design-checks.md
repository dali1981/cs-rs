# AUDIT: hardened gates and clean-design checks

- **Date:** 2026-12-30 (verified at `origin/main` = `e28b438`, after PR #25)
- **Initiative:** [`README.md`](../README.md)
- **Source findings:** [`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md) (`TRG-04`–`TRG-09`)

---

## `TRG-04` — CI push range compares only `HEAD~1`

- **Status:** Done in [`S01`](../sessions/S01-plan.md). The lines below describe the code before the change.
- [`.github/workflows/architecture-fitness.yml:51-63`](../../../../.github/workflows/architecture-fitness.yml#L51-L63): sets `CHECK_BASE="${PR_BASE_SHA}"` on PRs, else falls back to `HEAD~1` on push, missing earlier commits in multi-commit pushes.
- Live online CI run with `SIBLING_REPOS_TOKEN` remains unrecorded (owner-triggered once pushed).

## `TRG-05` — `scripts/check.sh guard` blind spots

- **Status:** Done in [`S01`](../sessions/S01-plan.md). The lines below describe the code before the change.
- [`scripts/check.sh:226`](../../../../scripts/check.sh#L226): `pattern='#\[ignore|#\[allow\(|todo!\(|unimplemented!\('` checks only outer `#[allow(` attributes and misses crate-wide inner `#![allow(`.
- [`scripts/check.sh:271-278`](../../../../scripts/check.sh#L271-L278): loops over `cur_crates.items()` only, ignoring keys deleted from `scripts/warning_baseline.json`.

## `TRG-06` — Demo mode `EARNINGS_DATA_DIR` leak & `read_failures_stay_loud` host config leak

- **Status:** Done in [`S01`](../sessions/S01-plan.md). The lines below describe the code before the change.
- [`cs-cli/src/args/common_run.rs:33`](../../../../cs-cli/src/args/common_run.rs#L33): `#[arg(long, env = "EARNINGS_DATA_DIR", conflicts_with = "earnings_file")]` populates `args.earnings_dir` from the environment.
- [`cs-cli/src/config/builder.rs:180-185`](../../../../cs-cli/src/config/builder.rs#L180-L185): `matches!(data_source, DataSourceConfig::Demo) && args.earnings_dir.is_none()` falls through to provider mode whenever `EARNINGS_DATA_DIR` is set in env.
- [`cs-cli/tests/read_failures_stay_loud.rs`](../../../../cs-cli/tests/read_failures_stay_loud.rs#L65-L195): CLI test invocations do not pass `--no-system-config` or isolate `HOME`/`XDG_CONFIG_HOME`, so they read the host user's `system.toml`.

## `TRG-07` — Unanchored `.gitignore` rules

- **Status:** Done in [`S01`](../sessions/S01-plan.md). The lines below describe the code before the change.
- [`.gitignore:37-38`](../../../../.gitignore#L37-L38): `results/` and `data/` lack leading `/` anchors and match nested directories anywhere in the tree.

## `TRG-08` — 27 pre-existing production `.unwrap()` calls (`PROD_MAX=27`)

Measured with `prod_code_check` from [`scripts/check_arch.sh:267`](../../../../scripts/check_arch.sh#L267) (matches [`CONSTRAINTS.md:24`](../../../../CONSTRAINTS.md#L24)):

- **Input-reachable / non-constant (6 sites):**
  - `cs-domain/src/datetime.rs:233` (`NaiveTime::from_hms_opt(self.hour, self.minute, 0).unwrap()`)
  - `cs-domain/src/value_objects/timing.rs:72,76` (`NaiveTime::from_hms_opt(self.entry_hour/exit_hour, ...).unwrap()`)
  - `cs-domain/src/value_objects/fill.rs:145` (`positive[2..].iter().max_by_key(...).unwrap()`)
  - `cs-studies/src/minute_aligned_iv_use_case.rs:677-678` (`observations.iter().map(|o| o.date).min()/max().unwrap()`)
- **Test-only module counted as production (6 sites):**
  - `cs-domain/src/entities/test_fixtures.rs:36,38,39,41,44,112` (declared `pub(crate) mod test_fixtures;` in `cs-domain/src/entities.rs:42`; not matched by `prod_code_check`'s test-file filter).
- **Constant literals (15 sites):**
  - `cs-analytics/src/black_scholes.rs:96,208,242` (`Normal::new(0.0, 1.0).unwrap()`)
  - `cs-backtest/src/config/mod.rs:313-314` (`NaiveDate::from_ymd_opt(2020, 1, 1 / 12, 31).unwrap()`)
  - `cs-cli/src/config/app.rs:660-661` (`NaiveDate::from_ymd_opt(2020, 1, 1 / 12, 31).unwrap()`)
  - `cs-domain/src/datetime.rs:62` (`NaiveDate::from_ymd_opt(1970, 1, 1).unwrap()`)
  - `cs-domain/src/trading_period/spec.rs:93,94,103,104,113,114` (`NaiveTime::from_hms_opt(9, 35 / 15, 55, 0).unwrap()`)
  - `cs-pricing/src/condition_pricer.rs:72` (`NaiveTime::from_hms_opt(9, 30, 0).unwrap()`)

**S02 status:** Done. All 27 sites are gone and `PROD_MAX` is 0.

## `TRG-09` — First four machine-enforced `clean-design` checks

- **Status:** Done in [`S03`](../sessions/S03-plan.md). The lines below describe the code before the change.

Live baselines measured at `e28b438` using `prod_code_check` semantics:

1. **Falling caps (R6):**
   - Production `unwrap_or(0.0)`: **6** sites (`cs-backtest/src/investment/portfolio_allocator.rs:797,1270,1291,1316`, `cs-backtest/src/investment/risk_target.rs:358`, `cs-domain/src/hedging/metrics.rs:94`).
   - Production `Result<_, String>`: **73** sites across `cs-backtest`, `cs-cli`, `cs-domain`, `cs-position`, and `cs-strategy`.
2. **No `env::var` / `home_dir` outside `cs-app` and `cs-cli` (R4):**
   - **1** production hit: `cs-data/src/demo_repos.rs:27` (`demo_fixtures_dir()` reading `DEMO_FIXTURES_DIR`), re-exported via `cs-app/src/lib.rs:15` and called from `cs-data/src/demo_repos.rs:43,202,287`, `cs-cli/src/commands/backtest.rs:76`, and `cs-cli/src/config/validation.rs:311,323`.
   - `cs-python/src` has **0** `env::var` or `home_dir` calls. Hits in `cs-data/src/earnings_repo.rs:142`, `cs-data-finq/src/finq_equity_repo.rs:118,132`, and `cs-data-finq/src/finq_options_repo.rs:302,316` are inside `#[cfg(test)]`.
3. **`cargo machete` in `full` and CI (R11):**
   - **2** unused dependencies reported today: `proc-macro2` in `tools/api-purity/Cargo.toml` and `async-trait` in `cs-studies/Cargo.toml`.
4. **Maths-in-entrypoint check across `cs-cli/src` and `cs-python/src` (R3):**
   - `cs-python/src/backtest.rs` already delegates `win_rate`, `total_pnl`, and `avg_pnl` to `result.summary()` (lines 331–334).
   - [`scripts/check_arch.sh:308`](../../../../scripts/check_arch.sh#L308) currently scopes the `per_trade_sharpe|sample_std` check to `cs-cli/src/output/` only; needs extending across all of `cs-cli/src` and `cs-python/src` without false-positiving on DTO field names (`pub per_trade_sharpe`, `s.per_trade_sharpe`).
