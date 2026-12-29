# `to-initiatives` and `to-sessions`: from a source to sessions

Both commands only write documents under `work/`. They never touch code, commit, or
create a branch. Each has two parts: a proposal, then the files once the user approves.
Neither runs the other, and neither starts a session. Names, folders and records follow
[`work-layout.md`](work-layout.md).

The user always names the target: a file or folder, or, for something standalone, a
sentence that says what to fix. If the target is missing or could be two things, STOP
and ask.

## `to-initiatives <source>`

The source is a review, a feature, or a standalone thing to fix.

1. **Read the whole source:** for a review, every report and `REVIEW-POINTS.md`. Read
   the constraints file, the ADRs it touches and `work/README.md`, so that nothing
   already planned is planned twice.
2. **Check it against the code as it is now.** Mark each finding as still true, already
   fixed, or not checked.
3. **Group by result.** One initiative makes one thing true that is not true today,
   ideally something a test or a gate can enforce. Do not make one initiative per
   finding or per report. A standalone thing to fix is usually one initiative.
4. **Order them:** what gives wrong results silently comes first, then what others
   depend on.
5. **Show the proposal and STOP:** the initiatives in order, each with its goal in one
   sentence, what it remedies in words, and what it depends on. Then list every finding
   that no initiative handles, and why. Change it until the user approves it.

After approval, write:
- one folder per initiative in `work/input/`, with a `README.md`: where it came from,
  goal, "done when", what it remedies with links, what it depends on, and open
  decisions, each with a recommendation;
- `work/specs/PROGRAM-<name>.md` with the order and the dependencies, if there is more
  than one initiative;
- for a review, the initiatives and state of every row in `REVIEW-POINTS.md`. Every
  finding has a row. For a loose note, its state;
- the list in `work/README.md`.

Do not write `PLAN.md` or session cards. STOP and report what was written.

## `to-sessions <initiative>`

1. **Read** the initiative's `README.md`, what it links to, and the code it names. A
   recommendation in a review is not a plan.
2. **Settle the open decisions first.** Show each one with options and a
   recommendation. One that belongs to a single session may stay open for its `plan`.
3. **Split into sessions.** Each is one change that can be implemented, validated and
   committed on its own, and leaves the repository working. Order them by dependency.
4. **Show the proposal and STOP:** the sessions in order, each with its goal in one
   sentence, what it changes, how it is checked, and what it depends on. Change it until
   the user approves it.

After approval, write in the initiative's folder:
- `PLAN.md`: the decisions, the sessions in order, and why in that order;
- `STATUS.md`: every session as `Not started`;
- `audits/AUDIT-<name>.md`: what was found in the code, with `file:line`;
- one card per session, `sessions/S<NN>-<name>.md`: goal, `Implements Spec:` with a link
  to the design it follows (the `README.md` if there is no separate spec), scope and what is
  out of scope, how it is checked, and what it depends on.

If the initiative already has sessions, keep the numbers of those that are done or in
progress, and show what would change before changing it.

STOP and report what was written. The initiative stays where it is.

## Starting an initiative

This is not part of either command. Only when the user says to start one, move its
folder to `work/active/` and update the links and lists. Commit its documents or create
its branch only if they ask for that too.
