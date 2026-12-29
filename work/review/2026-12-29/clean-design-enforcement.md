# Clean design rules: what cs-rs can check by machine

**State:** Planned in [01-triage-hardening-and-fixes](01-triage-hardening-and-fixes/REVIEW-POINTS.md) (suggested first four).

- **Status:** Provisional list for the owner. No gate has been changed.
- **Date:** 2026-12-29 · read at `d97673b`
- **Rules:** the user-level `clean-design` skill

Many of today's checks in `scripts/check_arch.sh` look for one named mistake (a deleted type, a known constant). They stop that mistake from returning and do not catch a new one of the same kind.

| Rule | Enforced today | Could be enforced | Needs judgment |
|---|---|---|---|
| R1 One owner | `check_arch.sh`: one risk-free rate, market close, IV bounds, contract multiplier and vehicle table | A script that fails when the same `const` name is defined in two crates | Two formulas with different names for one concept |
| R2 Replace means remove | `check_arch.sh`: retired names stay retired; compiler warnings are capped at 0, which catches unused private code | Require each session that retires a type to add its name to that list | Whether a new path replaces an old one |
| R3 Entry points only parse, call, print | `check_dependencies.py` and `check_arch.sh`: no `polars` in `cs-cli`; `check_arch.sh`: no Sharpe or standard deviation helpers in CLI output, no matrix row type or reader in the CLI | Extend the maths check to all of `cs-cli/src` and `cs-python/src`. It would fail today on `cs-python/src/backtest.rs:170,183` (win rate and average), which S05 is due to move | Policy defaults hidden in arguments |
| R4 Dependencies point inward | `check_dependencies.py`: internal allow-list, vendor owners, wiring only in `cs-app`; `check_public_api.sh`: no `polars` types in the `cs-domain` API | Forbid `env::var` and `home_dir` outside `cs-app` and `cs-cli`. It would fail today in `cs-data`, `cs-data-finq` and `cs-python` | Imports between modules inside one crate |
| R5 Invalid values cannot be built | None in general; `check_arch.sh` blocks the infallible `Strike` to `f64` conversion | Extend `tools/api-purity`: flag a public type that has a fallible `new`, and also public fields or a plain `Deserialize` | Units |
| R6 Failures stay visible | `check_arch.sh`: at most 27 production `.unwrap()` lines; no substituted values in named pricing files; no `Result<_, String>` in three places | Count `unwrap_or(0.0)` and `Result<_, String>` across all production code, and only let the counts fall, as for `.unwrap()` | Whether a gap is recorded clearly enough |
| R7 Everything offered works | `guard`: no new `todo!()` or `unimplemented!()` | A test that every CLI argument changes the resolved config or is on a short exception list; a test that every documented `cs` command parses (both proposed in PRG-16 and PRG-03) | Whether a result field is meaningful |
| R8 Interchangeable implementations | Partial: `cs-data-finq` and `cs-data-ib` each have their own contract tests. `cs-data`, which holds the demo adapter, has no `tests/` folder; its unit tests were not checked | Run one contract suite over every method of every adapter | Whether the contract is right |
| R9 No half-added case | The compiler, where a `match` has no `_` arm | Clippy `wildcard_enum_match_arm`, starting with `cs-position` and `cs-domain` | Tables keyed by text |
| R10 One reason to change | `check_arch.sh`: no `helpers.rs` files | A file size limit that can only fall. Largest today: `cs-strategy/src/vehicle.rs`, 2,559 lines | Whether a module has one job |
| R11 Nothing without a caller | Unused private code, through the warning cap | `cargo machete` in `full`. It is installed here and reports unused dependencies in six crates, so clean those first. Rustc does not report unused `pub` items | Whether an abstraction is worth having |
| R12 Checks fail closed | `check.sh full` in CI; `test_check_dependencies.py`; `guard` blocks new `#[ignore]` and `#[allow]`; the ignored-test limit; the demo test ignores the user's config | A small test that breaks each rule in `check_arch.sh` on purpose and expects a failure | Whether a test proves the behaviour |

## Suggested first four

These cost least and cover the most common findings:

1. A falling count for `unwrap_or(0.0)` and `Result<_, String>` (R6).
2. No environment or home-folder reads outside `cs-app` and `cs-cli` (R4).
3. `cargo machete` in `full` (R11).
4. The maths check over all of `cs-cli` and `cs-python` (R3), after S05.
