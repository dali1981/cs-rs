# Status: 05 layers hold

- **Implements Spec:** [`SPEC-layers-hold.md`](../../specs/SPEC-layers-hold.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) — **Initiative 5 of 7**
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-layers-hold.md`](audits/AUDIT-layers-hold.md)
- **Branch:** `refactor/layers-hold` (cut from `refactor/one-definition` at `0c283bd`)

## Sessions

| Session | Content | Numbers move | State |
|---|---|---|---|
| [S01](sessions/S01-domain-ports-and-infra-cleanup.md) | Domain ports, `RepositoryError`, `test-support`, earnings adapters | No | Done |
| [S02](sessions/S02-artifact-io-and-typed-investment-usecases.md) | Library artifact I/O (`schema_version`) & typed `InvestmentError` | No | Done |
| [S03](sessions/S03-reporting-maths-and-research-policy.md) | Reporting summaries & research policy moved out of `cs-cli` | No | Done |
| [S04](sessions/S04-app-facade-config-layering-and-cli-thinning.md) | `cs-app` run facade, config layering, `CommonRunArgs`, thin `cs-cli` | No (check D5) | Done |
| [S05](sessions/S05-python-alignment-and-domain-serde.md) | `cs-python` alignment/packaging & domain serde cleanup | Only Python defaults (D2) | Done |
| [S06](sessions/S06-library-examples-and-arch-guards.md) | Runnable library examples & architecture guards | No | Done |

## R1–R7 compliance audit (2026-12-29, S06, live code)

| Rule | Result | Evidence and remaining gap |
|---|---|---|
| R1 domain free of infrastructure, narrow ports | Met | `check_arch.sh` guards; chain and bar repository ports are split; one case-insensitive symbol filter. `TradeResultMethods` is kept by owner decision `D-S01-2 = A`. |
| R2 artifacts and typed investment errors in the library | Met | No `polars` in `cs-cli`; `schema_version` on rows; no `Result<_, String>` in `cs-backtest::investment` or `cs-investment-math`. |
| R3 reporting maths and research policy in the library | Met | One `CONTRACT_MULTIPLIER`; `MatrixSummary` is in `cs-backtest`. `BprSummary` lives in `cs-domain::accounting`, not in `cs-backtest` as the spec wording says. |
| R4 one run facade, one config layering, thin CLI | Met | `cs-cli` modules private; `atm-iv` and `pricing-study` use `load_app_config`; `--data-source` is a `DataSourceArg`. |
| R5 aligned Python bindings, clean domain serde | Met within S05 scope | `cs-python` runs through `cs_app::run_backtest`; `pyproject.toml` exists. Open: `StructuredTradeResult` serde split (`DOM-13`), `cs-domain` module count (`LAY-10`), `.pyi` stubs (`PRG-12`). |
| R6 runnable library examples | Met | Three examples, compiled and run by `scripts/check.sh` (`full`, and `task` when `cs-pricing` or `cs-app` changes). |
| R7 parity and clean gates | Met | `check.sh full` exit 0 (902 passed, 0 failed, 14 ignored); all four reference runs equal before and after; `demo_golden.txt` hash unchanged. |

## Baseline Parity Anchor (Post-`one-definition`, `29986c8`)

- **`fixtures/demo_golden.txt`:** SHA-256 `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`.
- **`configs/reference.toml`** (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe (per trade) `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, `premium`/`capital-required` `$1969.85` (`8/8`).
