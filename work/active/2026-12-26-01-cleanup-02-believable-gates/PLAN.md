# Plan: believable gates

- **Implements Spec:** [`SPEC-believable-gates.md`](../../specs/SPEC-believable-gates.md)
- **Home:** [`README.md`](README.md) · **Audit:** [`audits/AUDIT-believable-gates.md`](audits/AUDIT-believable-gates.md) · **Status:** [`STATUS.md`](STATUS.md)

## Autonomous Execution Protocol (Owner-Approved)

This initiative is IT/infrastructure work only (no quant, pricing, or signal logic). Execute all 3 cohesive chunks in one continuous run on branch `chore/believable-gates` **without pausing for owner approval between chunks**:

1. Execute chunk [`S01`](sessions/S01-local-gates-and-hygiene.md) (red-phase proofs first → minimal fixes → full chunk verification).
2. Dispatch an independent **read-only Pro-model validator subagent** (`Model: "pro"`, read-only) with the chunk's acceptance criteria, changed files, and verification commands.
3. If the validator reports **any** issue, fix every reported issue and re-run the Pro validator. Loop until it returns **PASS**.
4. Commit the validated chunk cleanly on `chore/believable-gates` (verify every new/moved file with `git ls-files`; use `git add -f` if `.gitignore` still ignores `*.md` prior to S01 landing). Record exact command results, commit SHA, and validator verdict in [`STATUS.md`](STATUS.md).
5. Repeat steps 1–4 for [`S02`](sessions/S02-additive-features-and-hermetic-demo.md), then [`S03`](sessions/S03-pinned-clean-clone-and-ci.md).
6. After S03 passes its Pro validator and is committed, stop and hand over a single summary to the owner for final review.

### Hard guardrails

- **Never** upload the owner's personal `gho_` OAuth token to GitHub Actions secrets.
- **Do not** merge to `main` or modify quant/pricing/strategy logic.
- **Do not** raise warning baselines or add `#[ignore]`, `#[allow(..)]`, `todo!()`, or `unimplemented!()`.
- **Do not** force-push or drop real edits in sibling repos — inspect full diffs in `ib-data` and `ib-data-collector` before reverting pure `rustfmt` noise.
- Keep `fixtures/demo_golden.txt` byte-identical.

## Chunks

| Chunk | Session | Scope | Validator Gate |
|---|---|---|---|
| 1 | [S01](sessions/S01-local-gates-and-hygiene.md) | Fail-closed local gates, 14-crate dependency allow-list, directory `.gitignore`, 7 `.ipynb` → `.py` scripts + gate, delete 6 dead bins, `LICENSE` + `rust-toolchain.toml` | Pro validator PASS (incl. secret scan & zero 347 MB `output/` leaks) |
| 2 | [S02](sessions/S02-additive-features-and-hermetic-demo.md) | Additive Cargo features (`finq`, `ib`, `earnings`, `full`), runtime `--data-source demo`, `--no-system-config`, hermetic `demo_smoke` | Pro validator PASS (all 4 feature matrices + hostile `system.toml` test) |
| 3 | [S03](sessions/S03-pinned-clean-clone-and-ci.md) | Clean/push 4 private sibling repos, pin HTTPS `git` + `rev`, commit both lockfiles, `/tmp` clean-clone build, single-entrypoint CI workflow | Pro validator PASS (zero external path deps, `/tmp` clean clone, CI YAML & link check) |

## Follow-ups (Post-Handover, Owner Action)

- Create a fine-grained GitHub PAT with **Contents: Read-only** on `{dali1981/finq-rs, dali1981/earnings-rs, dali1981/ib-data, dali1981/ib-data-collector}`, save it as Actions secret `SIBLING_REPOS_TOKEN` in `dali1981/cs-rs`, and trigger `workflow_dispatch` (or open a PR) to record the live green CI run.
