# Plan: one definition per concept

- **Implements Spec:** [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md)
- **Home:** [`README.md`](README.md) · **Audit:** [`audits/AUDIT-one-definition.md`](audits/AUDIT-one-definition.md) · **Status:** [`STATUS.md`](STATUS.md)
- **Branch:** `refactor/one-definition` (cut from `refactor/one-execution-path` @ `0917d9c`)

## The Big Picture (Before → After)

Initiative #3 collapsed `cs-rs` onto one execution path, but core definitions inside that path are still written in multiple places and silently disagree. Initiative #4 deletes dead second definitions and consolidates five live concepts onto their existing canonical owners (`cs-analytics`, `cs-domain`, `StructureKind`, `TradingPeriodSpec`, and run config) without introducing new crates or traits.

```mermaid
flowchart LR
  subgraph Before["Split Today"]
    B1["Scattered 0.05 / 16:00 / unwrap_or fallbacks"]
    B2["Three surface builders + mixed sqrt(T) / whole-day / total-variance rules"]
    B3["Dual vehicle tables + scattered margin / static-arb / TradeType"]
    B4["BacktestConfig::spread entry floors + dead SignalSpec.timing"]
    B5["Hard-coded attribution StickyMoneyness + unchecked serde loads"]
  end
  subgraph After["Single Owner Afterwards"]
    A1["cs-analytics constants + checked Option conversions"]
    A2["One bar-to-point builder + total-variance time rule to market close"]
    A3["Single vehicle table + StructureKind exhaustive rules"]
    A4["Per-trade StructureKind entry rules + TradingPeriodSpec"]
    A5["Run's PricingModel + validated Strike / TimingConfig"]
  end
  B1 --> A1
  B2 --> A2
  B3 --> A3
  B4 --> A4
  B5 --> A5
```

| Concept | Split today | Single owner afterwards | Sessions |
|---|---|---|---|
| Pricing defaults & conversions | Rate, close time, and silent `0.0`/`0.5`/`1.0` fallbacks scattered across crates | `cs-analytics` / `cs-pricing` constants (distinct solver vs. surface bounds) + checked `Option` conversions | S01, S02 |
| Surface construction & expiry time | Multiple bar-to-point loops, positional `price_leg` args, and conflicting time/interpolation rules | One bar-to-point helper, cohesive leg request, and linear total variance to market close | S01, S03 |
| Structure identity & risk rules | Duplicate vehicle list/parser, `TradeType` mirror, duplicated strangle margin & static-arb checks | Single vehicle table and exhaustive `StructureKind` policy with one formula per rule | S01, S04 |
| Entry rules & trade timing | `BacktestConfig::spread` dictates floors/caps for all matrix vehicles; dead `SignalSpec.timing` | Per-trade `StructureKind` entry rules; `TradingPeriodSpec` solely owns timing | S05 |
| Attribution model & load invariants | Attribution hard-codes `StickyMoneyness`; unchecked serde & misleading no-legs error | Run's configured `PricingModel`; validated `Strike`/`TimingConfig` and dedicated no-legs error | S06 |

## Sessions & Sequencing

| Session | Outcome | Kind | Spec Rules | Numbers Move | Decisions |
|---|---|---|---|---|---|
| [S01](sessions/S01-delete-dead-second-definitions.md) | Delete dead duplicate definitions & lock them out with `check_arch.sh` | Mechanical | R1, R8 | No | — |
| [S02](sessions/S02-pricing-constants-and-checked-conversions.md) | Single home for pricing constants; remove silent numeric fallbacks | Mechanical | R2, R6 (rate), R8 | No | D1 |
| [S03](sessions/S03-surface-builder-and-total-variance-time-rule.md) | Unify surface building, total-variance expiry interpolation & leg request | **Quant / Math** | R3, R8 | **Yes (D2)** | D2 |
| [S04](sessions/S04-single-structure-definition-and-margin-rules.md) | Single vehicle table, single strangle/static-arb rules & retire `TradeType` | Architectural | R4, R8 | No | — |
| [S05](sessions/S05-per-structure-entry-rules-and-single-timing-owner.md) | Resolve entry rules per trade structure; single timing owner | **Behavior** | R5, R8 | **Yes (`cs matrix`)** | D4, D5 |
| [S06](sessions/S06-attribution-pricing-model-and-load-invariants.md) | Use run's pricing model in attribution; enforce load-time invariants | **Behavior / Boundary** | R6, R7, R8 | **Yes (D3)** | D3 |

Delete dead duplicates first (`S01`) so consolidation only touches live code. Isolate parity-preserving refactors (`S01`, `S02`, `S04`) from the three sessions that intentionally move numbers (`S03`, `S05`, `S06`) so every metric delta has a single, auditable cause. `S01` and `S04` have no open decision blockers; `S02`, `S03`, `S05`, and `S06` wait on `D1`–`D5` in [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md).

## Risks, Blast Radius & Review Focus

| Risk / Failure Mode | Session | Control |
|---|---|---|
| Deleting a symbol that gained a caller since `0917d9c` | S01 | Re-verify zero callers in Phase 0; skip and note any symbol with a live user. |
| Expiry-day zero-time division or broken flat extrapolation on single-expiry / missing-wing surfaces | S03 | Separate behavior-preserving builder/request refactor from the total-variance math shift; pin expiry-day-before-close (`Some`), `tte <= 0` (`None`), and single-expiry flat behavior with tests. |
| Saved outputs or cost models breaking when `TradeType` collapses onto `StructureKind` | S04 | Audit all serialized/displayed `TradeType` strings and `Single`/`Custom` usages in Phase 0 and pin text stability before swapping. |
| Per-structure entry floors accidentally altering single-spread `cs backtest` results | S05 | Keep `cs backtest` baseline parity identical while verifying mixed-vehicle `cs matrix` applies each vehicle's own floor/IV cap independently. |
| Breaking valid saved TOML/JSON configs while tightening `Strike` / `TimingConfig` deserialization | S06 | Preserve existing wire keys; fail loudly on invalid values (e.g., strike `0`, `entry_hour: 24`) naming the offending field. |
| Silent attribution drift when attribution follows the run's `PricingModel` | S06 | Test on a non-`StickyMoneyness` run (e.g., `StickyStrike`) and record before/after attribution deltas in `STATUS.md`. |

## Execution & Parity Rules

- Follow [`.agents/skills/session-execution/SKILL.md`](../../../.agents/skills/session-execution/SKILL.md) (Phase 0 discovery → Phase 1 approval → red-phase uncommitted implementation → owner review → commit) and [`CONSTRAINTS.md`](../../../CONSTRAINTS.md).
- One session = one code commit (plus a follow-up docs commit recording its SHA in [`STATUS.md`](STATUS.md)).
- **Parity sessions (`S01`, `S02`, `S04`):** `fixtures/demo_golden.txt` byte-identical and `configs/reference.toml` exact match against [`one-execution-path/STATUS.md`](../2026-12-26-01-cleanup-03-one-execution-path/STATUS.md) (`743a982`).
- **Moving-number sessions (`S03`, `S05`, `S06`):** record exact before/after metrics and root cause in [`STATUS.md`](STATUS.md); never update `fixtures/demo_golden.txt` without that record.
