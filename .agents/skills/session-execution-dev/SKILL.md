---
name: session-execution-dev
description: >-
  Use only when the user names `session-execution-dev`. Trial version of
  `session-execution` that also enforces the `clean-design`
  rules, with the commands `to-initiatives`, `to-sessions`, `plan`, `implement`,
  `validate` (alias `review`), `commit`, `triage` (go through what was set aside) and
  `align` (bring `work/` to the standard layout). For a request that
  says plain `session-execution`, or does not name a skill, use
  `session-execution` instead.
---

# Session Execution Workflow, Trial Version (3-Agent-Session Model)

This skill separates each **initiative session** (e.g. `S01`–`S06`) into three
distinct **agent sessions** so different models can own planning,
implementation, and validation independently across any repository:

| Command | Agent Session / Role | Typical Model | Mutates Code? | Commits? |
|---|---|---|---|---|
| `plan` | 1. **Planner** | Gemini Neon (Zed AGY ACP) | **No** (writes only `S<NN>-plan.md` + planning/program docs) | **Never** |
| `implement` | 2. **Implementer** | Claude Sonnet | **Yes** (uncommitted only) | **Never** |
| `validate` / `review` | 3. **Validator** | Gemini Neon (Zed AGY ACP) | **No** (writes only Validation Report + provisional review notes) | **Never** |
| `commit` | 3b. **Committer** (after explicit owner sign-off) | Validator session or owner | Finalize session docs status only | **Yes — one commit for all session work (only after explicit owner approval)** |

Four commands are not part of a session: `to-initiatives` and `to-sessions` do the
planning that comes before one, `triage` goes through what sessions set aside, and `align`
brings a repository's `work/` folder to the standard layout.

[`references/work-layout.md`](references/work-layout.md) defines the folders,
names and records under `work/`. Read it before creating, naming or moving
anything there. If the repository does not follow it yet, work with the folders
as they are, tell the owner that `align` would fix it, and do not rename
anything as part of a session.

All three agent sessions coordinate through one durable markdown handoff file
living beside the session card:

