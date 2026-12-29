# Plan: vendor boundary

- **Implements Spec:** [`SPEC-vendor-boundary.md`](../../specs/SPEC-vendor-boundary.md)

## On approval

1. Move this folder to `work/active/` and update `work/README.md` and the links.
2. Create branch `refactor/vendor-boundary` in this worktree from `3486ffb`.
3. Commit the spec and initiative with `git add -f` (`.gitignore` excludes `*.md`).

## Order

```mermaid
flowchart LR
  S01["S01 CallPut"] --> S02["S02 gate"]
  S02 --> S04["S04 adapter on finq-sdk"]
  S03["S03 finq-rs gaps"] --> S04
  S04 --> S05["S05 adapter crates"]
```

## For every cs-rs session

- Write the tests first where behaviour is being pinned. Tests are committed.
- `CHECK_BASE=3486ffb scripts/check.sh task` passes. `full` passes before the branch is handed over.
- No new `#[ignore]`, `#[allow]` or stubs; no raised baselines (`CONSTRAINTS.md`).
- `fixtures/demo_golden.txt` does not change.
- `docs/` is updated only in the commit that lands the behaviour.
- One commit per session. No push or PR unless asked.

## Risks

| Risk | Control |
|---|---|
| Type swap changes serialized output | Both types serialize and display as `call` / `put`; a test pins it |
| SDK hides read errors (worse APP-08) | S03 lands before S04 |
| As-of behaviour drifts in the adapter | Existing parity and as-of tests stay unchanged in S04 |
| CI cannot catch regressions (LAY-05) | Gates run locally; fixing CI is not part of this initiative |
