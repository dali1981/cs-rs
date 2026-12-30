# SPEC: backtest results can be trusted

- **Status:** Implemented 2026-12-27 (including R6 follow-up in [`work/archived/2026-12-26-01-cleanup-01b-read-failures-stay-loud/`](../archived/2026-12-26-01-cleanup-01b-read-failures-stay-loud/README.md))
- **Initiative:** [`work/archived/2026-12-26-01-cleanup-01-trustworthy-results/`](../archived/2026-12-26-01-cleanup-01-trustworthy-results/README.md)
- **Author:** Mohamed-Ali Ben Hamouda · 2026-12-27

## Rules

1. **R1.** No substitute value (IV, Greeks, price) is used unless the result carries a tag saying so.
2. **R2.** A value that cannot be computed is `None` or an error, never `0`, a default or a partial sum.
3. **R3.** All vehicles compared for one event use the same expiry rule.
4. **R4.** Every accepted option takes effect, or the run is rejected.
5. **R5.** Every adapter, demo included, follows the same time rules.
6. **R6.** A read failure is never reported as "no data".
7. **R7.** The same position gives the same return on capital in every path.

Each rule is enforced by committed behaviour tests.

## Out of scope

Merging execution paths (program initiative 3), CI (2), and moving code between layers (5).