```text
work/active/<initiative>/sessions/S<NN>-plan.md
```
*(or the repository's equivalent initiative session directory).*

## From a review to a session

| Command | Starts from | Gives |
|---|---|---|
| `to-initiatives <source>` | A review (several files, findings on different axes), a feature, or a standalone thing to fix | Its initiatives, in order. They do not map one to one to findings. |
| `to-sessions <initiative>` | One initiative | Its `PLAN.md` and one card per session, `sessions/S<NN>-<name>.md` |
| `plan`, `implement`, `validate`, `commit` | One session | The session done and committed |

`plan` always means planning one session. Every command runs only when the user gives
it, stops when its own result is ready, and never starts the next one. If a session has
no card yet, **STOP** and say that its initiative needs `to-sessions` first.

## Git

- **One initiative, one branch, one worktree.** The branch is named after the last
  part of the initiative's folder: `refactor/stable-api` for
  `work/active/2026-03-14-01-cleanup-05-stable-api/`.
- **The branch tells which initiative is meant.** Take the branch name after its
  last `/`. The initiative is the folder in `work/active/` with that name, or whose
  name after its last two-digit number, such as `05` or `01b` for a follow-up, is
  that name.
- **All sessions of an initiative run on its branch,** one commit per session. `plan`,
  `implement` and `validate` of a session use the same worktree, because its changes
  stay uncommitted until the user approves the commit.
- **The results of `to-initiatives` and `to-sessions` are committed before the
  initiative's branch is created,** so the branch starts with its plan and cards.
- **Never create, switch, rename, merge or push a branch, or add a worktree, unless
  the user asks.** On the wrong branch, say which branch or worktree has the
  initiative (`git worktree list`) and STOP.

## Command Dispatch & Shorthand Resolution

Invoke the skill by name:
- `/session-execution-dev to-initiatives work/review/2026-03-14/01-cleanup`
- `/session-execution-dev to-sessions work/input/2026-03-14-01-cleanup-05-stable-api`
- `/session-execution-dev plan S02`
- `/session-execution-dev implement S02`
- `/session-execution-dev validate S02` (or `/session-execution-dev review S02`)
- `/session-execution-dev commit S02`
- `/session-execution-dev triage` (no target)
- `/session-execution-dev align` (no target)

This is a trial version and works in any repository. It needs the `clean-design`
skill beside it; read that skill wherever a step below names it. Plain
`session-execution` is unchanged.
A session planned with this skill is implemented and validated with it too.

**Finding the session.** The user names the session; never choose one for them.
1. **A referenced file** (session card or `S<NN>-plan.md`) is the target.
2. **A session number** such as `S05` belongs to the initiative of the current
   branch (see Git). Open `sessions/S05-*.md` and `sessions/S05-plan.md` there.
   Do not search the other initiatives.
3. **Otherwise STOP and ask:** no session named, no active initiative for this
   branch, or no such session in it. For a number, list the active initiatives that
   have it. Do not guess and do not start.

Determine the requested command from the user's message:

- **`to-initiatives <source>`** and **`to-sessions <initiative>`**: follow
  [`references/breakdown.md`](references/breakdown.md). They need no session card.
- **`plan <target>`** (also the default when the user says "execute session S02"
  with this skill and no `Approved` `S<NN>-plan.md` exists yet): run **Command 1 (`plan`)**.
  Never jump straight into code edits without an `Approved` plan.
- **`implement <target>`**: run **Command 2 (`implement`)**.
  - **Fail closed:** if `S<NN>-plan.md` does not exist, its `- **State:**` is
    not `Approved (ready for implement)` (or `Validated: NEEDS FIXES` for a
    targeted fix pass), or any row in `## Owner Decisions` is still `OPEN`,
    **STOP immediately** and tell the user what must be approved first.
- **`validate <target>`** or **`review <target>`**: run **Command 3
  (`validate`)**.
  - **Fail closed:** if the working tree has no uncommitted changes or
    `## Implementation Report` in `S<NN>-plan.md` is still empty, **STOP** and
    report what is missing before reviewing.
- **`commit <target>`** (or explicit owner reply approving commit after a
  `Validated: PASS` report): run **Command 4 (`commit`)**.
- **`triage`**: follow [`references/triage.md`](references/triage.md). It needs no
  session card or plan.
- **`align`**: follow [`references/align.md`](references/align.md). It needs no
  session card or plan.

## Handoff State Machine (`sessions/S<NN>-plan.md`)

Track state in the top metadata block of `S<NN>-plan.md`:

1. `Draft (awaiting owner approval)` — Planner finished discovery & wrote draft plan.
2. `Approved (ready for implement)` — Owner answered all open decisions; Planner
   locked them into `S<NN>-plan.md`.
3. `Implemented (uncommitted, awaiting validation)` — Implementer finished
   uncommitted code/tests/docs + filled `## Implementation Report`.
4. `Validated: NEEDS FIXES` — Validator found blocking issues; returns to
   Implementer (same or fresh `implement` session) to address listed items, then
   back to `validate`.
5. `Validated: PASS (awaiting owner commit approval)` — Validator independently
   verified diff, invariants, gates, and parity; awaiting owner commit command.
6. `Committed` — Code, tests, guards, plan, and initiative docs committed together in one single commit and tracking-verified.

## Reference Runs & Significant Results

**Reference runs** are the runs a repository uses to notice that its results
changed. Its constraints file (e.g. `CONSTRAINTS.md`) lists each one with its
command, the numbers that count and the rounding allowed. Run names, commands and
metrics belong in that file, never in this skill. If the owner has recorded that
there is no reference run, skip the steps that run them; bugs still get entries.

A **significant result** is either:
- a counted number of a reference run that moves by more than the rounding
  allowed, whether or not the plan expected it; or
- a bug that makes earlier results unreliable, even when no reference run moves.

Each one gets its own file, `work/significant-results/<YYYY-MM-DD>-<slug>.md`,
with the fields in [`significant-result-template.md`](significant-result-template.md),
and one line at the end of the list in `work/significant-results/README.md`.
In a repository without `work/`, use its equivalent. If the folder is missing,
create it with a `README.md` that holds the line
`**Last reviewed by improve-from-results:** never` and the list of entries.
The entry is the one place for the before and after numbers; reports and
`STATUS.md` link to it. The Implementer writes it and the Validator confirms it.

Entries are output only: no command here uses entries from earlier sessions as
input. The separate `improve-from-results` skill reads them.

---

## Command 1 — `plan` (Agent Session 1: Planner)

**Hard constraints:** Read-only across all source code, build configs, scripts,
and fixtures. Never run `git add` or `git commit`. Write only
`sessions/S<NN>-plan.md` (and, once decisions are approved, any program/spec
handoff notes documenting items explicitly deferred to future initiatives).

### Step 1.0 — Read-Only Discovery

1. Read the session card (`sessions/S<NN>-*.md`), its `Implements Spec:` file,
   and the initiative's `README.md` (especially open "To validate" questions),
   `PLAN.md`, `STATUS.md`, and `audits/AUDIT-*.md` (or the repository's
   equivalent initiative/planning docs).
2. Read any referenced review findings (e.g. `work/review/<date>/<NN-name>/`
   and its `REVIEW-POINTS.md`),
   relevant ADRs (`docs/adr/`), and project constraint/gate definitions (e.g.
   `CONSTRAINTS.md`, check scripts, `Makefile`, or CI workflows), and the
   `clean-design` skill.
3. Trace every affected file, symbol, caller, dependency, and test read-only
   across the entire workspace (including cross-language callers, scripts, and
   docs). Verify whether each audit claim is still live, already resolved, or
   mathematically impossible (document honest findings rather than inventing
   contrived tests).

### Step 1.1 — Write Draft `sessions/S<NN>-plan.md` (Hard Stop)

Write `sessions/S<NN>-plan.md` with `- **State:** Draft (awaiting owner approval)`
containing these required sections:

1. **Metadata header:** Session Card link, `Implements Spec`, `State`,
   `Target Branch`, `Base Commit`, `Numbers Move` (if applicable), and role
   tracker (`Planner`, `Implementer`, `Validator`).
2. **Owner Decisions:** table of every open spec decision (`D1`–`D5`) and
   session-local design choice (`D-S<NN>-1..k`) with options, clear
   recommendation, and `Decision` = `OPEN`.
3. **Finding Provenance & Phase 0 Discovery:** where each finding ID originates
   (review report + module/package/crate/layer), exact `file:line` inventory of
   every site to change, verified caller counts, and any honest
   non-reproducibility notes.
4. **Design:** the six answers `clean-design` asks for (modules; boundaries and
   dependency direction; interfaces; error handling; reuse and removal; tests and
   checks), each checked against its rules. A rule the plan cannot meet becomes
   an `OPEN` row in `## Owner Decisions`.
5. **Implementation Plan (Logical Steps):** ordered by finding/concept — **never
   labeled `Commit 1..N`**. Each step must be concrete enough for a separate
   agent session to execute without guesswork:
   - Exact files and symbols to add/modify/delete.
   - Exact behavior and signature changes.
   - Exact architecture/lint/AST guards (ensuring production-only guards do not
     false-positive on test literals).
   - Red-phase test(s) or guard(s) that must fail before the fix and pass after.
6. **Strict Scope Boundaries & Non-Goals:** explicit list of adjacent code the
   implementer must NOT touch (and where deferred items belong).
7. **Verification & Parity Checklist:** exact targeted tests, full quality/arch
   gates, golden fixtures, and the reference runs from the constraints file, with
   the numbers this session is expected to move (or "none"), in which direction
   and why. If there is no such file or it lists no reference run, add an `OPEN` owner decision that
   proposes one, or records that there is none.
8. **Implementation Report:** empty template block for the Implementer to fill.
9. **Validation Report:** empty template block for the Validator to fill.

Then **STOP** and present a concise decision-first summary to the owner (open
decisions first, link to `S<NN>-plan.md`).

### Step 1.2 — Lock Decisions & Approve Plan (After Owner Replies)

Once the owner answers the open decisions and approves the plan:
1. Update `sessions/S<NN>-plan.md` to record every owner decision verbatim,
   adjust any affected implementation steps so zero ambiguity remains, and flip
   `- **State:**` to `Approved (ready for implement)`.
2. **Anchor deferred items so future initiatives cannot forget them:** if any
   decision defers work to a later initiative, name that initiative and record it
   directly in the program roadmap (e.g. `work/specs/PROGRAM-*.md`), update the
   spec decision row, and log a provisional file:line catalog under
   `work/review/<YYYY-MM-DD>/` linked from both, with the state `Planned`. If a
   non-goal leaves real work that no initiative will take, record it as open: what is
   left of a review point goes in its row of `REVIEW-POINTS.md`, anything else in a
   loose note (see `work-layout.md`). Note any pre-existing planning
   doc edits at the top of `S<NN>-plan.md` so the Validator does not mistake
   them for Implementer scope creep.
3. Provide the short handoff command for Agent Session 2 (Implementer):
   > `/session-execution-dev implement S<NN>`
4. **STOP.** Do not implement code in the Planner session.

---

## Command 2 — `implement` (Agent Session 2: Implementer)

**Hard constraints:** Never run `git add` or `git commit`. Leave all changes
uncommitted. Never modify `## Owner Decisions` or weaken project constraints,
architecture checks, or warning/test baselines.

1. **Preflight Gate (Fail Closed):**
   - Read the repo's constraint/gate doc (e.g. `CONSTRAINTS.md`), the session
     card, `sessions/S<NN>-plan.md`, and the `clean-design` skill.
   - Verify `- **State:**` is `Approved (ready for implement)` (or
     `Validated: NEEDS FIXES`, in which case address every listed blocking item
     in `## Validation Report`) and zero decisions are `OPEN`. If not, stop and
     report.
   - If you hit an unforeseen design decision or blocker that contradicts the
     approved plan, **STOP** and report it instead of silently inventing a
     workaround.
   - Run every reference run before the first edit and keep its output as the
     "before". On a `NEEDS FIXES` pass, keep the "before" already recorded. If a
     run cannot be executed, **STOP** and report it.
2. **Red-Phase Before Green-Phase (Every Finding & Guard):**
   - Write failing behavior test(s) and/or new architecture/lint guards first,
     run them, and record exact failure output.
   - If a finding does not reproduce (or is confirmed impossible per the plan),
     record that honestly instead of forcing a contrived test.
   - Implement the approved steps and `## Design` with the smallest change that
     also meets every `clean-design` rule, and verify targeted tests and guards
     turn green. A smaller change that breaks a rule is not finished.
   - Rerun the reference runs after each step that could move numbers, so a
     shift is tied to the step that caused it.
   - On a significant result, find the cause and write its entry before the next
     step. If the plan did not expect it, then **STOP** and tell the owner. A bug
     outside the approved scope gets its entry, not a fix.
3. **Hold Strict Scope:**
   - Do not fold in out-of-scope bugs or broader refactors. If a `clean-design`
     rule can only be met outside the approved scope, **STOP** and report it.
   - Note any newly discovered out-of-scope observations in
     `## Implementation Report` (under *Deviations / Out-of-Scope Observations*)
     so the Validator can log provisional review notes cleanly.
4. **Run Full Verification Before Handing Back:**
   - Formatting, linting, type-checking, dependency/architecture/public-API/
     warning-budget/guard gates defined by the repository, with the full-gate command
     its constraints file gives (or else its test, linter, AST boundary and
     schema/arch gate scripts).
   - Never weaken the quality bar: zero new skipped/ignored tests, unjustified
     lint suppressions, stubs, or raised warning baselines (e.g. Rust
     `#[ignore]`, `#[allow(..)]`, `todo!()`, `unimplemented!()`; Python/TS
     `pytest.mark.skip`, `noqa`/`type: ignore`, `@ts-ignore`).
   - **Pre-commit / floor-guard discipline:** Check the repo's pre-commit hook
     and the default base commit its diff-scoped guards compare with. Keep hard blockers scoped to real bar-lowering
     (suppressions, stubs, raised debt ceilings, rule edits). If a diff-scoped
     guard fails due to a stale base commit or an assertion-deletion grep
     on an intentional behavior change, **do not** suggest `--no-verify` —
     surface the mis-scoped gate cleanly in `## Implementation Report`.
   - Full workspace/repository test suites, optional/feature-gated tests,
     fixed/golden smoke tests, and a last pass of the reference runs.
5. **Update Initiative Docs (Uncommitted) & Fill `## Implementation Report`:**
   - Update `sessions/S<NN>-*.md`, `STATUS.md`, `audits/AUDIT-*.md`, and
     `README.md` with status `Implemented (uncommitted, awaiting validation)`.
     If the initiative changes state, follow the last rule of `work-layout.md`.
   - Fill `## Implementation Report` in `sessions/S<NN>-plan.md` with:
     - Implementer model/session
     - Explicit confirmation that `HEAD` equals `Base Commit` and all changes
       are uncommitted
     - Exact red-phase failure outputs
     - Files modified grouped by finding/step
     - Exact verification & parity command outputs, including each reference
       run before and after
     - Links to the significant-result entries written, or "none"
     - **Checks not run:** every check that the plan or the gates ask for and you did
       not run, manual ones included, with the reason and what you did instead, or "none"
     - Any deviations, edge cases, or out-of-scope observations
   - Flip `- **State:**` in `sessions/S<NN>-plan.md` to
     `Implemented (uncommitted, awaiting validation)`.
6. **STOP** and provide the short handoff command for Agent Session 3
   (Validator):
   > `/session-execution-dev validate S<NN>`

---

## Command 3 — `validate` / `review` (Agent Session 3: Validator)

**Hard constraints:** Do not edit production or test code (unless the owner
explicitly authorizes a tiny fix later). Never run `git add` or `git commit`.
Never trust the Implementer's self-reported test results without independently
re-running verification.

1. **Preflight Gate:**
   - Read the repo's constraint doc, `SPEC-*`, the session card,
     `sessions/S<NN>-plan.md` (both the approved plan and
     `## Implementation Report`), and the `clean-design` skill.
   - Confirm uncommitted changes exist (`git status --short`, `git diff --stat`)
     and `HEAD` still equals `Base Commit`.
2. **Independent Code & Plan Audit:**
   - Inspect the full `git diff` across all modified and untracked files.
   - Verify against every requirement:
     - Every Owner Decision (`D*`, `D-S<NN>-*`) was implemented faithfully.
     - Every Acceptance Invariant in `sessions/S<NN>-*.md` and every Spec rule
       referenced in `Implements Spec:` holds.
     - Every new architecture/lint/AST guard catches real regressions and does
       not false-positive on test literals.
     - Zero silent fallbacks, zero new suppressions/skips/stubs, zero scope
       creep, and zero weakened assertions or baselines.
     - Initiative docs (`STATUS.md`, `README.md`, `sessions/S*.md`,
       `audits/AUDIT-*.md`) are consistent with zero broken relative links.
   - Answer the full `clean-design` checklist for the diff, with `file:line`
     evidence, and check that the code matches the plan's `## Design`. A design
     breach is a blocking issue: the verdict is `NEEDS FIXES` even when every
     test and gate passes and the code matches the plan.
3. **Independent Verification Re-Run:**
   - Independently re-run the repo's full gate suite, golden/smoke checks, and the reference runs.
   - Compare the reference runs with the Implementer's "before". For each
     significant result, confirm the entry's numbers and check its cause against
     the diff. A shift with no entry, or an entry with a wrong cause, is a
     blocking issue. The Implementer corrects the entry, not you.
   - Run every check listed under *Checks not run* that you can. A missing list is a
     blocking issue. A check that you cannot run either does not block, but the owner
     must see it before approving the commit.
4. **Findings vs. Specs Rule (Out-of-Scope Observations):**
   - Record any raw out-of-scope observations, architectural root causes, or
     future ideas (from your audit or the Implementer's report) as lightweight
     **Provisional** notes under a dated review folder (e.g.
     `work/review/<YYYY-MM-DD>/<topic>.md`) — **not** as normative spec files
     under `work/specs/`. One note holds one thing and starts with its state (see
     `work-layout.md`). What is left of a review point goes in its row of
     `REVIEW-POINTS.md` instead. Verify zero broken relative links.
5. **Write `## Validation Report` & Owner Check Gate (Hard Stop):**
   - Fill `## Validation Report` in `sessions/S<NN>-plan.md` with:
     - **Verdict:** `PASS` or `NEEDS FIXES`
     - Audit checklist (Owner Decisions, Spec Rules, Guards/Tests, Scope,
       Parity, Significant Results, Docs & Links) and the answered `clean-design` checklist
     - Independent verification outputs
     - Blocking issues (`file:line` + concrete fix required) if `NEEDS FIXES`
     - Checks still not run, and why, or "none"
     - Provisional review notes logged (if any)
   - Set `- **State:**` to `Validated: PASS (awaiting owner commit approval)` or
     `Validated: NEEDS FIXES`.
   - Present a concise review summary to the owner (checks still not run first, modified
     files with clickable links, independent verification results, verdict, explicit
     confirmation all changes remain uncommitted) and **STOP**.
   - If `NEEDS FIXES`, provide `/session-execution-dev implement S<NN>` to send back
     to the Implementer. If `PASS`, ask the owner for explicit commit approval
     (`/session-execution-dev commit S<NN>`). Do **not** ask about commit
     granularity — every session is committed as one single commit.

---

## Command 4 — `commit` (Only After Explicit Owner Approval)

Run only after `Validated: PASS` and explicit owner instruction to commit.
Every session lands in **one single commit** containing all code, tests,
guards, fixtures, `sessions/S<NN>-plan.md`, initiative docs, provisional review
notes, and any significant-result entries with their index lines — never split into a separate code commit and follow-up docs
commit, and never ask the owner about commit granularity.

1. **Finalize session docs before staging:**
   - Update `STATUS.md`, `README.md`, `sessions/S<NN>-*.md`,
     `audits/AUDIT-*.md`, and `sessions/S<NN>-plan.md` (`- **State:**
     Committed`) from `Implemented (uncommitted, awaiting validation)` /
     `Validated: PASS` to `Done` / `Committed`, removing any `(uncommitted)`
     markers. If the initiative changes state, follow the last rule of `work-layout.md`.
   - Update the state of every review point and loose note that this session settles, in
     full or in part.
   - A check still not run when the owner approves the commit becomes an open loose note.
2. **Commit-message & gate check:**
   - When a commit intentionally replaces/removes a test assertion or deletes an
     obsolete test, state the exact reason in the commit message (per repo
     constraints such as `CONSTRAINTS.md`).
   - Run commits with pre-commit hooks enabled; never use `--no-verify` to get
     past a stale guard base commit or assertion-grep false positives (fix
     the gate config in its own focused commit instead).
3. **`.gitignore` trap check (e.g. `*.md` or extension-based ignores):**
   whenever docs or files under `work/` (including `sessions/S<NN>-plan.md` and
   `work/review/<YYYY-MM-DD>/`) were created or moved, check
   `git ls-files <path>`. If `.gitignore` ignores them, a plain `git add`
   commits only deletions of old paths and silently drops moved/new files —
   always stage intentionally tracked files explicitly with `git add -f`.
4. **Create the single session commit** containing all session code, tests,
   guards, fixtures, plan, initiative docs, review notes, and significant-result
   entries with their index lines, and report its short SHA to the owner.
5. **Final tracking checks:**
   - `git status --short` is clean.
   - `git ls-files` confirms every new/moved doc is tracked.
   - `git log -n 3 --oneline` matches expectations.
