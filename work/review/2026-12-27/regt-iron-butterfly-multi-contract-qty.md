# Provisional Review Note: `RegTOptionEngine::iron_butterfly_margin` Multi-Contract `qty > 1` Scaling

**State:** Done in [session S01](../../archived/2026-12-29-01-triage-hardening-and-fixes-01-margin-and-pnl-correctness/sessions/S01-plan.md).

- **Date:** 2026-12-27
- **Status:** Provisional (out of scope for `one-execution-path` S03)
- **Location:** [`cs-domain/src/accounting/bpr/mod.rs`](../../../cs-domain/src/accounting/bpr/mod.rs) (`RegTOptionEngine::iron_butterfly_margin`)
- **Discovered during:** [`S03-port-four-strike-condor-and-iron-condor.md`](../../archived/2026-12-26-01-cleanup-03-one-execution-path/sessions/S03-port-four-strike-condor-and-iron-condor.md) Phase 0 discovery

## Observation

In `RegTOptionEngine::iron_butterfly_margin`, `net_premium` is computed by folding `Decimal::from(leg.qty) * leg.mark_premium`, which scales `net_premium` by `|qty|` (e.g., `2` contracts doubles `net_premium`), while `wing_width` remains per-share. The helper then computes `calc.iron_butterfly_margin(net_credit, wing_width)` and multiplies the result by `CONTRACT_MULTIPLIER * qty` a second time.

- For `|qty| == 1` (the single-contract path used by `cs-position` BPR timelines today), both formulas coincide.
- For `|qty| > 1`, `net_credit` is over-subtracted against `wing_width`, understating Reg-T margin (and clamping to `0` once `|qty| * net_credit >= wing_width`).

## Recommendation

Switch `iron_butterfly_margin` to fold `Decimal::from(leg.qty.signum()) * leg.mark_premium` (matching `standard_butterfly_margin`, `condor_margin`, and `iron_condor_margin`), and add a `qty = 2` regression test.
