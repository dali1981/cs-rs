# ADR-0010: Default fill policy remains `FixedWindow` (renamed from `Legacy`); `Density` stays opt-in

Status: Accepted and decided (D1t closed 2026-11-28): default remains `FixedWindow` (renamed from `Legacy`; `"legacy"` was retired in favor of `"fixed_window"`); `Density` remains opt-in
Date: 2026-10-17 (updated 2026-11-28 after A5 & D1t)

## Context

`FillPolicy` offers two distinct execution-pricing methodologies (`docs/execution_price_policy.md`):

| Dimension | `FixedWindow` (formerly `Legacy`, default) | `Density` (opt-in) |
|---|---|---|
| **Fallback order** | `print -> parity -> surface` | `print (age-capped by 15m density) -> 120m surface -> stale print -> parity` |
| **Window coupling** | Single fixed lookback (`--max-option-bar-age`, default 15m) for prints and surface | Decouples print freshness (`3/15/20/60m` by `prints_15m`) from 120m surface window |
| **Exit look-ahead** | Chain-wide +30m forward fallback when 15m chain is empty | Backward-only (120m window), no forward look-ahead |
| **Unusable bar closes** | Takes latest bar first, then checks close | Skips null/NaN/`<= 0` closes first so an older valid print stands |

Task A5 aligned `pricing_study.rs` and `spread_pricer.rs` on `prints_15m`, recalibrated `DensityFill` thresholds on production counts (`130 / 55 / 12`, keeping `3 / 15 / 20 / 60` min), and measured both methods on 456,588 study rows and three fixed backtests (`pre`, `cross`, `pre-09:35`):
- Study pricing error drops overall (`4.68%` -> `4.07%` median; `35.80%` -> `30.00%` p90), and `pre`/`cross` tail noise falls (`SD` `$209 -> $97` on `pre`, `$191 -> $150` on `cross`).
- On fully printed trades (`4/4` prints), both methods agree (`median diff = $0.00`).
- At `09:35` entries, `Density`'s 120m window is truncated by the 09:30 open (5m entry vs 120m exit asymmetry), moving `pre-09:35` mean P&L from `-$9.60` to `-$22.44`.

## Decision

1. **Keep `FixedWindow` as the default** (`FillPolicy::default()`), closing D1t. Preserves continuity with historical runs and cross-engine comparisons (`cs-q`, `options_strategy`) while avoiding unrequested baseline shifts and the `09:35` entry/exit window asymmetry.
2. **Rename `Legacy` → `FixedWindow`** (`"fixed_window"` in TOML, `--fill-policy fixed-window` in CLI) so the name describes the methodology rather than implying deprecation (`"legacy"` was retired in favor of `"fixed_window"`).
3. **`Density` stays opt-in** via `--fill-policy density` or `[pricing.fill] kind = "density"`.

## Consequences

- Default backtest results are unchanged.
- Both methodologies are clearly named, documented, and independently selectable.
