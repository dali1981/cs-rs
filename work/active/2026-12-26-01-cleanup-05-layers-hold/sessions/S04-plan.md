# Execution Plan: S04 — Unified `cs-app` run facade, config layering, and CLI thinning

- **Session Card:** [`S04-app-facade-config-layering-and-cli-thinning.md`](S04-app-facade-config-layering-and-cli-thinning.md)
- **Implements Spec:** [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md) (`R4`, `R7`; `D5 = A` approved 2026-12-28)
- **State:** `Committed`
- **Target Branch:** `refactor/layers-hold` (planning worktree branch `worktree-bridge-cse_01AZi7LPemLuNBKogkpBDGew`)
- **Base Commit:** `d97673b40b6136491ed854a9f04a8ab42ac9e345` (`d97673b`, S03; initiative branch cut from `0c283bd`)
- **Numbers Move:** No (`fixtures/demo_golden.txt` SHA-256 remains `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` — verified from `cs-cli/tests/demo_smoke.rs:150-156` that `demo_smoke` slices stdout starting at `"Results:"`, so removing the `D5 = A` banner does not alter `fixtures/demo_golden.txt`; `configs/reference.toml` baseline must remain identical)
- **Roles:**
  - **Planner:** Gemini Neon (2026-12-28)
  - **Implementer:** Claude Sonnet 5.6 (2026-12-29)
  - **Validator:** Gemini Neon (2026-12-29)

---

## Owner Decisions

Initiative-level decision **`D5 = A`** was approved on 2026-12-28 (see [`SPEC-layers-hold.md`](../../../specs/SPEC-layers-hold.md)): remove the `"Calendar Spread Backtest - Rust Edition"` stdout banner completely from `cs-cli/src/main.rs`.

