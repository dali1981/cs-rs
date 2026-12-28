# Status: one definition per concept

- **Implements Spec:** [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md)
- **Home:** [`README.md`](README.md) · **Plan:** [`PLAN.md`](PLAN.md) · **Audit:** [`audits/AUDIT-one-definition.md`](audits/AUDIT-one-definition.md)
- **Branch:** `refactor/one-definition` (cut from `refactor/one-execution-path` @ `0917d9c`)

## Sessions

| Session | Content | Numbers move | State |
|---|---|---|---|
| [S01](sessions/S01-delete-dead-second-definitions.md) | Delete dead second definitions | No | Not started |
| [S02](sessions/S02-pricing-constants-and-checked-conversions.md) | One set of pricing constants; no substituted values | No | Not started |
| [S03](sessions/S03-surface-builder-and-total-variance-time-rule.md) | One surface builder and time rule; `price_leg` request | Yes (D2) | Not started |
| [S04](sessions/S04-single-structure-definition-and-margin-rules.md) | One definition per structure | No | Not started |
| [S05](sessions/S05-per-structure-entry-rules-and-single-timing-owner.md) | One owner for entry rules and timing | Yes (`cs matrix`) | Not started |
| [S06](sessions/S06-attribution-pricing-model-and-load-invariants.md) | Hedging/attribution model; load-time invariants | Yes (D3) | Not started |

Owner decisions D1–D5: open.

## Baseline Parity Anchor

- Reference baseline from [`one-execution-path/STATUS.md`](../../archived/one-execution-path/STATUS.md) (`743a982`):
  - **`fixtures/demo_golden.txt`:** SHA-256 `2697015c6aba710b1ed93ea9295e8a7800eab51a934a866e29c1f0c079c50a6c` (byte-identical anchor pinned by `demo_smoke`).
  - **`configs/reference.toml`** (`2025-07-21..2025-07-25`, 10 symbols, `--no-parallel`): `9` opportunities, `8` trades entered, `1` dropped (`SELECTION_FAILED`), Win Rate `50.00%`, Option/Total P&L `$-94.96`, Avg P&L `$-11.87`, Mean Return `-13.77%`, Std Dev `91.69%`, Sharpe (per trade) `-0.15`, Daily-Normalized Sharpe `-1.86`, Profit Factor `0.85`, `premium`/`capital-required` `$2131.37` (`8/8`).
