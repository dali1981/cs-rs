# `align`: bring `work/` to the standard layout

The target is [`work-layout.md`](work-layout.md). `align` changes names, links and
records, and replaces the naming rules in `work/README.md`. It changes nothing else that
a document says, and never moves an initiative to another state, commits or pushes. `LAYOUT` below stands for `python3 -I <this skill's folder>/scripts/work_layout.py`.

## 1. Take stock (read only)

- List every review, loose note, initiative and session file under `work/`, and anything
  that keeps the same kind of documents elsewhere (another folder, other state names).
- Run `git status --short`. Uncommitted changes stay as they are. If a merge or rebase is
  in progress, stop.
- Run `git worktree list` and `git branch --no-merged`. Name the branches that hold
  initiatives of their own: they need `align` too, or a merge that follows the renames.

## 2. Find where each one came from

Read the initiative's own documents, the program or plan that lists it, and the date its
first document was added:

```bash
git log --diff-filter=A --follow --format='%ad %h %s' --date=short -- <file> | tail -1
```

A date, group, order or origin that no document or commit states is **inferred**. Mark it
so wherever you write it. Do not turn a guess into a fact.

## 3. Show the plan and stop

Show the owner, before changing any file:

1. The renames: old path, new path, where it came from, and the evidence. Mark inferred values.
2. The files that will be written: origin lines, `REVIEW-POINTS.md` tables, `work/README.md`.
3. What does not fit and is left alone, such as a finished initiative still in `active/`.

Wait for approval. If everything already matches the layout, say so and stop.

## 4. Move and repair

1. `LAYOUT start` records the starting point.
2. Write the approved renames to a file outside the repository, one `old<TAB>new` per
   line, and run `LAYOUT move <file>`. It checks the whole list before it moves anything,
   then repoints links and rewrites old paths written as text. `LAYOUT` alone prints the
   rules for the list.
3. Read `git diff HEAD`. A sentence that records history ("moved from `input/x`") must
   still be true, and code that names one of these paths must still work.

## 5. Write the records

- The origin line in every initiative's `README.md`.
- `REVIEW-POINTS.md` for every review. Count the points in the reports and in the table:
  the counts must match.
- In `work/README.md`: the sections *Names* and *Links and records*, copied word for word
  from the layout in place of any older naming rules, and the list of initiatives.

## 6. Check and report

1. Run `LAYOUT finish`. Repair every link it lists, unless the same link was already broken
   under its old path. Run `git add -N -f` on every hidden file it lists. Repeat until only
   such old links are left. It also proves that the undo works.
2. If the repository's checks read `work/` or its links, run them.
3. Report what moved, what is inferred, what was left alone, the links that were already
   broken (`LAYOUT links`), and the undo command, `LAYOUT undo`, with the script's full path.

Everything stays uncommitted for the owner to review.
