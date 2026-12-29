# Status: Axes & Strategy Abstraction Refactor

- **Current Lifecycle Folder:** `work/archived/2026-11-28-01-axes-and-strategy-refactor/`
- **Base Commit:** `3c7ac21` (`refactor/cs-backtest`, post-P5)
- **Normative Spec:** [`SPEC-axes-and-strategy-abstraction.md`](../../specs/SPEC-axes-and-strategy-abstraction.md)
- **Last Updated:** 2026-11-28

## Phase & Session Tracker

| Phase | Session | Title | State | Verification Gate |
|---|---|---|---|---|
| P6 | [S01](sessions/S01-purge-helpers-dead-code-and-polars.md) | Purge `*helpers*`, dead code, unused `polars`, & leaky re-exports | `done` | `scripts/check.sh task` + `check_dependencies.py` + `demo_smoke` |
| P7 | [S02](sessions/S02-extract-pure-strategy-axis.md) | Extract pure `cs-strategy` axis & reconcile `cs-domain::strategy` | `done` | `scripts/check.sh task` + `check_dependencies.py` + `demo_smoke` |
| P8 | [S03](sessions/S03-separate-position-mechanics-hedging-and-pnl.md) | Separate `cs-position` (hedging, PnL settlement, costs, BPR, attribution) | `done` | `scripts/check.sh task` + `check_dependencies.py` + `demo_smoke` |
| P9 | [S04](sessions/S04-shrink-backtest-to-pure-runner-and-unify-campaign.md) | Shrink `cs-backtest` to pure runner & unify `campaign/` path | `done` | `scripts/check.sh full` + `demo_smoke` + `experimental-cli` |
| P10 | [S05](sessions/S05-enforce-library-vs-program-boundaries-and-docs.md) | Lock Library vs. Program boundaries, `cs-studies` I/O, AST/arch gates & docs | `pending` | `scripts/check.sh full` + `check_arch.sh` + `check_public_api.sh` |

## Quality Bar (Must Hold After Every Session)

- [ ] `scripts/check.sh fast` (workspace build including `cs-python` on Python 3.13 + `cargo fmt --check`)
- [ ] `scripts/check.sh task` (tests + `cs-cli --features experimental-cli` + `demo_smoke`)
- [ ] `fixtures/demo_golden.txt` unchanged (`Total P&L $-99.00`, `Mean Return (simple) -6.45%`)
- [ ] `python3 scripts/check_dependencies.py` — 0 violations
- [ ] `bash scripts/check_public_api.sh` — 0 violations
- [ ] `python3 scripts/check_warning_budget.py` — 0 warnings
- [ ] `bash scripts/check_arch.sh` — 0 violations
