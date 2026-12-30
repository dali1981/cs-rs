# `build_bpr_contexts` substitutes entry spot when exit spot fails `Decimal::try_from`

**State:** Done in [session S01](../../archived/2026-12-29-01-triage-hardening-and-fixes-01-margin-and-pnl-correctness/sessions/S01-plan.md).

**Source:** Observed during S02 of [nothing-stale](../../archived/2026-12-26-01-cleanup-06-nothing-stale/sessions/S02-plan.md) (2026-12-29).

In `cs-backtest/src/engine/runner.rs:124`, `build_bpr_contexts` computes:

```rust
let exit_spot = Decimal::try_from(sim.exit_spot).unwrap_or(fallback_spot);
```

where `fallback_spot` is the entry spot. If `sim.exit_spot` is non-finite or fails `Decimal::try_from`, BPR evaluation silently reuses the entry spot rather than recording a failed timestamp or BPR degradation (`clean-design` R6). Return a checked error or skip/degrade the BPR snapshot explicitly (natural fit when splitting `runner.rs` in S04 of [nothing-stale](../../archived/2026-12-26-01-cleanup-06-nothing-stale/README.md)).
