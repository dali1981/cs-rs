# Actionable Plan: Pricing Provenance, Selection Horizon & Mechanical P&L Attribution (Groups A–D)

- **Implements Spec:** [`SPEC-backtest-pricing-selection-and-attribution.md`](../../specs/SPEC-backtest-pricing-selection-and-attribution.md) (§0–§5, §8 Groups A–D)
- **Audit Baseline:** [`audits/AUDIT-2026-11-30-baseline-defects-and-working-tree.md`](audits/AUDIT-2026-11-30-baseline-defects-and-working-tree.md)
- **Deferred (Out of Scope):** Group E (Iron Butterfly wing selection & `max_loss`, separate spec/session) and Spec §7 (Open Policy Decisions D1–D4).

---

## Execution Order & Subagent Dispatch Topology

Once this folder moves from `work/input/` → `work/active/`:

```text
  [S01 — Group A: Cleanup & Revert Silent Policies]
          │  (single write subagent; establishes clean, fail-loud baseline)
          ▼
    ┌─────┴──────────────────────────────────┐
    ▼                                        ▼
[S02 — Group B: Selection Horizon]   [S03 — Group C: Mechanical P&L Attribution
 (cs-strategy + cs-domain +           & Snapshot Clock IT Fix]
  cs-backtest/runner wiring)          (cs-position/attribution + cs-domain +
                                       cs-backtest/attribution wiring)
    └─────┬──────────────────────────────────┘
          ▼  (merge/verify disjoint crate changes together via scripts/check.sh task)
  [S04 — Group D: Condition-Tagged Pricing & A/B Impact Studies]
          │  (Part 1: read-only Polygon data probe on HCA/JLL/SRE/UNP/CVE
          │   Part 2: opt-in tagged pricing outside core IV surface builder
          │   Part 3: controlled with-vs-without Q3 2025 impact studies)
          ▼
  Final Gate: scripts/check.sh full + baseline audit refresh
```

### Why This Partitioning Works Cleanly
- **`S01` runs first alone** because it cleans up uncommitted prototype edits across `cs-pricing`, `cs-position`, and `cs-strategy` so `S02`–`S04` build on a strictly fail-loud baseline with zero hidden fallbacks.
- **`S02` and `S03` can run concurrently** after `S01` because their core crate edits are cleanly separated (`cs-strategy` vs. `cs-position/src/attribution/`). The only shared touchpoint is `cs-backtest/src/engine/runner.rs` (where `S02` touches `StrategyContext` construction and `S03` verifies the attribution invocation); coordinate or serialize the small `runner.rs` hunk if running in the same workspace.
- **`S04` runs last** after `S01`–`S03` are verified green, so the controlled A/B impact studies run on top of clean contract selection and working mechanical daily P&L attribution.

---

## Phase-by-Phase Summary

### Group A — [`S01`](sessions/S01-revert-silent-fallbacks-and-unapproved-policies.md): Revert Silent Fallbacks & Unapproved Global Policies
- Remove hardcoded opposite-type surface IV fallback in `cs-pricing/src/spread_pricer.rs` and `cs-position/src/attribution/greeks_computer.rs`.
- Restore `cs-pricing/src/iv_surface_builder.rs` so core volatility surface construction is untouched by deep-ITM edge cases.
- Remove silent Gatheral calendar variance clamp from `cs-pricing/src/spread_pricer.rs` and `cs-pricing/src/composite_pricer.rs`.
- Remove silent `09:30 → 09:35 → 09:45` and `16:00 → 15:55` fallback loops from `cs-position/src/attribution/snapshot_collector.rs`.
- Revert `cs-position/src/settlement/iron_butterfly_impl.rs` back to base so Group E starts cleanly in its own dedicated spec/session (leaving zero mixed iron-butterfly edits in this initiative).
- Keep the mechanical P&L attribution gate fix (`runner.rs` / `trade_executor.rs`) for `S03` to own cleanly.

