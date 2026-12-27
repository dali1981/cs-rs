# S01: delete `cs campaign`, dead execution paths, and campaign-only domain modules

- **Implements Spec:** [`SPEC-one-execution-path.md`](../../../specs/SPEC-one-execution-path.md) (R1, R6)
- **Plan:** [`../PLAN.md`](../PLAN.md) · **Audit:** [`../audits/AUDIT-one-execution-path.md`](../audits/AUDIT-one-execution-path.md) · **Status:** [`../STATUS.md`](../STATUS.md)
- **Status:** Done (uncommitted, awaiting review)
- **Findings:** `APP-01`, `APP-02`, `APP-03`, `DOM-01`, `DOM-10`, `DOM-15`, `PRC-05`, `STR-03`, campaign R6 follow-up, S05/S06 campaign follow-ups

## Phase 0 Pre-Flight Check (Read-Only)

Run a single workspace-wide `rg` inventory covering:
- `CampaignUseCase`, `CampaignConfig`, `CampaignCommand`, `CampaignArgs`, `CampaignConfigBuilder`, `CampaignOutputHandler`, `create_campaign`, `SessionExecutor`, `DefaultTradeFactory`, `TradeExecutor`
- `TradingCampaign`, `TradingCampaignBuilder`, `TradingSession`, `PeriodPolicy`, `RollPolicy`, `ExpirationPolicy`, `OptionStrategy`, `TradeFactory`, `RollableTrade`, `ExecutionConfig::for_strategy`
- `TradeSimulator::run`, `RawSimulationOutput`, `failed_output`, `execute_trade_lifecycle`
- References in `cs-cli` (`--features experimental-cli`), `cs-app`, `cs-backtest`, `cs-position`, `cs-domain`, `cs-python`, `scripts/`, `CONSTRAINTS.md`, and `docs/`.

Confirm zero unexpected production callers before editing. Re-confirm baseline `cargo test` / ignored-test counts.

## Red-Phase / Baseline Proofs (Record Before Deleting)

1. Confirm `read_failures_stay_loud.rs` currently exercises `execute_trade_lifecycle` on entry-chain and surface-spot `Storage` errors (`cs-backtest/tests/read_failures_stay_loud.rs`).
2. Record `fixtures/demo_golden.txt` checksum and `configs/reference.toml` baseline output.
3. Note that `APP-03` items `TradeExecutorFactory` and `TradeExecutor::execute_rolling` were already deleted in `trustworthy-results` S06; only `execute_trade_lifecycle` remains.

## Implementation Steps

1. **Migrate R6 test coverage off `execute_trade_lifecycle`:**
   - Update `cs-backtest/tests/read_failures_stay_loud.rs` so entry-chain `Storage` error, surface-spot `Storage` error, and happy-path coverage run through `execute_priced_trade` / `BacktestUseCase::execute_vehicle_matrix` (losing zero R6 coverage).
2. **Delete `cs campaign` front-end and factory wiring:**
   - Delete `cs-cli/src/commands/campaign.rs`, `cs-cli/src/args/campaign.rs`, `cs-cli/src/config/campaign_builder.rs`, and `cs-cli/src/output/campaign.rs`, plus their registrations in `mod.rs` / CLI dispatch.
   - Delete `UseCaseFactory::create_campaign` from `cs-app/src/use_case_factory.rs` and `CampaignConfig`/`CampaignUseCase` re-exports.
3. **Delete `cs-backtest/src/campaign/` and duplicate runner paths:**
   - Delete `cs-backtest/src/campaign/{campaign_config,campaign_use_case,session_executor,trade_executor,trade_factory,mod}.rs` and its exports in `cs-backtest/src/lib.rs`.
   - Delete `TradeSimulator::run`, `TradeSimulator::failed_output`, and `RawSimulationOutput` from `cs-backtest/src/engine/trade_simulator.rs` (keeping `TradeSimulator::prepare` and `PrepareError`).
   - Delete `execute_trade_lifecycle` from `cs-backtest/src/engine/runner.rs` and its re-export in `cs-backtest/src/lib.rs`.
4. **Delete campaign-only `cs-domain` and `cs-position` surfaces:**
   - Delete `cs-domain/src/campaign/`, `cs-domain/src/roll/`, `cs-domain/src/expiration/`, `cs-domain/src/ports/trade_factory.rs`, `cs-domain/src/entities/rollable_impls.rs` (check whether `TradeResult` trait stays temporarily in `cs-domain/src/trade/rollable.rs` until `S02` deletes legacy results — keep `TradeResult` only if `S02` still needs it, deleting `RollableTrade` and `TradeConstructionError`).
   - Delete `OptionStrategy`, `TradingCampaignBuilder`, and `ExecutionConfig::for_strategy` (`cs-position/src/settlement/types.rs`).
   - Keep `TradingPeriodSpec` and `ExpirySchedule`.
   - Preserve quant scheduling notes (3rd-Friday monthly/weekly cycles, inter-earnings/DTE rolling) in [`AUDIT-one-execution-path.md`](../audits/AUDIT-one-execution-path.md) — do not silently discard them.
5. **Doc & script sync:**
   - Remove references to deleted campaign modules from `docs/execution_paths.md`, `cs-backtest/tests/execution_paths_spec.rs` (if referenced), `scripts/check_arch.sh` / `scripts/check_dependencies.py` (only if stale), and note any doc-only updates needed in `docs/adr/` without rewriting historical ADRs.

## Acceptance & Verification Gate

- `rg` confirms zero remaining references to `CampaignUseCase`, `SessionExecutor`, `DefaultTradeFactory`, `TradeExecutor`, `TradeFactory`, `RollableTrade`, `OptionStrategy`, `TradingCampaign`, `PeriodPolicy`, `RollPolicy`, `ExpirationPolicy`, `TradeSimulator::run`, or `execute_trade_lifecycle` across `cs-*/`.
- `read_failures_stay_loud` passes via `execute_priced_trade` / `BacktestUseCase` (zero R6 regression).
- `scripts/check.sh full`, `cargo test --locked --no-default-features -p cs-cli --test demo_smoke`, and `cargo check --locked --workspace --all-features` all exit `0` with zero new warnings, `#[ignore]`, or `#[allow(..)]`.
- `fixtures/demo_golden.txt` byte-identical; `configs/reference.toml` matches [`STATUS.md`](../STATUS.md) baseline exactly.
- Independent read-only **Pro validator** returns **PASS** before owner commit approval.
