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
| No failing test, and no more ignored tests than the baseline (15) | `cargo test -p <changed crate> --no-fail-fast` (task), `cargo test --workspace --no-fail-fast` (full) | Measured 2026-12-27 at `bc2075f`: 39 suites, 882 pass, 0 fail, 15 ignored (8 unit `#[ignore]` + 7 doc-test `ignore`). Lowered from 19 (`docs/baseline.md`, 2026-10-17). An ignored test is a test nobody runs |
| The experimental CLI tests pass (unconditional in `full`, when `cs-cli` changes in `task`) | `cargo test -p cs-cli --features experimental-cli` | Non-canonical commands (`atm-iv`, `pricing-study`) are behind `experimental-cli`, so the default run never compiles them. All targets compile after removing the 6 dead/ad hoc binaries from `cs-cli/src/bin/` (`PRG-06`) |
| The three library examples compile and run (in `full`, and in `task` when `cs-pricing` or `cs-app` changes) | `library_examples` in `scripts/check.sh` | A documented example that no longer runs is worse than none. All three are hermetic: in-memory data or the demo fixtures, no vendor crate (`cs-app` ones run with `--no-default-features`) |
| Formatting is clean | `cargo fmt --all -- --check` (in `fast` and `full`) | One style, so diffs show only changes. Works with `--all` now that sibling repos are pinned git dependencies rather than local path deps |
| No new `#[ignore]`, `#[allow(..)]`, `#![allow(..)]`, `todo!()`, `unimplemented!()`; no raised or deleted warning baseline entry | `scripts/check.sh guard` | These are how a bar gets lowered quietly. Skipped or deleted tests are checked by reading the diff at review |
| No `.unwrap()` in production code: 0 lines | `bash scripts/check_arch.sh` (section 3; test code is not counted) | A panic, or a substituted value, is not error handling: return a typed error. The ceiling went from 27 to 0 on 2026-12-30 (S02); `test_fixtures.rs` is skipped as test code and a guard keeps it `#[cfg(test)]` |
| `cs-domain` has no clippy warning (lib target) | `cargo clippy -p cs-domain -- -D warnings` (in `full`, and in `task` when `cs-domain` changes) | Brought from 45 to 0 in task F10, 2026-10-17; the test targets still carry 10 |
| No `.ipynb` files committed | `bash scripts/check_arch.sh` (section 5) | Notebooks are stored as `# %%` percent-format Python scripts under `notebooks/` (no embedded binary outputs) |
| No `target/` or `results/` committed | `git ls-files target results` prints nothing | Build output and run output are not source |

## Enforced numbers

| Metric | Limit | Command | Why |
|--------|-------|---------|-----|
| Dependency direction and external ban violations | 0 (15-crate internal allow-list, direct + transitive, zero `SKIP`; `clap` only in `cs-cli`; `polars` forbidden in pure/adapter/FFI crates and normal/build deps of `cs-app`) | `python3 scripts/check_dependencies.py` | `cs-domain` and library axes must not reach up the stack (ADR-0001, ADR-0012, ADR-0013) |
| Direct vendor dependencies outside owner adapter crate / non-SDK `finq-*` / vendor adapters outside `cs-app` | 0 (`finq-sdk` only in `cs-data-finq`, `ib-data-collector` only in `cs-data-ib`, `earnings-rs` only in `cs-data-earnings`; `cs-data-finq`/`cs-data-ib`/`cs-data-earnings` only in `cs-app`) | `python3 scripts/check_dependencies.py` (tested by `python3 scripts/test_check_dependencies.py`) | Vendor libraries stay isolated per adapter crate (R1, R4), `finq` is reached only via `finq-sdk` (R2), and shared wiring lives solely in `cs-app`; includes normal, dev, build, and optional deps (ADR-0013) |
| Public API purity violations in `cs-domain` | 0 | `bash scripts/check_public_api.sh` | No infrastructure types in domain signatures (ADR-0001, ADR-0004) |
| Compiler warnings per crate | at most `scripts/warning_baseline.json` (allowed and actual today: 0 in all 15 crates) | `python3 scripts/check_warning_budget.py` | A budget that only goes down. |
| Vocabulary and `clap` outside `cs-cli` | 0 | `bash scripts/check_arch.sh` | CLI types are DTOs (ADR-0003); retired names stay retired |
| Production lines with `unwrap_or(0.0)` | at most 6 (measured 2026-12-30, after S02) | `bash scripts/check_arch.sh` | Missing data is never zero (R6). The cap only goes down |
| Production lines with `Result<_, String>` | at most 72 (measured 2026-12-30, after S02) | `bash scripts/check_arch.sh` | Errors are typed (R6). The cap only goes down |
| `env::var` / `home_dir` reads in production code outside `cs-app` and `cs-cli` | 0 | `bash scripts/check_arch.sh` | Only the composition roots read the environment (R4) |
| Inline statistical or financial maths in `cs-cli` and `cs-python` (pattern match: `.sqrt()`, `.powi/f(`, `/ x.len() as f64`, named helpers) | 0 | `bash scripts/check_arch.sh` | Entry points parse, call and print (R3) |
| Unused dependencies | 0 (`cargo-machete` 0.9.1; one documented ignore, `proc-macro2` in `tools/api-purity`) | `cargo machete` (in `full`, which fails if the tool is missing) | Nothing without a caller (R11) |

