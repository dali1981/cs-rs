# Review 01 — Workspace layout and crate architecture

> **Review author (model): claude-sonnet-5-6 (Anthropic), via Hermes Agent** · 2026-12-26 · commit 3486ffb · full-codebase review

## Contents

1. [Read this in 2 minutes](#read-this-in-2-minutes)
2. [Method and limits](#1-method-and-limits)
3. [Architecture as built](#2-architecture-as-built)
4. [Strengths](#3-strengths)
5. [Findings summary](#4-findings-summary)
6. [Build self-containment and features](#5-build-self-containment-and-features) (LAY-01 to 04)
7. [CI and guard scripts](#6-ci-and-guard-scripts) (LAY-05 to 09)
8. [Crate decomposition and layering](#7-crate-decomposition-and-layering) (LAY-10 to 13)
9. [Repository hygiene and docs](#8-repository-hygiene-and-docs) (LAY-14 to 17)
10. [Proposed target layout](#9-proposed-target-layout)
11. [Suggested order of work](#10-suggested-order-of-work)

## Read this in 2 minutes

| | |
|---|---|
| **Verdict** | The internal crate DAG is clean and acyclic, with no upward edges. The workspace **boundary** is the weak part: it cannot build from a clone, and CI has been red on `main`. |
| **Worst problem** | "Demo, no external dependencies" is false. `ib-data-collector` and `finq-core` are mandatory path dependencies outside the repo (LAY-01). |
| **Second** | CI checks out only this repo. The last five runs on `main` failed; the one I opened failed on manifest loading (LAY-05). |
| **Third** | `check_arch.sh`, which `check.sh task/full` runs, has its own warning counter that passes a crate that fails to build (LAY-06). |
| **Also** | `.gitignore` ignores `*.py`, `*.md`, `*.toml`, `*.json`, `*.txt` and `Cargo.lock`, so new files vanish silently (LAY-14). |
| **Do first** | LAY-01, then LAY-05, then LAY-06. |

## 1. Method and limits

- Read: manifests, `README.md`, `CONSTRAINTS.md`, `scripts/`, the CI workflow, `.gitignore`, ADR 0001/0002/0004/0011/0012, the bounded-context map, parts of the other docs.
- Edges derived from `Cargo.toml` plus a text scan for `use`/path references, and `cargo tree --offline`. A text scan can miss macro-only use; confirm unused dependencies with `cargo machete` or by removing them and building.
- `gh run list` / `gh run view` for CI history.
- Not done: the test suite (given: 762 pass, 0 fail, 16 ignored; 56/56 dependency rules; API purity clean; `scripts/check.sh full` passes with 0 warnings in all ten crates). No clean-machine build. ADR 0003 and 0005 to 0010 were not read.
- `.env` was not read.

## 2. Architecture as built

### 2.1 Containers

```mermaid
flowchart TB
  subgraph repo["cs-rs repository"]
    cli["cs-cli (binary cs)"]
    py["cs-python (PyO3 cs_rust)"]
    bt["cs-backtest"]
    st["cs-studies"]
    pos["cs-position"]
    strat["cs-strategy"]
    pr["cs-pricing"]
    an["cs-analytics"]
    data["cs-data"]
    dom["cs-domain"]
  end
  subgraph ext["Outside the repository (path dependencies)"]
    fc["finq-core"]
    ff["finq-flatfiles (optional)"]
    er["earnings-rs (optional)"]
    ib["ib-data-collector, ib-data, ibapi"]
  end
  cli --> bt & st & data
  cli --> strat & pos & an & dom
  py --> bt & data & an & dom
  bt --> pos & strat & pr & an & dom
  st --> pr & an & dom
  pos --> pr & an & dom
  strat --> an & dom
  pr --> an & dom
  data --> dom
  dom --> fc
  data --> ib
  data -.-> ff
  data -.-> er
```

`finq-core` is also a direct dependency of `cs-data`, `cs-pricing`, `cs-strategy`, `cs-position`, `cs-backtest`, `cs-cli` and `cs-python`. `cs-cli` declares `cs-pricing` but I found no use of it.

### 2.2 Crate sizes and roles

Line counts include each crate's tests and examples.

| Crate | Lines | Internal deps | Role |
|---|---:|---|---|
| `cs-domain` | 24,777 | none | Entities, ports, accounting, costs, hedging types, campaign, rules, config, test builders |
| `cs-cli` | 15,230 | 8 | Composition root, DTOs, output |
| `cs-backtest` | 14,890 | 5 | Runner, campaign, matrix, investment studies |
| `cs-position` | 10,838 | 3 | Hedging, settlement, BPR, attribution, sizing |
| `cs-analytics` | 9,000 | none | Black-Scholes, surfaces, SVI, statistics |
| `cs-pricing` | 4,476 | 2 | Pricers |
| `cs-strategy` | 4,142 | 2 | Selection, rules, vehicles |
| `cs-data` | 3,276 | 1 | Repository adapters |
| `cs-studies` | 1,928 | 3 | ATM IV and pricing studies |
| `cs-python` | 1,841 | 4 | Python bindings |

### 2.3 How a demo run selects its adapters

```mermaid
sequenceDiagram
  participant U as "User"
  participant C as "cargo"
  participant CLI as "cs-cli factory"
  participant D as "cs-data"
  participant B as "cs-backtest"
  U->>C: "run --no-default-features --features demo -p cs-cli"
  Note over C: "Loads every member manifest and resolves path dependencies"
  C-->>U: "Fails if ../finq-rs or ../trading_project is absent"
  C->>CLI: "compile with cfg demo"
  Note over CLI: "full and demo together is a compile_error"
  CLI->>D: "Demo*Repository"
  CLI->>B: "BacktestUseCase with demo repositories"
  B-->>U: "Results"
```

### 2.4 Port and adapters

```mermaid
classDiagram
  class OptionsDataRepository {
    <<trait>>
    get_option_bars()
    get_option_minute_bars()
    get_option_bars_at_time_within()
  }
  class DemoOptionsRepository
  class FinqOptionsRepository
  class IbOptionsRepository
  OptionsDataRepository <|.. DemoOptionsRepository : "always compiled"
  OptionsDataRepository <|.. FinqOptionsRepository : "feature full"
  OptionsDataRepository <|.. IbOptionsRepository : "always compiled"
```

## 3. Strengths

- **Acyclic, layered internal graph.** `cs-domain` and `cs-analytics` have no internal dependencies. `cs-strategy` does not see pricing; `cs-backtest` does not see `cs-data`.
- **No infrastructure in the pure crates' manifests.** No `polars` or `clap` in domain, analytics, pricing, strategy, position, studies or backtest. `cs-domain` uses `tokio` only as a dev dependency. It does use `async-trait` and `tracing` (one use, `cs-domain/src/value_objects.rs:145`), which I consider acceptable for async ports.
- **Structural dependency check.** `scripts/check_dependencies.py` walks `cargo metadata` transitively.
- **Syntax-aware purity check.** `tools/api-purity` parses with `syn` and has its own `[workspace]`, so it runs without the sibling repos.
- **ADRs explain the choices**, and ADR-0011 removed a default trait method so a missing adapter method is a compile error.
- **Demo golden** (`fixtures/demo_golden.txt`) plus a parameter-sync check between script and smoke test.
- **`work/README.md`** gives a clear lifecycle that separates plans from as-built docs.
- **`compile_error!`** stops an ambiguous `full` + `demo` build (`cs-cli/src/factory/repository_factory.rs:3-4`).

## 4. Findings summary

| ID | Severity | Title | Effort |
|---|---|---|---|
| LAY-01 | **High** | Demo build is not self-contained | M |
| LAY-02 | Medium | External dependencies unpinned; `Cargo.lock` not committed | S–M |
| LAY-03 | Medium | Features are exclusive modes, not additive | M |
| LAY-04 | Low | Unused and phantom dependencies | S |
| LAY-05 | **High** | CI cannot build the workspace | M |
| LAY-06 | **High** | Duplicate warning gate passes broken crates | S |
| LAY-07 | Medium | Local `full`/`guard` checks have holes | S |
| LAY-08 | Medium | CI and local gates have diverged | S |
| LAY-09 | Low | Dependency check is a hand-written deny list | S |
| LAY-10 | Medium | `cs-domain` is still a catch-all | L |
| LAY-11 | Medium | Sibling type `finq_core::OptionType` is in the domain API | M |
| LAY-12 | Medium | Infrastructure concerns remain in `cs-domain` | M |
| LAY-13 | Low | Composition and binaries in `cs-cli` / `cs-python` | M |
| LAY-14 | Medium | `.gitignore` is deny-by-extension | S |
| LAY-15 | Low | Root clutter and four planning locations | S |
| LAY-16 | Medium | Docs have drifted from the code | S |
| LAY-17 | Low | Declared metadata is not backed | S |

## 5. Build self-containment and features

### LAY-01 · High · Demo build is not self-contained

**Evidence**
- `Cargo.toml:35-42`: `finq-*` and `earnings-rs` point to `../finq-rs` and `../trading_project`.
- `cs-data/Cargo.toml:18`: `ib-data-collector = { path = "../../trading_project/ib-data-collector" }`, **not optional**. It pulls `ib-data` and `ibapi`, plus arrow/parquet.
- `cs-data/Cargo.toml:15` and `cs-domain/Cargo.toml:7`: `finq-core` is mandatory.
- `cs-data/src/lib.rs:23-24`: IB modules compile in every mode.
- `cargo tree -p cs-cli --no-default-features --features demo` lists `finq-core`, `ib-data-collector`, `ib-data`, `ibapi`.
- `err.txt` at the root records this exact failure (`finq-core` manifest not found).
- `README.md:14`, `:95`, `:101`, `:121` claim no external dependencies.
- In this worktree the build works only because `../finq-rs` and `../trading_project` are symlinks into the home directory.

**Principle.** A product boundary (ADR-0002) must be reproducible from its own repository. An optional capability should not be a mandatory dependency.

**Recommendation**
1. Make `ib-data-collector` optional behind an `ib` feature and gate `ib_*_repo` and `IbRepositoryFactory`.
2. Obtain `finq-core` by git dependency with a pinned `rev` (`finq-rs` has a GitHub remote), or vendor it. It is small: serde, chrono, rust_decimal, thiserror.
3. Do the same for `finq-flatfiles` and `earnings-rs`. Note that Cargo reads optional path dependencies' manifests too, so **optional alone is not enough**; they must be git/registry dependencies, or live in a separate workspace.

**Effort** M.

*Current state (2026-12-27):* Partially improved in S05 (`cs-data` is vendor-free and `cs-app --features demo` compiles without vendor adapters), but still **open**: Cargo still loads optional path dependency manifests from sibling repos for `cs-data-finq`, `cs-data-ib`, and `cs-data-earnings`.

### LAY-02 · Medium · External dependencies unpinned; no committed lockfile

**Evidence**
- `.gitignore:3` ignores `Cargo.lock`; `git ls-files` does not list it, although the workspace ships a binary.
- `Cargo.toml:34` says "path for dev, version for release"; no version is declared.
- `earnings-rs` depends on `polars 0.46`, the workspace on `0.41` (`Cargo.toml:51`). `Cargo.lock` holds both `polars 0.41.3` and `0.46.0`, and `thiserror` 1 and 2.
- `scripts/check.sh:17` and `CONSTRAINTS.md` record that `cargo fmt --all` fails because a sibling path dependency has a missing file.

**Principle.** Reproducible builds; a golden-output regression needs fixed inputs, including dependency versions.

**Recommendation.** Commit `Cargo.lock`. Pin siblings by `rev`. Align polars versions when `earnings-rs` is next touched.

**Effort** S (lockfile), M (pinning).

*Current state (2026-12-27):* `finq-sdk` replaced `finq-core`/`finq-flatfiles` (S04); still **open** for pinning sibling revisions and committing `Cargo.lock` (check repo ignore policy).

### LAY-03 · Medium · Features are exclusive modes, not additive

**Evidence**
- `cs-cli/src/factory/repository_factory.rs:3-4`: `full` and `demo` cannot coexist.
- `cs-python/Cargo.toml:17` forces `cs-data/full`, so feature unification turns `full` on in any build that includes `cs-python`.
- `README.md:121-122` suggests `cargo test --no-default-features --features demo` at the root. That selects all members, including `cs-python`, so `cs-data` still gets `full`.
- `cs-data/Cargo.toml:11`: `demo = []` gates nothing in `cs-data`; demo repositories are always compiled (`cs-data/src/lib.rs:30-31`).
- `cs-cli/Cargo.toml` `[[test]] demo_smoke` requires `demo`, so a default `cargo test --workspace` never runs it.
- `cs-cli/src/factory/use_case_factory.rs:15-35` and `commands/matrix.rs:255-265` carry parallel `cfg` paths.

**Principle.** Cargo features should be additive; runtime choices should be runtime configuration.

**Recommendation.** Replace `full`/`demo` with additive provider features (`finq`, `earnings`, `ib`). Always compile demo and select it with `--source demo`. Delete the `compile_error!`. Let `cs-python` expose the same features.

**Effort** M.

*Current state (2026-12-27):* Still **open** — exclusive `full`/`demo` feature switching moved from `cs-data`/`cs-cli` to `cs-app` (S05), and `cs-python` depends on `cs-app/full`.

### LAY-04 · Low · Unused and phantom dependencies

| Declared | Where | Status |
|---|---|---|
| `tokio` | `cs-backtest/Cargo.toml:13` | no reference found in `src/` or `tests/` (only a comment) |
| `cs-pricing` | `cs-cli/Cargo.toml:62` | no reference found |
| `serde` | `cs-pricing/Cargo.toml:14` | no reference found |
| `thiserror` | `cs-strategy/Cargo.toml:13` | no reference found |
| `tracing` | `cs-studies/Cargo.toml:13` | no reference found |
| `tokio-stream`, `finq-rest`, `finq-websocket`, `finq-sdk` | `Cargo.toml:37-39,46` | declared in the workspace, used by no member |

Also `Cargo.toml:72` has an empty `# Parallelism` section.

*Current state (2026-12-27):* Partially resolved — unused `finq-rest`, `finq-websocket`, and `finq-core`/`finq-flatfiles` were removed from root `Cargo.toml` in S04 (`finq-sdk` is now used by `cs-data-finq`). Remaining items (`tokio`, `cs-pricing`, `serde`, `thiserror`, `tracing`, `tokio-stream`) are still open.

**Recommendation.** Remove them and add `cargo machete` to CI. The unused `finq-*` paths are also noise in the external footprint. **Effort** S.

## 6. CI and guard scripts

### LAY-05 · High · CI cannot build the workspace

**Evidence**
- `.github/workflows/architecture-fitness.yml`: every job uses a single `actions/checkout@v4`, with no sibling checkout.
- `gh run list`: the five most recent runs on `main` all failed (dated 2026-09-12).
- Run `34720156556`: dependency direction and demo smoke failed; the demo log says `failed to load manifest for dependency earnings-rs`. The warning-budget job was **green** in that run, on the version of the script then on `main`, although the workspace could not load there.
- `.github/workflows/architecture-fitness.yml:4-6` triggers only on pushes to `main` and on PRs. The current branch is 193 commits ahead of `main`.
- By the same mechanism, the `warning-budget` and `tests` jobs cannot succeed on this commit either (inferred, not run).

**Principle.** A gate that is always red is not a gate.

**Recommendation.** Fix LAY-01 first. As a stopgap, check out the siblings with a deploy key into the expected relative paths. Then require the checks on `main`.

**Effort** M.

### LAY-06 · High · Duplicate warning gate passes broken crates

**Evidence**
- `scripts/check_arch.sh:164-192` re-implements the budget inline. It runs `cargo check` (`:181-182`), ignores `returncode`, and counts lines starting `warning:` (`:186`). A crate that fails with `error:` lines counts 0 and prints `OK`.
- `scripts/check_warning_budget.py` does it correctly (JSON messages, fails on non-zero exit).
- `scripts/check.sh:49` (`task`) and `:60` (`full`) call `check_arch.sh`, not the Python script.
- The inline count also includes dependency warnings and summary lines, so the two gates can disagree.
- `cs-python` currently fails the budget (1 against 0, measured today), and CI's job for it cannot report this (LAY-05).

**Principle.** One implementation per rule; gates fail closed.

**Recommendation.** Replace `check_arch.sh:164-192` with `python3 scripts/check_warning_budget.py || overall_fail=1`.

**Effort** S.

### LAY-07 · Medium · Local `full` and `guard` have holes

**Evidence**
- `scripts/check.sh:5` says `full` includes formatting; `full()` at `:59-64` never calls `fmt_check`, and runs no clippy and no `guard`.
- `guard` (`:66-91`) reads `git diff HEAD` and `$BASE...HEAD`, so **untracked new files** are invisible: a new file with `#[allow]` or `#[ignore]` passes until committed.
- `BASE` defaults to `refactor/design` (`:10`). If that ref is absent (a fresh clone), errors are swallowed (`|| true` at `:68`, `2>/dev/null` at `:13`) and only uncommitted changes are inspected. The ref exists locally today.
- `changed_crates` ignores root `Cargo.toml`, `fixtures/` and `configs/`, so such a change runs no crate tests (the demo golden still runs).
- The ignored-test cap (`CONSTRAINTS.md:19`) has no automated check.

**Recommendation.** Add `fmt_check` to `full`; include `git ls-files --others --exclude-standard` in `guard`; fail if `BASE` does not resolve; treat root manifest changes as "all crates".

**Effort** S.

### LAY-08 · Medium · CI and local gates have diverged

| Check | `check.sh full` | CI |
|---|:-:|:-:|
| Dependency direction | yes | yes |
| API purity | yes | yes |
| Vocabulary/`clap` (full list) | yes | 4 aliases + `clap` in 2 crates |
| `polars` / investment-layer rules | yes | **no** |
| Formatting | **no** | **no** |
| Clippy (`cs-domain`) | **no** | **no** |
| `experimental-cli` tests | conditional on changed crates | **no** |
| Demo golden | yes | yes |

`experimental_cli_tests` (`scripts/check.sh:22-27`) runs only if `cs-cli` changed, so a change in a library crate can break the gated commands unnoticed, even in `full`.

**Recommendation.** CI should call `scripts/check.sh full` plus `fmt` and clippy, and delete the inline shell guards. Run experimental tests unconditionally in `full`. **Effort** S.

### LAY-09 · Low · Dependency check is a hand-written deny list

**Evidence.** `scripts/check_dependencies.py:36-93` lists forbidden pairs. A new crate or a missing pair is allowed by default. A missing crate only prints `SKIP`. It checks no external crates (`polars`, `clap`, `tokio`); those rely on grep and manifest text in `check_arch.sh`. The documented table (`docs/architecture/bounded-context-map.md:28-35`) is a second copy of the policy.

**Recommendation.** Declare an allow list per crate (internal and banned external) and fail on any unlisted edge. **Effort** S.

*Current state (2026-12-27):* Partially improved in S02/S04/S05 — `scripts/check_dependencies.py` now checks 126 forbidden edges across 14 crates plus per-vendor ownership (`finq-sdk` only in `cs-data-finq`, `ib-data-collector` only in `cs-data-ib`, `earnings-rs` only in `cs-data-earnings`) and `cs-app`-only adapter wiring (tested by 9 unit tests in `scripts/test_check_dependencies.py`). Switching from deny-list to allow-list remains open.

## 7. Crate decomposition and layering

The ten-crate split is reasonable for this size. I would not merge or add many crates; the problem is what sits inside `cs-domain`.

### LAY-10 · Medium · `cs-domain` is still a catch-all

**Evidence**
- 24.8k lines; `cs-domain/src/lib.rs:9-34` exposes 23 modules, including `accounting`, `campaign`, `config`, `hedging`, `investment`, `trading_costs`, `testing`.
- `lib.rs:38,42,57,61` still glob re-export `entities`, `value_objects`, `hedging` and `repositories`, which ADR-0001 says to remove incrementally.
- Large files: `entities.rs` 1,763, `value_objects.rs` 1,477, `hedging.rs` 1,463 lines.
- "investment" is spread across `cs-domain/src/investment`, `cs-analytics/src/investment` and `cs-backtest/src/investment` (the last holds `portfolio_allocator.rs`, 2,314 lines, and `risk_target.rs`, 1,940), so allocation logic sits in the execution crate.
- `YEAR_DAYS` is defined twice: `cs-domain/src/datetime.rs:55`, `cs-analytics/src/math_utils.rs:5`.

**Principle.** ADR-0001 bounded contexts; single source of truth.

**Recommendation.** First split the large files and drop glob re-exports. Then consider one `cs-portfolio` crate for allocation, sizing and pure-signal work from `cs-backtest`. Give `YEAR_DAYS` one home.

**Effort** L.

### LAY-11 · Medium · `finq_core::OptionType` is part of the domain API

*Current state (2026-12-27):* **Resolved (S01, `VEN-01`).** Replaced with `cs_domain::value_objects::CallPut` across all seven inner/entrypoint crates; `finq-core` is removed from the workspace.

**Evidence.** `cs-domain/src/entities.rs:2`, `ports/trade_factory.rs:6`, `entities/results.rs:4`, `entities/structured_trade.rs:6`, `strategy/types.rs:4`; then used directly in pricing, strategy, position, backtest (for example `cs-backtest/src/config/mod.rs:139`, `engine/commands.rs:45`). The domain also has `OptionRight`, mapped by hand in `cs-position/src/margin/bpr.rs:145-146`.

**Principle.** ADR-0001: translate external types at the boundary. This one edge is why every crate except analytics and studies needs the sibling repo.

**Recommendation.** Define `OptionType` in `cs-domain`, convert in `cs-data/src/mappers`, and merge or justify `OptionRight`. This removes most of the need for `finq-core` and helps LAY-01.

**Effort** M (mechanical, wide).

### LAY-12 · Medium · Infrastructure concerns remain in `cs-domain`

*Current state (2026-12-27):* **Partially resolved (S05 + follow-up).** Both `cs-domain/src/config/data_source.rs` (`DataSourceConfig`) and `cs-domain/src/config/earnings_source.rs` (`EarningsProvider`, `EarningsSourceConfig` — missed in initial `VEN-03`, caught in S05 follow-up) have moved to `cs-app` and are forbidden in `cs-domain`/`cs-backtest` by `scripts/check_arch.sh`. `RepositoryError::Polars`, storage-shaped methods, and unconditional `pub mod testing` remain open.

**Evidence**
- `cs-domain/src/config/data_source.rs:4-13` reads `FINQ_DATA_DIR` and `HOME` and assumes `~/polygon/data`; `config/earnings_source.rs:47-51` does the same for `EARNINGS_DATA_DIR`.
- `cs-domain/src/repositories.rs:18-19` still has `RepositoryError::Polars`, used by all the parquet adapters (for example `cs-data/src/demo_repos.rs:48`). ADR-0004 says to replace it.
- `repositories.rs:122,159-166` keeps storage-shaped methods (`get_option_minute_bars`, `max_forward_minutes`), also against ADR-0004.
- `cs-domain/src/testing.rs` is `pub` in every build (builders for other crates' tests).

**Recommendation.** Move defaults and env lookup to `cs-cli`; rename the variant to `Storage`; put `testing` behind a `test-support` feature.

**Effort** M.

### LAY-13 · Low · Composition and binaries in entry points

*Current state (2026-12-27):* **Partially resolved (S05).** Shared composition root `cs-app` was extracted and is used exclusively by both `cs-cli` and `cs-python` (`cs-cli/src/factory/` removed). Diagnostic binaries, `plotters`, and large CLI Parquet I/O modules remain open.

**Evidence**
- `cs-cli/Cargo.toml` declares six diagnostic binaries (`test_*`, `debug_idxx`, `view_atm_iv`, `plot_atm_iv`). `CONSTRAINTS.md` records that two debug bins do not build. `plotters` is an unconditional `cs-cli` dependency (`cs-cli/Cargo.toml:84`) used only by `plot_atm_iv.rs`. (`polars` is also used by the CLI's output modules, so it has to stay.)
- `cs-cli/src/output/investment_io.rs` (1,572) and `structured_df.rs` (1,577) are large I/O modules that `cs-python` cannot reuse without depending on the CLI.
- `cs-python` wires repositories itself (`cs-python/src/backtest.rs:9`), separately from `cs-cli/src/factory/`.

**Recommendation.** Delete or move the diagnostics to examples; make `plotters` optional. If Python and CLI must share wiring or Parquet export, extract a small `cs-app` crate; not before.

**Effort** M.

## 8. Repository hygiene and docs

### LAY-14 · Medium · `.gitignore` is deny-by-extension

**Evidence** (`git check-ignore --no-index`)
- `.gitignore:30` `*.py`, `:65` `*.json`, `:68` `*.toml`, `:80` `*.md`, `:92` `docs/*`, `:99` `scripts/*`.
- Silently ignored: a new script, a new config, a JSON fixture, `work/active/new/PLAN.md`.
- Currently untracked: `research/*.py`, `skills/`, `plans/`, `scripts/install_cs_rust.sh`, and much of `work/active/*/` and `work/specs/`.
- `work/README.md` links to files that are not in git, so those links break in a clone.
- This review file is ignored too.

**Principle.** Source control should be opt-out for source files.

**Recommendation.** Ignore outputs by directory (`results/`, `output/`, `data/`, `target/`) and drop the extension rules. Review and then add the untracked files (check for secrets first).

**Effort** S.

### LAY-15 · Low · Root clutter and four planning locations

| Item | State | Action |
|---|---|---|
| `err.txt` | untracked, stale error dump | delete (local) |
| `interactive_iv_viewer.ipynb` | tracked at root | move to `notebooks/` |
| `tasks/baseline.md` | one file, still cited by `CONSTRAINTS.md:19` | move to `docs/`, update the reference |
| `plans/` | untracked QuantConnect plans and results | move to `work/archived/` or `research/` |
| `research/`, `skills/` | untracked | track or keep outside the repo |
| `examples/configs/README.md` | a `configs` example dir separate from `configs/` | merge |
| `docs/` vs `work/` | the split is good | keep |

**Effort** S.

### LAY-16 · Medium · Docs have drifted

| Claim | Reality |
|---|---|
| `README.md:68-73` lists 5 crates | 10 members (`Cargo.toml:3-14`) |
| `README.md:136`: 76 test modules, concentrated in domain and analytics | predates the split (not recounted) |
| `CONSTRAINTS.md:19`: 652 pass, 19 ignored | 762 pass, 16 ignored; the cap can be lowered to 16 |
| `CONSTRAINTS.md:39`: 61,442 source lines | 90,703 tracked `*.rs` lines, under a "must not get worse" heading |
| ADR-0002 demo dates 2024-11-06 to 11-20 | `scripts/demo_command.sh`: 2024-08-14 to 08-28 |
| `bounded-context-map.md:17-21,29`: analytics above and depending on domain | `cs-analytics` has no `cs-domain` dependency |
| `docs/ARCHITECTURE_AND_RUN_SPEC.md`: `configs/defaults.toml`, `cs-backtest/src/backtest_use_case.rs`, `cs-backtest/src/config/earnings_source.rs` | file is in `engine/`; the other two do not exist |
| `configs/README.md`: `short_straddle_iv_filtered.toml` | `configs/` holds only `demo.toml` and `reference.toml` |

**Recommendation.** Fix these; generate the crate table from `cargo metadata`; drop volatile counts from prose. **Effort** S.

*Current state (2026-12-27):* Partially resolved for the 14-crate layout and `cs-app` (`bounded-context-map.md`, `adr/0013`, `ARCHITECTURE_AND_RUN_SPEC.md`, `execution_paths.md`, `run_contract.md` updated for `DataSourceConfig` and `EarningsSourceConfig`/`EarningsProvider`). Other drifted items above (`README.md`, `CONSTRAINTS.md` line count, `configs/README.md`, ADR-0002 demo dates) remain open.

### LAY-17 · Low · Declared metadata is not backed

**Evidence.** `Cargo.toml:19-20` declares `rust-version = "1.75"` and `license = "MIT"`. No member manifest sets `rust-version.workspace` or `license.workspace`, so neither applies. There is no `LICENSE` file, no `rust-toolchain.toml`, and CI uses `stable`. Python 3.13 is hard-coded as a Homebrew path (`scripts/check.sh:9`).

**Recommendation.** Inherit the fields or remove them; add `rust-toolchain.toml` and `LICENSE`. **Effort** S.

## 9. Proposed target layout

Moving directories is optional and cosmetic. The dependency changes are what matter.

```text
cs-rs/
├── Cargo.toml  Cargo.lock  rust-toolchain.toml  LICENSE
├── README.md  CONSTRAINTS.md
├── crates/
│   ├── cs-domain/        # own OptionType; no env/HOME; no sibling deps
│   ├── cs-analytics/
│   ├── cs-pricing/
│   ├── cs-strategy/
│   ├── cs-position/
│   ├── cs-portfolio/     # optional, later: allocation, sizing, pure signal
│   ├── cs-backtest/
│   ├── cs-studies/
│   ├── cs-data/          # features: finq, earnings, ib (all off = demo only)
│   ├── cs-cli/
│   └── cs-python/
├── tools/api-purity/
├── configs/  fixtures/  scripts/
├── docs/     # as built (adr/, architecture/)
├── work/     # plans and specs (absorbs plans/, tasks/)
├── research/ # QuantConnect and other studies
└── notebooks/
```

```mermaid
flowchart LR
  subgraph core["Builds from a clone"]
    dom["cs-domain"]
    libs["analytics, pricing, strategy, position, backtest, studies"]
    demo["cs-data (demo adapter)"]
    cli["cs-cli"]
  end
  subgraph opt["Opt-in features, pinned git dependencies"]
    finq["finq"]
    earn["earnings"]
    ib["ib"]
  end
  libs --> dom
  demo --> dom
  cli --> libs
  cli --> demo
  finq -.-> demo
  earn -.-> demo
  ib -.-> demo
```

## 10. Suggested order of work

1. **LAY-06** (one-line gate fix).
2. **LAY-14**, then commit `Cargo.lock` (**LAY-02**).
3. **LAY-11** and **LAY-01** together.
4. **LAY-05** and **LAY-08**: make CI call the same entry point.
5. **LAY-03**, **LAY-04**, **LAY-16**.
6. **LAY-10**, **LAY-12**, **LAY-13** as ordinary refactoring work.
