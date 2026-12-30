# Session S01 Plan: Iron-Butterfly Margin Scaling and BPR Exit-Spot Handling

- **Session Card:** [`S01-iron-butterfly-margin-and-bpr-exit-spot.md`](S01-iron-butterfly-margin-and-bpr-exit-spot.md)
- **Implements Spec:** [`README.md`](../README.md) (Initiative 01: margin and P&L correctness) · [`PLAN.md`](../PLAN.md)
- **Audit:** [`AUDIT-margin-and-pnl-correctness.md`](../audits/AUDIT-margin-and-pnl-correctness.md)
- **Findings:** `TRG-01`, `TRG-02` ([`01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md))
- **State:** `Committed`
- **Target Branch:** `fix/margin-and-pnl-correctness`
- **Base Commit:** `92229180d210568b657830e37cdeb63039aa8bd8`
- **Numbers Move:** None expected (all reference runs use single-contract `|qty| == 1` BPR legs and finite exit spots; verified before and after across all 4 `CONSTRAINTS.md` reference runs)
- **Roles:**
  - **Planner:** Gemini Neon
  - **Implementer:** Claude Sonnet 5.6
  - **Validator:** Gemini Neon

---

## Owner Decisions

| ID | Topic | Options | Recommendation | Decision |
|---|---|---|---|---|
| `D1` | Non-convertible `sim.exit_spot` in `build_bpr_contexts` (from `PLAN.md`) | **A:** Do not drop the trade and do not fabricate an exit BPR context from entry spot; omit invalid exit context and record explicit BPR degradation/diagnostic.<br>**B:** Drop the trade with a typed error. | **A** (pre-locked in `PLAN.md`) | **A (Locked — owner confirmed: "dont drop the trade, especially if it is an exit. log error and mark error in results")** |
| `D-S01-1` | Exact representation of `D1 = A` when `Decimal::try_from(sim.exit_spot)` fails in `build_bpr_contexts` | **A1:** Omit exit context + `tracing::warn!`; degrade only if `equity_repo` also fails.<br>**A2:** Omit exit context, log `tracing::error!`, and propagate `bpr_exit_spot_error: Option<&str>` into `attach_post_trade_enrichments` → `attach_bpr_timeline` so `EnrichmentDegradation::BprTimelinePartial` (or `BprTimelineFailed` if no snapshots) is **always** recorded on `result.degraded_enrichments` when `MarginMode != Off`. | **A2** (matches owner directive) | **A2 (Locked — owner: "dont drop the trade, especially if it is an exit. log error and mark error in results")** |
| `D-S01-2` | Balanced-quantity match & signed `net_cost_per_share` parity in `RegTOptionEngine::iron_butterfly_margin` | **A (Recommended):** Alongside switching `Decimal::from(leg.qty)` → `Decimal::from(leg.qty.signum())`, return `None` from the iron-butterfly spread matcher on zero/unbalanced wing quantities (`q == 0 || wing_call.qty != -q || wing_put.qty != -q`) so `RegTOptionEngine::compute` falls through to conservative per-leg Reg-T margin (never rejecting the trade), and compute credit/debit using `(-net_cost_per_share).max(Decimal::ZERO)` / `net_cost_per_share.max(Decimal::ZERO)`, matching `iron_condor_margin` (`cs-domain/src/accounting/bpr/mod.rs:632-649`).<br>**B:** Change only line 404 (`leg.qty` → `leg.qty.signum()`) and leave unbalanced-wing matching and `.abs()` untouched. | **A** | **A (Approved — fall through to per-leg Reg-T on unbalanced wings, never rejecting the trade)** |

---

## Finding Provenance & Phase 0 Discovery

### `TRG-01`: `RegTOptionEngine::iron_butterfly_margin` double-scales `qty > 1`
- **Provenance:** [`work/review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-01-regtoptionengineiron_butterfly_margin-double-scales-qty--1), originally logged in [`work/review/2026-12-27/regt-iron-butterfly-multi-contract-qty.md`](../../../review/2026-12-27/regt-iron-butterfly-multi-contract-qty.md).
- **Verified live site:** [`cs-domain/src/accounting/bpr/mod.rs:351-416`](../../../../cs-domain/src/accounting/bpr/mod.rs#L351-L416):
  - Line 387–390 checks `center_call.qty.abs() != center_put.qty.abs()`, but does **not** check `center_call.qty == 0` or that `wing_call.qty == -center_call.qty` and `wing_put.qty == -center_call.qty`.
  - Lines 402–405:
    ```rust
    let qty = Decimal::from(center_call.qty.unsigned_abs());
    let net_premium = legs.iter().fold(Decimal::ZERO, |acc, leg| {
        acc + (Decimal::from(leg.qty) * leg.mark_premium.value())
    });
    ```
  - Lines 407–415 convert `net_premium.abs()` to `PerContract`, call `self.calc.iron_butterfly_margin(...)` (credit) or `self.calc.debit_spread_margin(...)` (debit), and multiply `per_contract.value() * qty`.
- **Concrete failure modes verified:**
  - **Credit iron butterfly** (`center = -2`, `wings = +2`, `wing_width = 10`, `net_credit = 6/share`):
    - Current code: `net_premium = -12`, `net_premium.abs() = 12` → `($1000 - $1200).max(0) * 2 = $0` (clamped to zero!).
    - Correct value: `($1000 - $600) * 2 = $800`.
  - **Debit iron butterfly** (`center = +2`, `wings = -2`, `net_debit = 6/share`):
    - Current code: `net_premium = 12` → `$1200 * 2 = $2400` (`4×` instead of `2×`!).
    - Correct value: `$600 * 2 = $1200`.
- **Sibling parity verified:** `standard_butterfly_margin` (L509–516), `condor_margin` (L564–571), `iron_condor_margin` (L632–649), and `calendar_straddle_margin` (L740–742) all validate matched leg quantities and fold `Decimal::from(leg.qty.signum()) * leg.mark_premium.value()`.
- **Callers verified:**
  - `RegTOptionEngine::iron_butterfly_margin` is private; sole caller is `RegTOptionEngine::compute` at [`cs-domain/src/accounting/bpr/mod.rs:274`](../../../../cs-domain/src/accounting/bpr/mod.rs#L274).
  - Existing unit tests in `cs-domain/src/accounting/bpr/mod.rs`: **0 tests** currently cover `iron_butterfly_margin`.
  - `cs-position/src/margin/bpr.rs:108-111` currently constructs `OptionLegInput` with `qty = 1` or `-1` (so reference runs are unaffected until multi-contract sizing lands in Initiative 7).

### `TRG-02`: `build_bpr_contexts` silently substitutes entry spot when exit spot fails `Decimal::try_from`
- **Provenance:** [`work/review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md`](../../../review/2026-12-29/01-triage-hardening-and-fixes/01-findings.md#trg-02-build_bpr_contexts-silently-substitutes-entry-spot-when-exit-spot-fails-decimaltry_from), originally logged in [`work/review/2026-12-29/bpr-exit-spot-falls-back-to-entry-spot.md`](../../../review/2026-12-29/bpr-exit-spot-falls-back-to-entry-spot.md).
- **Verified live site:** [`cs-backtest/src/engine/runner/mod.rs:60-79`](../../../../cs-backtest/src/engine/runner/mod.rs#L60-L79):
  - Line 69: `let fallback_spot = contexts[0].spot;`
  - Line 70: `let exit_spot = Decimal::try_from(sim.exit_spot).unwrap_or(fallback_spot);`
- **Callers & downstream flow verified:**
  - `build_bpr_contexts` is private; sole caller is `simulate_and_finalize_trade` at [`cs-backtest/src/engine/runner/mod.rs:155`](../../../../cs-backtest/src/engine/runner/mod.rs#L155).
  - `&bpr_contexts` is passed via `enrichment::PostTradeEnrichmentContext` into `enrichment::attach_post_trade_enrichments` ([`cs-backtest/src/engine/runner/mod.rs:205-221`](../../../../cs-backtest/src/engine/runner/mod.rs#L205-L221)) → `attach_bpr_timeline` ([`cs-backtest/src/engine/enrichment.rs:19-74`](../../../../cs-backtest/src/engine/enrichment.rs#L19-L74)) → `cs_position::build_bpr_timeline` ([`cs-position/src/margin/bpr.rs:41-215`](../../../../cs-position/src/margin/bpr.rs#L41-L215)).
  - Existing tests calling `attach_post_trade_enrichments` / `attach_bpr_timeline`:
    - [`cs-backtest/src/engine/runner/enrichment_tests.rs:230`](../../../../cs-backtest/src/engine/runner/enrichment_tests.rs#L230) (`attach_bpr_timeline`)
    - [`cs-backtest/src/engine/runner/enrichment_tests.rs:462`](../../../../cs-backtest/src/engine/runner/enrichment_tests.rs#L462) (`attach_post_trade_enrichments`)
  - No other callers exist across the workspace.

---

## Design (`clean-design` Check)

1. **Modules (R3, R10):**
   - `cs-domain/src/accounting/bpr/mod.rs`: computes Reg-T and stock margin snapshots for option structures and hedges.
   - `cs-backtest/src/engine/runner/mod.rs`: orchestrates single-trade simulation, cost/hedge application, and post-trade enrichment wiring.
   - `cs-backtest/src/engine/enrichment.rs`: attaches optional post-trade enrichments (BPR timeline, attribution, daily marks) and records `EnrichmentDegradation` tags on `StructuredTradeResult`.
   - `cs-backtest/src/engine/runner/enrichment_tests.rs`: tests post-trade enrichment and BPR context construction for the runner.
2. **Boundaries and dependency direction (R3, R4):**
   - No new imports or cross-crate dependencies. `cs-domain` remains pure domain logic with zero infrastructure imports; `cs-backtest` depends inward on `cs-position` and `cs-domain`. No CLI/Python entry points are touched.
3. **Interfaces (R5, R7, R8, R11):**
   - No public API signatures change (all modified functions/structs in `cs-backtest` are private or `pub(crate)`).
   - `RegTOptionEngine::iron_butterfly_margin(&self, legs: &[OptionLegInput]) -> Option<Decimal>` (private; called by `RegTOptionEngine::compute`) keeps `PerShare` → `PerContract` unit wrappers and returns `None` on zero/unbalanced wing quantities so `compute` falls through to conservative per-leg Reg-T margin.
   - `build_bpr_contexts(entry_context: BprPricingContext, sim: &HedgedSimulationOutput<CompositePricing>) -> BprContextBuild` (private; called by `simulate_and_finalize_trade`) returns `contexts: Vec<BprPricingContext>` and `exit_spot_error: Option<String>`.
   - `PostTradeEnrichmentContext<'a>` (`pub(crate)`) gains `pub(crate) bpr_exit_spot_error: Option<&'a str>`, consumed by `attach_post_trade_enrichments` → `attach_bpr_timeline`.
4. **Error handling (R6):**
   - In `iron_butterfly_margin`: malformed/unbalanced 4-leg inputs return `None` (falling through to per-leg Reg-T calculation rather than silently mis-scaling).
   - In `build_bpr_contexts` + `attach_bpr_timeline`: when `Decimal::try_from(sim.exit_spot)` fails:
     - The trade is **not** dropped.
     - No exit `BprPricingContext` is fabricated from `entry_context.spot`.
     - `tracing::error!` logs the non-convertible exit spot with symbol, exit time, value, and conversion error.
     - `attach_bpr_timeline` records `EnrichmentDegradation::BprTimelinePartial` (when `timeline.is_some()`) or `EnrichmentDegradation::BprTimelineFailed` (when `timeline.is_none()`) on `result.degraded_enrichments` whenever BPR is enabled (`MarginMode != Off`), even if `equity_repo` subsequently returned a spot.
5. **Reuse and removal (R1, R2, R9):**
   - Reuses `MarginCalculator::iron_butterfly_margin`, `MarginCalculator::debit_spread_margin`, `PerShare::to_per_contract`, and the existing `EnrichmentDegradation::{BprTimelinePartial, BprTimelineFailed}` tags on `StructuredTradeResult`.
   - Deletes the `fallback_spot` / `unwrap_or(fallback_spot)` silent substitution in `build_bpr_contexts` and the double-scaled `Decimal::from(leg.qty)` fold in `iron_butterfly_margin`.
6. **Tests and checks (R12):**
   - Failing-first unit tests in `cs-domain/src/accounting/bpr/mod.rs` (credit & debit iron butterflies at `qty = 1` and `qty = 2`, asymmetric wings, plus unbalanced/zero-qty fallthrough to per-leg Reg-T margin).
   - Failing-first unit tests in `cs-backtest/src/engine/runner/enrichment_tests.rs` (`build_bpr_contexts` with `f64::NAN`, `f64::INFINITY`, `f64::NEG_INFINITY`, and finite `sim.exit_spot`; plus `attach_bpr_timeline` verifying `EnrichmentDegradation::BprTimelinePartial` is marked both when `equity_repo` lacks exit spot and when `equity_repo` succeeds).
   - Full repo gate (`scripts/check.sh full`) and all 4 `CONSTRAINTS.md` reference runs before and after.

---

## Implementation Plan (Logical Steps)

### Step 1: Fix `RegTOptionEngine::iron_butterfly_margin` multi-contract scaling (`TRG-01`)
- **File:** [`cs-domain/src/accounting/bpr/mod.rs`](../../../../cs-domain/src/accounting/bpr/mod.rs#L351-L416)
- **Red-phase test (write and run first):**
  - Add unit test `reg_t_iron_butterfly_symmetric_asymmetric_and_multi_contract` (and malformed/unbalanced-leg checks) in `cs-domain/src/accounting/bpr/mod.rs` `mod tests`:
    - Symmetric short (credit) iron butterfly `90P / 100P / 100C / 110C`, `wing_width = 10`, `net_credit = 6/share`:
      - `qty = 1` → `(dec!(400), dec!(400))`
      - `qty = 2` → `(dec!(800), dec!(800))` (fails before fix: currently returns `(dec!(0), dec!(0))`)
    - Asymmetric short (credit) iron butterfly `85P / 100P / 100C / 110C`, `wing_width = 15`, `net_credit = 6/share`:
      - `qty = 1` → `(dec!(900), dec!(900))`
      - `qty = 2` → `(dec!(1800), dec!(1800))` (fails before fix: currently returns `(dec!(600), dec!(600))`)
    - Long (debit) iron butterfly `90P / 100P / 100C / 110C`, `net_debit = 6/share`:
      - `qty = 1` → `(dec!(600), dec!(600))`
      - `qty = 2` → `(dec!(1200), dec!(1200))` (fails before fix: currently returns `(dec!(2400), dec!(2400))`)
    - Unbalanced wing quantities (`center = -2`, `wing_call = +1`, `wing_put = +2`) and zero quantity (`center = 0`) return `None` from `engine.iron_butterfly_margin(...)` (and `engine.compute(...)` falls through to conservative per-leg Reg-T margin rather than charging defined-risk spread margin).
  - Run `cargo test -p cs-domain reg_t_iron_butterfly` and confirm failure before editing production code.
- **Green-phase change:**
  - In `RegTOptionEngine::iron_butterfly_margin`:
    - Validate `let q = center_call.qty; if q == 0 || wing_call.qty != -q || wing_put.qty != -q { return None; }`.
    - Compute per-share net cost with `leg.qty.signum()`:
      ```rust
      let net_cost_per_share = legs.iter().fold(Decimal::ZERO, |acc, leg| {
          acc + Decimal::from(leg.qty.signum()) * leg.mark_premium.value()
      });
      ```
    - Compute credit/debit per-contract margin matching `iron_condor_margin`:
      ```rust
      let per_contract = if q < 0 {
          let net_credit = PerShare::new((-net_cost_per_share).max(Decimal::ZERO)).to_per_contract();
          self.calc
              .iron_butterfly_margin(net_credit, PerShare::new(wing_width).to_per_contract())
      } else {
          let net_debit = PerShare::new(net_cost_per_share.max(Decimal::ZERO)).to_per_contract();
          self.calc.debit_spread_margin(net_debit)
      };
      ```
    - Return `Some(per_contract.value() * Decimal::from(q.unsigned_abs()))`.
  - Re-run `cargo test -p cs-domain reg_t_iron_butterfly` and `cargo clippy -p cs-domain -- -D warnings`.

### Step 2: Remove silent entry-spot fallback in `build_bpr_contexts`, log error, and mark degradation in results (`TRG-02`)
- **Files:**
  - [`cs-backtest/src/engine/runner/mod.rs`](../../../../cs-backtest/src/engine/runner/mod.rs#L60-L79) (and `simulate_and_finalize_trade` at L155, L205–221)
  - [`cs-backtest/src/engine/enrichment.rs`](../../../../cs-backtest/src/engine/enrichment.rs#L19-L74) (and `PostTradeEnrichmentContext` / `attach_post_trade_enrichments` at L202–265)
  - [`cs-backtest/src/engine/runner/enrichment_tests.rs`](../../../../cs-backtest/src/engine/runner/enrichment_tests.rs)
- **Red-phase tests (write and run first):**
  - Add unit test `build_bpr_contexts_omits_exit_and_reports_error_when_exit_spot_is_non_convertible` in `cs-backtest/src/engine/runner/enrichment_tests.rs`:
    - For `sim.exit_spot = f64::NAN`, `f64::INFINITY`, and `f64::NEG_INFINITY` with `sim.exit_time != entry_time`:
      - Assert `contexts.len() == 1` (entry context only — never fabricates an exit context with `entry_context.spot`) and `exit_spot_error.is_some()`.
    - For finite `sim.exit_spot = 105.5`:
      - Assert `contexts.len() == 2`, `contexts[1].ts == exit_time`, `contexts[1].spot == dec!(105.5)`, and `exit_spot_error.is_none()`.
    - For `sim.exit_time == entry_time`:
      - Assert `contexts.len() == 1` and `exit_spot_error.is_none()`.
  - Add enrichment test `attach_bpr_timeline_marks_degraded_when_exit_spot_error_is_present`:
    - Call `enrichment::attach_bpr_timeline` with the omitted-exit context and `bpr_exit_spot_error: Some("...")` under `MarginMode::RegT`:
      - Case A (`equity_repo` fails at `exit_time`): `result.bpr_timeline` has 1 snapshot (entry only) and `result.degraded_enrichments` contains `EnrichmentDegradation::BprTimelinePartial`.
      - Case B (`equity_repo` succeeds at `exit_time`): `result.degraded_enrichments` still contains `EnrichmentDegradation::BprTimelinePartial` (error is always marked in results).
      - Case C (`MarginMode::Off`): returns without modifying `result.degraded_enrichments`.
  - Run `cargo test -p cs-backtest build_bpr_contexts_omits_exit` and confirm failure before editing production code.
- **Green-phase change:**
  - In `cs-backtest/src/engine/runner/mod.rs`:
    - Define private `struct BprContextBuild { contexts: Vec<BprPricingContext>, exit_spot_error: Option<String> }`.
    - In `build_bpr_contexts`: replace `fallback_spot` + `unwrap_or(fallback_spot)` with `match Decimal::try_from(sim.exit_spot)`:
      - `Ok(exit_spot)` → push exit `BprPricingContext`, `exit_spot_error = None`.
      - `Err(err)` → do NOT push exit context; set `exit_spot_error = Some(format!("exit spot {} is not representable as Decimal: {err}", sim.exit_spot))`.
    - In `simulate_and_finalize_trade`:
      - If `let Some(reason) = bpr_build.exit_spot_error.as_deref()`, emit `tracing::error!(symbol = %event.symbol, exit_time = %sim.exit_time, exit_spot = sim.exit_spot, error = %reason, "Failed to convert exit spot to Decimal for BPR context; omitting exit context")`.
      - Pass `bpr_contexts: &bpr_build.contexts` and `bpr_exit_spot_error: bpr_build.exit_spot_error.as_deref()` into `PostTradeEnrichmentContext`.
  - In `cs-backtest/src/engine/enrichment.rs`:
    - Add `pub(crate) bpr_exit_spot_error: Option<&'a str>` to `PostTradeEnrichmentContext<'a>` and `exit_spot_error: Option<&str>` to `attach_bpr_timeline`.
    - In `attach_bpr_timeline` (when `MarginMode != Off`):
      - On `Ok(out)` with `Some(timeline)`: if `!out.failed_timestamps.is_empty() || exit_spot_error.is_some()`, record `EnrichmentDegradation::BprTimelinePartial` (and log `tracing::error!` if `exit_spot_error` is `Some` and `!out.failed_timestamps.is_empty()` wasn't the sole reason, or log cleanly without duplicating noise).
      - On `Ok(out)` with `None` or `Err(_)`: already records `EnrichmentDegradation::BprTimelineFailed`.
  - Update the two existing test call sites in `cs-backtest/src/engine/runner/enrichment_tests.rs` (lines 230 and 462) to pass `None` for the new `exit_spot_error` / `bpr_exit_spot_error` parameter.
  - Re-run `cargo test -p cs-backtest build_bpr_contexts_omits_exit` and `cargo test -p cs-backtest attach_bpr_timeline_marks_degraded`.

---

## Strict Scope Boundaries & Non-Goals

- **Do NOT touch** `BacktestResult` P&L / `win_rate` semantics (`TRG-03` — belongs to `S02`).
- **Do NOT touch** `execute_priced_trade` or `simulate_with_hedging` (`TRG-10` — belongs to Initiative 02).
- **Do NOT touch** production `.unwrap()` sites outside `build_bpr_contexts` (`TRG-08` — belongs to Initiative 03; note `build_bpr_contexts` uses `.unwrap_or(...)`, not `.unwrap()`, so `PROD_MAX` stays 27).
- **Do NOT touch** `cs-position/src/margin/bpr.rs` (multi-contract BPR leg `qty` wiring belongs to Initiative 7: `sizing-and-allocation-architecture`).
- **Do NOT touch** any CLI, Python, or config files.

---

## Verification & Parity Checklist

1. **Targeted unit tests:**
   - `cargo test -p cs-domain reg_t_iron_butterfly`
   - `cargo test -p cs-backtest build_bpr_contexts_omits_exit`
   - `cargo test -p cs-backtest attach_bpr_timeline_marks_degraded`
2. **Full repository gate (per `CONSTRAINTS.md`):**
   - `CARGO_LOCKED=1 CHECK_BASE=92229180d210568b657830e37cdeb63039aa8bd8 bash scripts/check.sh full`
   - Covers `cargo fmt --all -- --check`, `cargo clippy -p cs-domain -- -D warnings`, `check_dependencies.py`, `check_public_api.sh`, `check_arch.sh`, `check_warning_budget.py`, `check.sh guard`, `demo_smoke` against `fixtures/demo_golden.txt`, experimental CLI tests, all 3 library examples, and full `--workspace` tests.
3. **Reference runs (before first edit and after final edit, per `CONSTRAINTS.md`):**
   - **Expected movement:** None on any of the four runs (single-contract BPR legs, finite exit spots). If any counted value moves, stop and write a `work/significant-results/` entry.
   - Run 1 (Demo): `bash scripts/demo_command.sh`
   - Run 2 (Reference config): `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`
   - Run 3 (Attribution, sticky strike): `OUT="$(mktemp -d)/attribution.json" && NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- backtest --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel --pricing-model sticky-strike --attribution --output "$OUT"` + `jq` totals check from `CONSTRAINTS.md`
   - Run 4 (Matrix, all default vehicles): `NO_COLOR=1 cargo run --locked -q -p cs-cli --bin cs -- matrix --conf configs/reference.toml --start 2025-07-21 --end 2025-07-25 --symbols GOOGL,TSLA,IBM,INTC,TXN,NOW,SAP,KO,GE,GM --no-parallel`
4. **Executable artifacts added/rewritten outside unit tests:** None.

---

## Implementation Report

- **Implementer:** Claude Sonnet 5.6 (Claude Code).
- `HEAD` equals the Base Commit `92229180d210568b657830e37cdeb63039aa8bd8`. All changes are uncommitted.

### Red phase
- `TRG-01`, `reg_t_iron_butterfly_symmetric_asymmetric_and_multi_contract`: `put_wing=90 q=-2`, `left: (0, 0)`, `right: (800, 800)`.
- `TRG-01`, `reg_t_iron_butterfly_unbalanced_or_zero_quantity_is_not_a_spread`: `left: Some(0)`, `right: None`.
- `TRG-02`, `build_bpr_contexts_omits_exit_...` (first written against the old `Vec` return): `exit_spot=NaN`, `left: 2`, `right: 1`.
- `TRG-02`, `attach_bpr_timeline_marks_degraded_...`: it cannot compile before the change (new parameter). Instead, with `|| exit_spot_error.is_some()` removed it fails with `left: {}`, `right: {BprTimelinePartial}`; the condition was then restored.

### Files modified
- `TRG-01`: `cs-domain/src/accounting/bpr/mod.rs` (fix and two tests).
- `TRG-02`: `cs-backtest/src/engine/runner/mod.rs` (`BprContextBuild`, `tracing::error!`), `cs-backtest/src/engine/enrichment.rs` (degradation tag), `cs-backtest/src/engine/runner/enrichment_tests.rs` (new argument at the two existing call sites), new file `cs-backtest/src/engine/runner/bpr_context_tests.rs`.

### Verification
- Targeted tests: `cargo test -p cs-domain reg_t_iron_butterfly` 2 passed; `cargo test -p cs-backtest build_bpr_contexts_omits_exit` 1 passed; `attach_bpr_timeline_marks_degraded` 1 passed.
- `CARGO_LOCKED=1 CHECK_BASE=92229180d210568b657830e37cdeb63039aa8bd8 bash scripts/check.sh full`: exit 0; 1014 passed, 0 failed, 14 ignored (ceiling 15).
- Reference runs, compared before the first edit, after Step 1 and at the end: the counted sections of Demo, Reference config, Attribution (with the `jq` totals) and Matrix are identical.
  - Demo, before and after: Total P&L `$-99.00`, Mean Return `-6.45%`.
  - Reference config, before and after: 9 opportunities, 8 entered, Total P&L `$66.55`.
  - Attribution totals, before and after: gamma -25.5, gross delta 103.8, hedge delta 0, net delta 103.8, theta 2597.98, unexplained -1571.79, vega -1043.66.

### Significant results
None.

### Checks not run
None.

### Deviations / Out-of-Scope Observations
- The new `cs-backtest` tests are in `bpr_context_tests.rs`, not in `enrichment_tests.rs` as planned: there they made the file 624 lines and `check_arch.sh` section 6 (600 lines at most) failed.
- The attribution and daily-mark tests named in the plan are unchanged apart from the new argument.
- Not traced, so not a confirmed defect: a non-finite `sim.exit_spot` is still passed as a raw `f64` to `to_result`, trading costs, hedge P&L and daily marks. This session only covers the BPR context.

---

## Validation Report

- **Validator:** Gemini Neon
- **Verdict:** **PASS** (awaiting owner commit approval)
- **Base Commit check:** `HEAD` equals `92229180d210568b657830e37cdeb63039aa8bd8`; all session changes remain uncommitted.

### Audit Checklist

- **Owner Decisions (`D1`, `D-S01-1`, `D-S01-2`):** PASS.
  - `D1 = A` & `D-S01-1 = A2`: `build_bpr_contexts` (`cs-backtest/src/engine/runner/mod.rs:67-96`) never fabricates an exit context from `entry_context.spot` when `Decimal::try_from(sim.exit_spot)` fails; `simulate_and_finalize_trade` (`L172-L181`) logs `tracing::error!` without dropping the trade; `attach_bpr_timeline` (`cs-backtest/src/engine/enrichment.rs:27, 60-62`) always records `EnrichmentDegradation::BprTimelinePartial` (when `timeline.is_some()`) or `BprTimelineFailed` (when `timeline.is_none()` / `Err(_)`) whenever `MarginMode != Off`, even if `equity_repo` supplies an exit spot.
  - `D-S01-2 = A`: `RegTOptionEngine::iron_butterfly_margin` (`cs-domain/src/accounting/bpr/mod.rs:402-421`) returns `None` on `q == 0 || wing_call.qty != -q || wing_put.qty != -q` (falling through to per-leg Reg-T in `compute`), folds `Decimal::from(leg.qty.signum()) * leg.mark_premium.value()`, uses `(-net_cost_per_share).max(Decimal::ZERO)` / `net_cost_per_share.max(Decimal::ZERO)` matching `iron_condor_margin` (`L636-L659`), and scales by `Decimal::from(q.unsigned_abs())`.
- **Spec Rules & Acceptance Invariants:** PASS. All `S01` card invariants and initiative `README.md` criteria for `TRG-01` and `TRG-02` hold.
- **Guards, Tests & Quality Bar:** PASS. Zero new `#[ignore]`, `#[allow(..)]`, `todo!()`, `unimplemented!()`, or weakened assertions/baselines (`scripts/check.sh guard` clean).
- **Scope:** PASS. Strictly confined to `TRG-01` (`cs-domain/src/accounting/bpr/mod.rs`) and `TRG-02` (`cs-backtest/src/engine/runner/mod.rs`, `cs-backtest/src/engine/enrichment.rs`, and runner unit tests).
- **Parity & Significant Results:** PASS. All 4 `CONSTRAINTS.md` reference runs match before/after identically; zero significant-result entries required.
- **Docs & Links:** PASS. `README.md`, `STATUS.md`, `AUDIT-margin-and-pnl-correctness.md`, `S01-iron-butterfly-margin-and-bpr-exit-spot.md`, and `S01-plan.md` are consistent with 0 broken relative links.

### `clean-design` Checklist

| Rule | Answer | Evidence |
|---|---|---|
| R1 | yes | Searched `rg -n "iron_butterfly_margin\|build_bpr_contexts\|BprContextBuild\|bpr_exit_spot_error"` across workspace crates: `RegTOptionEngine::iron_butterfly_margin` (`cs-domain/src/accounting/bpr/mod.rs:351`) delegates to `MarginCalculator::iron_butterfly_margin` (`cs-domain/src/accounting/margin.rs:232`); `build_bpr_contexts` / `BprContextBuild` (`cs-backtest/src/engine/runner/mod.rs:62-96`) have a single definition. |
| R2 | yes | Deleted silent `fallback_spot` / `unwrap_or(fallback_spot)` (`cs-backtest/src/engine/runner/mod.rs:77-89`) and double-scaled `Decimal::from(leg.qty)` fold (`cs-domain/src/accounting/bpr/mod.rs:407-409`). |
| R3 | n/a | No CLI, Python binding, script, or notebook entry points changed. |
| R4 | yes | No new cross-crate imports or vendor/storage/env access; `cs-domain` remains pure (`check_dependencies.py` + `check_public_api.sh` pass with 0 violations). |
| R5 | yes | `iron_butterfly_margin` rejects `q == 0` and unbalanced wings (`cs-domain/src/accounting/bpr/mod.rs:402-405`) and preserves `PerShare` → `PerContract` wrappers (`L411-L419`); `build_bpr_contexts` validates `Decimal::try_from(sim.exit_spot)` before building exit `BprPricingContext` (`cs-backtest/src/engine/runner/mod.rs:77-88`). |
| R6 | yes | Non-convertible `sim.exit_spot` is logged via `tracing::error!` (`cs-backtest/src/engine/runner/mod.rs:173-181`) and recorded on `result.degraded_enrichments` (`cs-backtest/src/engine/enrichment.rs:60-74`) with no substituted spot. |
| R7 | yes | Every added field/parameter (`BprContextBuild.exit_spot_error`, `PostTradeEnrichmentContext.bpr_exit_spot_error`, `attach_bpr_timeline`'s `exit_spot_error`) is wired and takes effect (`cs-backtest/src/engine/runner/mod.rs:172-181, 239`; `cs-backtest/src/engine/enrichment.rs:27, 60-62, 242`). |
| R8 | n/a | No trait or shared interface signature changed. |
| R9 | n/a | No closed-set enum variant or structure case added (reuses `EnrichmentDegradation::{BprTimelinePartial, BprTimelineFailed}`). |
| R10 | yes | Single-sentence module jobs: `cs-domain/src/accounting/bpr/mod.rs` computes Reg-T and stock margin snapshots; `cs-backtest/src/engine/runner/mod.rs` orchestrates single-trade simulation and enrichment wiring; `cs-backtest/src/engine/enrichment.rs` attaches post-trade enrichments and records degradation tags; `cs-backtest/src/engine/runner/bpr_context_tests.rs` tests BPR context building and exit-spot degradation. |
| R11 | yes | Every new item is private or `pub(crate)` with a production caller (`cs-backtest/src/engine/runner/mod.rs:172, 239`; `cs-backtest/src/engine/enrichment.rs:242`). |
| R12 | yes | Red-phase failures recorded for `TRG-01` and `TRG-02`; new tests are hermetic and deterministic; `scripts/check.sh full` fails closed and passed with exit 0. |

### Independent Verification Outputs

1. **Targeted unit tests:**
   - `cargo test -p cs-domain reg_t_iron_butterfly` → 2 passed, 0 failed.
   - `cargo test -p cs-backtest build_bpr_contexts_omits_exit` → 1 passed, 0 failed.
   - `cargo test -p cs-backtest attach_bpr_timeline_marks_degraded` → 1 passed, 0 failed.
2. **Full repository gate:**
   - `CARGO_LOCKED=1 CHECK_BASE=92229180d210568b657830e37cdeb63039aa8bd8 bash scripts/check.sh full` → exit 0 (`workspace test totals: 43 suites, 894 passed, 0 failed, 14 ignored (ceiling 15)`; experimental CLI tests ok; `library_examples: ok`; `guard: ok`; all architecture, dependency, public API, warning budget, and formatting checks passed).
3. **Reference runs (`CONSTRAINTS.md`):**
   - **Demo** (`bash scripts/demo_command.sh`): exit 0; `Total Opportunities 1`, `Trades Entered 1`, `Total P&L $-99.00`, `Mean Return (simple) -6.45%`, `Mean Daily Return -1.1043%` (matches `fixtures/demo_golden.txt` and Implementer before/after).
   - **Reference config**: exit 0; `Total Opportunities 9`, `Trades Entered 8`, `Trades Dropped 1`, `Win Rate 50.00%`, `Option P&L $66.55`, `Total P&L (with hedge) $66.55`, `Avg P&L per Trade $8.31` (identical).
   - **Attribution, sticky strike**: exit 0; `Option/Total P&L $60.82`; `jq` totals `{"total_gamma_pnl": -25.5, "total_gross_delta_pnl": 103.8, "total_hedge_delta_pnl": 0, "total_net_delta_pnl": 103.8, "total_theta_pnl": 2597.98, "total_unexplained": -1571.79, "total_vega_pnl": -1043.66}` (identical).
   - **Matrix, all default vehicles**: exit 0; `Opportunities: 99 | Executed: 91 | Dropped: 8`; all 11 vehicle rows identical (including `iron-butterfly-short`: `9 | 66.7% | $824.38 | $91.59 | 7.65%`).

### Disposition of Implementer Deviations & Observations

- **New tests placed in `cs-backtest/src/engine/runner/bpr_context_tests.rs` instead of `enrichment_tests.rs`:** **Accepted.** Adding them to `enrichment_tests.rs` exceeded the 600-line engine file cap enforced by `scripts/check_arch.sh` section 6; splitting into a dedicated test submodule is cleaner and satisfies the architectural gate.
- **Out-of-scope observation (downstream `f64` `sim.exit_spot` consumers):** Logged as provisional note [`non-finite-exit-spot-downstream-consumers.md`](../../../review/2026-12-30/non-finite-exit-spot-downstream-consumers.md) (`State: Open`).

### Checks Still Not Run

None.

### Provisional Review Notes Logged

- [`work/review/2026-12-30/non-finite-exit-spot-downstream-consumers.md`](../../../review/2026-12-30/non-finite-exit-spot-downstream-consumers.md) (`State: Open`)
