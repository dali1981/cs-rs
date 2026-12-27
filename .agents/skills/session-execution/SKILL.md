---
name: session-execution
description: >-
  Execute initiative sessions (e.g., work/active/<initiative>/sessions/S*.md)
  with strict owner validation gates: read-only discovery and decision-first plan
  approval before editing, red-phase-first uncommitted implementation, owner
  review before committing, provisional dated review notes for out-of-scope
  findings, and gitignore-safe tracking verification on commit. Use whenever the
  user asks to proceed with, implement, or execute a session card.
---

# Session Execution Workflow

Follow a strict four-phase gated loop. Never skip a gate and never assume commit
permission.

## Phase 0 — Read-Only Discovery (No Edits, No Commits)

1. Read the session card (`sessions/S*.md`), its `Implements Spec:` file, and
   the initiative's `README.md` (especially open "To validate" questions),
   `PLAN.md`, `STATUS.md`, and `audits/AUDIT-*.md`.
2. Read the referenced review findings in `work/review/<YYYY-MM-DD>/`, any
   relevant ADRs (`docs/adr/`), and `CONSTRAINTS.md` / `scripts/check.sh`.
3. Trace all affected files, symbols, callers, and tests read-only across the
   workspace before proposing changes.

## Phase 1 — Plan & Decision Gate (Hard Stop)

Present a concise, decision-first plan and **stop** until the user validates:

1. **Open decisions first:** surface any unresolved questions from `README.md`,
   policy/ADR tradeoffs, and adjacent defects found outside session scope.
2. **Finding provenance:** state explicitly where each finding ID comes from
   (review report + crate/layer) when a session spans multiple crates.
3. **Intended changes by logical fix step:** list files, symbols, exact behavior
   changes, and the red-phase test(s) that will fail before each fix.
   - **Never label proposed steps as `Commit 1..N`** before commit approval;
     label by finding ID or step number so commits are never implied or assumed.
4. **Verification plan:** targeted crate tests, quality gates, golden fixtures,
   and reference-run comparison.

Do not edit files or run mutating commands until the user approves.

## Phase 2 — Uncommitted Implementation (Red-Phase First)

1. **Leave all changes uncommitted.** Do not run `git add` or `git commit`.
2. **Red-phase before green-phase for every finding:**
   - Write failing behaviour test(s), run them, and record exact failure output.
   - If a finding does not reproduce, record that honestly instead of forcing a fix.
   - Implement the minimal fix and verify the targeted tests pass.
3. **Hold strict scope:**
   - Do not silently fold in adjacent bugs or broader refactors.
   - **Findings vs. specs rule:** record raw observations, architectural root
     causes, or future ideas as lightweight **Provisional** findings &
     recommendations under `work/review/<YYYY-MM-DD>/<topic>.md` — **not** as
     spec files under `work/specs/`. Keep `work/review/` organized by date
     (`YYYY-MM-DD/`) and verify zero broken relative links when moving/adding docs.
4. **Run full verification before handing back:**
   - Formatting, dependency/architecture/public-API/warning-budget/clippy/guard
     gates (`CONSTRAINTS.md`, `scripts/check.sh`). Zero new `#[ignore]`,
     `#[allow(..)]`, stubs, or raised baselines.
   - Full workspace tests, feature-gated tests, and fixed/golden smoke tests.
   - Reference run parity check against the prior session baseline.
5. **Update initiative docs as uncommitted:**
   - Update `sessions/S*.md`, `STATUS.md` (red-phase failures, fix breakdown,
     reference run, gate output, follow-up links), `audits/AUDIT-*.md`, and
     `README.md` with status `Done (uncommitted, awaiting review)`.

## Phase 3 — Owner Check Gate (Hard Stop)

Present a concise review summary and **stop**:
- Modified files with clickable links, grouped by finding.
- Red-phase reproductions and exact verification / reference-run results.
- Any provisional follow-up notes logged in `work/review/<YYYY-MM-DD>/`.
- Explicit confirmation that all changes are uncommitted (`git status`, `HEAD` unchanged).

Wait for the owner to check the diff or give explicit commit instructions.

## Phase 4 — Commit & Tracking Verification (Only After Approval)

Run only after the owner checks and asks to commit (or confirms they committed):

1. Confirm commit granularity (single commit vs. per-fix commits) if not stated.
2. **`.gitignore` trap check (`*.md`):** whenever markdown files under `work/`
   were created or moved (especially `work/review/<YYYY-MM-DD>/`), check
   `git ls-files <path>`. If `.gitignore` ignores `*.md`, a plain `git add`
   commits only deletions of old paths and silently drops moved/new files —
   always stage them explicitly with `git add -f`.
3. Update `STATUS.md`, `README.md`, `sessions/S*.md`, and `audits/AUDIT-*.md`
   from `uncommitted` to the actual commit SHA (using a follow-up commit rather
   than amending an already-cited SHA, unless the owner asks to amend).
4. Final checks: `git status --short` is clean, `git ls-files` confirms every
   moved/new doc is tracked, and `git log -n 3 --oneline` matches expectations.
