# The CI workflow has not been run online since the push-range fix

**State:** Done (live GitHub Actions run [52830769628](https://github.com/dali1981/cs-rs/actions/runs/52830769628) passed on PR #26, `chore/hardened-gates-and-clean-design-checks`, 2026-12-30).

The workflow [`architecture-fitness.yml`](../../../.github/workflows/architecture-fitness.yml) checks the whole push range (S01) and installs `cargo-machete@0.9.1` via `taiki-e/install-action@v2` (S03). Recorded when [session S01](../../archived/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/sessions/S01-plan.md) was committed, updated in [session S03](../../archived/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/sessions/S03-plan.md), and closed after PR #26 passed CI and merged (`3a73a95`).
