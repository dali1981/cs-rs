# ADR-0010: The default fill policy stays `legacy` until a measured comparison says otherwise

Status: Accepted (the rule); the flip itself is undecided (task D1t in `tasks/plan.md`)
Date: 2026-10-17

## Context

`FillPolicy::Density` prices a leg by how many contracts printed around the target time.
It is wired through config, CLI and the entry and exit paths with `legacy` as the default
(`docs/execution_price_policy.md`). Review found its thresholds (110/45/9) were calibrated
on a different count than production uses, its wiring has no tests, and the adapters
disagree on the chain rule. See tasks A1-A6.

## Decision

`legacy` stays the default. The default changes only when, on the same fixed backtest, with
the same trade set, density is measured against legacy on P&L, trade count and pricing
error, and the owner approves the table. The comparison, its inputs and the count the
thresholds use are recorded in `docs/execution_price_policy.md`; this ADR is superseded by
a new one when the default flips.

## Consequences

- Nothing about density affects published results until then.
- The owner reviews the A5 table; Claude does not flip the default.
