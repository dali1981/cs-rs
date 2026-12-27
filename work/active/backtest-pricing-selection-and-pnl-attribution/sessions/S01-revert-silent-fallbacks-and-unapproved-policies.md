# Session S01 (Group A): Revert Silent Fallbacks & Unapproved Global Policies

- **Implements Spec:** [`SPEC-backtest-pricing-selection-and-attribution.md`](../../../specs/SPEC-backtest-pricing-selection-and-attribution.md) — Core Principles 1 & 4, §2, §3, §5, §8 (Group A)
- **Addresses Audit Defects:** A-03, A-04, A-06, A-07 *(working-tree cleanup)*
- **Status:** Staged (`work/input/`)
- **Dependencies:** None (must complete before `S02`, `S03`, `S04`)
- **Subagent Profile:** Write-enabled worker (`Model: "inherit"`, `EnableWriteTools=true`, `EnableMCPTools=false`, `EnableSubagentTools=false`)

## Objective

Restore a strictly **fail-loud, zero-silent-fallback** working tree by reverting all unapproved global pricing/surface/clock fallbacks and reverting the premature iron butterfly `max_loss` clamp (so Group E starts cleanly in its own dedicated spec & session).

## Concrete Tasks

1. **Revert `cs-pricing` unapproved global policies to `HEAD`:**
   - `cs-pricing/src/iv_surface_builder.rs`: remove `is_deep_itm_for_surface` and `filter_deep_itm_by_expiry` so core IV surface construction is completely untouched by deep-ITM edge cases.
   - `cs-pricing/src/spread_pricer.rs` & `cs-pricing/src/spread_pricer/tests.rs`: remove hardcoded `surface_iv_with_parity_fallback` and silent `enforce_calendar_no_arbitrage` clamp (plus their prototype tests).
   - `cs-pricing/src/composite_pricer.rs`: remove silent calendar no-arbitrage post-processing call.
2. **Revert silent fallbacks in `cs-position/src/attribution/` to `HEAD`:**
   - `cs-position/src/attribution/snapshot_collector.rs`: remove silent `create_snapshot_with_fallbacks` (`09:30→09:35→09:45`, `16:00→15:55`).
   - `cs-position/src/attribution/greeks_computer.rs`: remove silent opposite-type IV fallback.
3. **Revert `cs-position/src/settlement/iron_butterfly_impl.rs` to `HEAD`:**
   - Keep Group E completely isolated for its own dedicated spec & session (no mixed iron-butterfly edits in this initiative).
4. **Do NOT touch:**
   - `cs-strategy/` and `cs-backtest/src/engine/runner.rs` (owned by `S02` and `S03`).
   - `notebooks/` and `work/` (diagnostic artifacts and specs).

## Explicit Non-Goals

- Do NOT introduce new config flags or condition pricing in `S01` (belongs in `S04`).
- Do NOT fix the `09:30 ET` snapshot clock in `S01` (belongs in `S03`).

## Acceptance Criteria & Verification

- `git diff --name-only -- cs-pricing/ cs-position/` is empty (all reverted files match `HEAD`).
- `bash scripts/check.sh task` exits `0` (all tests pass, `0` compiler warnings, `fixtures/demo_golden.txt` unchanged, `guard: ok`).