## Measured only (recorded, must not get worse)

| Metric | Today | Command | Note |
|--------|-------|---------|------|
| Source lines | 87,055 (measured 2026-12-29) | `git ls-files '*.rs' \| xargs cat \| wc -l` | All 15 crates, tests included. Hold it; do not let it grow without tests |

## Fixed-backtest regression

The demo backtest is the fixed backtest: `scripts/demo_command.sh` (`--no-default-features`, `--data-source demo --no-system-config`), deterministic, no market data.
Frozen golden (`fixtures/demo_golden.txt`, enforced in `cargo test --workspace`, `scripts/check.sh task`, and `full` via hermetic `demo_smoke`):
`Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return (simple) -6.45%`, `Std Dev n/a`, `Sharpe (per trade) n/a`, exit code 0.

The demo output (`Results:` section) must equal `fixtures/demo_golden.txt`, and any change that moves it must say so and update `fixtures/demo_golden.txt` in the same commit.
Known upcoming moves: (none).
Historical moves (frozen 2026-12-29: record new moves in `work/significant-results/`, not here):
- 2026-12-27 (`fix/trustworthy-results`, S06 — `APP-06` & `DOM-05` / R2): removed constant `Sessions Processed | 1` row (`sessions_processed` deleted from `BacktestResult`, `MatrixBacktestResult`, `RunSummary`, and `PyBacktestResult`), and wired `TradeStatistics` (`Option<Decimal>` `total_capital_deployed`) into `display_capital_weighted`, turning `0/1` `bpr-peak`/`bpr-avg` `total_basis` from `$0.00` to `n/a`. All P&L and return metrics are unchanged (`Total P&L $-99.00`, `Mean Return -6.45%`, `premium`/`capital-required`/`max-loss` `$1536.00`).
- 2026-12-23 (`refactor/signal-structure-decoupling`, Step 3b): unified `BacktestUseCase::execute` onto `ComposedStrategy` + `StructuredTradeResult` and removed legacy `StrategyCatalog` / `cs-strategy/src/strategies/`. Only the `max-loss` row in `Basis Metrics` moved (`n/a | $0.00 | 0/1` → `-6.45% | -6.45% | -6.45% | n/a | n/a | $1536.00 | 1/1`) because `StructuredTradeResult` reports exact piecewise-linear `max_loss` for long straddles (debit paid = `$1536.00`); `Total P&L` (`$-99.00`), `Mean Return` (`-6.45%`), `premium`/`capital-required` (`$1536.00`), `Mean Daily Return` (`-1.1043%`), and `Sample Trades` (`1. NVDA | P&L: $-99.00 (-6.44%)`) are unchanged.

## Reference runs

The runs that show whether a change moved the results. A session compares each one before and after
its own edits. No rounding is allowed on any of them: every printed value that counts must be equal.

| Run | Numbers that count | Time |
|-----|--------------------|------|
| Demo | The whole `Results:` section, as set out under "Fixed-backtest regression" above | 1 s |
| Reference config | The tables from `Results:` down to `Sample Trades` | 2 s |
| Attribution, sticky strike | The tables from `Results:` down to `Sample Trades`, and the attribution totals `jq` prints | 4 s |
| Matrix, all default vehicles | Everything from `Matrix Results:` to the end | 14 s |

```bash
# Demo
bash scripts/demo_command.sh

# Shared by the other three, which use real market data
export NO_COLOR=1
CS="cargo run --locked -q -p cs-cli --bin cs --"
REF="--conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel"

# Reference config
bash -c "$CS backtest $REF"

# Attribution, sticky strike (the totals are saved, not printed, so jq sums them over the trades)
OUT="$(mktemp -d)/attribution.json"
bash -c "$CS backtest $REF --pricing-model sticky-strike --attribution --output $OUT"
jq -S '[.results[].position_attribution | to_entries[] | select(.key | startswith("total_"))]
  | group_by(.key) | map({(.[0].key): (map(.value | tonumber) | add | . * 100 | round / 100)}) | add' "$OUT"

# Matrix, all default vehicles
bash -c "$CS matrix $REF"
```

Times were measured on 2026-12-29 with the binaries already compiled; all four together take about
30 s. The demo uses a release build, whose first compile took over 3 minutes. Two things vary between identical
runs and do not count: the timestamped log lines, and the order of trades in `Sample Trades` and in
saved files. The last three runs also read the user's system config and local data folders, so
compare two runs only on the same machine with the same data.

The full gate for a session is `CARGO_LOCKED=1 CHECK_BASE=<base commit> bash scripts/check.sh full`.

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
test baseline is stable.
