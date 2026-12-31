# Non-finite `sim.exit_spot` passed as raw `f64` to downstream post-simulation consumers

**State:** Planned in [01-triage-silent-bugs-and-hygiene](../2026-12-31/01-triage-silent-bugs-and-hygiene/REVIEW-POINTS.md) (`TRG2-03`)

**Source:** Observed during `S01` of [`margin-and-pnl-correctness`](../../archived/2026-12-29-01-triage-hardening-and-fixes-01-margin-and-pnl-correctness/sessions/S01-plan.md) (2026-12-30).

In [`cs-backtest/src/engine/runner/mod.rs`](../../../cs-backtest/src/engine/runner/mod.rs#L172-L245), `S01` removed the silent entry-spot fallback in `build_bpr_contexts` when `Decimal::try_from(sim.exit_spot)` fails and marked `EnrichmentDegradation::BprTimelinePartial` / `BprTimelineFailed`.

However, `sim.exit_spot` (a raw `f64`) is still forwarded to other downstream consumers in `simulate_and_finalize_trade`:
- `trade.to_result(...)` via `SimulationOutput` (`L182-L194`)
- `exec_config.apply_trading_costs(...)` (`L196-L208`)
- `enrichment::attach_post_trade_enrichments(...)` (`sim_exit_spot`, consumed by daily marks / attribution) (`L230-L248`)

(Note: `pos.try_calculate_pnl(sim.exit_spot)` at `L211` already returns a checked `Result`.)

Audit whether `sim.exit_spot` can ever be non-finite at this boundary and, if so, whether those downstream consumers handle non-finite values safely or should be guarded with a validated spot type (`clean-design` R5/R6).
