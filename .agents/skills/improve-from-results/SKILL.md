---
name: improve-from-results
description: >-
  Use only when the user asks to run `improve-from-results`, or asks what the
  recorded significant results should change in the skills, design rules or
  memories. Typically run by the user at the end of an initiative. Never run it
  as part of another workflow.
---

# Improve From Results

Turn what went wrong or moved during an initiative into better skills. Propose
only: change no file until the owner approves each proposal.

Usage: `/improve-from-results <initiative>`. With no initiative, skip step 1.

What a reference run and a significant result are, and where entries live, is
defined in the `session-execution-dev` skill. The runs themselves are listed in
the repo's constraints file. If it lists none, skip step 1 and say so. If there
are no entries, say so and stop after step 1.

## 1. Compare the start and the end

1. Take the reference-run "before" from the initiative's first session report.
   If it is missing, say so; offer to run the start commit in a temporary
   worktree.
2. Run the same commands at the initiative's last commit, on the same data and
   configuration. If either changed since the start, say that the comparison is
   not reliable.
3. List every counted number that moved beyond the rounding allowed, and the
   entries that explain it. Lead with any movement that no entry explains.

## 2. Read the new entries

Read the entries listed after the one named in the **Last reviewed** line of
`work/significant-results/README.md` (all of them if it says "never").

## 3. Propose

For each lesson, find what already covers it before proposing anything:

- **Covered, but not followed:** propose a clearer wording or a machine check,
  not a second rule.
- **Not covered:** propose one change, in the one place that owns the subject:
  - design of the code: `clean-design`
  - how sessions are run: `session-execution-dev`
  - a missing reference run or gate, or anything true of one repo only: that
    repo's constraints file, never a skill
  - a fact or preference to remember: the memories
- **One-off:** say so and propose nothing.

For each proposal give the entries behind it, the exact text to add, change or
remove, and what it would have caught. Prefer changing or removing text to
adding it. Then **STOP** and ask the owner to decide on each one.

## 4. After the owner decides

Apply only the approved proposals. Set the **Last reviewed** line to the newest
entry read and today's date, also when nothing was approved. Leave everything
uncommitted.
