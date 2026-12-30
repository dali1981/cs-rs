# Strategy Configuration Files

This directory holds two committed configs, `configs/demo.toml` and `configs/reference.toml`.

## Reference

`reference.toml` lists every choice that has an ADR (IV limits, fill policy, gamma trigger, return basis) with a comment on each. A test loads it, so it stays valid. Start there.

## Quick Start

Run from the repository root.

`configs/demo.toml` is a long ATM straddle on NVDA around its August 2024 earnings, on the
embedded fixtures. It is the command in `scripts/demo_command.sh`:

```bash
cargo run --release --no-default-features -p cs-cli --bin cs -- \
  backtest --data-source demo --no-system-config --conf configs/demo.toml \
  --start 2024-08-14 --end 2024-08-28
```

`configs/reference.toml` runs on real market data:

```bash
cargo run --release -p cs-cli --bin cs -- backtest \
  --conf configs/reference.toml \
  --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA
```

## Overriding Config Values

CLI arguments override the file:

```bash
# Iron butterfly with wider wings
cargo run --release -p cs-cli --bin cs -- backtest \
  --conf configs/reference.toml --spread iron-butterfly --wing-width 15 \
  --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA

# Put calendar with a chosen short-leg DTE range
cargo run --release -p cs-cli --bin cs -- backtest \
  --conf configs/reference.toml --spread calendar --option-type put \
  --min-short-dte 7 --max-short-dte 21 \
  --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA
```

## Configuration Priority

1. **CLI arguments** (highest priority)
2. **Strategy config file** (`--conf`)
3. **System config** (`~/.config/cs/system.toml`)
4. **Code defaults** (lowest priority)

## Creating Custom Configs

Copy the reference config, delete what you do not change, and pass the copy with `--conf`:

```bash
cp configs/reference.toml my_strategy.toml
# Edit my_strategy.toml
cargo run --release -p cs-cli --bin cs -- backtest --conf my_strategy.toml \
  --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA
```

## Config File Structure

Every key below is read; an unknown key, or a key in the wrong table, stops
the run. Top-level keys come before the first `[table]`: after a header,
TOML puts a key in that table.

```toml
# Legacy filters (top level): each becomes the rule of its type
min_market_cap = 1_000_000_000   # Event rule min_market_cap, in dollars
# Skip an event whose front-month at-the-money IV is above this (1.5 = 150%): a strategy
# filter, "do not trade when volatility is already extreme". Off when absent. Becomes the
# market rule max_entry_iv. There is no CLI flag for it (ADR-0007).
max_entry_iv = 1.5
# Drop a priced trade when any leg's IV is above this (2.0 = 200%): a data-quality guard,
# "this leg's IV is probably a bad fit". When absent it takes the value of max_entry_iv, so
# a file that only sets max_entry_iv keeps the per-leg check it always had.
# max_leg_iv = 2.0

[strategy]
spread_type = "calendar" | "iron-butterfly" | "straddle"
selection_type = "atm" | "delta" | "delta-scan"   # delta and delta-scan: calendars only
option_type = "call" | "put"     # Calendars only; default "call"
target_delta = 0.50              # For delta/delta_scan strategies
wing_width = 10.0                # For iron butterflies only
straddle_entry_days = 20         # Straddles: enter N trading days before earnings
straddle_exit_days = 5           # Straddles: exit N trading days before earnings

# Structure-agnostic named expiry slots (preferred over legacy [selection] DTE fields).
# Slot names are caller-chosen and decoupled from leg side (Long/Short). Every leg or
# vehicle bound to a slot receives the exact same resolved expiry date per event.
# Cannot be combined with legacy CLI DTE flags (--min-short-dte, --max-short-dte,
# --min-long-dte, --max-long-dte, --min-exit-dte).
# [expiries.main]
# min_entry_dte = 7
# max_entry_dte = 45
# min_exit_dte = 1
#
# [expiries.far]
# min_entry_dte = 14
# max_entry_dte = 90
# min_exit_dte = 1
# after = "main"

[selection]
# Legacy two-slot fallback when [expiries] is omitted (mapped to neutral slots e0 -> e1).
# Note: min_straddle_dte was removed in S01; set min_entry_dte on [expiries.<slot>] instead.
min_short_dte = 3
max_short_dte = 45
min_long_dte = 14
max_long_dte = 90
min_iv_ratio = 1.5               # Optional: short-dated IV / long-dated IV
min_iv_ratio_basis = "atm-7-30"  # "atm-7-30" (default) or "traded-legs" (calendars only)

[pricing]
model = "sticky_strike" | "sticky_moneyness" | "sticky_delta"
vol_model = "linear" | "svi"     # svi: delta and delta-scan selection only

[timing]
entry_hour = 9
entry_minute = 35
exit_hour = 15
exit_minute = 55

# Rules beside the legacy filters. The same rule as a legacy filter is fine;
# a different threshold for it (say a max_entry_iv rule at 2.0 here) stops the run.
[[rules.market]]
type = "iv_slope"
short_dte = 7                    # Short-term DTE for IV
long_dte = 30                    # Long-term DTE for IV
threshold_pp = 0.05              # Minimum slope in percentage points (5pp)

[[rules.event]]
type = "symbols"
include = ["AAPL", "MSFT"]

[[rules.trade]]
type = "entry_price_range"
min = 0.50                       # Minimum entry price
max = 50.0                       # Maximum entry price

# Entry checks: minimum net premium per share (debit paid or credit received)
# before a priced trade is simulated. These are the defaults.
[entry_checks.min_entry_cost]
calendar = 0.05
calendar_straddle = 0.50
straddle = 0.50                  # long, short and post-earnings
iron_butterfly = 0.10            # short and long
```

