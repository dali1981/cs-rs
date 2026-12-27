# S03: port real 4-strike `Condor` and `IronCondor` onto `StructureKind` & `VehicleBuilder`

- **Implements Spec:** [`SPEC-one-execution-path.md`](../../../specs/SPEC-one-execution-path.md) (R4, R6)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-execution-path.md`](../audits/AUDIT-one-execution-path.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Depends On:** [`S02`](S02-unify-trade-model-settlement-and-pricer.md)
- **Owner Decisions:** `D2` (real single-right 4-strike `Condor` + `IronCondor`), `D3` (localized geometry, explicit `body_width` + `wing_width`, `cs matrix` only), `D-S03-1 = A` (mixed `--vehicles` allowed with `--body-*`; reject if none 4-strike), `D-S03-2 = A` (exact piecewise-linear `theoretical_max_loss` for single-right `Condor`; `iron_condor_margin` for `IronCondor`), `D-S03-3 = A` (mixed `(body_width, wing_width)` modes, `LegStrikeSpec::OuterOffset`, `body_width: Option<WingWidthSpec>` directly on `VehicleSpec::parse*` + `requires_body_width`)
- **Status:** Done (uncommitted, awaiting review)

## Phase 0 Pre-Flight Check (Read-Only)

Confirm every exhaustive match site for `StructureKind` across the workspace (`rg -n "StructureKind" cs-*/`), plus `cs-domain/src/accounting/bpr/mod.rs` (`RegTOptionEngine`), `cs-domain/src/entities/accounting_impls.rs` (unbounded-short list), `cs-position/src/settlement/structured_trade_impl.rs`, `cs-strategy/src/vehicle.rs`, `cs-cli/src/args/matrix.rs`, and `cs-cli/src/output/investment_io.rs`.

## Red-Phase Tests (Write Failing First)

1. **Missing `body_width` fails loudly:** parsing or building any 4-strike vehicle (`condor-call-long`, `condor-call-short`, `condor-put-long`, `condor-put-short`, `iron-condor-short`, `iron-condor-long`) without explicit `body_width` returns `Err(...)` (zero hidden `2x` multiplier).
2. **Real 4-strike geometry & strict strike ordering:**
   - Single-right `Condor`: 4 distinct strikes `K1 < K2 < K3 < K4`, all `Call` or all `Put` (NOT `near_call == near_put` like legacy misnamed `Condor`).
   - `IronCondor`: `K1 P < K2 P < K3 C < K4 C` (strictly ordered put wing, short/long put body, short/long call body, call wing).
   - Incremental `Absolute`/`PctOfSpot` (`inner = ATM ± body_width`, `outer = inner ± wing_width`) and direct `TargetDelta` (`inner_delta > outer_delta`).
   - Collapsed, inverted, or wrong-side-of-ATM strikes fail loudly (`Err`).
3. **Defined-risk margin, max loss, and BPR parity:**
   - `capital_required_per_contract` returns `Some(...)` (no `_ => None`) matching exact defined-risk spread math:
     - Long debit `Condor` / `IronCondor`: `max(debit, max_loss)`.
     - Short credit `Condor` / `IronCondor`: `wider_wing * 100 - credit` (matching exact piecewise-linear `theoretical_max_loss`).
   - `RegTOptionEngine` recognizes both 4-strike `Condor` and `IronCondor` (no fallback to per-leg naked short equity margin).
   - Asymmetric wings use the wider wing for max loss and margin.

## Implementation Steps

1. **Domain (`cs-domain`):**
   - Add `StructureKind::Condor` and `StructureKind::IronCondor` to `cs-domain/src/value_objects/structure_spec.rs` (`as_str`, `is_multi_expiry` = `false`).
   - Update `StructuredTrade::new` (`cs-domain/src/entities/structured_trade.rs`) to validate exact 4-leg invariants (single expiry, strictly ordered `K1 < K2 < K3 < K4`, matching single right for `Condor` with signs `[+1, -1, -1, +1]` long / `[-1, +1, +1, -1]` short; `P, P, C, C` for `IronCondor` with signs `[+1, -1, -1, +1]` short-credit / `[-1, +1, +1, -1]` long-debit — double-check sign convention against `TradeDirection` and `VehicleSpec`!).
   - Confirm `Condor` and `IronCondor` are bounded-risk (NOT in the unbounded-short list in `cs-domain/src/entities/accounting_impls.rs`).
   - Add `condor_margin` and `iron_condor_margin` recognizers in `RegTOptionEngine` (`cs-domain/src/accounting/bpr/mod.rs`).
   - Check `TradeType` (`cs-domain/src/trading_costs/context.rs`) if a new cost variant is needed, else map cleanly and explicitly.
2. **Strategy — single localized 4-strike resolver (`cs-strategy/src/vehicle.rs`):**
   - Extend `CANONICAL_VEHICLE_IDS` and `VehicleSpec::parse_with_slots` with:
     `condor-call-long`, `condor-call-short`, `condor-put-long`, `condor-put-short`, `iron-condor-short`, `iron-condor-long`.
   - Keep 4-strike offset config/resolution localized in **one** place (e.g., `body_width: Option<WingWidthSpec>` alongside `wing_width`, plus a single private `resolve_four_strike_strikes` helper) so changing offset conventions later touches one cohesive function.
   - Verify `inner_delta > outer_delta` validation when `TargetDelta` is used, and reject missing `body_width` loudly for 4-strike vehicles.
   - Reject `body_width` passed to non-4-strike vehicles so accepted options never silently do nothing (R4 of `SPEC-trustworthy-results.md`).
3. **Position (`cs-position/src/settlement/structured_trade_impl.rs`):**
   - Handle `StructureKind::{Condor, IronCondor}` explicitly in `capital_required_per_contract` (using exact piecewise-linear `theoretical_max_loss` / wider wing; no `_ => None`) and `has_static_arb_violation` (verify piecewise-linear static-arb check covers both).
4. **CLI (`cs-cli`, `cs matrix` only — NOT `cs backtest --spread`):**
   - Add mutually exclusive `--body-pct`, `--body-delta`, and `--body-width` flags in `cs-cli/src/args/matrix.rs`, passing `Option<WingWidthSpec>` into `VehicleSpec` parsing.
   - Add `"condor"` and `"iron_condor"` arms in `cs-cli/src/output/investment_io.rs`.
   - Add integration tests executing `Condor` and `IronCondor` vehicles through `execute_vehicle_matrix` on synthetic chains (valid symmetric & asymmetric wings, missing `body_width` rejection, collapsed strike rejection).

## Acceptance & Verification Gate

- All red-phase tests pass green (real single-right `Condor` + `IronCondor`, strict ordering, missing/collapsed width rejection, exact defined-risk capital & `RegTOptionEngine` BPR).
- 4-strike geometry lives in one localized helper in `cs-strategy/src/vehicle.rs`.
- Existing 20 canonical vehicle IDs behave identically.
- `scripts/check.sh full`, `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`, and `cargo check --locked --workspace --all-features` all exit `0` with zero new warnings, `#[ignore]`, or `#[allow(..)]`.
- `fixtures/demo_golden.txt` byte-identical; `configs/reference.toml` matches [`STATUS.md`](../STATUS.md) baseline exactly.
- Independent read-only **Pro validator** returns **PASS** before owner commit approval.
