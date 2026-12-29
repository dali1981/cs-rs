# Initiative 06: nothing stale (dead code, god files, stale docs, typed units)

**Where it came from:** The [codebase review of 2026-12-26](../../review/2026-12-26/01-cleanup/00-INDEX.md). See [what the review found and who handles it](../../review/2026-12-26/01-cleanup/REVIEW-POINTS.md).

- **State:** `staged` (`work/input/2026-12-26-01-cleanup-06-nothing-stale/`) — **queued after Initiative 05 (`05-layers-hold`)**
- **Program:** [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md) — **Initiative 6 of 7** (2026-12-26 codebase review remediation)
- **Starts after:** [`layers-hold`](../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md)
- **Spec:** _To be written after `05-layers-hold` lands (only the current initiative is audited and planned in detail)._
- **Status:** [`STATUS.md`](STATUS.md)

## Goal

Remove dead code and vestigial abstractions, split the remaining god files (`cs-domain` and `cs-backtest/src/investment/`), eliminate drifted docs and stub commands, and close the typed money/unit and `StructuredTrade` validation handoffs from Initiative 04 (`one-definition`).

## Done when

- No dead public APIs, unused dependencies, stub commands, or vestigial abstractions remain.
- God files in `cs-domain` and `cs-backtest` are split along cohesive module boundaries with no behavior change.
- Documentation matches live commands, paths, and behavior (no references to deleted files or non-existent CLI commands).
- Money/unit boundaries (`PerShare`, `PerContract`, `Shares`, `Ratio`, `Symbol`) and `StructuredTrade` leg-validation handoffs are resolved or explicitly settled by owner decision.
- Notebooks consume library/artifact outputs instead of reimplementing engine logic.
- Full repo gate (`scripts/check.sh full`) and baseline parity stay green.

## Findings (from 2026-12-26 review)

> **Not yet re-checked against post-`05-layers-hold` code.** Each finding will be audited against live code when Initiative 06 becomes active.

| ID | Severity | Title | Re-checked | Report |
|---|---|---|---|---|
| `PRG-03` | High | Documented commands and files do not exist | Not yet | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L144) |
| `DOM-06` | Medium | Money and quantity types are mixed; units live in comments *(checked conversions done in #4 S02; newtypes & remaining fallbacks deferred here)* | Partly (#4 S02) | [02-domain](../../review/2026-12-26/01-cleanup/02-domain-model.md#L583) |
| `DOM-08` | Medium | `hedging.rs`, `entities.rs` and `value_objects.rs` are god files | Not yet | [02-domain](../../review/2026-12-26/01-cleanup/02-domain-model.md#L594) |
| `APP-05` | Medium | The docs describe code that is not there | Not yet | [05-application](../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L278) |
| `APP-15` | Medium | `parallel` is not real parallelism | Not yet | [05-application](../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L347) |
| `APP-18` | Medium | God files (`portfolio_allocator.rs`, `risk_target.rs`, `pure_signal.rs`, `matrix.rs`, `backtest_use_case.rs`) | Not yet | [05-application](../../review/2026-12-26/01-cleanup/05-application-layer-usecases-and-data-adapters.md#L365) |
| `LAY-16` | Medium | Docs have drifted | Not yet | [01-workspace](../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md#L401) |
| `PRG-05` | Medium | Stub and half-wired commands | Not yet | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L167) |
| `PRG-11` | Medium | Notebooks reimplement engine logic and depend on unversioned inputs | Not yet | [06-program](../../review/2026-12-26/01-cleanup/06-program-library-examples-and-python.md#L217) |
| `DOM-12` | Low | Unused or test-only code | Not yet | [02-domain](../../review/2026-12-26/01-cleanup/02-domain-model.md#L619) |
| `PRC-14` | Low | Unused public API | Not yet | [03-analytics](../../review/2026-12-26/01-cleanup/03-analytics-and-pricing.md#L338) |
| `STR-12` | Low | Vestigial abstractions | Not yet | [04-strategy](../../review/2026-12-26/01-cleanup/04-strategy-and-position.md#L371) |
| `LAY-04` | Low | Unused and phantom dependencies | Not yet | [01-workspace](../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md#L225) |
| `LAY-15` | Low | Root clutter and four planning locations | Not yet | [01-workspace](../../review/2026-12-26/01-cleanup/01-workspace-layout-and-crate-architecture.md#L387) |

## Deferred Handoffs Carried Into Initiative 06

- **`DOM-06` money & unit newtypes + non-pricing fallbacks:** [`s02-deferred-conversions-and-newtypes.md`](../../review/2026-12-28/s02-deferred-conversions-and-newtypes.md) (from `one-definition` S02).
- **Unused config VOs (`IronButterflyConfig`, `WingSelectionMode`, `MultiLegStrikeSelection`):** deferred from `one-definition` S01 ([`one-definition/STATUS.md`](../../archived/2026-12-26-01-cleanup-04-one-definition/STATUS.md)).
- **`StructuredTrade` leg-count / option-right / expiry validation & serde bypass:** [`s04-structured-trade-leg-validation-and-malformed-put-straddle.md`](../../review/2026-12-28/s04-structured-trade-leg-validation-and-malformed-put-straddle.md) and [`s06-surface-spot-serde-and-sample-order.md`](../../review/2026-12-28/s06-surface-spot-serde-and-sample-order.md).

## Open Decisions (to settle when planning Initiative 06)

1. **`DOM-06` newtype scope:** Introduce `PerShare` and `PerContract` first (smallest high-leverage step to prevent ×100 bugs) vs. full 5-type rollout (`PerShare`, `PerContract`, `Shares`, `Ratio`, `Symbol`) across all 7 crates. *Recommendation:* `PerShare` + `PerContract` first unless the audit shows the rest are cheap.
2. **`APP-18` investment god-file split vs. Initiative 07:** Split `portfolio_allocator.rs` / `risk_target.rs` here, or defer splitting those two files to Initiative 07 (`07-sizing-and-allocation-architecture`) so they aren't moved twice. *Recommendation:* Split `cs-domain` and `backtest_use_case.rs` here; leave `risk_target.rs` and `portfolio_allocator.rs` for Initiative 07.
3. **`PRG-11` notebooks:** Migrate existing notebooks to exported library/Parquet artifacts or archive obsolete exploratory notebooks. *Recommendation:* Keep active research notebooks on exported artifacts and archive obsolete ones.

## What it needs first

- Initiative 05 (`05-layers-hold`) completed and archived.
- Fresh audit of all 14 findings + 3 handoffs against the post-#5 tree, followed by `SPEC-nothing-stale.md`, `PLAN.md`, and session cards.
