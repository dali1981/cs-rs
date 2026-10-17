# ADR-0007: The two entry-IV caps are separate config-file settings, not CLI flags

Status: Accepted (not yet implemented; task B8 in `tasks/plan.md`)
Date: 2026-10-17

## Context

`max_entry_iv` has two active meanings (review item 1.7):

1. A market rule (`MarketRule::MaxEntryIv`, `rules/evaluator.rs`) on the front-month ATM IV:
   skip the event when volatility is already extreme. It acts before pricing.
2. A check on the priced trade (`execution/*_impl.rs`, `validate_entry`): reject a trade when
   any leg's IV exceeds the cap, because that IV is likely unreliable. It acts after pricing.

One setting switches both on. A log line says "per-leg IV" while the config says
"entry IV". `--max-entry-iv nan` rejects every trade under rule 1 and none under rule 2.

## Decision

Two settings, in the TOML config only. The `--max-entry-iv` flag is removed.

```toml
[entry]
# Skip the event when the front-month at-the-money IV is above this (e.g. 1.5 = 150%).
# A strategy filter: "do not trade when volatility is already extreme". Off when absent.
max_entry_iv = 1.5

# Reject a priced trade when any leg's IV is above this. A data-quality guard:
# "this leg's IV is probably a bad fit". When absent it takes the value of max_entry_iv,
# so a config that only sets max_entry_iv behaves as before.
# max_leg_iv = 2.0
```

Both must be finite and above zero; the config load rejects anything else with the key's name.

## Consequences

- A rejection message names the key that fired.
- Scripts and docs that pass `--max-entry-iv` must move to the config file. The task greps
  `scripts/`, `docs/`, `README.md` and notebooks before removing the flag.
- Python bindings that bypass the CLI are unaffected.
