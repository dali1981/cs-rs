# Known gaps: believable-gates and read-failures-stay-loud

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
