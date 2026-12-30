# Session S02 (Group B): Factor Contract-Selection Exit Horizon (`min_exit_dte`) Into One Shared Boundary

- **Implements Spec:** [`SPEC-backtest-pricing-selection-and-attribution.md`](../../../specs/SPEC-backtest-pricing-selection-and-attribution.md) — Core Principle 3, §1, §8 (Group B)
- **Addresses Audit Defects:** A-01, A-02
- **Status:** Staged (`work/input/`)
- **Dependencies:** `S01` complete (can run in parallel with `S03`, coordinating the small `runner.rs` hunk)
- **Subagent Profile:** Write-enabled worker (`Model: "inherit"`, `EnableWriteTools=true`, `EnableMCPTools=false`, `EnableSubagentTools=false`)

## Objective

Fix the contract-selection logic bug (entering options that expire before the scheduled exit date) in **one single factored place** instead of duplicating `.effective_criteria()` / `.max(ctx.min_expiration_for_exit())` across individual strategy files, and expose an explicit remaining-maturity-at-exit parameter (`min_exit_dte`) so strategies can clearly state how much remaining maturity (and tradable volatility) they require at exit.

## Concrete Tasks

1. **Inspect current shared selection path (`cs-strategy` & `cs-domain`):**
   - Check `cs-strategy/src/strategy.rs`, `cs-strategy/src/strategies/{calendar_spread,calendar_straddle,iron_butterfly,straddle}.rs`, `cs-domain/src/criteria.rs` (or `ExpirationCriteria` definition), and `cs-backtest/src/engine/runner.rs` (plus `campaign/` if applicable).
2. **Design & implement single-owner horizon enforcement:**
   - Add an explicit, documented field `min_exit_dte: i64` (default `0`, meaning `expiry >= exit_date`; configurable to `>= 1` when a strategy requires remaining maturity/vol at exit) on the selection criteria / context configuration.
   - Compute the tightened expiration lower bound **once** at the shared boundary when constructing `StrategyContext` (or inside a single shared `ExpirationSelector` / constructor `StrategyContext::new(...)` that enforces `criteria.min_short_dte` / `min_expiration >= exit_date + min_exit_dte` before any strategy sees `ctx.criteria`).
   - **Remove all duplicated per-strategy horizon logic** from `calendar_spread.rs`, `calendar_straddle.rs`, `straddle.rs`, and `iron_butterfly.rs` so individual strategies simply read `ctx.criteria` and cannot forget the invariant.
3. **Preserve expired-option pricing hard error:**
   - Confirm that pricing an expired option (`ttm <= 0`) remains a hard error with zero fallback.
4. **Unit & contract tests:**
   - Test that `min_exit_dte = 0` skips expirations strictly before `exit_date` (`expiry < exit_date`) while permitting `expiry == exit_date`.
   - Test that `min_exit_dte = 1` (or `2`) skips `expiry <= exit_date` (`0-DTE`) and picks the next valid expiry with remaining maturity at exit.
   - Verify across all strategy types (`CalendarSpread`, `CalendarStraddle`, `Straddle`, `IronButterfly`) without per-strategy boilerplate.

## Explicit Non-Goals

- Do NOT modify `cs-pricing/` or `cs-position/`.
- Do NOT change default `configs/reference.toml` to `min_exit_dte > 0` without explicit approval (default `0` preserves current survival semantics while exposing the knob cleanly).

## Acceptance Criteria & Verification

- Zero duplicated `effective_criteria` / `min_expiration_for_exit` calls inside `cs-strategy/src/strategies/*.rs`.
- `rg -n "min_expiration_for_exit|effective_criteria" cs-strategy/src/strategies/` returns nothing.
- `bash scripts/check.sh task` and `bash scripts/check_arch.sh` both exit `0` (`0` warnings, `fixtures/demo_golden.txt` unchanged).
