# Provisional Note: `DOM-07` Interface Hygiene Deferred to Initiative #5 (`layers-hold`)

**State:** Done in [layers-hold](../../archived/2026-12-26-01-cleanup-05-layers-hold/README.md) (`OptionChainRepository`/`OptionBarRepository`/`OptionDataPorts` split; `TradeResult::apply_hedge_results` removed from trait).

- **Date:** 2026-12-28
- **Origin:** `one-definition` S05 (`D4 = A`, approved by owner 2026-12-28)
- **Target Initiative:** Initiative #5 (`layers-hold`) in [`PROGRAM-review-remediation.md`](../../specs/PROGRAM-review-remediation.md)
- **Spec:** [`SPEC-one-definition.md`](../../specs/SPEC-one-definition.md) (`D4`) · **Source Review:** [`02-domain-model.md`](../2026-12-26/01-cleanup/02-domain-model.md) (`DOM-07`)
- **Status:** Provisional handoff catalog (non-normative)

## Summary

`DOM-07` originally flagged four interface/ISP items: `TradeFactory` and `RollableTrade` (deleted in Initiative #3), `TradeTiming` (deleted in `one-definition` S01 `e52f7a9`), and two live interface-hygiene items that are not duplicate definitions and were deferred per `D4 = A` to Initiative #5 (`layers-hold`):

1. **`OptionsDataRepository` wide port trait** — [`cs-domain/src/repositories.rs:213–305`](../../../cs-domain/src/repositories.rs#L213-L305)
   - Combines 7 distinct read shapes (`get_option_bars`, `get_option_minute_bars`, `get_option_bars_at_time`, `get_option_bars_at_time_within`, `get_option_bars_at_or_after_time`, `get_available_expirations`, `get_available_strikes`) into one trait.
   - Implemented by `FinqOptionsRepository` (`cs-data-finq/src/finq_options_repo.rs:74`), `IbOptionsRepository` (`cs-data-ib/src/ib_options_repo.rs:189`), `DemoOptionsRepository` (`cs-data/src/demo_repos.rs:82`), and test doubles (`cs-domain/src/testing.rs:286, 522`).
   - Evaluate splitting read-only chain/snapshot vs. minute-bar / forward-lookup ports when auditing `layers-hold` (#5).

2. **`TradeResult::apply_hedge_results` mutation method on read trait** — [`cs-domain/src/trade/result.rs:13, 94–100`](../../../cs-domain/src/trade/result.rs#L13-L100)
   - `TradeResult` is primarily a read-only result view (`symbol`, `pnl`, `entry_cost`, `exit_value`, Greeks, IV, hedge metrics) except for `&mut self` method `apply_hedge_results(...)` (`:94–100`).
   - Now that `StructuredTradeResult` is the sole `TradeResult` implementor (after Initiative #3), evaluate whether `TradeResult` can be split or simplified alongside `TradeResultMethods` (`cs-backtest/src/engine/backtest_use_case.rs:23`) in Initiative #5 (`layers-hold`).
