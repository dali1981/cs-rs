# `triage`: go through what was set aside

Work noticed during a session but left out of it is kept in two places, and only there:

- **Loose notes:** files directly in a dated folder, `work/review/<date>/<topic>.md`.
- **Review points:** the rows of every `work/review/<date>/<NN>-<name>/REVIEW-POINTS.md`.

The states and what they mean are in [`work-layout.md`](work-layout.md). `triage` runs only
when the user gives it. It never touches code, commits, or starts another command. It has
two parts: a proposal, then the records once the user has chosen.

## 1. Collect

Take every loose note and review point that is not `Done` or `Dropped`. For one that is
`Planned`, follow its link:
- the work is still to come or in progress: skip it, and count it in the report;
- the work is finished and covers it: propose `Done`;
- the work is finished or gone and does not cover it: treat it as open.

A note that holds several things gives one item each, and stays `Open` until all of them
are settled.

Do not search plans, audits or chats for more, unless the user asks to include old
initiatives. Then also read, in every initiative, the plans' non-goals, the
implementation reports and the audits, and keep only work that neither place above records.

## 2. Check

Check each item against the code as it is now: still true, already fixed, or cannot tell,
with `file:line` evidence. Merge items that say the same thing.

## 3. Show the list and STOP

One row per item, grouped by the result that fixing them would give. What gives wrong
results silently comes first. Each row has:
- what it is, in words, with a link to the note or point;
- whether it is still true, and where;
- a proposal: `Done`, `Dropped` and why, leave open, or plan it.

Say how many items were read, and how many were skipped because they are planned. The
user chooses. Anything they do not mention stays as it is.

## 4. Record the choices

- Update the state of every item the user decided on, in its own note or row.
- Put the items to plan in one new review, `work/review/<today>/<NN>-<name>/`: a report
  that says what each one is, with its evidence and a link to where it was noted, and a
  `REVIEW-POINTS.md` with one open row each. Where it was noted becomes `Planned`, with a
  link to that review, so an item is open in one place only.
- Add that review to `work/README.md` if reviews are listed there.

STOP and report what was written. That review is a source for `to-initiatives`, which the
user starts.
