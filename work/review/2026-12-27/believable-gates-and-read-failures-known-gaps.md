# Known gaps: believable-gates and read-failures-stay-loud

**State:** Open. Bullets 1–4 (`check.sh guard`, CI push base, demo `EARNINGS_DATA_DIR`, `.gitignore`) are done in [session S01](../../archived/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/sessions/S01-plan.md), apart from [the live online CI run](../2026-12-30/online-ci-run-not-yet-recorded.md); bullet 7 (converted notebooks comparison) is dropped (notebooks rewritten/archived in `nothing-stale` S05). Left: fail-loud revert tests and `earnings-rs` unreadable folder.

Both initiatives were validated by the owner on 2026-12-27. Only the unreadable options folder
was ordered repaired (`finq-rs` `1c126aa`). The independent review also reported the items below;
they were **not** repaired and are not scheduled.

- `check.sh guard` says OK when a warning-baseline entry is deleted or a crate-wide `#![allow(warnings)]` is added (reproduced).
- CI on push compares only the last commit (reproduced locally; live CI never run).
- The demo reads `EARNINGS_DATA_DIR` from the environment (reproduced).
- `.gitignore` rules `data/` and `results/` also match source folders (reproduced).
- Some fail-loud arms have no test that catches a revert (reviewer finding).
- `earnings-rs` also reports an unreadable folder as no data (reviewer finding).
- Converted notebooks were not compared for content.
