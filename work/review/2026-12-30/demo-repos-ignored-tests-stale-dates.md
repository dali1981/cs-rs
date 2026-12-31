# Ignored unit tests in `cs-data/src/demo_repos.rs` query stale November 2024 dates

**State:** Planned in [01-triage-silent-bugs-and-hygiene](../2026-12-31/01-triage-silent-bugs-and-hygiene/REVIEW-POINTS.md) (`TRG2-07`)

The three `#[ignore]` unit tests in [`cs-data/src/demo_repos.rs`](../../../cs-data/src/demo_repos.rs#L393-L421) (`test_demo_options_repository`, `test_demo_equity_repository`, `test_demo_earnings_repository`) query `2024-11-14` / `2024-11-01..2024-11-30`, whereas the demo fixtures in `fixtures/` contain August 2024 NVDA data (`2024-08-14` to `2024-08-28`). Running `cargo test --locked -p cs-data demo_repos -- --ignored` fails all three tests (confirmed pre-existing at `2735b8f` before [session S03](../../archived/2026-12-29-01-triage-hardening-and-fixes-03-hardened-gates-and-clean-design-checks/sessions/S03-plan.md)).
