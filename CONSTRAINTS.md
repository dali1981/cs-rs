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
| No failing test, and no more ignored tests than the baseline (19) | `cargo test -p <changed crate> --no-fail-fast` (task), `cargo test --workspace --no-fail-fast` (full) | Measured 2026-10-17 (`tasks/baseline.md`): 652 pass, 0 fail, 19 ignored. An ignored test is a test nobody runs |
| The experimental campaign tests pass when `cs-cli` changes | `cargo test -p cs-cli --features experimental-cli --lib --bin cs` (in `task` and `full`; 77 pass today, all in the lib: the `cs` bin now uses the lib instead of compiling its modules a second time) | The campaign command is behind a feature, so the default run never compiles it. Its two debug bins (`debug_idxx` and one more) do not build and are excluded |
| Formatting is clean | `cargo fmt -p cs-analytics -p cs-domain -p cs-backtest -p cs-cli -p cs-python -- --check` (in `fast`; `--all` fails on the sibling `ib-data` path dependency) | One style, so diffs show only changes. Formatted in one commit, 2026-10-17 |
| No new `#[ignore]`, `#[allow(..)]`, `todo!()`, `unimplemented!()`; no raised warning baseline | `scripts/check.sh guard` | These are how a bar gets lowered quietly. Skipped or deleted tests are checked by reading the diff at review |
| `cs-domain` has no clippy warning (lib target) | `cargo clippy -p cs-domain -- -D warnings` (in `task` when `cs-domain` changes) | Brought from 45 to 0 in task F10, 2026-10-17; the test targets still carry 10 |
| No `target/` or `results/` committed | `git ls-files target results` prints nothing | Build output and run output are not source |

## Enforced numbers

| Metric | Limit | Command | Why |
|--------|-------|---------|-----|
| Dependency direction violations | 0 (9 of 9 rules pass today) | `python3 scripts/check_dependencies.py` | `cs-domain` must not reach up the stack (ADR-0001) |
| Public API purity violations in `cs-domain` | 0 (81 files clean today) | `bash scripts/check_public_api.sh` | No infrastructure types in domain signatures (ADR-0001, ADR-0004) |
| Compiler warnings per crate | at most `scripts/warning_baseline.json` (allowed and actual today: 0 in all five crates) | `python3 scripts/check_warning_budget.py` | A budget that only goes down. |
| Vocabulary and `clap` outside `cs-cli` | 0 | `bash scripts/check_arch.sh` | CLI types are DTOs (ADR-0003); retired names stay retired |

## Measured only (recorded, must not get worse)

| Metric | Today | Command | Note |
|--------|-------|---------|------|
| Source lines | 61,814 (was 61,935 before the lean phase) | `git ls-files '*.rs' \| xargs cat \| wc -l` | The lean phase deleted about 1,900 lines of dead code and added about 1,800 of tests and docs, so the net is small. Hold it; do not let it grow without tests |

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
| (none) | | | | |

## Time budget

`scripts/check.sh fast`: seconds. `scripts/check.sh task`: under 2 minutes on the changed crates
(the whole workspace's tests take 39 s with a warm build, measured in T0.1; if that grows past the budget, `task` runs unit tests only and `full` runs the rest).
Everything else runs in CI or at review.

## Not enforced, on purpose

Coverage, mutation score, secrets scanning, dependency audit, accessibility and web performance.
This is an offline research tool with no running URL and no network service, and none of these has a
tool installed here. A number without a tool is only an aspiration. Coverage can be revisited now that the
test baseline is stable (652 pass, 0 fail).