## Filters and rules

Every setting is either applied or the run stops with a configuration error
before any data loads. Nothing is accepted and then ignored.

**`min_iv_ratio` and its basis.** `min_iv_ratio` is a short-dated IV over a
long-dated IV. `min_iv_ratio_basis` (`--min-iv-ratio-basis`) says which:

| basis | compares | checked | structures |
|---|---|---|---|
| `atm-7-30` (default) | ATM IV at 7 DTE / ATM IV at 30 DTE | before selection, as a market rule | all |
| `traded-legs` | the calendar's short-leg IV / long-leg IV at entry | after pricing; drops as `IV_RATIO_BELOW_MIN` | calendars only |

The ATM 7/30 basis uses the same maturities for every event, so one threshold
means the same thing everywhere. The traded legs' maturities vary by event.

**Legacy filter fields become rules.** The top-level filter fields are
migrated into the rule of their type, whatever the `[rules]` section holds:

| legacy field | rule |
|---|---|
| `symbols` | `[[rules.event]] symbols` |
| `min_market_cap` | `[[rules.event]] min_market_cap` |
| `max_entry_iv` | `[[rules.market]] max_entry_iv` |
| `min_iv_ratio` with basis `atm-7-30` | `[[rules.market]] min_iv_ratio`, DTE 7 and 30 |
| `min_notional` | `[[rules.market]] min_notional` (not implemented: an error) |
| `min_entry_price`, `max_entry_price` | `[[rules.trade]] entry_price_range` |

The same rule already in `[rules]` counts as migrated. A different rule of the
same type (say `max_entry_iv = 0.5` with a `max_entry_iv` rule at 1.5) is not
migrated: the run stops and names both. Before RS-1.6, any rule in a tier
silently dropped that tier's legacy fields.

**CLI rule flags** (`--entry-iv-slope`, `--entry-iv-vs-hv`) replace the file's
rule of the same type and keep its other rules.

**Entry checks.** Every priced trade must have its structure's sign (a
calendar, calendar straddle, long straddle or long iron butterfly is a debit;
a short straddle or short iron butterfly a credit), a premium of at least
`[entry_checks.min_entry_cost]` for its structure, and every leg's IV at or
below `max_leg_iv` when set (else `max_entry_iv`). A trade that fails is dropped as
`ENTRY_VALIDATION_FAILED`. Before RS-1.1 the backtest path never ran these
checks.

**Not implemented.** `iv_vs_hv` and `min_notional` rules stop the run: market
rules have no historical-volatility or option-volume input yet (RS-1.8).