Three session-local design choices were approved by the owner on 2026-12-29 (recorded by the Implementer session from the owner's message: "I validated the plan with the default recommendation from the planner"):

| ID | Question | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D-S04-1` | `cs_app::run_matrix` needs `cs_strategy::{VehicleSpec, SignalSpec, RuleEvaluator}` to construct the signal and validate matrix vehicles (`cs-strategy` is already a transitive dependency of `cs-app` via `cs-backtest`). How should `cs-app` access these types? | **A:** Add `cs-strategy = { workspace = true }` directly to `cs-app/Cargo.toml` and add `"cs-strategy"` to `ALLOWED_INTERNAL_DEPS["cs-app"]` in `scripts/check_dependencies.py` (updating `Cargo.lock` with one internal edge, zero new external crates).<br>**B:** Re-export `VehicleSpec`, `SignalSpec`, and `RuleEvaluator` from `cs-backtest` so `cs-app`'s direct dependency list does not change. | **A** (cleanest composition-root boundary: `cs-strategy` is already in `cs-app`'s allowed transitive closure, avoids widening `cs-backtest`'s public re-exports, and keeps `cs-app` explicit about its direct inputs) | `A` |
| `D-S04-2` | When routing `atm-iv` and `pricing-study` through `AppConfig` layering (`PRG-07`), should they also gain `--conf`, `--data-source` (`DataSourceArg`), and `--ib-data-dir` (plus layering `[pricing] model` for `pricing-study`), or only read `system.toml` / `[paths] data_dir`? | **A:** Add `--conf` (`-c`), `--data-source` (`DataSourceArg`, default `finq`), and `--ib-data-dir` to both `AtmIvArgs` and `PricingStudyArgs`; route both through a shared `load_app_config` helper respecting `--no-system-config` and `[paths] data_dir` (defaulting to `cs_app::default_data_dir()` when unset); make `PricingStudyArgs::pricing_model: Option<PricingModelArg>` so `[pricing] model` from TOML layers below `--pricing-model`.<br>**B:** Add only `--conf` to `AtmIvArgs` and `PricingStudyArgs` and resolve `[paths] data_dir` via `AppConfig` into `DataSourceConfig::for_data_dir(...)` with no `--data-source` flag. | **A** (gives all subcommands identical `AppConfig` + `DataSourceConfig` layering and lets `pricing-study` / `atm-iv` work with `ib` or `demo` sources without special cases) | `A` |
| `D-S04-3` | How narrow should `cs-cli/src/lib.rs` become (`PRG-13`), and how should `cs-cli/tests/backtest_config_boundary.rs` be handled? | **A:** Make all 8 internal modules in `cs-cli/src/lib.rs` private (`mod args; ...`), export only `pub async fn run() -> anyhow::Result<()>` (called by a thin `cs-cli/src/main.rs`), and move the 4 tests from `cs-cli/tests/backtest_config_boundary.rs` verbatim into a `cs-cli` unit test module (`cs-cli/src/config/boundary_tests.rs`, zero deleted tests/assertions; `demo_smoke.rs` and `read_failures_stay_loud.rs` already invoke the `cs` binary via `assert_cmd`).<br>**B:** Make all 8 `mod` declarations private in `cs-cli/src/lib.rs`, export `pub async fn run()`, and keep `cs-cli/tests/backtest_config_boundary.rs` as an integration test via minimal `pub use` re-exports (`args::{BacktestArgs, CommonRunArgs, GlobalArgs}`, `cli::{Cli, Commands}`, `config::{validate_run_input, BacktestConfigBuilder}`). | **A** (truly closes `PRG-13` with a 1-function public surface on `cs-cli` while preserving 100% of boundary tests; note: Implementer must first verify via `rg` that no other integration test or crate imports `cs_cli::*`) | `A` |

---

## Finding Provenance & Phase 0 Discovery

### Finding Provenance

| Finding | Source Report | Layer / Crate | Live Status (Verified 2026-12-28) |
|---|---|---|---|
| `PRG-02` | [`06-program-library-examples-and-python.md`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L131) | `cs-app`, `cs-cli` | `cs-app` provides `RepositoryFactory` and `UseCaseFactory`, but has no high-level run facade (`run_backtest`, `run_matrix`, `run_pricing_study`). Matrix orchestration (`infer_signal_name`, `with_default_min_exit_dte(1)`, `timing_spec()`, `validate_for_matrix_vehicles(&vehicles)`, `build_rules_config()`, `SignalSpec::new(...)`) still lives in `cs-cli/src/commands/matrix.rs:55-85,155-205`. Default path functions (`default_finq_dir`, `default_earnings_dir`) are private in `cs-app`, so `cs-cli/src/config/app.rs:256-267` duplicates `~/polygon/data` and `~/trading_project/nasdaq_earnings/data`. |
| `APP-14` | [`05-application-layer-usecases-and-data-adapters.md`](../../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L340) | `cs-data`, `cs-app`, `cs-cli` | `DemoOptionsRepository::default()` (`cs-data/src/demo_repos.rs:73-79`), `DemoEquityRepository::default()` (`:265-270`), and `DemoEarningsRepository::default()` (`:421-426`) still panic via `.expect(...)`. `cs-cli/src/commands/pricing_study.rs:72` still wires `RepositoryFactory::create_market_data_repos(&data_source, Duration::minutes(15))` directly with a literal `15`. |
| `PRG-07` | [`06-program-library-examples-and-python.md`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L178) | `cs-cli` | `atm-iv` (`cs-cli/src/commands/atm_iv.rs:62-72`) and `pricing-study` (`cs-cli/src/commands/pricing_study.rs:63-71`) bypass `AppConfig` layering entirely: they ignore `system.toml`, `--no-system-config`, `--conf`, `[paths] data_dir`, and default `~/polygon/data`, requiring `--data-dir` or `FINQ_DATA_DIR`. |
| `PRG-13` | [`06-program-library-examples-and-python.md`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L235) | `cs-cli` | `cs-cli/src/lib.rs:1-8` exports all 8 internal modules (`args`, `cli`, `cli_args`, `commands`, `config`, `display`, `output`, `parsing`) as `pub`. |
| `PRG-15` | [`06-program-library-examples-and-python.md`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L245) | `cs-cli` | `--data-source` in `cs-cli/src/args/backtest.rs:20` and `cs-cli/src/args/matrix.rs:34` is a free `String` (`default_value = "finq"`) validated only at runtime in `DataSourceConfig::resolve`. `cs-cli/src/main.rs:28-34` prints `"Calendar Spread Backtest - Rust Edition"` + blank line to stdout on every command (`D5 = A` approved to remove). |
| `PRG-16` | [`06-program-library-examples-and-python.md`](../../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L249) | `cs-cli` | `BacktestArgs` (`cs-cli/src/args/backtest.rs:14-109`) and `MatrixArgs` (`cs-cli/src/args/matrix.rs:27-160`) duplicate 23 identical fields/flattened groups; `MatrixArgs::to_backtest_args` (`:247-291`) manually copies all of them field by field; `BacktestConfigBuilder::build_cli_overrides` (`cs-cli/src/config/builder.rs:254-485`) manually copies every flag into `CliOverrides` without an automated clap `Arg` coverage test. |

### Verified `file:line` Inventory

#### 1. `cs-app` Facade & Default Path Resolution (`PRG-02`, `APP-14`)
- **`cs-app/src/data_source.rs:5-15`:** private `fn default_finq_dir() -> PathBuf` reads `FINQ_DATA_DIR` else `$HOME/polygon/data`.
- **`cs-app/src/earnings_source.rs:45-55`:** private `fn default_earnings_dir() -> PathBuf` reads `EARNINGS_DATA_DIR` else `$HOME/trading_project/nasdaq_earnings/data`.
- **`cs-cli/src/config/app.rs:256-267`:** `PathsConfig::default()` duplicates `dirs::home_dir()...join("polygon/data")` and `.join("trading_project/nasdaq_earnings/data")` (pure home defaults without reading env vars, because clap's `env = ...` puts `FINQ_DATA_DIR`/`EARNINGS_DATA_DIR` at CLI-override priority above TOML `[paths]`).
- **`cs-app/src/use_case_factory.rs:11-13`:** already defines `fn default_max_bar_age() -> chrono::Duration` using `cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES`.
- **`cs-cli/src/commands/backtest.rs:94-100`:** calls `UseCaseFactory::create_backtest` + `.execute().await`.
- **`cs-cli/src/commands/matrix.rs:55-85,155-205`:** owns `infer_signal_name`, magic `with_default_min_exit_dte(1)`, `config.timing_spec()`, `config.validate_for_matrix_vehicles(&vehicles)`, `config.build_rules_config()`, `SignalSpec::new(signal_name, RuleEvaluator::new(rules_cfg))`, `UseCaseFactory::create_matrix_backtest`, and `.execute_vehicle_matrix(&signal, &vehicles).await`.
- **`cs-cli/src/commands/pricing_study.rs:70-74`:** calls `RepositoryFactory::create_market_data_repos(&data_source, Duration::minutes(15))?` and `pricing_study::run(&cfg, options.as_ref(), equity.as_ref()).await?`.

#### 2. `Demo*::default()` Panics (`APP-14`)
- **`cs-data/src/demo_repos.rs:73-79`:** `impl Default for DemoOptionsRepository` (`.expect(...)`).
- **`cs-data/src/demo_repos.rs:265-270`:** `impl Default for DemoEquityRepository` (`.expect(...)`).
- **`cs-data/src/demo_repos.rs:421-426`:** `impl Default for DemoEarningsRepository` (`.expect(...)`).
- **`cs-app/src/repository_factory.rs:34,65,112`:** already uses fallible `DemoOptionsRepository::new()`, `DemoEquityRepository::new()`, and `DemoEarningsRepository::new()`.

#### 3. CLI Args, `CommonRunArgs`, `--data-source` Enum & Banner (`PRG-15`, `PRG-16`, `D5 = A`)
- **`cs-cli/src/args/backtest.rs:14-109`:** `BacktestArgs` (23 shared fields/groups + `output` + `strategy`).
- **`cs-cli/src/args/matrix.rs:27-160`:** `MatrixArgs` (same 23 shared fields/groups + `output` + matrix-specific fields).
- **`cs-cli/src/args/matrix.rs:247-291`:** `MatrixArgs::to_backtest_args(&self) -> BacktestArgs` (to be deleted).
- **`cs-cli/src/config/builder.rs:15-24,35-44,113-195,254-485`:** `BacktestConfigBuilder` stores `args: Option<BacktestArgs>` and manually maps fields into `CliOverrides`.
- **`cs-cli/src/main.rs:28-34`:** prints `"Calendar Spread Backtest - Rust Edition"` + blank line to stdout (`use console::style;` at `:5` becomes unused once removed).
- **`cs-cli/tests/demo_smoke.rs:150-156`:** slices stdout starting at `stdout.find("Results:")` — verified that removing the banner does not affect `fixtures/demo_golden.txt`.

#### 4. `AppConfig` Layering for `atm-iv` and `pricing-study` (`PRG-07`)
- **`cs-cli/src/args/atm_iv.rs:8-56`:** `AtmIvArgs` has no `--conf`, `--data-source`, or `--ib-data-dir`.
- **`cs-cli/src/commands/atm_iv.rs:62-72,96`:** reads `self.global.data_dir` or `FINQ_DATA_DIR` directly, ignoring `AppConfig` / `system.toml` / `--no-system-config`.
- **`cs-cli/src/args/pricing_study.rs:9-54`:** `PricingStudyArgs` has no `--conf`, `--data-source`, or `--ib-data-dir`; `pricing_model` has `default_value = "sticky-moneyness"`.
- **`cs-cli/src/commands/pricing_study.rs:63-74`:** reads `self.global.data_dir` directly, ignoring `AppConfig` / `system.toml` / `--no-system-config`.

#### 5. `cs-cli/src/lib.rs` Visibility (`PRG-13`)
- **`cs-cli/src/lib.rs:1-8`:** all 8 modules are `pub mod`.
- **`cs-cli/src/main.rs:8-13,60-71`:** imports `cs_cli::args::*`, `cs_cli::cli::*`, `cs_cli::commands::*`.
- **`cs-cli/tests/backtest_config_boundary.rs:20-23`:** imports `cs_cli::args::GlobalArgs`, `cs_cli::cli::{Cli, Commands}`, `cs_cli::config::{validate_run_input, BacktestConfigBuilder}`.
- **`cs-cli/tests/demo_smoke.rs`** and **`cs-cli/tests/read_failures_stay_loud.rs`:** invoke `Command::cargo_bin("cs")` only — zero `cs_cli::` imports.

### Unverified in Headless Planning (Implementer Preflight Checks)

Because this plan was written in a headless environment without shell access, the Implementer **must** verify the following before editing code:

1. **All `Demo*::default()` callers:** run `rg -n 'Demo(Options|Equity|Earnings)Repository::default|Default::default' cs-*/` to confirm no production code, test, or example calls `Demo*::default()` (update any test caller to `::new().unwrap()`).
2. **All `cs_cli::` callers and `cs-cli/tests/` inventory:** list `cs-cli/tests/` and run `rg -n 'cs_cli::|use cs_cli' .` across the entire repo to confirm whether any other integration test, example, or crate besides `cs-cli/src/main.rs` and `cs-cli/tests/backtest_config_boundary.rs` imports `cs_cli::*`.
3. **All callers of `BacktestArgs`, `MatrixArgs`, `to_backtest_args`, and `BacktestConfigBuilder::from_args`:** run `rg -n 'to_backtest_args|BacktestConfigBuilder::from_args|BacktestArgs\s*\{|MatrixArgs\s*\{' cs-cli/` to inventory every test fixture (including `cs-cli/src/config/builder/tests.rs` and `cs-cli/src/args/matrix.rs` unit tests) that constructs or accesses these structs.
4. **Existing `atm-iv`, `pricing-study`, and banner tests:** run `rg -n 'Calendar Spread Backtest|AtmIvCommand|PricingStudyCommand|Data directory not specified' cs-cli/` to confirm whether any existing test asserts the removed banner or asserts that `atm-iv`/`pricing-study` fail without `--data-dir`.
5. **Baseline gate & parity:** run `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full` (or `fast`) and `shasum -a 256 fixtures/demo_golden.txt` to confirm the starting tree is green on `d97673b`.

---

## Implementation Plan (Logical Steps)

*(Exact details of Steps 2, 4, and 5 will be locked once `D-S04-1`, `D-S04-2`, and `D-S04-3` are approved; steps below reflect the recommended `A` options.)*

### Step 1 — Preflight Scans & Red-Phase Tests + Architecture Guards
1. Run the 5 preflight `rg` / `ls` checks listed in *Unverified in Headless Planning* and record any unexpected callers before editing.
2. Add red-phase architecture guards to `scripts/check_arch.sh` (under Section 3):
   - `prod_code_check "no Default impl on Demo repositories" 'impl\s+Default\s+for\s+Demo(Options|Equity|Earnings)Repository' cs-data/src/demo_repos.rs`
   - `prod_code_check "no literal 15-minute bar age in cs-cli" 'Duration::minutes\(\s*15\s*\)' cs-cli/src/`
   - `prod_code_check "no Calendar Spread Backtest banner in cs-cli" 'Calendar Spread Backtest - Rust Edition' cs-cli/src/`
   - `prod_code_check "no MatrixArgs::to_backtest_args" '\bfn\s+to_backtest_args\b' cs-cli/src/`
   - `prod_code_check "no infer_signal_name in cs-cli" '\bfn\s+infer_signal_name\b' cs-cli/src/`
   - `prod_code_check "no pub mod in cs-cli lib.rs" '^\s*pub\s+mod\b' cs-cli/src/lib.rs`
   - Run `bash scripts/check_arch.sh` and record all 6 red-phase failures.
3. Write failing red-phase tests in `cs-cli`:
   - **Clap `Arg` coverage test:** introspect `BacktestArgs::augment_args(clap::Command::new("backtest"))` and `MatrixArgs::augment_args(clap::Command::new("matrix"))`, verifying every `Arg` id either visibly alters the resolved `(BacktestConfig, DataSourceConfig, EarningsSourceConfig)` when supplied on the CLI or is in an explicit, minimal non-config allow-list (`conf`, `output`, `drops_output`, `daily_marks_output`, `vehicles`, `wing_*`, `body_*`, `signal_name`, `help`, `version`), AND verifying `--data-source` rejects invalid values at clap parse time (`ValueEnum`).
   - **`AppConfig` layering test for `atm-iv` and `pricing-study`:** verify that `system.toml` < `--conf` < CLI `--data-dir` (and `--no-system-config` ignoring `system.toml`, plus `--conf` `[pricing] model` < `--pricing-model` for `pricing-study`) resolve the expected `DataSourceConfig` and `PricingModel` without requiring `--data-dir` / `FINQ_DATA_DIR`.
   - Run `cargo test -p cs-cli --features experimental-cli` and record exact red-phase failures.

### Step 2 — `cs-app` High-Level Run Facade, Default Paths & `Demo*::default()` Removal (`PRG-02`, `APP-14`)
1. **Default path resolution in `cs-app`:**
   - In `cs-app/src/data_source.rs`: expose `pub fn default_data_dir_path() -> PathBuf` (pure `$HOME/polygon/data` fallback, no env lookup — for `AppConfig` Layer 1 `PathsConfig::default()`) and `pub fn default_finq_data_dir() -> PathBuf` (`FINQ_DATA_DIR` else `default_data_dir_path()` — used by `DataSourceConfig::default()`).
   - In `cs-app/src/earnings_source.rs`: expose `pub fn default_earnings_dir_path() -> PathBuf` (pure `$HOME/trading_project/nasdaq_earnings/data` fallback) and `pub fn default_earnings_dir() -> PathBuf` (`EARNINGS_DATA_DIR` else `default_earnings_dir_path()` — used by `EarningsSourceConfig::default()` and serde default).
   - Re-export these path helpers from `cs-app/src/lib.rs`.
   - Update `cs-cli/src/config/app.rs` `PathsConfig::default()` to call `cs_app::default_data_dir_path()` and `cs_app::default_earnings_dir_path()` (eliminating duplicated path literals).
2. **Add `cs-app/src/run.rs` (high-level run facade) and re-export from `cs-app/src/lib.rs`:**
   - Per `D-S04-1 = A`: add `cs-strategy = { workspace = true }` to `cs-app/Cargo.toml` and `"cs-strategy"` to `ALLOWED_INTERNAL_DEPS["cs-app"]` in `scripts/check_dependencies.py` (update `Cargo.lock` once via `cargo check`, verifying zero external crate changes).
   - Export `pub const DEFAULT_MATRIX_MIN_EXIT_DTE: i64 = 1;`.
   - Move `pub fn infer_signal_name(spec: &TradingPeriodSpec) -> String` from `cs-cli/src/commands/matrix.rs:55-85` into `cs-app/src/run.rs` (with unit tests covering all 5 `TradingPeriodSpec` variants).
   - Add `pub fn resolve_matrix_signal(config: &BacktestConfig, signal_name: Option<String>) -> Result<SignalSpec>` (calls `config.timing_spec()`, `config.build_rules_config()`, infers name if `None`, builds `SignalSpec::new(name, RuleEvaluator::new(rules_cfg))`).
   - Add `pub async fn run_backtest(config: BacktestConfig, data_source: &DataSourceConfig, earnings_source: &EarningsSourceConfig) -> Result<BacktestResult<StructuredTradeResult>>`:
     - Wires `UseCaseFactory::create_backtest(config, data_source, earnings_source)?` and executes `.execute().await`.
   - Add `pub async fn run_matrix(config: BacktestConfig, vehicles: &[VehicleSpec], signal_name: Option<String>, data_source: &DataSourceConfig, earnings_source: &EarningsSourceConfig) -> Result<MatrixBacktestResult>`:
     - Validates `config.validate_for_matrix_vehicles(vehicles)?`, builds `SignalSpec` via `resolve_matrix_signal(&config, signal_name)?`, wires `UseCaseFactory::create_matrix_backtest(config, data_source, earnings_source)?`, and calls `.execute_vehicle_matrix(&signal, vehicles).await`.
   - Add `pub async fn run_pricing_study(config: &StudyConfig, data_source: &DataSourceConfig) -> Result<(Vec<cs_studies::pricing_study::Row>, cs_studies::pricing_study::StudyCounts)>`:
     - Wires `RepositoryFactory::create_market_data_repos(data_source, default_max_bar_age())?` (using `cs_domain::DEFAULT_MAX_OPTION_BAR_AGE_MINUTES`, no literal `15`) and calls `cs_studies::pricing_study::run(config, options.as_ref(), equity.as_ref()).await`.
   - Add unit tests in `cs-app/src/run.rs` covering `infer_signal_name`, `run_backtest` on `DataSourceConfig::Demo` + `EarningsSourceConfig::Demo`, and `run_matrix` validation rejection of invalid matrix configs.
3. **Remove panicking `Demo*::default()` impls (`APP-14`):**
   - Delete `impl Default for DemoOptionsRepository` (`cs-data/src/demo_repos.rs:73-79`), `impl Default for DemoEquityRepository` (`:265-270`), and `impl Default for DemoEarningsRepository` (`:421-426`).
   - Update any callers found in Step 1 preflight to use `::new()`.
4. **Delegate `cs-cli` commands to `cs-app` facade:**
   - `cs-cli/src/commands/backtest.rs`: call `cs_app::run_backtest(config, &data_source, &earnings_source).await`.
   - `cs-cli/src/commands/matrix.rs`: remove local `infer_signal_name`, use `cs_app::DEFAULT_MATRIX_MIN_EXIT_DTE`, `cs_app::resolve_matrix_signal` (for pre-run display if needed), and `cs_app::run_matrix(config, &vehicles, self.args.signal_name.clone(), &data_source, &earnings_source).await`.
   - `cs-cli/src/commands/pricing_study.rs`: replace `RepositoryFactory::create_market_data_repos(&data_source, Duration::minutes(15))` + `pricing_study::run(...)` with `cs_app::run_pricing_study(&cfg, &data_source).await?`.

### Step 3 — `DataSourceArg` ValueEnum, `CommonRunArgs`, Delete `MatrixArgs::to_backtest_args` & Banner Removal (`PRG-15`, `PRG-16`, `D5 = A`)
1. **Add `DataSourceArg` ValueEnum (`PRG-15`):**
   - Create `cs-cli/src/args/data_source.rs` with `#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, ValueEnum)] pub enum DataSourceArg { #[default] Finq, Ib, Demo }` and `as_str(&self) -> &'static str` / `into_data_source_config(self, data_dir: PathBuf, ib_data_dir: Option<PathBuf>) -> Result<DataSourceConfig>` delegating to `DataSourceConfig::resolve`.
   - Export `DataSourceArg` from `cs-cli/src/args/mod.rs`.
2. **Extract `CommonRunArgs` (`PRG-16`):**
   - Create `cs-cli/src/args/common_run.rs` (or place in `cs-cli/src/args/common.rs`) containing all 23 shared run fields/flattened groups currently duplicated across `BacktestArgs` and `MatrixArgs`:
     `conf`, `data_source: DataSourceArg`, `ib_data_dir`, `earnings_source`, `earnings_dir`, `earnings_file`, `start`, `end`, `symbols`, `pricing_model`, `fill_policy`, `missing_quote_policy`, `deep_itm_policy`, `calendar_arb_policy`, `vol_model`, `strike_match_mode`, `no_parallel`, plus flattened `timing`, `selection`, `hedging`, `attribution`, `rules`, `metrics`.
   - Flatten `#[command(flatten)] pub common: CommonRunArgs` into both `BacktestArgs` (leaving only `output` + `strategy`) and `MatrixArgs` (leaving only `output` + matrix-specific fields).
   - Delete `MatrixArgs::to_backtest_args`.
   - Update `BacktestConfigBuilder` (`cs-cli/src/config/builder.rs`) to accept `&CommonRunArgs` plus optional `&StrategyArgs` (e.g., `from_common(&CommonRunArgs)` and `from_args(&BacktestArgs)` delegating to `from_common(&args.common).with_strategy(&args.strategy)`), and move per-group override mapping (`to_cli_timing`, `to_cli_selection`, `to_cli_strategy`, `to_cli_hedging`, `to_cli_attribution`, `to_cli_metrics`, `to_cli_pricing`) onto the arg groups so `builder.rs` no longer hand-copies every leaf field.
   - Update `BacktestCommand`, `MatrixCommand`, and tests (`cs-cli/src/args/matrix.rs`, `cs-cli/src/config/builder/tests.rs`, `cs-cli/tests/backtest_config_boundary.rs`) to use `args.common.*` and `BacktestConfigBuilder::from_common(&self.args.common)`.
3. **Remove stdout banner (`PRG-15`, `D5 = A`):**
   - Delete the `"Calendar Spread Backtest - Rust Edition"` `println!` + trailing `println!()` from `cs-cli/src/main.rs:28-34` (and remove unused `use console::style;`).
   - Add an assertion in `cs-cli/tests/demo_smoke.rs` verifying stdout does not contain `"Calendar Spread Backtest - Rust Edition"`.

### Step 4 — Route `atm-iv` and `pricing-study` Through `AppConfig` Layering (`PRG-07`)
1. Add a shared helper in `cs-cli/src/config/app.rs` (e.g., `pub fn load_app_config(global: &GlobalArgs, conf_files: &[PathBuf], cli_overrides: CliOverrides) -> Result<AppConfig>`) that applies `global.data_dir` into `cli_overrides.paths`, respects `global.no_system_config`, and loads `AppConfig` through the exact same `load_config_with_base` / `load_config_with_system_and_base` pipeline used by `BacktestConfigBuilder`.
2. Per `D-S04-2 = A`:
   - In `cs-cli/src/args/atm_iv.rs`: add `#[arg(long, short = 'c')] pub conf: Vec<PathBuf>`, `#[arg(long, value_enum, default_value_t = DataSourceArg::Finq)] pub data_source: DataSourceArg`, and `#[arg(long, env = "IB_DATA_DIR")] pub ib_data_dir: Option<PathBuf>`.
   - In `cs-cli/src/commands/atm_iv.rs`: resolve `AppConfig` via `load_app_config(&self.global, &self.args.conf, CliOverrides::default())?` and `DataSourceConfig` via `self.args.data_source.into_data_source_config(app_config.paths.data_dir, self.args.ib_data_dir.clone())?`.
   - In `cs-cli/src/args/pricing_study.rs`: add `conf`, `data_source`, `ib_data_dir`, and change `pub pricing_model: Option<PricingModelArg>` (dropping `default_value = "sticky-moneyness"` so TOML `[pricing] model` layers below CLI `--pricing-model` and falls back to `PricingModel::default()` = `StickyMoneyness`).
   - In `cs-cli/src/commands/pricing_study.rs`: resolve `AppConfig` via `load_app_config` (passing `pricing.model` override if `self.args.pricing_model.is_some()`), derive `pricing_model: app_config.pricing.model` and `data_source` from `app_config.paths.data_dir`, and call `cs_app::run_pricing_study(&cfg, &data_source).await?`.
3. Verify the Step 1 red-phase `AppConfig` layering tests for `atm-iv` and `pricing-study` now pass.

### Step 5 — Narrow `cs-cli/src/lib.rs` Public Surface (`PRG-13`)
1. Per `D-S04-3 = A`:
   - Change all 8 `pub mod` declarations in `cs-cli/src/lib.rs` to private `mod` declarations.
   - Move the CLI dispatch logic (`run()` async entrypoint, logging init, command match, and handler dispatch) into `cs-cli/src/lib.rs` as `pub async fn run() -> anyhow::Result<()>` (keeping `cs-cli/src/main.rs` as a minimal `#[tokio::main] async fn main() -> anyhow::Result<()> { cs_cli::run().await }`).
   - Move the 4 tests in `cs-cli/tests/backtest_config_boundary.rs` verbatim into `cs-cli/src/config/boundary_tests.rs` (wired via `#[cfg(test)] mod boundary_tests;` in `cs-cli/src/config/mod.rs`) and delete `cs-cli/tests/backtest_config_boundary.rs` (state the exact test relocation in the eventual commit message per `CONSTRAINTS.md`; zero deleted tests or weakened assertions).
   - *(If owner chooses `D-S04-3 = B` instead, keep `cs-cli/tests/backtest_config_boundary.rs` and add minimal `pub use` re-exports in `cs-cli/src/lib.rs`.)*

### Step 6 — Architecture Guards & Gate Updates
1. Verify all 6 new guards in `scripts/check_arch.sh` pass (`no Default impl on Demo repositories`, `no literal 15-minute bar age in cs-cli`, `no Calendar Spread Backtest banner in cs-cli`, `no MatrixArgs::to_backtest_args`, `no infer_signal_name in cs-cli`, `no pub mod in cs-cli lib.rs`).
2. Confirm `scripts/check_dependencies.py` and `scripts/test_check_dependencies.py` pass with `"cs-strategy"` in `ALLOWED_INTERNAL_DEPS["cs-app"]` (per `D-S04-1 = A`).
3. Confirm `Cargo.lock` diff contains only the internal `cs-app -> cs-strategy` edge (zero new external crate downloads).

---

## Strict Scope Boundaries & Non-Goals

Do **NOT** touch the following in S04:
- **`cs-python` (`PRG-12`, `D2 = A`):** do not modify `cs-python` in S04; aligning `cs-python` to call `cs_app::run_backtest` / `default_earnings_dir` with `10:00/15:45` defaults, `#[pyo3(name = ...)]`, and `pyproject.toml` belongs to **S05**.
- **Domain serde & `cs-domain` cleanup (`DOM-13`, `LAY-10`, `D3 = B`):** do not touch `DeltaComputation`, `HedgeStrategy`, `cs-domain/src/lib.rs` glob re-exports, or `YEAR_DAYS` — belongs to **S05**.
- **Runnable library examples (`PRG-14`):** belongs to **S06**.
- **`[matrix]` or `[research]` TOML sections:** do not add new TOML sections to `AppConfig` in S04 (`#[serde(deny_unknown_fields)]` and existing `configs/*.toml` stay backward-compatible).
- **`cs-cli/src/commands/investment.rs` and `cs-cli/src/output/` reporting maths:** already completed in S02–S03; do not refactor in S04.
- **`cs-cli/src/commands/{analyze,price,earnings}.rs` experimental stubs or `atm_iv --plot`:** out of scope for S04 (`PRG-05` is not assigned to S04).

---

## Verification & Parity Checklist

1. **Targeted tests:**
   - `cargo test -p cs-data --no-fail-fast`
   - `cargo test -p cs-app --no-fail-fast`
   - `cargo test -p cs-app --no-default-features --no-fail-fast`
   - `cargo test -p cs-cli --features experimental-cli --no-fail-fast`
   - `cargo test --no-default-features -p cs-cli --test demo_smoke`
2. **Full repo gate (must exit `0` with zero new warnings, `#[allow]`, or `#[ignore]`):**
   - `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full`
3. **Golden demo parity:**
   - `shasum -a 256 fixtures/demo_golden.txt` equals `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (and `demo_smoke` passes inside `check.sh full`, plus confirms banner is absent from stdout).
4. **Reference-run parity (`configs/reference.toml`):**
   - Run `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel` and confirm exact match against [`../STATUS.md`](../STATUS.md): `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe (per trade) `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, `premium`/`capital-required` `$1969.85` (`8/8`).
5. **Lockfile hygiene:**
   - `git diff Cargo.lock` contains only the internal `cs-app -> cs-strategy` edge (per `D-S04-1 = A`), with zero new external crates.

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6, 2026-12-29.
- **Git state:** `HEAD` is still `d97673b40b6136491ed854a9f04a8ab42ac9e345` (the Base Commit). Every change is uncommitted; nothing was staged.
- **Decisions:** the plan was still `Draft` with `OPEN` rows when this session started. The owner's message ("I validated the plan with the default recommendation from the planner") was recorded as `D-S04-1 = A`, `D-S04-2 = A`, `D-S04-3 = A`, and the state was set to `Approved` before any code edit.
- **Preflight findings:** no caller of `Demo*::default()`; only `cs-cli/src/main.rs` and `tests/backtest_config_boundary.rs` imported `cs_cli`; no test asserted the banner or the old "Data directory not specified" error. Baseline `check.sh full` on `d97673b` exited `0`.
- **Red-phase failure outputs:**
  - `check_arch.sh`: all 6 new guards failed (`impl Default for Demo*Repository` at `demo_repos.rs:73,229,385`; literal 15-minute age; banner; `to_backtest_args` at `args/matrix.rs:251`; `infer_signal_name` at `commands/matrix.rs:55`; 8 `pub mod` lines).
  - `unknown_data_source_is_rejected_by_clap`: `backtest accepted --data-source bogus`.
  - `config_layering`: `atm-iv: Error: Data directory not specified. Use --data-dir or set FINQ_DATA_DIR`.
  - `every_run_flag_reaches_the_configuration` **passed on the old code** (after its inputs were corrected). No flag was being dropped, so it is a regression lock, not a reproduction.
- **Files modified:**
  - Facade and paths: `cs-app/src/{run.rs (new),lib.rs,data_source.rs,earnings_source.rs,use_case_factory.rs}`, `cs-app/Cargo.toml`, `Cargo.lock`, `scripts/check_dependencies.py`, `cs-data/src/demo_repos.rs`.
  - CLI args and builder: `cs-cli/src/args/{common_run.rs,data_source.rs (new),backtest.rs,matrix.rs,mod.rs,timing,selection,strategy,hedging,attribution,metrics,rules,atm_iv,pricing_study}.rs`, `config/{builder.rs,builder/tests.rs,app.rs,mod.rs}`.
  - Commands: `commands/{backtest,matrix,atm_iv,pricing_study}.rs`.
  - Surface: `lib.rs`, `main.rs`, `output/backtest.rs`; `tests/backtest_config_boundary.rs` moved to `src/config/boundary_tests.rs` (same 4 tests; only import paths and `args.common.*` field paths changed).
  - Tests and guards: `config/arg_coverage_tests.rs` (new), `tests/config_layering.rs` (new), `tests/demo_smoke.rs`, `scripts/check_arch.sh`.
  - Docs: the moved test path in `docs/{ARCHITECTURE_AND_RUN_SPEC,execution_paths,run_contract}.md`; `STATUS.md`, `README.md`, the audit and the session card.
- **Verification and parity:**
  - `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full`: exit `0`.
  - `cargo test -p cs-cli --features experimental-cli`: 99 unit tests and all integration tests pass. `cargo test -p cs-app --no-default-features` and `demo_smoke` with `--no-default-features` pass.
  - `fixtures/demo_golden.txt` SHA-256 `2697015c…9c50a6c`, unchanged.
  - `configs/reference.toml`: 9 opportunities, 8 entered, 1 dropped (`SELECTION_FAILED`), win rate 50.00%, P&L `$66.55`, mean return -11.00%, Std Dev 93.70%, Sharpe -0.12, daily-normalized -1.37, profit factor 1.11, `$1969.85` (8/8). Matches `STATUS.md`.
  - `Cargo.lock`: one added line, the `cs-app -> cs-strategy` edge.
- **Deviations:**
  - `resolve_matrix_signal` takes the vehicles and also runs `validate_for_matrix_vehicles`, so the CLI reports configuration errors before printing the run header, as before.
  - No shared `from_common(..).with_strategy(..)` method: `from_args` sets the strategy field directly.
  - `--data-source` accepts any letter case (`ignore_case`), as the old string parsing did.
  - `atm-iv` and `pricing-study` now print the resolved data source (and `pricing-study` the pricing model), which is what `config_layering` asserts.
  - Making modules private exposed dead code: removed `BacktestOutputHandler::display` and four unused arg re-exports; `has_rules`, `load_config_with_system` and `PricingStudyArgs` are now `cfg`-gated to their users.
- **Behaviour change to review:** `atm-iv` and `pricing-study` now read `system.toml`, so without `--data-dir` they default to `~/polygon/data` instead of failing, and `pricing-study` takes `[pricing] model` from TOML.
- **Out-of-scope observations:** `atm-iv --plot` still only prints "not yet implemented".

### Fix pass (2026-12-29, `session-execution-dev`, Claude Sonnet 5.6)

- **Git state:** `HEAD` is `ed02dc6`, not the Base Commit `d97673b`. That one commit is the owner's, adds the two skills and a review note, and touches no `.rs`, `Cargo.toml` or script file. All S04 changes are still uncommitted and unstaged.
- **Failing before the fix:** `warning: constant `IB` is never used` at `cs-cli/src/config/arg_coverage_tests.rs:33`; `rg` showed `default_finq_data_dir`, `default_earnings_dir` and `infer_signal_name` used only in their defining modules.
- **Blocking issue 1:** removed the unused `IB` constant.
- **Blocking issue 2:** the three functions are private again and no longer re-exported from `cs-app`. `default_data_dir_path` and `default_earnings_dir_path` stay public because `cs-cli` calls them. This departs from plan Step 2, which asked to re-export all the path helpers; S05 can make `default_earnings_dir` public when `cs-python` calls it.
- **Blocking issue 3:** moved the S04 audit note under section 4.
- **Verification:** `check.sh full` (`CHECK_BASE=0c283bd`) exit `0`; `cs-app` and `demo_smoke` with `--no-default-features` pass; test targets of `cs-app` and `cs-cli --features experimental-cli` show only the macOS linker warning; golden SHA-256 and the `configs/reference.toml` results are unchanged; `Cargo.lock` still differs by one line.
- **No `## Design` section:** the plan predates `session-execution-dev`; the Validator already audited the diff against the 12 rules directly.

---

## Validation Report

- **Validator:** Gemini Neon (2026-12-29, `session-execution-dev` — re-validation after fix pass)
- **Verdict:** `PASS`
- **Git state note:** All S04 changes remain uncommitted and unstaged. `HEAD` is `ed02dc6` (owner commit adding `.agents/skills/clean-design` and `.agents/skills/session-execution-dev`, one commit ahead of the plan's recorded `Base Commit` `d97673b`). Untracked `logs/` is present in the worktree and must not be staged on commit.
- **Prior blocking issues (all 3 resolved):**
  1. `cs-cli/src/config/arg_coverage_tests.rs`: unused `const IB` removed; zero Rust compiler warnings across all crates and test targets (including `cs-cli --features experimental-cli`).
  2. `cs-app/src/{data_source.rs,earnings_source.rs,run.rs,lib.rs}`: `default_finq_data_dir`, `default_earnings_dir`, and `infer_signal_name` are private `fn` again and removed from `cs-app/src/lib.rs` re-exports (`default_data_dir_path`, `default_earnings_dir_path`, `DEFAULT_MATRIX_MIN_EXIT_DTE`, `resolve_matrix_signal`, `run_backtest`, `run_matrix`, and `run_pricing_study` all have active production callers in `cs-cli`).
  3. `work/active/layers-hold/audits/AUDIT-layers-hold.md:31`: `- **S04 update (2026-12-29):**` moved under `### 4. Run Facade, Config Layering & CLI`.
- **Audit checklist:**
  - **Owner Decisions (`D5 = A`, `D-S04-1`–`D-S04-3`):** All 4 implemented faithfully (`D5 = A` banner deleted in `cs-cli/src/main.rs` and asserted absent in `cs-cli/tests/demo_smoke.rs:155-158`; `D-S04-1 = A` `cs-strategy` added to `cs-app/Cargo.toml:19`, `scripts/check_dependencies.py:54`, and `Cargo.lock` with 1 internal edge and 0 external crates; `D-S04-2 = A` `atm-iv` and `pricing-study` gain `--conf`, `--data-source`, `--ib-data-dir` and layer through `load_app_config` + `pricing_model: Option<PricingModelArg>`; `D-S04-3 = A` all 8 `cs-cli/src/lib.rs` modules private, `pub async fn run()` exported, and all 4 tests from `cs-cli/tests/backtest_config_boundary.rs` moved verbatim into `cs-cli/src/config/boundary_tests.rs`).
  - **Spec Rules (`SPEC-layers-hold.md` `R4`, `R7`):** Both satisfied with zero Rust compiler warnings, zero new `#[allow]`/`#[ignore]`/stubs, and exact parity.
  - **Guards & Tests:** All 6 new `scripts/check_arch.sh:270-275` guards are production-only (`prod_code_check`), failed in red phase, and pass cleanly. `arg_coverage_tests.rs` and `tests/config_layering.rs` pass.
  - **Scope & Quality Bar:** Strict scope held (no `cs-python`, `cs-domain`, or example edits; no new TOML sections). `Cargo.lock` diff is a single internal line (`"cs-strategy"` under `cs-app`).
  - **Parity (`R7`):** Exact match on both `fixtures/demo_golden.txt` and `configs/reference.toml`.
  - **Docs & Links:** `STATUS.md`, `README.md`, `sessions/S04-*.md`, `audits/AUDIT-layers-hold.md`, and `docs/{ARCHITECTURE_AND_RUN_SPEC,execution_paths,run_contract}.md` are consistent with zero broken relative links.
- **`clean-design` checklist:**
  *Note: `S04-plan.md` predates `session-execution-dev` and has no `## Design` section; the diff is audited directly against all 12 `clean-design` rules.*

| Rule | Answer | Evidence |
|---|---|---|
| R1 | **yes** | Single owners in `cs-app/src/data_source.rs:6-17`, `cs-app/src/earnings_source.rs:46-57`, `cs-app/src/run.rs:13-44,94`, `cs-cli/src/args/common_run.rs:14`. Verified via `rg` across `cs-*/`, `scripts/`, `docs/` (`cs-python/src/backtest.rs:266` is pre-existing and assigned to S05). |
| R2 | **yes** | Deleted `MatrixArgs::to_backtest_args` (`cs-cli/src/args/matrix.rs`), `infer_signal_name` in `cs-cli/src/commands/matrix.rs`, `impl Default for Demo*Repository` (`cs-data/src/demo_repos.rs`), stdout banner (`cs-cli/src/main.rs`), `BacktestOutputHandler::display` (`cs-cli/src/output/backtest.rs`), and old `cs-cli/tests/backtest_config_boundary.rs`. |
| R3 | **yes** | `cs-cli/src/commands/{backtest.rs:94,matrix.rs:122-164,pricing_study.rs:72-82,atm_iv.rs:64-68}` parse/layer config, call `cs_app`, and print; `cs-cli/src/main.rs:4-5` only calls `cs_cli::run().await`. |
| R4 | **yes** | `cs-app/Cargo.toml:19` adds inward dep `cs-strategy` (already in transitive closure); `scripts/check_dependencies.py:54` passes 4/4 checks. Env access stays in `cs-app` and `cs-cli`. |
| R5 | **yes** | `DataSourceArg` `ValueEnum` (`cs-cli/src/args/data_source.rs:10-15`) rejects invalid providers at parse time; `Demo*::default()` panics removed in favor of fallible `::new()`; `resolve_matrix_signal` (`cs-app/src/run.rs:47-63`) validates before building `SignalSpec`. |
| R6 | **yes** | `cs-app/src/run.rs:47-98`, `cs-cli/src/config/app.rs:403-419`, and `cs-data/src/demo_repos.rs` propagate typed/contextual errors with no substituted values or `.expect()` panics. |
| R7 | **yes** | `cs-cli/src/config/arg_coverage_tests.rs:192-223` verifies every `backtest`/`matrix` flag reaches config; `cs-cli/tests/config_layering.rs:8-70` verifies `--conf`, `--data-dir`, `--no-system-config`, `--data-source`, and `--pricing-model` on `atm-iv`/`pricing-study`. |
| R8 | **n/a** | No trait/interface was added or changed in this diff. |
| R9 | **yes** | Exhaustive `match` on `TradingPeriodSpec` (`cs-app/src/run.rs:17-43`) and `DataSourceArg` (`cs-cli/src/args/data_source.rs:19-23`); clap introspection in `arg_coverage_tests.rs` panics on any unmapped new flag. |
| R10 | **yes** | `cs-app/src/run.rs` (high-level run facade), `cs-cli/src/args/common_run.rs` (shared run CLI flags), `cs-cli/src/args/data_source.rs` (`DataSourceArg` enum + conversion), `cs-cli/src/lib.rs` (private modules + single `run()` entrypoint), `cs-cli/src/main.rs` (binary shim). |
| R11 | **yes** | Verified via `rg` across `cs-app/` and `cs-cli/`: every new `pub` item (`default_data_dir_path`, `default_earnings_dir_path`, `DEFAULT_MATRIX_MIN_EXIT_DTE`, `resolve_matrix_signal`, `run_backtest`, `run_matrix`, `run_pricing_study`, `CommonRunArgs`, `DataSourceArg`, `cs_cli::run`) has a live production caller; unused `const IB` removed and internal helpers (`default_finq_data_dir`, `default_earnings_dir`, `infer_signal_name`) are private. |
| R12 | **yes** | All 6 new `scripts/check_arch.sh:270-275` guards, `unknown_data_source_is_rejected_by_clap`, and `config_layering` failed in red phase and pass now; all checks fail closed. |

- **Independent verification outputs:**
  - `CARGO_LOCKED=1 CHECK_BASE=0c283bd bash scripts/check.sh full`: exit `0` (`43 suites, 897 passed, 0 failed, 14 ignored (ceiling 15)`, `cs-cli --features experimental-cli`: 99 unit + 12 integration tests passed, `guard: ok`, zero Rust compiler warnings — only the standard macOS linker `__eh_frame` message).
  - `cargo test --locked -p cs-app --no-default-features --no-fail-fast`: 19 passed, 0 failed.
  - `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`: 3 passed, 0 failed.
  - `shasum -a 256 fixtures/demo_golden.txt`: `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (exact match).
  - `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`: `9` opportunities, `8` entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, `premium`/`capital-required` `$1969.85` (`8/8`), and no stdout banner (exact match to `STATUS.md`).
  - `git diff Cargo.lock`: single added line (`"cs-strategy"` under `cs-app`).
- **Blocking issues:** None.
- **Provisional review notes logged:** None (`atm-iv --plot` is already tracked under `PRG-05` in `work/review/2026-12-26/06-program-library-examples-and-python.md`).
