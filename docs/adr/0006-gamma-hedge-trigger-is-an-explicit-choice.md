# ADR-0006: The gamma hedge trigger is an explicit choice, defaulting to delta drift

Status: Accepted (not yet implemented; task B7 in `tasks/plan.md`)
Date: 2026-10-17

## Context

The `gamma` hedge strategy fires when `|gamma| x spot^2 x 0.01 > delta_threshold x 100`
(`cs-cli/src/config/app.rs`, `cs-domain/src/hedging.rs`). The left side is the dollar
value of the delta change over a 1% move. The right side is a fixed 10 dollars at the
default `delta_threshold` of 0.10. That matches the delta strategy only for a stock near
$100: a $20 stock needs about 2 and a $500 stock about 50. The `x 100` had no comment or test.

Assumption to verify in the B7 test: position gamma is on the same per-share scale as
position delta (`shares_to_hedge` multiplies delta by 100, so delta is per share).

## Decision

Both rules exist, and the config names which one runs:

```toml
[hedging]
strategy = "gamma"
gamma_trigger = "delta_drift"       # default
# delta_drift:  fire when |gamma| * spot * 0.01 > delta_threshold
#               (the delta moves by more than delta_threshold over a 1% move;
#                same unit as the delta strategy, correct at any share price)
# dollar_gamma: fire when |gamma| * spot^2 * 0.01 > gamma_dollar_threshold
#               (a fixed dollar exposure, whatever the share price)
gamma_dollar_threshold = 10.0       # used only by dollar_gamma; 10.0 = the old default at $100
```

`delta_drift` is the default because it needs one threshold with one meaning and scales
with the price. `dollar_gamma` stays for runs that want a fixed dollar exposure; with the
default threshold it reproduces the old rule.

## Consequences

- Results move for hedged runs on stocks far from $100 under the default. The task records
  before and after numbers on the fixed backtest.
- `delta_threshold` is the only threshold for `delta` and `delta_drift`; the `x 100` is gone.
- The config file comments above are the user-facing explanation; this ADR is the reason.
