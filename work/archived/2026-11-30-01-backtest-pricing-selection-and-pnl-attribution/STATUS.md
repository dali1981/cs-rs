# Status: Backtest Pricing Provenance, Selection Horizon & Mechanical P&L Attribution (Groups A–D)

- **Current Lifecycle Folder:** `work/archived/2026-11-30-01-backtest-pricing-selection-and-pnl-attribution/`
- **Closed 2027-01-01:** code is on `main` (`f6eb85a`) and the full check passed. The open items below were not individually worked; no code review is recorded.
- **Normative Spec:** [`SPEC-backtest-pricing-selection-and-attribution.md`](../../specs/SPEC-backtest-pricing-selection-and-attribution.md)
- **Last Updated:** 2026-11-30

## Session Tracker

| Group | Session                                                                | Title                                                | State                        | Verification                                                                                                                                                           |
| ----- | ---------------------------------------------------------------------- | ---------------------------------------------------- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A     | [S01](sessions/S01-revert-silent-fallbacks-and-unapproved-policies.md) | Revert silent fallbacks & unapproved global policies | `done`                       | `check.sh task` exit 0 (orchestrator-reviewed)                                                                                                                         |
| B     | [S02](sessions/S02-factor-selection-horizon-min-exit-dte.md)           | `min_exit_dte` in one shared boundary                | `done`                       | `check.sh task` + `check_arch.sh` exit 0 after S01+S02+S03 merge (orchestrator-run)                                                                                    |
| C     | [S03](sessions/S03-mechanical-pnl-attribution-and-snapshot-clock.md)   | Mechanical attribution & explicit snapshot clock     | `done`                       | same merged gate as S02                                                                                                                                                |
| D     | [S04](sessions/S04-condition-tagged-pricing-and-impact-studies.md)     | Condition-tagged pricing + A/B impact studies        | `implemented — gate pending` | Worker-reported: fmt, `check_arch.sh`, warning budget, clippy, `demo_smoke`, `cargo test --workspace` exit 0. **Not re-run by orchestrator; `check.sh full` not run.** |

## Open Items Before Archiving

- [ ] Run `bash scripts/check.sh full` on the final tree (S04 acceptance criterion)
- [ ] Review S04 code diff (strict DI, no thin wrappers, `cs-domain` API) — not yet reviewed by orchestrator
- [ ] Move S04 audit from `docs/diagnostics/s04_data_pricing_audit.md` into `audits/` and write `AUDIT-2026-11-30-s04-ab-impact-study.md` (card requires it there; `docs/` is for built behaviour)
- [ ] Sign off `cs-position/src/settlement/iron_butterfly_impl.rs` (only condition-tag fields added; Group E file)
- [ ] Commit, then move initiative to `work/archived/`

## S04 A/B Findings (worker-reported, Q3 2025, all policies stay default OFF)

- `OppositeTypeParity` fabricated ~+$661 of P&L (flattens `iv_short == iv_long`); prefer `SameDaySameTypePrint` if a missing-quote policy is ever enabled.
- `IntrinsicDeltaOne` fixes `B` (−$2.80 → +$8.11) but worsens `ORCL`, `SN` (mixed-source asymmetry).
- `Clamp` rescues inverted entries that rightly fail entry validation; keep `Allow`.
- S02 check: 0 expired-option drops. S03 check: attribution populated on 303/303 `pre-calendar` trades.
