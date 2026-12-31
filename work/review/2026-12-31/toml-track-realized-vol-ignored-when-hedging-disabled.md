# TOML `[hedging] track_realized_vol = true` silently ignored when hedging is disabled

**State:** Planned in [01-triage-silent-bugs-and-hygiene](01-triage-silent-bugs-and-hygiene/REVIEW-POINTS.md) (`TRG2-04`)

**Source:** Observed during S05 Fix Pass 1 of [`07-sizing-and-allocation-architecture`](../../archived/2026-12-26-01-cleanup-07-sizing-and-allocation-architecture/sessions/S05-plan.md) (2026-12-31).

## Observation

In `cs-cli/src/config/app.rs` (`AppConfig::hedging_to_domain_config`), when `[hedging] enabled = false` (the default) and a TOML config sets `[hedging] track_realized_vol = true`, the early return for `!self.hedging.enabled` drops `track_realized_vol` back to `HedgeConfig::default().track_realized_vol` (`false`).

By contrast, passing `--track-realized-vol` on the CLI without `--hedge` fails closed in `BacktestConfigBuilder::build_raw_config` (`args.hedging.sub_flags_given() && !app_config.hedging.enabled`). As a result, a TOML file with `[hedging] track_realized_vol = true` and hedging off is silently accepted and ignored in both 1-contract and portfolio modes (pre-existing behavior outside S05 scope).

## Proposed Follow-Up

Reject `[hedging] track_realized_vol = true` (or other non-default `[hedging]` execution keys) when `[hedging] enabled = false` inside `AppConfig::hedging_to_domain_config`, matching the CLI fail-closed behavior (`clean-design` R7).
