# Plan

1. **Done:** rerun 2025 on today's code ([audit](audits/AUDIT-2027-01-01-rerun-on-current-code.md)).
2. Find which change moved the strike choice, decide how far from the stock price an "at-the-money" strike may be, then rerun.
3. Run 2024 the same way, leaving out September to November (option data is badly incomplete).
4. Add `--half-spread-pct`, `--commission-per-leg-side` and `--pure-print-only` to `cs risk-sweep` and `cs allocate`, and company size as a column of the matrix.
5. Check real closing bid-ask spreads, if a free source exists.

Still wanted from the old follow-up: testing the filtering signals on data they were not chosen on.
