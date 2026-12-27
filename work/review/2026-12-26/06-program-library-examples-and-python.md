# Program vs library vs example vs script: CLI, Python, notebooks and docs

> **Review author (model): claude-sonnet-5-6 (Anthropic), via Hermes Agent** · 2026-12-26 · commit 3486ffb · full-codebase review

## Contents
1. [Two-minute summary](#two-minute-summary)
2. [How do I run X](#how-do-i-run-x)
3. [Current shape](#current-shape) (diagrams)
4. [Findings](#findings)
5. [Bins, examples, scripts: keep, move or delete](#bins-examples-scripts-keep-move-or-delete)
6. [Strengths](#strengths)
7. [Target layout](#target-layout)
8. [Order of work](#order-of-work)
9. [Scope and verification](#scope-and-verification)

## Two-minute summary

> - **The program boundary leaks.** The on-disk matrix schema (writer and reader), the research-stage policy presets, run wiring and part of the reporting maths live in `cs-cli`. `cs-python` does not depend on `cs-cli`, so Python and notebooks redo this work.
> - **There is no single entry point to the engine.** The CLI, Python and each CLI subcommand assemble a run differently and read different defaults and config layers.
> - **The documentation has drifted badly.** Most config files named in `configs/README.md` and `examples/configs/README.md` do not exist, and the README "Full Usage Example" command does not run.
> - **Dead surface.** Three subcommands are stubs, two feature-gated binaries do not compile, and the `cs-python` Rust tests can never run.
> - **What works well.** The default CLI surface is small and tested, the demo has a golden test (2/2 pass at this commit), and the newer investment statistics stay in the library crates.

Counts: 4 High, 9 Medium, 3 Low.

## How do I run X

"Verified" means checked against clap `--help` output or executed at this commit. "Read" means checked against source only.

| Goal | Command | Status |
|---|---|---|
| Demo backtest | `scripts/demo_command.sh` | Verified through `cargo test -p cs-cli --no-default-features --features demo --test demo_smoke` (same arguments) |
| Real backtest | `cargo run --release -p cs-cli --bin cs -- backtest --start 2025-01-01 --end 2025-12-31` | Verified that it parses and starts; not run to completion |
| Matrix | `cs matrix --start .. --end .. --output m.parquet --daily-marks-output marks.parquet --drops-output drops.json` | Verified (help) |
| Stage 1 | `cs evaluate --matrix m.parquet --daily-marks marks.parquet --drops drops.json` | Verified (help) |
| Stage 2 | `cs risk-sweep --matrix m.parquet --policy target-vol --target-grid 0.1,0.2 --equity-grid 100000` | Verified (help) |
| Stage 3 | `cs allocate --matrix m.parquet --policy erc --target-vol 0.15 --equity 500000` | Verified (help) |
| Campaign, ATM IV, pricing study | `cargo run -p cs-cli --features experimental-cli --bin cs -- campaign\|atm-iv\|pricing-study ..` | Verified (help) |
| `price`, `analyze`, `earnings-analysis` | Same feature flag | Stubs: they print their arguments only (PRG-05) |
| Python extension | `bash scripts/install_cs_rust.sh [python]` | Read |
| Notebooks | Percent-format `.py` files and `.ipynb`; inputs under git-ignored `results/` and `notebooks/output/` | Read; not executed |
| README "Full Usage Example" | `cargo run --release -- backtest ..` | **Fails**: "could not determine which binary to run" (PRG-03) |

## Current shape

### Command to use case map

```mermaid
flowchart LR
  subgraph defaultCmds[default cs commands]
    BT[backtest] --> BCB[BacktestConfigBuilder] --> UCF[UseCaseFactory] --> BUC[BacktestUseCase]
    MX[matrix] --> BCB
    MX --> SIG[SignalSpec built in CLI] --> UCF
    EV[evaluate] --> IO[cs-cli investment_io] --> PSE[PureSignalEvaluator]
    RS[risk-sweep] --> IO --> RTS[RiskTargetSimulator]
    AL[allocate] --> IO --> PA[PortfolioAllocator]
  end
  subgraph exp[experimental-cli]
    CA[campaign] --> CCB[CampaignConfigBuilder] --> CUC[CampaignUseCase]
    IV[atm-iv] --> STU[cs-studies IV use cases]
    PS[pricing-study] --> PSS[cs-studies pricing_study]
    PR[price / analyze / earnings-analysis] --> NOOP[println only]
  end
  PY[cs-python PyBacktestUseCase] -->|own wiring| BUC
```

### Config resolution today

```mermaid
flowchart TD
  D1[AppConfig::default in cs-cli] --> F[figment merge]
  SYS["system.toml (~/.config/cs or platform dir)"] --> F
  CONF["--conf files, in order"] --> F
  CLI["CliOverrides (clap and env)"] --> F
  F --> ATTR[attribution flags patched after merge]
  ATTR --> TBC[to_backtest_config: placeholder dates and sources]
  TBC --> PATCH[builder patches data source, earnings, dates, rules]
  PATCH --> CMD[map_config_to_command: RunBacktestCommand]
  CMD --> BACK[command_to_config: BacktestConfig again]

  CAMP[campaign] -->|flags, env, code defaults; no TOML| CUC[CampaignConfig]
  STUDY[atm-iv / pricing-study] -->|flags and env; no TOML| REPO[repositories]
  PY[Python] -->|own defaults; no TOML| PYCFG[BacktestConfig]
```

### Types

```mermaid
classDiagram
  class BacktestArgs
  class MatrixArgs
  class CliOverrides
  class AppConfig
  class BacktestConfig
  class RunBacktestCommand
  class PyBacktestConfig
  MatrixArgs ..> BacktestArgs : to_backtest_args
  BacktestArgs ..> CliOverrides : hand copied
  CliOverrides ..> AppConfig : figment
  AppConfig ..> BacktestConfig : to_backtest_config
  BacktestConfig ..> RunBacktestCommand : map_config_to_command
  RunBacktestCommand ..> BacktestConfig : command_to_config
  PyBacktestConfig ..> BacktestConfig : direct
```

```mermaid
classDiagram
  class MatrixBacktestResult { cs-backtest }
  class StructuredMatrixRow { cs-cli output }
  class TradeUnitSnapshot { cs-domain }
  class Notebooks { pandas }
  MatrixBacktestResult ..> StructuredMatrixRow : try_from_result
  StructuredMatrixRow ..> TradeUnitSnapshot : read_matrix_snapshots
  StructuredMatrixRow ..> Notebooks : columns re-read by name
```

## Findings

### High

#### PRG-01: The matrix artifact contract and its reader live in the program
- **Severity:** High. **Effort:** M (2–4 days).
- **Evidence:**
  - The schema struct and row derivation are at `cs-cli/src/output/structured_df.rs:26` and `:208-435`. They compute returns on capital, print/surface flags and attribution precedence (daily attribution over single-step).
  - The reader is at `cs-cli/src/output/investment_io.rs:274`. It rebuilds `TradeUnitSnapshot` twice, once for Parquet and once for JSON, with fallbacks that change results: hold days (`:384`), hedge capital defaulting to zero (`:455`, `:532`), and `combine_capital_required` (`:87`).
  - `structured_df.rs:17` redefines `DEFAULT_RISK_FREE_RATE`, which `cs-strategy/src/surface_features.rs:8` already exports.
- **Principle:** A file format that one stage writes and another reads is a library contract. A program only chooses paths and renders.
- **Impact:** A Rust or Python user cannot run Stages 1–3 on a matrix file without depending on the CLI crate. The two reader branches can diverge.
- **Recommendation:** Move the row type, DataFrame conversion, reader and snapshot construction into one library module (`cs-backtest::artifacts`, or a small `cs-io` crate). Parse Parquet and JSON into the same row type, then convert once. Add a schema version column.

#### PRG-02: Run assembly has no library facade, so callers diverge
- **Status (2026-12-27):** **Partially resolved (S05 + follow-up).** `cs-app` now provides the shared composition root (`RepositoryFactory`, `UseCaseFactory`, `DataSourceConfig`, `EarningsProvider`, `EarningsSourceConfig`) used by both `cs-cli` and `cs-python`, with `Arc<dyn ...>` use cases and no `BacktestUseCaseEnum`. Still open: Python defaults (09:35/15:55 vs 10:00/15:45) and calendar-only limit, CLI matrix orchestration, the `command_to_config` shim, and mutually exclusive `full`/`demo` features.
- **Severity:** High. **Effort:** L (1–2 weeks, incremental).
- **Evidence:**
  - Matrix orchestration (signal construction, name inference, validation order, `min_exit_dte=1`) is in `cs-cli/src/commands/matrix.rs:58` and `:193-241`.
  - Python wires repositories and `BacktestConfig` itself (`cs-python/src/backtest.rs:265-330`). It accepts only calendar + ATM (`:250-256`, `:307-308`).
  - Python defaults to 09:35/15:55 (`backtest.rs:82-85`). The CLI and the library default to 10:00/15:45 (`cs-domain/src/datetime.rs:190-208`).
  - The config is converted `BacktestConfig` → `RunBacktestCommand` → `BacktestConfig` (`cs-cli/src/factory/use_case_factory.rs:146`), which the code itself calls a "temporary shim".
  - The factory's public types change with the feature: `BacktestUseCaseEnum` and `execute_matrix` under `full`, a concrete use case and `execute_vehicle_matrix` under `demo` (`use_case_factory.rs:30-58`, `matrix.rs:255-264`). The two features are mutually exclusive (`repository_factory.rs:3-4`).
- **Principle:** One composition root exposed as a library. Cargo features should only add to an API.
- **Impact:** The same dates and symbols give different trades from Python and from the CLI. Every new front end copies the wiring.
- **Recommendation:** Add a facade in `cs-backtest` (or a new `cs-app`) with `Engine::builder().data(..).earnings(..).build()` and `run_backtest(RunSpec)` / `run_matrix(RunSpec)`. Inject repositories as trait objects and treat demo as one more adapter. Have the CLI, Python and examples call it. Accept `RunBacktestCommand` in the use case and delete `command_to_config`.

#### PRG-03: Documented commands and files do not exist
- **Severity:** High. **Effort:** S (half a day, plus a doc test).
- **Evidence:**
  - `configs/` holds only `demo.toml`, `reference.toml` and `README.md`. `configs/README.md:15-105` names seven strategy files that are absent.
  - `examples/configs/` holds only a README, which lists `system.toml`, `aggressive.toml` and `conservative.toml` (`examples/configs/README.md:8-12`, `:26-47`).
  - `README.md` "Full Usage Example" uses `cargo run --release -- backtest`, which fails because the package set has several binaries. I reproduced this with `cargo run -- --help`.
  - `README.md` lists "8 spread types" including strangles, butterflies and condors; `cs backtest --spread` offers seven values, none of those three (they are matrix vehicles or campaign strings).
  - `README.md` points to `cs-domain/examples/`, which does not exist.
  - `examples/configs/README.md` documents a `[strategy] type = atm|delta|delta_scan` key; the loader has `spread_type`/`selection_type` and denies unknown fields (`cs-cli/src/config/app.rs:127-145`).
- **Principle:** Documentation that can be executed should be tested.
- **Recommendation:** Delete `examples/configs/README.md` or add the files. Rewrite `configs/README.md` around `demo.toml` and `reference.toml`. Fix the README command (`-p cs-cli --bin cs`) or set `default-run`/`default-members`. Add a test that loads every `*.toml` and parses every documented `cs ...` line with `Cli::try_parse_from`.

#### PRG-04: Python result fields are empty or misleading, and their tests cannot run
- **Severity:** High. **Effort:** S–M.
- **Evidence:**
  - All eight leg Greek fields are hard-coded `None` (`cs-python/src/domain.rs:238-245`), while `cs-python/README.md` advertises "entry Greeks for both legs".
  - `pnl_per_contract` is assigned the same value as `pnl` (`domain.rs:235-236`).
  - `domain.rs:263` onwards is a `#[cfg(test)]` module, but `cs-python/Cargo.toml:11-12` sets `test = false`. The comment there says "No Rust tests here", and CI only runs `cargo check -p cs-python`. `cs-python/README.md` still says `cargo test --package cs-python`.
- **Principle:** A public field is a promise. A test that cannot run gives false confidence.
- **Recommendation:** Populate the Greeks from the legs or remove the fields; remove `pnl_per_contract`. Move the conversion (`StructuredTradeResult` → calendar view) into a library crate and test it there. Add a Python smoke test that imports `cs_rust` and runs one backtest on fixtures.

### Medium

#### PRG-05: Stub and half-wired commands
- **Severity:** Medium. **Effort:** S.
- **Evidence:** `price`, `analyze` and `earnings-analysis` are TODOs that print their arguments and return success (`commands/price.rs:26`, `analyze.rs:26`, `earnings.rs:26`). `atm-iv --plot` is accepted and then reports "not yet implemented" (`commands/atm_iv.rs:143`, `:186`). Campaign sets `iron_butterfly_config: None` with a TODO (`config/campaign_builder.rs:101`).
- **Principle:** Every accepted option is applied or rejected; `configs/README.md` states this rule.
- **Recommendation:** Delete the three stubs and `--plot`. Exit 0 with no work is worse than "unrecognized subcommand".

#### PRG-06: Feature-gated binaries rot, and they are ad hoc probes
- **Severity:** Medium. **Effort:** S.
- **Evidence:** `cargo build -p cs-cli --features experimental-cli --bins` fails: `debug_idxx` and `test_load_idxx` call DataFrame methods on `Vec<OptionBar>`. `scripts/check.sh:20-25` records this and skips them. CI has no experimental-feature job (`.github/workflows/architecture-fitness.yml`). Symbols, dates and home paths are hard-coded (`src/bin/test_ib_chain_schema.rs`, `test_load_idxx.rs`). `plotters` is a normal dependency of `cs-cli` (`Cargo.toml:84`) and the plotting code I saw is in `plot_atm_iv`.
- **Recommendation:** See the [disposition table](#bins-examples-scripts-keep-move-or-delete).

#### PRG-07: Config layering differs by subcommand
- **Severity:** Medium. **Effort:** M.
- **Evidence:**
  - `backtest` and `matrix` merge code defaults, system.toml, `--conf` and flags.
  - `campaign` reads none of the TOML layers: data dir is flag/env/default (`campaign_builder.rs:45-57`), earnings is `EarningsSourceConfig::default()` (`:64`), and `parallel` is fixed `true` (`:103`). Its comment says TradingView, but the default is Nasdaq (`cs-domain/src/config/earnings_source.rs:9-11`). *(2026-12-27: `EarningsProvider`/`EarningsSourceConfig` moved to `cs-app/src/earnings_source.rs` and the misleading TradingView comment in `campaign_builder.rs` was fixed; the TOML layering divergence remains open.)*
  - `atm-iv` and `pricing-study` require `--data-dir` or `FINQ_DATA_DIR` and ignore `[paths]` and the home default (`commands/atm_iv.rs:63-73`, `pricing_study.rs:64-68`).
  - `matrix` takes vehicle sizing only from clap (`--wing-pct` falls back to 0.05 at `args/matrix.rs:166`; `--min-straddle-dte` defaults to 7 at `:125`), so `[strategy]` keys in a shared `--conf` do not apply to vehicles. This part is read from source, not executed.
  - Entry-rule defaults live in the builder (`config/builder.rs:214-250`), while other defaults are in `config/app.rs:200-330` and again in `cs-backtest/src/config/mod.rs:335`.
- **Recommendation:** One `resolve(layers) -> ResolvedConfig` in a library, used by every command and by Python. Defaults come from one `Default` impl. Add `cs config show` to print each value and its layer.

Target resolution:

```mermaid
flowchart LR
  A[library defaults] --> R[resolve]
  B[system.toml, opt-in] --> R
  C[--conf files] --> R
  D[CLI or Python overrides] --> R
  R --> V[validate once] --> S[RunSpec] --> E[Engine]
  R --> P[provenance saved with output]
```

#### PRG-08: Research-stage policy is hard-coded in the CLI argument layer
- **Severity:** Medium. **Effort:** S.
- **Evidence:** `cs-cli/src/args/investment.rs` fixes rolling-vol window 20/20 (`:40`), risk aversion 2.0 (`:68`), CVaR 0.95/0.05 (`:70`), pairwise correlation 0.35 and stress divisor 2.5 (`:192-195`), open-risk multiple 4× (`:205`) and the BPR single-trade half rule (`:218`). `commands/investment.rs:298-305` fixes the capital floor at 50 (configurable in `evaluate`, not in `risk-sweep`) and `HedgeCapitalBasis::PeakMargin`. None of these can be set by flag or file, and the printed report does not show them.
- **Principle:** Assumptions that change results belong in named library presets and are recorded in outputs.
- **Recommendation:** Add `RiskTargetPolicy::preset_*` and `AllocationPolicy::preset_*` in `cs-domain`; let a `[research]` TOML section override them; write the resolved values into the output.

#### PRG-09: Reporting metrics are computed in output handlers
- **Severity:** Medium. **Effort:** M.
- **Evidence:** `output/backtest.rs:711-815` (`compute_basis_metrics`: basis selection, weighted return, Sharpe), `:431-560` (BPR portfolio and ROC statistics), `commands/matrix.rs:88-175` (win rate, mean return, all-print count). The matrix table hard-codes `ReturnBasis::CapitalRequired` (`:117`) whatever the configured return basis.
- **Principle:** Library computes a summary; program formats it.
- **Recommendation:** `BacktestResult::summary(basis)` and `MatrixBacktestResult::summary(basis)` returning serialisable structs, used by CLI tables, JSON output and Python.

#### PRG-10: Tests and demo depend on the developer's machine
- **Severity:** Medium. **Effort:** S.
- **Evidence:** `BacktestConfigBuilder` reads system.toml unless a `#[cfg(test)]` method disables it (`config/builder.rs:22`, `:63-66`). That switch is unavailable to the integration test `tests/demo_smoke.rs`, which does not isolate `HOME`, so the golden demo output can change with a user's `~/.config/cs/system.toml`. This machine has one, and a run logged it being loaded.
- **Recommendation:** Add `--no-system-config` (or `CS_SYSTEM_CONFIG=`) and use it in the demo script and smoke test.

#### PRG-11: Notebooks reimplement engine logic and depend on unversioned inputs
- **Severity:** Medium. **Effort:** M–L.
- **Evidence:**
  - `notebooks/hypothesis_mechanism/hypothesis_mechanism_lib.py:362-440` rebuilds the Stage 1 "clean trade" mask and unit return; `verify_cli_ffi_parity` (`:1033`) exists to detect drift from `cs evaluate`.
  - `notebooks/hypothesis_lib.py:286` computes peak concurrent capital; `audit_lib.py:127` and `strategy_pattern_lib.py:183` are two separate normalisers of the backtest JSON; `portfolio_lib.py:305` is a further matrix loader.
  - `strategy_pattern_lib.py:31-52` loads the first `.env` found up the tree into the process environment at import.
  - Inputs are under git-ignored `results/` and `notebooks/output/`. The regeneration script named at `strategy_pattern_lib.py:100` is therefore not in the repository.
  - `13_small_account_1k_pre_earnings_study.py:40-80` analyses QuantConnect output, not this engine's.
  - `notebooks/README.md` covers 01–09 only and contains duplicated blocks and doubled words ("nbconvertnbconvert").
- **Principle:** Notebooks plot and narrate; a number that drives a decision has one implementation.
- **Recommendation:** Expose the clean mask and unit return as columns in the matrix artifact (PRG-01) and add one installable `cs_research` Python package for loaders and plotting. Commit the artifact generation script outside `results/`. Move QuantConnect studies to `research/`.

#### PRG-12: PyO3 surface is uneven and unpackaged
- **Status (2026-12-27):** `cs-python` now depends on `cs-app` (`full`) rather than `cs-data/full` (S05); all other items in `PRG-12` remain open.
- **Severity:** Medium. **Effort:** M.
- **Evidence:** Exports are `py_`-prefixed (`cs-python/src/lib.rs:35-60`). Backtest exposes one structure, while there is no matrix, evaluate, risk-sweep or allocate. `PyBacktestResult` recomputes win rate and P&L itself (`backtest.rs:173-192`). The cost ladder labels and construction are built in the binding (`investment.rs:42`, `:745-775`), although the module header says "zero duplicated formulas" (`:3-4`). There is no `pyproject.toml` or `.pyi`; installation copies a dylib by hand (`scripts/install_cs_rust.sh`). The crate forces `cs-data` `full` (`Cargo.toml:17`), so it cannot run on demo fixtures.
- **Recommendation:** After PRG-02, bind `Engine.run_backtest/run_matrix/evaluate`, return Arrow/Parquet-compatible tables, drop the `py_` prefix via `#[pyo3(name=..)]`, move the ladder builder into `cs-backtest`, and add maturin metadata.

#### PRG-13: The library target of `cs-cli` exposes everything
- **Severity:** Medium. **Effort:** S once PRG-01 and PRG-02 are done.
- **Evidence:** `cs-cli/src/lib.rs` makes all ten modules `pub`, including `display`, `parsing` and `cli_args`. The external consumer seen is the crate's own integration test (`tests/command_mapper.rs:15`). `cs-domain/src/lib.rs` glob-re-exports `entities::*`, `value_objects::*`, `timing::*`, `hedging::*` and `repositories::*`, and there is no prelude or facade for "run a backtest".
- **Recommendation:** Keep `cs-cli` as a thin binary plus a minimal test-only surface. Offer a curated `prelude` in the facade crate.

### Low

#### PRG-14: No library examples
- **Severity:** Low. **Effort:** S. **Evidence:** the only Cargo examples are two data probes in `cs-data/examples/`; top-level `examples/` contains no code. **Recommendation:** add `run_backtest.rs`, `run_matrix_and_evaluate.rs` and `price_and_greeks.rs` on demo fixtures, built in CI.

#### PRG-15: CLI ergonomics
- **Status (2026-12-27):** The IB factory `.expect()` panic was removed in S05 (fallible `RepositoryFactory` in `cs-app`); the remaining items in `PRG-15` stay open.
- **Severity:** Low. **Effort:** S. **Evidence:** `--data-source` is a free `String` checked at run time (`args/backtest.rs:20`, `config/builder.rs:140`) while neighbouring options are `ValueEnum`; `campaign --strategy/--direction` are strings; the IB factory panics via `expect` on construction failure (`factory/ib_repository_factory.rs:47`, `:52`). `main.rs` prints a "Calendar Spread Backtest" banner for every command. **Recommendation:** enums for closed sets, `Result` from the factory trait, banner to stderr or removed.

#### PRG-16: Flag-to-config copying is manual
- **Severity:** Low. **Effort:** M. **Evidence:** `config/builder.rs:261-500` copies each flag into `CliOverrides` (`cli_args.rs`) and then into `AppConfig`; comments there record several past flags that were parsed and dropped (RS-1.3, RS-1.4, RS-2.6). `MatrixArgs::to_backtest_args` adds another manual copy (`args/matrix.rs:205-245`). **Recommendation:** let each args group produce its own partial config, and add a test that every `Arg` id changes the resolved config or is on an explicit allow-list.

## Bins, examples, scripts: keep, move or delete

| Item | Now | Proposal |
|---|---|---|
| `cs` | program | Keep |
| `debug_idxx`, `test_load_idxx` | do not compile | Delete |
| `test_earnings`, `test_ib_chain_schema` | hard-coded probes | Delete, or turn into `#[ignore]`-free integration tests gated on an env var in `cs-data` |
| `view_atm_iv`, `plot_atm_iv` | file viewers with embedded signal thresholds | Move to a notebook or Python script; drop `plotters` |
| `cs-data/examples/check_*` | VWAV probes | Delete or generalise into `cs data doctor` |
| `price`, `analyze`, `earnings-analysis` | stubs | Delete |
| `campaign` | experimental | Promote after it uses shared config, or remove |
| `atm-iv`, `pricing-study` | experimental studies | Keep behind the feature, with a CI build job |
| `scripts/check*`, `tools/api-purity` | CI tooling | Keep |
| `scripts/demo_command.sh`, `install_cs_rust.sh` | user scripts | Keep; replace the installer with maturin when packaged |
| `interactive_iv_viewer.ipynb` (repo root) | tracked notebook | Move under `notebooks/` or delete |
| `skills/system/run-workflow` | agent tooling, not tracked by git | Not part of the product; leave untracked or remove locally |

## Strengths
- The default help shows only the canonical commands, and a test enforces it (`cs-cli/tests/canonical_help.rs`).
- The demo has one set of parameters, a sync test and a golden output (`tests/demo_smoke.rs`).
- Config loading rejects unknown keys (`config/app.rs:25` onwards, `deny_unknown_fields`), reports conflicting system files (`:412`), and a test loads `configs/reference.toml` (`:1018`).
- Output paths are validated before long runs (`commands/backtest.rs`, `matrix.rs:178-190`, `campaign.rs`).
- Hedge and attribution sub-flags without the parent switch are errors (`config/builder.rs:118-132`).
- The `investment` handlers delegate evaluation, sweep and allocation to `cs-backtest`, and the Python statistics bindings delegate the maths to `cs-analytics`/`cs-backtest`.
- `tools/api-purity` is a small, standalone, parser-based boundary check.

## Target layout

```text
cs-analytics  cs-domain  cs-pricing  cs-strategy  cs-position   (unchanged)
cs-data          adapters: finq, ib, demo (all behind one trait object factory)
cs-backtest      use cases, evaluators, result summaries
cs-app (new)     Engine facade, config resolve, RunSpec, artifacts (matrix read/write), presets
cs-cli           clap args -> cs-app; table rendering only
cs-python        bindings over cs-app; pyproject.toml, .pyi
python/cs_research/   loaders and plots shared by notebooks
notebooks/       narrative only, grouped audit/ hypothesis/ allocation/
research/        external-engine (QuantConnect) studies
examples/        configs/*.toml and *.rs, all built or loaded in CI
```

```mermaid
classDiagram
  class Engine {
    +run_backtest(RunSpec) BacktestReport
    +run_matrix(RunSpec) MatrixReport
  }
  class ConfigResolver { +resolve(layers) RunSpec }
  class MatrixArtifact {
    +write(path)
    +read(path)
    +snapshots() TradeUnitSnapshots
  }
  class Cli
  class Python
  class Examples
  Cli --> ConfigResolver
  Python --> ConfigResolver
  Cli --> Engine
  Python --> Engine
  Examples --> Engine
  Engine --> MatrixArtifact
```

## Order of work
1. Fix docs and delete stubs and broken bins (PRG-03, 05, 06). About one day.
2. Fix Python fields and tests (PRG-04) and isolate the demo test (PRG-10).
3. Move the artifact contract and presets into a library (PRG-01, 08, 09).
4. Add the facade and single config resolver (PRG-02, 07), then rebind Python (PRG-12).
5. Consolidate notebook helpers and add examples (PRG-11, 14).

## Scope and verification
- **Executed:** `cs --help` with and without `experimental-cli`, help for each subcommand, `cargo run -- --help` (ambiguous binary), a build of all experimental binaries (fails), the demo smoke test (2 passed), and a brief start of a real-data backtest with `--timing-strategy PreEarnings` (accepted through an alias; output was cut off after startup).
- **Not executed:** notebooks, the Python extension, matrix → Stage 1–3 end to end.
- **Partly read:** the large writers in `investment_io.rs` (after line 632), much of `structured_df.rs`'s DataFrame code, `config/validation.rs`, `.ipynb` cell contents and most notebook library bodies. Claims about them are limited to the cited lines.
- `.env` was not read. This file is the only one written; `cargo` also updated `target/`.
