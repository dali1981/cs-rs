# The CI workflow has not been run online since the push-range fix

**State:** Open.

The workflow [`architecture-fitness.yml`](../../../.github/workflows/architecture-fitness.yml) now checks the whole push range. It was checked locally only. A live GitHub Actions run needs the branch pushed and the `SIBLING_REPOS_TOKEN` repository secret. Recorded when [session S01](../../active/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/sessions/S01-plan.md) was committed.
