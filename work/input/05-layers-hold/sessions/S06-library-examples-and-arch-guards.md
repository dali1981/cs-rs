# S06: Runnable library examples and architecture guards

- **Implements Spec:** [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md) (R6, R7)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-layers-hold.md`](../audits/AUDIT-layers-hold.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `PRG-14`
- **Depends on:** S05
- **Status:** Planned

## Scope

1. Add three runnable, self-contained library examples (no external data required):
   - Price a structure (`cs-pricing` / `cs-domain`)
   - Run a demo backtest via the `cs-app` facade
   - Run a demo matrix → evaluate flow via `cs-app` + `cs-app::artifacts`
2. Wire example compilation (and demo-example execution where fast/hermetic) into `scripts/check.sh`.
3. Run the final `R1`–`R7` compliance audit across S01–S06 and record results in [`../STATUS.md`](../STATUS.md).

## Red-Phase First

- Add the example compilation check to `scripts/check.sh` before wiring the examples so missing/broken examples fail the gate.

## Acceptance

- `CARGO_LOCKED=1 CHECK_BASE=<branch-base> bash scripts/check.sh full` exits `0`.
- All 3 examples compile and run cleanly without external data directories.
- `fixtures/demo_golden.txt` SHA-256 and `configs/reference.toml` baseline match [`../STATUS.md`](../STATUS.md).
