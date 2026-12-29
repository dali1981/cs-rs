# Session S04 (Group D): Condition-Tagged Pricing (Missing Quotes & Deep-ITM Outside Core IV Surface) + A/B Impact Studies

- **Implements Spec:** [`SPEC-backtest-pricing-selection-and-attribution.md`](../../../specs/SPEC-backtest-pricing-selection-and-attribution.md) — Core Principles 1, 2 & 4, §0, §2, §3, §8 (Group D)
- **Addresses Audit Defects:** A-03, A-04
- **Status:** Staged (`work/input/`)
- **Dependencies:** `S01`, `S02`, `S03` all complete and green
- **Subagent Profile:**
  - Step 1 (Data probe): Read-only research worker (`research`) inspecting raw Polygon day files for `HCA`, `JLL`, `SRE`, `UNP`, `CVE`, and `B`.
  - Steps 2–3 (Implementation & A/B study): Write-enabled worker (`Model: "inherit"`, `EnableWriteTools=true`, `EnableMCPTools=false`, `EnableSubagentTools=false`).

## Objective

Design and implement **explicit, opt-in (default OFF), condition-tagged pricing policies** for (1) missing same-type quotes and (2) deep-ITM options handled **outside** the core volatility surface builder—while keeping P&L completely uncoupled from provenance—and run controlled Q3 2025 A/B impact studies comparing default OFF vs. each opt-in policy ON.

## Concrete Tasks

### Part 1 — Data Investigation First (Before Designing Any Pricing Rule)
1. Inspect the raw Polygon full-day option minute flatfiles for the 6 Q3 2025 `IV surface interpolation failed` events (`UNP` 2025-07-15, `HCA` 2025-07-23, `CVE` 2025-07-22, `JLL` 2025-08-04, `SRE` 2025-08-05, etc.) and `B` (2025-08-07):
   - Did same-type calls trade *earlier* on that trading day (outside the 30-minute window), or was call volume literally zero all day?
   - What strikes and timestamps traded on that day?
   - Record the empirical findings in a brief audit addendum under `audits/` before finalizing the condition-pricing options in Part 2.

### Part 2 — Provenance & Condition-Tagged Pricing Architecture (`cs-domain`, `cs-pricing`, `cs-cli`)
2. **First-class condition tagging (decoupled from P&L):**
   - Keep P&L math 100% pure and uncoupled.
   - Add an explicit, serializable `PricingConditionTag` (or `Option<PricingCondition>`) alongside existing `PriceSource` (`Print | Parity | Surface`) on priced legs / trade results so every trade priced under a non-standard condition is **searchable, countable, and sliceable** in downstream analysis.
3. **Opt-in missing same-type quote condition policy (default OFF):**
   - Default (`None` / disabled): fails loudly / drops trade when required same-type quotes are absent.
   - Opt-in named strategies (configurable via `PricingConfig` / CLI / TOML) grounded in Part 1's findings—for example:
     - Same-day traded same-type contract adjusted for strike difference (if Part 1 confirms earlier same-day prints exist), and/or
     - Opposite-type surface parity (`allow_opposite_type_iv_fallback`).
   - Tag every leg and trade where this condition triggered.
4. **Opt-in deep-ITM pricing condition *outside* the core IV surface builder (default OFF):**
   - Keep `cs-pricing/src/iv_surface_builder.rs` clean for standard contracts—do NOT mutate global surface building around deep-ITM edge cases.
   - Route deep-ITM contracts (explicitly defined delta-1 / intrinsic-dominated trigger) through a separate, opt-in deep-ITM condition pricer **outside** `iv_surface_builder.rs`, tagging every affected leg & trade.
5. **Explicit calendar static no-arbitrage policy (default `Allow` — diagnostic only):**
   - Expose `CalendarArbPolicy::{Allow, Reject, Clamp}` (default `Allow`), tagging any modeled calendar spread where $\sigma_1^2 T_1 > \sigma_2^2 T_2$ (or `exit_value < 0`) so it is visible without silently altering numbers unless explicitly configured.

### Part 3 — Controlled Q3 2025 A/B Impact Studies
6. Run controlled Q3 2025 comparisons on `pre-calendar` and `cross-calendar`:
   - Baseline (all opt-in condition policies OFF) vs. each opt-in policy ON individually.
   - Report for each condition: how many trades entered that condition, which exact symbols triggered, how they were priced, and whether tagged trades produced spurious positive or negative P&L compared to untagged trades.
   - Ensure `cs-studies` existing contract tests remain 100% green.

## Explicit Non-Goals

- Do NOT touch iron butterfly wing selection or `max_loss` (deferred to Group E's own spec).
- Do NOT change any default backtest behavior when opt-in flags are unset (`fixtures/demo_golden.txt` and default runs must remain fail-loud).

## Acceptance Criteria & Verification

- `cs-pricing/src/iv_surface_builder.rs` remains free of deep-ITM edge-case filtering logic.
- All new condition policies default to OFF / `Allow` (zero silent behavioral change on default config).
- Every trade priced by an opt-in condition policy carries an explicit, searchable JSON tag.
- Controlled A/B impact study summary saved in `audits/` (and inspectable in notebooks).
- `bash scripts/check.sh full` and `bash scripts/check_arch.sh` exit `0` (`0` warnings, `fixtures/demo_golden.txt` unchanged).
