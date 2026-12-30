# `cs --help` still describes the CLI as "Calendar Spread Backtest CLI"

**State:** Done in [session S02](../../archived/2026-12-29-01-triage-hardening-and-fixes-02-dead-code-and-cli-cleanup/sessions/S02-plan.md).

**Source:** Observed during S06 of [`layers-hold`](../../archived/2026-12-26-01-cleanup-05-layers-hold/sessions/S06-plan.md) (2026-12-29).

`D5` in [`SPEC-layers-hold.md`](../../specs/SPEC-layers-hold.md) removed the `"Calendar Spread Backtest - Rust Edition"` stdout banner from `cs-cli/src/main.rs`, but `cs-cli/src/cli.rs:11,14` still carries `#[command(about = "Calendar Spread Backtest CLI")]` and the matching doc comment. Update the `--help` description to reflect that `cs` is generic across option structures and signals.
