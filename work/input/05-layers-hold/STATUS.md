# Status: 05 layers hold

- **Implements Spec:** [`SPEC-layers-hold.md`](../../specs/SPEC-layers-hold.md)
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) — **Initiative 5 of 7**
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-layers-hold.md`](audits/AUDIT-layers-hold.md)
- **Branch:** _To be cut as `refactor/layers-hold` from `refactor/one-definition` on owner approval_

## Sessions

| Session | Content | Numbers move | State |
|---|---|---|---|
| [S01](sessions/S01-domain-ports-and-infra-cleanup.md) | Domain ports, `RepositoryError`, `test-support`, earnings adapters | No | Planned |
| [S02](sessions/S02-artifact-io-and-typed-investment-usecases.md) | Library artifact I/O (`schema_version`) & typed `InvestmentError` | No | Planned |
| [S03](sessions/S03-reporting-maths-and-research-policy.md) | Reporting summaries & research policy moved out of `cs-cli` | No | Planned |
| [S04](sessions/S04-app-facade-config-layering-and-cli-thinning.md) | `cs-app` run facade, config layering, `CommonRunArgs`, thin `cs-cli` | No (check D5) | Planned |
| [S05](sessions/S05-python-alignment-and-domain-serde.md) | `cs-python` alignment/packaging & domain serde cleanup | Only Python defaults (D2) | Planned |
| [S06](sessions/S06-library-examples-and-arch-guards.md) | Runnable library examples & architecture guards | No | Planned |

## Baseline Parity Anchor (Post-`one-definition`, `29986c8`)

- **`fixtures/demo_golden.txt`:** SHA-256 `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c`.
- **`configs/reference.toml`** (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$66.55`, Avg P&L `$8.31`, Mean Return `-11.00%`, Std Dev `93.70%`, Sharpe (per trade) `-0.12`, Daily-Normalized Sharpe `-1.37`, Profit Factor `1.11`, `premium`/`capital-required` `$1969.85` (`8/8`).
