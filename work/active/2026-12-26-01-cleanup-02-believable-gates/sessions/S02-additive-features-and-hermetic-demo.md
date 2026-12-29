# S02: additive Cargo features and hermetic demo

- **Implements Spec:** [`SPEC-believable-gates.md`](../../../specs/SPEC-believable-gates.md) (R4)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-believable-gates.md`](../audits/AUDIT-believable-gates.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Findings:** `LAY-03`, `PRG-10`

Keep demo work minimal and focused (owner decision A5): just enough so features are additive and demo runs hermetically on any clean machine.

## Red-Phase Proofs (Record Before Editing)

1. `LAY-03`: record `cargo check --workspace --all-features` failing on `compile_error!`, and `cargo test --no-default-features --features demo` failing at workspace root via `cs-python` feature unification.
2. `PRG-10`: record `demo_smoke` failing when run with an empty temp `HOME`/`XDG_CONFIG_HOME` (due to `validate_data_presence` checking `~/polygon/data` and `~/trading_project/nasdaq_earnings/data`), and confirm `~/.config/cs/system.toml` is read without `--no-system-config`.

## Implementation Steps

1. **Additive features (`cs-app/Cargo.toml`, `cs-cli/Cargo.toml`, `cs-python/Cargo.toml`, `LAY-03`):**
   - Replace exclusive `full`/`demo` with:
     - `default = ["full"]`
     - `full = ["finq", "ib", "earnings"]`
     - `finq = ["dep:cs-data-finq"]` (forwarded as `cs-app/finq` in `cs-cli` and `cs-python`)
     - `ib = ["dep:cs-data-ib"]` (forwarded as `cs-app/ib`)
     - `earnings = ["dep:cs-data-earnings"]` (forwarded as `cs-app/earnings`)
   - Drop forced `cs-app = { features = ["full"] }` in `cs-python/Cargo.toml` (use `default-features = false` + feature forwarding).
   - Remove `required-features = ["demo"]` from `[[test]] name = "demo_smoke"` in `cs-cli/Cargo.toml` so `cargo test --workspace` always runs it. Keep `[[test]] name = "read_failures_stay_loud"` (`required-features = ["full"]`) intact.

2. **Runtime demo selection & unified factory (`cs-app`, `cs-cli`):**
   - Add `DataSourceConfig::Demo` in `cs-app/src/data_source.rs` (handling `resolve("demo", ...)` and `data_dir()` / `describe_dir_source()` cleanly).
   - Add `EarningsSourceConfig::Demo` in `cs-app/src/earnings_source.rs` (handling `Display` and accessors cleanly).
   - Add `EarningsSourceArg::Demo` in `cs-cli/src/args/earnings_source.rs`.
   - Delete both `compile_error!` guards in `cs-app/src/repository_factory.rs` and unify into one `impl RepositoryFactory` dispatching at runtime on `DataSourceConfig` and `EarningsSourceConfig` with per-vendor `#[cfg(feature = "...")]` arms returning explicit feature-disabled errors when requested without the feature compiled in.
   - In `cs-cli/src/config/builder.rs`, when `--data-source demo` is given without explicit `--earnings-file`, `--earnings-dir`, or `--earnings-source`, auto-default earnings to `EarningsSourceConfig::Demo`.

3. **Hermetic demo & `--no-system-config` (`PRG-10`):**
   - Add `--no-system-config` flag on `cs-cli/src/args/common.rs::GlobalArgs`.
   - Remove `#[cfg(test)]` from `BacktestConfigBuilder::without_system_config()` in `cs-cli/src/config/builder.rs`, and wire `if global.no_system_config { builder = builder.without_system_config(); }` in `BacktestCommand` and `MatrixCommand`.
   - Update `cs-cli/src/config/validation.rs::validate_data_presence` so `DataSourceConfig::Demo` and `EarningsSourceConfig::Demo` validate the fixtures directory (`DEMO_FIXTURES_DIR` or `./fixtures`) instead of `~/polygon/data` and `~/trading_project/nasdaq_earnings/data`.
   - Update `scripts/demo_command.sh` to invoke `--no-default-features` with `--data-source demo --no-system-config`.
   - Update `cs-cli/tests/demo_smoke.rs` to run with isolated empty temp `HOME` & `XDG_CONFIG_HOME` and cleared `FINQ_DATA_DIR`, `IB_DATA_DIR`, `EARNINGS_DATA_DIR`. Add a regression test placing a hostile `system.toml` (e.g. overriding `entry_hour = 9` and `min_market_cap = 999_999_999_999_999`) inside temp `HOME/.config/cs/system.toml` and asserting `fixtures/demo_golden.txt` is unaffected with `--no-system-config`.
   - Update `scripts/check.sh` `demo_golden()` to `cargo test -q --no-default-features -p cs-cli --test demo_smoke`.
   - Update `README.md`, `CONSTRAINTS.md`, `docs/adr/0002-demo-is-first-class.md`, `docs/adr/0013-vendors-only-at-the-boundary.md`, and `docs/architecture/bounded-context-map.md`.

## Acceptance & Pro Validator Gate

Dispatch a **read-only Pro-model validator** (`Model: "pro"`) verifying:
- Red→green proof recorded for `LAY-03` and `PRG-10`.
- All 4 feature matrices pass:
  - `cargo test --workspace` (runs `demo_smoke` too)
  - `cargo test --no-default-features -p cs-cli --test demo_smoke`
  - `cargo check --workspace --all-features`
  - `cargo check -p cs-app --no-default-features --features finq`
- Hostile `system.toml` + empty-`HOME` test passes and fails without `--no-system-config`.
- `fixtures/demo_golden.txt` is byte-identical (`git diff fixtures/demo_golden.txt` is empty).
- `scripts/check.sh full` passes (and `git diff` stays minimal — zero unnecessary demo redesign).
- Loop until validator returns **PASS**, then commit on `chore/believable-gates` and update `../STATUS.md`.
