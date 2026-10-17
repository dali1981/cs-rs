# ADR-0006: The gamma hedge trigger is an explicit choice, defaulting to delta drift

Status: Accepted; implemented 2026-10-17 (task B7)
Date: 2026-10-17

## Context

The `gamma` hedge strategy fires when `|gamma| x spot^2 x 0.01 > delta_threshold x 100`
(`cs-cli/src/config/app.rs`, `cs-domain/src/hedging.rs`). The left side is the dollar
value of the delta change over a 1% move. The right side is a fixed 10 dollars at the
default `delta_threshold` of 0.10. That matches the delta strategy only for a stock near
$100: a $20 stock needs about 2 and a $500 stock about 50. The `x 100` had no comment or test.

Verified in the code: the simulator updates `option_delta += option_gamma * spot_change`, so gamma and
delta are on the same per-share scale. The `delta_drift` formula relies on that.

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

- Results move for gamma-hedged runs on stocks far from $100 under the default. No before/after
  number was recorded: the demo backtest cannot run from a clean checkout and has no hedging (task G4).
  A real-data gamma run should be compared once before the new default is trusted.
- `delta_threshold` is the only threshold for `delta` and `delta_drift`; the `x 100` is gone.
- The config file comments above are the user-facing explanation; this ADR is the reason.
