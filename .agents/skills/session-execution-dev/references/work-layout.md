# The `work/` layout

One fixed standard for every repository, and for old and finished work too. The
repository is brought to it with `align`; the standard is never bent to the repository.

- A **review** is findings, in several files on different axes. It plans nothing.
- An **initiative** is planned action. Even before it is planned in detail, it states
  its goal and what it remedies. One initiative can remedy several findings, and one
  finding can need several initiatives.
- A **program** is the ordered set of initiatives that a review or a feature was broken
  down into.
- A **session** is one piece of an initiative, small enough to plan, implement and
  validate on its own.

```text
work/
├── README.md                      # the two sections below, then every initiative
├── specs/                         # designs (SPEC-*.md) and programs (PROGRAM-*.md)
├── review/<date>/<NN>-<name>/     # one review: its reports and REVIEW-POINTS.md
├── review/<date>/<topic>.md       # loose notes made while working
├── significant-results/           # one file per change or bug that moved results
└── input/ active/ blocked/ archived/     # only initiative folders; the folder is the state
```

An initiative folder holds `README.md` from the start, and `STATUS.md`, `PLAN.md`,
`audits/` and `sessions/` once it is broken down into sessions. Findings never go in
`input/`: they belong in `review/`.

Any other folder under `work/` that holds no reviews or initiatives belongs to the
owner. `align` leaves its name and contents alone and only repairs its links.

## Names

| What | Folder | Example |
|---|---|---|
| Review | `review/<date>/<NN>-<name>/` | `review/2026-03-14/01-cleanup/` |
| Initiative from a review | `<review date>-<NN>-<review name>-<step>-<name>` | `active/2026-03-14-01-cleanup-05-stable-api/` |
| Initiative of a feature that takes several | `<start date>-<NN>-<feature>-<step>-<name>` | `active/2026-03-02-01-search-02-ranking/` |
| Initiative on its own | `<start date>-<NN>-<name>` | `active/2026-03-02-02-export-format/` |

- **`<NN>` is one count per date**, shared by reviews, features and initiatives on their
  own, in the order they started. No two of them share a date and a number. If two
  branches took the same one, the second to merge takes the next number.
- **`<step>` is the order inside the review or feature.** Work discovered while doing step
  `01` is a follow-up, `01b`, if it belongs to the same review or feature. Otherwise it is
  an initiative on its own.
- **Every number has two digits:** months, days, `<NN>`, `<step>` and sessions (`S05-plan.md`).
- **`<name>` is a few plain words** that say what the work achieves, never a code.
- **A branch is named after `<name>`:** `refactor/stable-api`.

## Links and records

- **An initiative's `README.md` says where it came from** directly under its title:
  `**Where it came from:**`, then words and a link to the review, feature, plan or
  initiative that led to it.
- **A review has `REVIEW-POINTS.md`** beside its reports. Every point has a row: what it
  is, in words with a link to the report; the initiatives that handle it, one or several,
  or `None` and why; and its state.
- **A loose note holds one thing** and has its state directly under its title:
  `**State:** Open`.
- **Review points and loose notes have the same four states:** `Open`; `Planned`, with a
  link to the initiative or review that takes it; `Done`, with a link to the session or
  commit; `Dropped`, and why. One that is done in part is still `Open`, followed by what is
  left, in words. One with none of these states is read as `Open`.
- **Refer to things in words, with a link.** Never use a code or a finding ID alone.
- **`work/README.md` lists every initiative**, grouped by where it came from, in order,
  with its origin, its state and what is left.
- **When an initiative changes state**, move its folder, repair the links to it, and
  update that list and the review's `REVIEW-POINTS.md`, all in the same change.
