# Constraints

The quality bar for this repository. Agents read this file and do not weaken it to make a
change pass: no lowered numbers, no new suppressions, no skipped or deleted tests, no stubs.
To change a number, change it here, in the same commit, with the reason.

Decisions (why the code is shaped the way it is) live in `docs/adr/`. This file holds the bar;
the ADRs hold the choices. There is no `CLAUDE.md` in this repo by design.

Measured 2026-10-17 at `92ad9e4` on branch `refactor/design`. Checks run through
`scripts/check.sh fast|task|full|guard`. A failed check warns while editing and blocks at task end:
a task is not done while `scripts/check.sh task` fails.

## Floor (always, every task)

| Rule | Command | Why |
|------|---------|-----|
| The workspace builds, including `cs-python` | `scripts/check.sh fast` (sets `PYO3_PYTHON` to Python 3.13; PyO3 0.22 rejects 3.14) | A broken build hides every other result |
| The set of failing tests does not grow | `cargo test -p <changed crate> --no-fail-fast` (task), `cargo test --workspace --no-fail-fast` (full) | 12 tests fail locally today; task T0.1 records the exact list in `tasks/baseline.md`. A new red test is a regression, an old one is debt |
| No new `#[ignore]`, `#[allow(..)]`, `todo!()`, `unimplemented!()`; no raised warning baseline | `scripts/check.sh guard` | These are how a bar gets lowered quietly. Skipped or deleted tests are checked by reading the diff at review |
| No `target/` or `results/` committed | `git ls-files target results` prints nothing | Build output and run output are not source |

## Enforced numbers

| Metric | Limit | Command | Why |
|--------|-------|---------|-----|
| Dependency direction violations | 0 (9 of 9 rules pass today) | `python3 scripts/check_dependencies.py` | `cs-domain` must not reach up the stack (ADR-0001) |
| Public API purity violations in `cs-domain` | 0 (81 files clean today) | `bash scripts/check_public_api.sh` | No infrastructure types in domain signatures (ADR-0001, ADR-0004) |
| Compiler warnings per crate | at most `scripts/warning_baseline.json` (allowed: analytics 0, domain 3, backtest 0, cli 0, python 0; actual today: all 0) | `python3 scripts/check_warning_budget.py` | A budget that only goes down. The `cs-domain` allowance can drop from 3 to 0 now with `check_warning_budget.py --update` |
| Vocabulary and `clap` outside `cs-cli` | 0 | `bash scripts/check_arch.sh` | CLI types are DTOs (ADR-0003); retired names stay retired |

## Measured only (recorded, must not get worse)

| Metric | Today | Command | Note |
|--------|-------|---------|------|
| Files failing `cargo fmt --check` | 30 | `cargo fmt --all -- --check 2>&1 \| grep -c '^Diff in'` | Becomes a floor rule after task T0.3 formats the tree in one commit |
| Clippy errors in `cs-domain` | 45 (review item 3.8) | `cargo clippy -p cs-domain` | Task F10 removes them; then it becomes a floor rule |
| Failing tests | 12 (list pending T0.1) | see floor | Ratchet down only |
| Source lines | recorded by T0.1 | `git ls-files '*.rs' \| xargs wc -l` | The lean phase should remove about 1,700 |

## Fixed-backtest regression (pending its tool)

The demo backtest is the fixed backtest: `scripts/demo_command.sh`, deterministic, no market data.
Today (run twice, output diffed apart from log timestamps):
`Sessions Processed 1`, `Trades Entered 1`, `Total P&L $-104.00`, `Mean Return -6.75%`, exit code 0.

It is not enforced yet, because on a clean checkout it does not run:
1. `configs/demo.toml` and the fixtures (`fixtures/nvda_options.parquet`, `nvda_equity.parquet`,
   `earnings.csv`) are untracked. `.gitignore` excludes `*.toml` and `*.parquet`; the files exist
   only in `~/cs-rs`. The CI `demo-smoke` job cannot find them.
2. The `~/cs-rs` `demo.toml` is rejected on this branch (`vol_model = svi does nothing with ATM
   selection`).
3. The fixture's earnings time `AfterMarketClose` is not in the parser's alias list (review item
   0.1) and is treated as Unknown.

Task G4 fixes these and adds the golden-file check. After that the rule is: the demo output equals
the golden file, and a change that moves it says so and updates the golden file in the same commit.
Known upcoming moves: C2 (one trade prints `n/a`, not 0.00, for Std Dev and Sharpe), B7, C3, C4.

## Exceptions

| Constraint | Exception | Owner | Expires | Reason |
|------------|-----------|-------|---------|--------|
| Failing tests do not grow | 12 tests already fail locally | Mo | 2026-11-30 | Sibling path dependencies are not visible to CI and some tests need local data; T0.1 lists them and the lean phase fixes or removes them |
| Format check | 30 files not formatted | Mo | 2026-11-30 | One formatting commit (T0.3) before more feature work |

## Time budget

`scripts/check.sh fast`: seconds. `scripts/check.sh task`: under 2 minutes on the changed crates
(to be timed in T0.1; if a crate's tests exceed it, `task` runs unit tests only and `full` runs the rest).
Everything else runs in CI or at review.

## Not enforced, on purpose

Coverage, mutation score, secrets scanning, dependency audit, accessibility and web performance.
This is an offline research tool with no running URL and no network service, and none of these has a
tool installed here. A number without a tool is only an aspiration. Revisit coverage once T0.1
gives a stable test baseline.
