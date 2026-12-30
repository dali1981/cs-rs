# Significant results

Changes and bugs that moved this repository's results, one file each. What counts, and who writes
an entry, is defined in the `session-execution` skill.

**Last reviewed by `improve-from-results`:** never

## Entries, oldest first

- [2026-12-28](2026-12-28-attribution-ignored-pricing-model.md): bug. Daily P&L attribution ignored the run's pricing model (`29986c8`).
- [2026-12-30](2026-12-30-hedge-pnl-row-gross-of-costs.md): bug. The `Hedge P&L` row left out hedge costs, and `total_pnl()` / `avg_pnl()` left out the hedge.
- [2026-12-30](2026-12-30-bpr-capped-leftover-buying-power-unused.md): intended change. `risk-sweep --policy bpr-capped` no longer spends leftover buying power in its second sizing pass.