### Group B — [`S02`](sessions/S02-factor-selection-horizon-min-exit-dte.md): Factor Contract-Selection Exit Horizon (`min_exit_dte`) Into One Shared Boundary
- Remove duplicated `.effective_criteria()` / `.max(ctx.min_expiration_for_exit())` calls from the 4 individual strategy files (`calendar_spread.rs`, `calendar_straddle.rs`, `straddle.rs`, `iron_butterfly.rs`).
- Introduce an explicit, documented `min_exit_dte: i64` (default `0`, meaning `expiry >= exit_date`; configurable to `>= 1` when a strategy requires remaining maturity/volatility at exit).
- Enforce the horizon constraint in **one** single shared boundary (when building tightened `ExpirationCriteria` / eligible expirations prior to strategy dispatch) so adding a new strategy cannot reintroduce expired-option selection.
- Keep pricing an expired option (`ttm <= 0`) as a hard error.

### Group C — [`S03`](sessions/S03-mechanical-pnl-attribution-and-snapshot-clock.md): Mechanical Daily P&L Attribution & Explicit Snapshot Clock IT Fix
- Ensure daily **P&L attribution** (stored in `PositionAttribution`) runs mechanically for every trade when enabled—both hedged (`rehedge_count > 0`) and unhedged (`rehedge_count == 0`, hedge shares `= 0`).
- Fix the IT / bar-timestamp bug cleanly at the configuration/clock layer: document Polygon's 1-minute bar-close convention (`[09:30, 09:31)` closes at `09:31 ET`), make open/close snapshot times explicit on `AttributionConfig` (e.g., default `09:35 ET` / `15:55 ET`, matching `configs/reference.toml`), and fail/record explicitly when a requested snapshot timestamp has missing data—**zero** silent clock substitution.
- Add clear unit tests verifying both unhedged attribution execution and explicit failure reporting when a configured timestamp has no data.

### Group D — [`S04`](sessions/S04-condition-tagged-pricing-and-impact-studies.md): Condition-Tagged Pricing (Missing Quotes & Deep-ITM Outside Core IV Surface) + A/B Impact Studies
- **D.1 (Data Investigation First):** Inspect raw Polygon daily option files for the 6 Q3 2025 `IV surface interpolation failed` cases (`HCA`, `JLL`, `SRE`, `UNP`, `CVE`) to verify whether calls traded earlier that day or truly had zero call volume all day.
- **D.2 (Condition-Tagged Pricing Architecture):**
  - Keep P&L pure and uncoupled; keep `source` (`Print | Parity | Surface`) plus an explicit optional `pricing_condition_tag` as first-class metadata on priced legs and serialized trade results.
  - Design explicit, **opt-in (default OFF)** condition pricing policies:
    1. *Missing same-type quote condition* (explicit named method—e.g. same-day traded same-type contract with strike adjustment or opposite-type surface parity—strictly opt-in and tagged).
    2. *Deep-ITM condition handled outside `iv_surface_builder.rs`* (delta-1 / intrinsic-dominated contracts routed to an opt-in condition pricer without mutating core IV surface construction, tagged on every affected leg/trade).
    3. *Calendar static no-arbitrage policy* (`Allow` [default, diagnostic only] | `Reject` | `Clamp`), tagged whenever triggered.
- **D.3 (Controlled Impact Studies):** Run Q3 2025 A/B backtests (default OFF vs. each opt-in policy ON), reporting exact count of tagged trades, which symbols triggered, and whether tagged trades produce spurious positive or negative P&L.

---

## Global Subagent Guardrails (Apply to S01–S04)

- Strict compliance with `CONSTRAINTS.md`: 0 compiler warnings, 0 dependency-direction violations, 0 `cs-domain` public API purity violations, 0 new lint suppressions, ignored tests or stubs, `fixtures/demo_golden.txt` unchanged.
- Strict DI and separation of concerns: no hidden fallback constructors, no thin 1-line forwarding wrappers, no DB/FS handles in high-level services.
- Single-pass verification per session via `bash scripts/check.sh task` (and `scripts/check.sh full` at completion of `S04`).
