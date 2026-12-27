# Session S03 (Group C): Mechanical Daily P&L Attribution & Explicit Snapshot Clock IT Fix

- **Implements Spec:** [`SPEC-backtest-pricing-selection-and-attribution.md`](../../../specs/SPEC-backtest-pricing-selection-and-attribution.md) — Core Principle 5, §4, §5, §8 (Group C)
- **Addresses Audit Defects:** A-05, A-06
- **Status:** Staged (`work/input/`)
- **Dependencies:** `S01` complete (can run in parallel with `S02`, coordinating `runner.rs` if touched simultaneously)
- **Subagent Profile:** Write-enabled worker (`Model: "inherit"`, `EnableWriteTools=true`, `EnableMCPTools=false`, `EnableSubagentTools=false`)

## Objective

1. Ensure daily **P&L attribution** (stored in `PositionAttribution`) runs **mechanically for every trade** when enabled—whether hedged (`rehedge_count > 0`) or unhedged (`rehedge_count == 0`, hedge shares `= 0`).
2. Fix the `09:30:00 ET` snapshot failure cleanly as an **IT / bar-timestamp convention bug**—with explicit, configurable open/close snapshot times and **loud failure/reporting** when data is missing (zero silent timestamp or opposite-type IV fallbacks).

## Concrete Tasks

1. **Verify mechanical P&L attribution execution (`cs-backtest`):**
   - Confirm `cs-backtest/src/engine/runner.rs` and `cs-backtest/src/campaign/trade_executor.rs` run daily P&L attribution whenever `attribution_config.is_some()`, regardless of whether `rehedge_count > 0`.
   - Check CLI / config validation (`cs-backtest/src/config/mod.rs` and `cs-cli/`): document clearly whether `--attribution` can be enabled with or without `--hedge`, preserving existing contract tests unless explicitly updated in tandem.
2. **Diagnose & document the `09:30:00 ET` IT / data-clock convention (`cs-data` & `cs-position`):**
   - Inspect how `EquityDataRepository::get_spot_price` and `OptionsDataRepository` filter Polygon 1-minute bars around `09:30:00 ET` and `16:00:00 ET` (confirm `[09:30, 09:31)` bar-close semantics and 0-DTE `16:00:00 ET` expiry boundary).
   - Add a brief, factual doc comment explaining the bar-close timestamp convention next to `SnapshotTimes` / `AttributionConfig`.
3. **Make snapshot clock explicit & fail-loud (`cs-domain` & `cs-position/src/attribution/`):**
   - Ensure `AttributionConfig` / `SnapshotTimes` exposes explicit configurable open/close clock times (e.g., `open_time = 09:35:00 ET`, `close_time = 15:55:00 ET` matching `configs/reference.toml` and Polygon bar availability, or explicit `SnapshotTimes::Custom { open, close }` used as default for Polygon minute bars).
   - Ensure `SnapshotCollector` uses the exact configured timestamps—**NO silent fallback chain** (`09:30→09:35→09:45`) and **NO silent opposite-type IV fallback** in `greeks_computer.rs`.
   - When a configured snapshot timestamp genuinely lacks market data, surface/record the failure explicitly (structured warning / diagnostic counter) rather than silently hiding it.
4. **Unit tests:**
   - Test mechanical daily P&L attribution on an unhedged position (`hedge_timeline` empty, `hedge_delta_pnl == 0`, option Greeks attributed).
   - Test explicit snapshot clock behavior: succeeds at configured `09:35` / `15:55` bars, and fails loudly / records missing snapshot when requested timestamp has no bar (does NOT silently substitute another minute).

## Explicit Non-Goals

- Do NOT add any silent clock or IV fallbacks.
- Do NOT touch `cs-pricing/` or `cs-strategy/`.

## Acceptance Criteria & Verification

- Zero silent fallback loops in `cs-position/src/attribution/snapshot_collector.rs` and `greeks_computer.rs`.
- Unhedged trades with `--attribution` produce populated daily P&L attribution on Q3 2025 `pre-calendar`.
- `bash scripts/check.sh task` exits `0` (`0` compiler warnings, `fixtures/demo_golden.txt` unchanged, `guard: ok`).
