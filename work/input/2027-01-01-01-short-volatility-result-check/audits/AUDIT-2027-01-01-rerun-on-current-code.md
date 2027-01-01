# First rerun on today's code

- **Date:** 2027-01-01, code of `origin/main`
- **Script:** [`03_h3_cross_earnings_iv_crush_v2.py`](../../../../notebooks/hypothesis_mechanism/03_h3_cross_earnings_iv_crush_v2.py)
- **Calendar:** the Nasdaq snapshots as backed up on 2027-01-01 (none changed since 2026-12-23).

Average return per trade on minimum capital, 2025, before costs, filters as in the script.

| Universe | Structure | 23 December | Today |
|---|---|---|---|
| $10B or more | short straddle | +0.96% (1,847) | +0.42% (1,926) |
| $10B or more | short strangle | +1.06% (887) | +0.94% (832) |
| All companies | short straddle | -0.16% (3,370) | -0.79% (3,444) |
| All companies | short strangle | +0.33% (1,134) | +0.42% (1,065) |

Large-company short straddle breakeven half-spread fell from 1.32% to 0.45%; its date-clustered t-statistic from 2.50 to 0.97.

## Why the straddle moved

- **Expiry.** It now uses the same expiry as the strangle (`min_short_dte = 3` from `system.toml`) instead of its own 7-day minimum, removed by `d835fc3`.
- **Not only expiry.** With `--min-short-dte 7` the shared straddles have the 23 December expiries, yet the average is +0.33%.
- **Strike choice.** In that 7-day run, 604 trades moved strike and their average fell from +3.11% to +1.06%. Straddles more than 5% from the stock price went from 9% to 20% (17% with the 3-day default). Which commit changed the choice is not yet identified.

The 55 large-company strangles that disappeared all fail the entry check for a premium below $0.50.
