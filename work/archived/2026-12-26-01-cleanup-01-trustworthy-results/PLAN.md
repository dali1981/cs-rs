# Plan: trustworthy results

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../specs/SPEC-trustworthy-results.md)

## On approval

1. Move this folder to `work/active/`; update `work/README.md` and links.
2. Branch `fix/trustworthy-results` from the merged `main`, or from tag `vendor-boundary-2026-12-27` if not yet merged.

## Order

S01 to S06. They are largely independent, so any can be dropped or moved.

## Every session

- Reproduce each finding in a failing test before fixing it. If it does not reproduce, record that and close it.
- One commit per fix. Record how it changes backtest results on the reference run.
- `scripts/check.sh task` passes; `full` before handover.
- No new `#[ignore]`, `#[allow]`, stubs or raised baselines.
- A change to `fixtures/demo_golden.txt` is explained in the same commit.
