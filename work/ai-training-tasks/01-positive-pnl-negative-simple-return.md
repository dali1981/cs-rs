# 01: Positive Total P&L Alongside Negative Simple Mean Return

- **Category:** Portfolio Accounting, Return Metrics & Diagnostics
- **Difficulty:** Medium (quantitative reasoning + reporting contract design)
- **Git Provenance (survives branch deletion):**
  - **Accounting fix (`DOM-05`):** branch `fix/trustworthy-results`, commit `1b67bfe` (`1b67bfe0881d20931180e696ac7e72572b0898b7`; before: `1b67bfe~1`)
  - **Reproducible reference run:** branch `refactor/layers-hold` (and `refactor/one-definition`), commit `d97673b` (`d97673b40b6136491ed854a9f04a8ab42ac9e345`)
- **Primary Sources:** [`work/archived/2026-12-26-01-cleanup-05-layers-hold/STATUS.md`](../archived/2026-12-26-01-cleanup-05-layers-hold/STATUS.md), [`work/archived/2026-12-26-01-cleanup-01-trustworthy-results/STATUS.md`](../archived/2026-12-26-01-cleanup-01-trustworthy-results/STATUS.md) (S06)

## Plain-English Summary

On the canonical `configs/reference.toml` backtest (10 symbols over one earnings week), the summary table shows **positive Total P&L (`+$66.55`)** right next to a **negative Mean Return (`-11.00%`)** and negative Sharpe (`-0.12`). At first glance this looks like a sign bug — how can a portfolio make money in dollars while its average return is `-11%`?

It is **not** a bug: it is a classic **equal-weighted vs. capital-weighted** divergence. The winning trades had more dollars at risk on average than the losing trades (and one loser lost more than 100% of its entry capital). So in **dollars**, the winners beat the losers (`+$66.55`, or **`+3.38%`** capital-weighted on `$1,969.85` deployed), while the **equal-weighted** average of per-trade percentages is dragged negative (`-11.00%`) by large percentage losses on smaller-dollar trades.

## Exact Numbers Observed (`configs/reference.toml`)

| Metric | Value |
|---|---|
| Total Opportunities | `9` |
| Trades Entered / Dropped | `8` / `1` (`SELECTION_FAILED`) |
| Win Rate | `50.00%` (4 winners, 4 losers) |
| **Total P&L (with hedge)** | **`+$66.55`** |
| Avg P&L per Trade | `+$8.31` |
| **Mean Return (simple, equal-weighted)** | **`-11.00%`** |
| Std Dev / Sharpe (per trade) | `93.70%` / `-0.12` |
| Daily-Normalized Sharpe | `-1.37` |
| Profit Factor | `1.11` |
| **`return_on_basis` (capital-weighted, `premium`/`capital-required`, `$1,969.85`, `8/8`)** | **`+3.38%`** |
| Avg Winner | `+$165.88 (+62.67%)` |
| Avg Loser | `-$149.24 (-84.68%)` |
| Lost More Than Capital | `1` |

### Algebraic Check
- **Capital-weighted return:** $\sum \text{PnL}_i / \sum \text{Capital}_i = +\$66.55 / \$1,969.85 = \mathbf{+3.38\%}$ (same sign as Total P&L).
- **Simple mean return:** $\frac{1}{N} \sum (\text{PnL}_i / \text{Capital}_i) = \frac{1}{2}(+62.67\%) + \frac{1}{2}(-84.68\%) \approx \mathbf{-11.00\%}$.

## How to Reproduce

Requires local market/earnings data (`~/polygon/data` and `~/trading_project/nasdaq_earnings/data`). Check out `d97673b` (or any later commit on `refactor/layers-hold`) and run:

```bash
NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest \
  --conf configs/reference.toml \
  --start 2025-07-21 --end 2025-07-25 \
  --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM \
  --no-parallel
```

Inspect the `Results:` table (`Total P&L = $66.55`, `Mean Return (simple) = -11.00%`), the `Basis Metrics:` table (`return_on_basis = 3.38%`, `total_basis = $1969.85`, `coverage = 8/8`), and `Normalized PnL Metrics:` (`Lost More Than Capital = 1`).

## Why It Makes a Good AI Training Task

- **Before (`1b67bfe~1`):** `TradeStatistics` dropped trades without capital silently, mixed hedge costs into `option_pnl`, and displayed `$0.00` for `0/N` coverage — making it hard to tell whether a P&L/return mismatch was a real accounting bug or a weighting effect.
- **After (`1b67bfe`):** Both capital-weighted (`return_on_basis`) and equal-weighted (`mean_return`) returns are shown side-by-side with explicit `total_basis`, `coverage`, and `Lost More Than Capital`.
- **Task prompt idea:** Give an agent the `Results:` table and codebase before `1b67bfe` and ask it to (1) diagnose whether the opposite signs are a bug or weighting effect, (2) verify the accounting math, and (3) expose capital-weighted vs. simple metrics clearly without hiding tail losses.
