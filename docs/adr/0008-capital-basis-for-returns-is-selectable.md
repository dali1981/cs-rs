# ADR-0008: Hedge capital and credit-trade capital have a default and a selectable alternative

Status: Accepted (not yet implemented; tasks C3 and C4 in `tasks/plan.md`)
Date: 2026-10-17

## Context

Return on capital depends on two definitions that disagree today (review items 0.6, 0.8):

- **Hedge capital.** `cs-domain/src/hedging.rs` uses peak shares x spot at the peak: long
  hedges at full notional, short hedges times `margin_rate`. `cs-domain/src/pnl/convert.rs`
  uses peak shares x average hedge price x 0.5 for both sides. Both are printed.
- **Credit trades.** `CapitalRequirement::for_premium_basis` uses the premium as capital,
  which overstates return on capital. The code comment calls it a conservative proxy.

## Decision

Implement both for each, pick a default, label the output.

```toml
[hedging]
# peak_margin:   peak shares x spot at the peak; long at full notional, short x margin_rate.
#                Closest to the cash and margin actually tied up. Default.
# average_price: peak shares x average hedge price x 0.5. Understates capital when spot
#                moves after entry.
capital_basis = "peak_margin"
```

For credit trades the default return basis is margin-based capital (the existing
`MarginCalculator`). `ReturnBasis::Premium` stays selectable and reproduces the old number.

## Consequences

- Printed returns change for hedged and credit runs under the defaults. Each task records
  before and after on the fixed backtest; anything published earlier is rerun.
- One function computes hedge capital; the four copies in `convert.rs` collapse into a call to it.
- The output names the basis it used.
