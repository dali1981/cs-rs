# Plan: one execution path (one trade engine)

- **Implements Spec:** [`SPEC-one-execution-path.md`](../../specs/SPEC-one-execution-path.md)
- **Home:** [`README.md`](README.md) · **Audit:** [`audits/AUDIT-one-execution-path.md`](audits/AUDIT-one-execution-path.md) · **Status:** [`STATUS.md`](STATUS.md)

## Execution Protocol

Follow [`.agents/skills/session-execution/SKILL.md`](../../../.agents/skills/session-execution/SKILL.md) for every session:

1. **Approval gate (done):** Approved and activated under `work/active/one-execution-path/` on branch `refactor/one-execution-path` (cut from `chore/believable-gates` @ `6e93e12`).
2. **Phase 0–1 (per session):** Read-only discovery + `rg` pre-flight check across all crates/tests/docs/scripts, surface any unexpected callers or decisions, stop for owner sign-off before editing.
3. **Phase 2 (uncommitted, red-phase first):** Write failing behavior/compile-time tests (or baseline checks for pure deletions), apply the minimal scoped changes, update docs, and run full verification (`scripts/check.sh full`, `--no-default-features` `demo_smoke`, `--all-features` check, `configs/reference.toml` parity).
4. **Phase 3 (owner check + independent Pro validator):** Dispatch a read-only Pro-model validator (`Model: "pro"`) covering acceptance criteria, quant edge cases, and zero broken links. Loop until **PASS**, then stop with all edits uncommitted for owner review.
5. **Phase 4 (commit only after approval):** Commit cleanly, verify tracked paths with `git ls-files`, and record exact commit SHAs and gate outputs in [`STATUS.md`](STATUS.md).

### Hard Guardrails

- Zero raised warning baselines in `scripts/warning_baseline.json`.
- Zero new `#[ignore]`, `#[allow(..)]`, `todo!()`, or `unimplemented!()`.
- `fixtures/demo_golden.txt` must remain byte-identical across all four sessions.
- `configs/reference.toml` baseline metrics must match exactly across all four sessions.
- Lose zero R6 read-failure test coverage when deleting `execute_trade_lifecycle` (migrate coverage onto `execute_priced_trade` / `BacktestUseCase`).
- Do **not** touch `cs-backtest/src/investment/` (`APP-17` belongs to Initiative #7).
- Do **not** decompose `StructuredTradeResult` (Model A stays flat; Models B/C deferred).

## Session Dependency Graph

```mermaid
flowchart LR
  S01["S01: Delete campaign & dead execution paths (R1)"] --> S02["S02: Unify trade model, settlement & CompositePricer (R2, R3)"]
  S02 --> S03["S03: Port real 4-strike Condor & IronCondor (R4)"]
  S03 --> S04["S04: Single BacktestConfig boundary (R5)"]
```

*Note:* `S01` clears all campaign callers so `S02` can cleanly delete all 10 legacy trade structs, 8 settlement impls, 8 result structs, and legacy pricers without breaking anything. `S03` ports 4-strike `Condor` and `IronCondor` directly onto the unified stack with zero legacy baggage. `S04` collapses the `RunBacktestCommand` / `RunInput` / `RunOutput` layer and runs the final initiative-wide parity verification.

## Sessions

| Order | Session | Scope | Spec Rules |
|---|---|---|---|
| 1 | [S01](sessions/S01-delete-campaign-and-dead-execution-paths.md) | Delete `cs campaign`, `TradeSimulator::run`, `execute_trade_lifecycle`, `ExecutionConfig::for_strategy`, and campaign-only `cs-domain` modules | R1, R6 |
| 2 | [S02](sessions/S02-unify-trade-model-settlement-and-pricer.md) | Update `StrikeSelector` to return `StructuredTrade`; delete all 10 legacy trade structs, 7 dead selector methods, `multi_leg.rs`, 8 settlement impls, 8 result structs, legacy trait impls, `HasBprTimeline`/`HasDailyMarks`, `to_failed_result`, `failure_reason`, `multi_leg_pricer.rs`, 6 `CompositePricer` newtypes, `SpreadPricing`/`price_spread*`, `ToTradingContext`, and `TradePricer` trait | R2, R3, R6 |
| 3 | [S03](sessions/S03-port-four-strike-condor-and-iron-condor.md) | Add real 4-strike `Condor` and `IronCondor` to `StructureKind`, `StructuredTrade`, localized `VehicleSpec`/`VehicleBuilder`, `structured_trade_impl.rs`, `RegTOptionEngine`, and `cs-cli` (`MatrixArgs` + `investment_io.rs`) | R4, R6 |
| 4 | [S04](sessions/S04-single-backtest-config-boundary.md) | Delete `RunInput`, `RunOutput`, `RunSummary`, `StrategyFamily`, `RunBacktestCommand`, `cs-cli` command mapper, and `UseCaseFactory::command_to_config`; update docs & contract tests; run final initiative verification | R5, R6 |
