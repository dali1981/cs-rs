# Audit: findings in scope

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md)
- **Author (model):** claude-sonnet-5-6 (Anthropic), via Hermes Agent · 2026-12-27
- **Method:** static search at `4943b59`. **Nothing was reproduced by running it.** Full descriptions are in [`work/review/`](../../../review/00-INDEX.md), reports 02–06.

| Finding | Session | State | Evidence |
|---|---|---|---|
| STR-02 | S01 | Fixed in S01 (`d835fc3`, `c447350`) | Reproduced in red-phase tests; replaced `min_straddle_dte` with per-slot `ExpirySchedule` + `LegSpec` and rejected delta selection on non-calendars |
| PRC-03 | S02 | Code present | `cs-analytics/src/iv_surface.rs:119` falls back to the other option type |
| PRC-04 | S02 | Code present | `spread_pricer.rs:703-739` estimates volatility, defaults to 0.30 |
| PRC-06 | S02 | Partly checked | `try_put_call_parity` at `spread_pricer.rs:751`; tagging and age not re-read |
| STR-11 | S02 | Partly checked | `hedging/engine.rs:597,612` turns missing Greeks into 0.0 |
| PRC-01 | S03 | Code present | `vol_slice.rs` uses `inv_norm_cdf(delta + 1.0)` for puts |
| PRC-02 | S03 | Code present | `get_iv_at_strike` (`vol_slice.rs:298`) never reads the mode or SVI fit |
| PRC-07 | S03 | Not re-checked | several small gaps; confirm each |
| STR-01 | S04 | Code present | only one provider implements `compute_gamma`; `hedging.rs:841` uses 0.0 |
| STR-04 | S04 | Code present | `set_entry_vol` has no caller |
| STR-10 | S04 | Code present | `iron_butterfly_impl.rs:112` uses the call wing |
| APP-07 | S05 | Code present | `demo_repos.rs:289` takes `timestamp <= target` |
| APP-08 | S05 | Code present (IB only) | `ib_options_repo.rs` maps read errors to `NotFound` |
| APP-11 | S05 | Code present | `atm_iv_use_case.rs:141,147` returns `Ok(None)` on any error |
| APP-12 | S05 | Code present | `minute_aligned_iv_use_case.rs:685` passes `max_window + 10` |
| APP-13 | S05 | Code present | BPR failures logged at `debug` (`runner.rs:166`, `bpr.rs:203`) |
| APP-16 | S05 | Code present | `into_values()` order in `repositories.rs:81`; effect on selection unproven |
| DOM-02 | S06 | Code present | `rolling_result.rs:219` (3x credit), `capital.rs:146` |
| DOM-05 | S06 | Code present | `accounting_statistics` is called only by tests |
| DOM-14 | S06 | Code present | `rollable.rs:74-78` does not state signs |
| DOM-16 | S06 | Code present | `has_accounting.rs:64` returns 0.0 for missing capital |
| APP-06 | S06 | Code present | `matrix.rs:389` hard-codes `sessions_processed` |
| APP-20 | S06 | Code present | `config/mod.rs:285,319`; no caller found |
| PRG-04 | S06 | Code present | `cs-python/src/domain.rs:237-244` Greeks are `None`; `test = false` |
