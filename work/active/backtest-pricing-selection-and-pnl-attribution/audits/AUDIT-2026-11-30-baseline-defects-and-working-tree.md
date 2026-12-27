# Audit: Q3 2025 Baseline Backtest Defects & Uncommitted Working-Tree Reconciliation

- **Date:** 2026-11-30
- **Branch:** `refactor/cs-backtest`
- **Baseline Artifacts:** `results/post-refactor-baseline-2026-11-28/runs/` (pre-fix backup in `pre-fix-backup/`)
- **Normative Spec:** [`SPEC-backtest-pricing-selection-and-attribution.md`](../../../specs/SPEC-backtest-pricing-selection-and-attribution.md)

---

## 1. Point-in-Time Findings from Q3 2025 Baseline Runs

| ID | Area | Observed Evidence (Q3 2025) | Classification | Target Session |
|---|---|---|---|---|
| **A-01** | Contract selection horizon | `191` `FATAL: Attempted to price expired option` errors on `pre-calendar` (`7 -> 2` d): e.g., entry Tue `2025-07-08`, exit Mon `2025-07-14`, selected Fri `2025-07-11` weekly (`3 DTE >= min_short_dte(1)`). | Genuine contract-selection logic bug | `S02` (Group B) |
| **A-02** | Duplicated selection fix in working tree | Prototype added `StrategyContext::effective_criteria()` and edited 4 separate strategy files (`calendar_spread.rs`, `calendar_straddle.rs`, `straddle.rs`, `iron_butterfly.rs`). | Architectural defect (poor factoring) | `S02` (Group B) |
| **A-03** | Missing same-type quotes at exit | `6` `IV surface interpolation failed` drops (`HCA`, `JLL`, `SRE`, `UNP`, `CVE`) with `matching_type_points = 0` in the 30-min window (e.g., `HCA` needed `K=360 Call`, only `K=335 Put` printed in window). Prototype hardcoded silent opposite-type fallback in `spread_pricer.rs`. | Unapproved silent default; needs data probe + opt-in tagged condition pricing | `S01` (revert) → `S04` (Group D) |
| **A-04** | Deep-ITM IV distortion & calendar inversion | On `B` (Barrick Gold, `K=21.5` Call, `S=23.17` at exit, 1 DTE), deep-ITM noise produced `131.5%` exit IV (`short $177.70 > long $174.90`, `exit_value = -$2.80`). Prototype mutated global `iv_surface_builder.rs` (`points → candidates`) and silently clamped Gatheral calendar variance in `spread_pricer.rs`. | Unapproved global surface mutation + silent clamp; deep-ITM must be handled outside core IV surface builder | `S01` (revert) → `S04` (Group D) |
| **A-05** | Inactive daily P&L attribution gate | `pre-calendar` with `--attribution` produced `0 / 144` daily P&L attributions because `runner.rs` (line 451) and `trade_executor.rs` (line 298) gated attribution behind `&& !pos.hedges.is_empty()` / `rehedge_count() > 0`. | Genuine bug (should run mechanically for hedged & unhedged trades) | `S03` (Group C) |
| **A-06** | `09:30:00 ET` snapshot failure | Once `A-05` was lifted, all `312` trades still produced `0` daily snapshots because `SnapshotCollector` hardcoded `SnapshotTimes::OpenClose = 09:30:00 ET / 16:00:00 ET`, while Polygon's first 1-minute bar `[09:30, 09:31)` has not closed at `09:30:00 ET`. Prototype added silent `09:30→09:35→09:45` and `16:00→15:55` fallback loops + silent opposite-type IV fallback in `greeks_computer.rs`. | IT / bar-timestamp convention bug masked by silent fallback | `S01` (revert) → `S03` (Group C) |
| **A-07** | Iron butterfly wing selection & `max_loss` *(deferred)* | `125 / 203` trades had asymmetric wings; old upper-wing-only formula gave negative `max_loss` (`NOW: -$841.69`, `RBRK: -$202.17`); Polygon trace in `notebooks/05_iron_butterfly_max_loss_study.ipynb` revealed `RBRK` `80` Put had already traded by `09:35 ET` yet selector picked `65`, and `NOW` `910` Put never traded all day. | Separate dedicated spec & session (Group E — out of scope here; revert working-tree clamp in `S01`) | Deferred (Group E) |

---

## 2. Current Uncommitted Working-Tree Files to Reconcile

As of `2026-11-30`, 15 tracked Rust files contain prototype edits:
- `cs-pricing/src/iv_surface_builder.rs` *(revert in S01)*
- `cs-pricing/src/spread_pricer.rs`, `cs-pricing/src/spread_pricer/tests.rs`, `cs-pricing/src/composite_pricer.rs` *(revert in S01)*
- `cs-position/src/attribution/snapshot_collector.rs`, `cs-position/src/attribution/greeks_computer.rs` *(revert silent fallbacks in S01; fix explicitly in S03)*
- `cs-position/src/settlement/iron_butterfly_impl.rs` *(revert in S01 so Group E starts cleanly in its own spec/session)*
- `cs-strategy/src/strategy.rs`, `cs-strategy/src/strategies/{calendar_spread,calendar_straddle,iron_butterfly,straddle,mod}.rs` *(refactor out of individual strategy files into one shared boundary in S02)*
- `cs-backtest/src/engine/runner.rs`, `cs-backtest/src/campaign/trade_executor.rs` *(horizon wiring in S02; mechanical P&L attribution in S03)*
