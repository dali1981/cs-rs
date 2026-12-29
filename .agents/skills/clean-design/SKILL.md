---
name: clean-design
description: >-
  Use when planning, writing or reviewing code in any language, before choosing
  modules, interfaces, types or error handling, and when judging whether a
  change that passes its tests is well designed. Symptoms it applies to:
  duplicated logic, a second code path beside an old one, silent defaults,
  logic in a CLI or script, vendor types in core code, large files, unused
  options or abstractions.
---

# Clean Design

Write code that needs no follow-up refactor. A change is finished when its tests
pass **and** every rule below holds for the code it adds or changes.

IDs in brackets are findings from the cs-rs review of 2026-12-26
(`work/review/2026-12-26/01-cleanup/`). They show what each rule prevents.

## Rules

**R1. One owner per concept.** Each rule, formula, constant, default and type is
defined once, and every user reads it from there. Search the codebase before
writing a new one.
*Three capital rules gave the same trade three returns (DOM-02).*

**R2. Replacing means removing.** The change that adds a new path moves its
callers and deletes the old path. If the removal cannot fit, the plan names the
session that does it.
*A second trade engine stayed behind and drifted from the first (APP-01).*

**R3. Entry points only parse, call and print.** CLIs, bindings, scripts and
notebooks hold no calculation, policy default or file format. Those live in the
library, where every entry point can use them.
*The matrix file reader lived in the CLI, so Python could not use it (PRG-01).*

**R4. Dependencies point inward.** Core code knows nothing about vendors,
storage, environment variables or the user interface. Each vendor sits behind
one adapter, and one place assembles the program.
*One vendor enum in the domain tied eight crates to that vendor (VEN-01).*

**R5. Invalid values cannot be built.** Validate in the constructor, and make
every way in, including deserialization, go through it. Put units in the type or
the name, never only in a comment.
*Per-contract values passed as per-share were wrong by 100 times (STR-03).*

**R6. Failures stay visible.** Missing data is reported as missing, never as
zero, a default or an estimate. "Not found" and "could not read" are different
errors. An accepted loss of quality is recorded in the result, not only logged.
*A corrupt file was reported as "not found" (APP-08); a missing gamma became
0.0, so hedging never traded (STR-01).*

**R7. Everything offered works.** Every option, field, command and documented
example has its stated effect, or is rejected with an error before work starts.
*A selectable attribution source could never succeed (STR-04).*

**R8. Implementations are interchangeable.** All implementations of an interface
follow the same rules and pass one shared test suite. An interface has no default
method that hides a missing implementation.
*The demo adapter used different time rules from the real ones (APP-07).*

**R9. A new case cannot be half added.** Keep what varies by case in one table or
module. Handle closed sets exhaustively, with no catch-all branch, so a missed
case fails the build or a test.
*A new structure touched 8 to 12 files and most omissions were silent (STR-06).*

**R10. One reason to change.** A module does one job that a single sentence can
state. An interface holds only what its callers use together.
*One file held validation, optimisation, ledger, sizing and metrics (APP-18).*

**R11. Nothing without a caller.** Add an abstraction, option, public item or
dependency only when production code uses it in the same change. Keep everything
else private.
*A statistics type used only by tests had two wrong fields (DOM-05).*

**R12. Rules are checked by a machine that fails closed.** Each new behaviour has
a test that failed first. Each new boundary has a lint or script where one is
possible. A check that cannot run fails. Tests do not depend on the developer's
machine, the clock or unordered output.
*A warning check passed crates that did not compile (LAY-06).*

## Before writing code: the Design section

Write these six answers in the plan, or in your reply when there is no plan:

1. **Modules:** each module added or changed, and its one job (R3, R10).
2. **Boundaries and dependency direction:** who may import whom, and where outside
   systems enter (R3, R4).
3. **Interfaces:** new or changed signatures, their types and units, and the
   production caller of each (R5, R7, R8, R11).
4. **Error handling:** each way it can fail, and what the caller sees (R6).
5. **Reuse and removal:** what you searched for, what you reuse, and what you
   delete (R1, R2, R9).
6. **Tests and checks:** what fails first, and what guards each boundary (R12).

## Scope

- The rules apply to the code the change adds or edits.
- A breach that was already there, in code the change does not edit, is written
  down for later and not fixed.
- If a rule can only be met by going beyond the approved scope, stop and ask the
  owner. Do not widen the change, and do not leave the breach unreported.
- Only the owner can accept a breach. The plan records the rule, the reason and
  where it will be fixed.

## Checklist for the reviewer

Answer each question for the diff with **yes**, **no** or **n/a**, and give
`file:line` evidence for every yes and no. A **no** without a recorded owner
exception is a design breach, even when all tests pass.

| Rule | Question |
|---|---|
| R1 | Does each concept the diff defines have no other definition in the codebase? (Give the search used.) |
| R2 | Is every path the diff replaces deleted, or its removal assigned to a named session? |
| R3 | Are the changed entry points free of calculations, policy defaults and file formats? |
| R4 | Do all new imports point inward, with vendor, storage and environment access only in adapters or the assembly code? |
| R5 | Does every way of building a new or changed type validate it, and is each unit in a type or name? |
| R6 | Does every new failure path reach the caller as an error or a recorded gap, with no substituted value? |
| R7 | Does every new option, field, command and documented example take effect or get rejected? |
| R8 | Do all implementations of a changed interface pass the same shared tests? |
| R9 | Would leaving out one case fail the build or a test? |
| R10 | Can each new or changed module's job be stated in one sentence? (State it.) |
| R11 | Does every new abstraction, option, public item and dependency have a production caller? |
| R12 | Did each new test or check fail before the change, and does each check fail when it cannot run? |
