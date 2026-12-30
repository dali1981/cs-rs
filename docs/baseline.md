# Baseline (T0.1), 2026-10-17, branch `refactor/design` at `52f35b9`

Command: `PYO3_PYTHON=/opt/homebrew/bin/python3.13 cargo test --workspace --no-fail-fast`
Wall time: 39 s with a warm build cache.

| Result | Count |
|--------|-------|
| Passed | 652 |
| Failed | 0 |
| Ignored | 19 (8 in `cs-domain` unit tests, 5 and 6 in two `cs-domain` integration targets) |

Per target: cs-analytics 138; cs-backtest 117 + 6 + 1 + 3 (+ `test_crbg_execution` 0); cs-cli 57 (lib) + 57 (bin) + 1 + 5;
cs-domain 256 + 9 + 2 (+ ignored-only targets).

Other measured values:

| Metric | Value | Command |
|--------|-------|---------|
| Rust source lines (tracked `*.rs`) | 61,935 | `git ls-files '*.rs' \| xargs cat \| wc -l` |
| Files failing `cargo fmt --check` | 30 | `cargo fmt --all -- --check 2>&1 \| grep -c '^Diff in'` |
| Warnings per crate | 0 in all five | `python3 scripts/check_warning_budget.py` (Python 3.13) |

Correction: earlier notes said 12 tests fail locally. That was the `~/cs-rs` checkout, whose sibling path
dependencies and local data differ. In this worktree nothing fails, so the floor is "no failing test"
and the number of ignored tests may not grow.
