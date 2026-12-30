# S04: hedging, attribution, max loss

- **Implements Spec:** [`SPEC-trustworthy-results.md`](../../../specs/SPEC-trustworthy-results.md) (R2, R4)
- **Findings:** STR-01, STR-04, STR-10
- **Status:** Done (`71f6d5b`)

## Scope

1. Reject gamma hedging with delta modes that provide no gamma.
2. Pass entry IV/HV to attribution, or reject those sources at config validation.
3. Iron butterfly max loss uses the wider wing.

## Acceptance

- Each finding has a test that failed before its fix, or a note that it did not reproduce.
- No accepted configuration reports a hedge or attribution that did not happen.

## Summary

- **`STR-01` (`RehedgePolicy`):** Split `cs-domain/src/hedging.rs` into `hedging/mod.rs` + `hedging/policy.rs` defining `RehedgePolicy` and `HedgePolicyError`; removed silent `self.last_gamma.unwrap_or(0.0)` in `GenericHedgeState::update`; enforced `RehedgePolicy::for_config` in `HedgingEngine::simulate_hedge_path`, `BacktestConfig::validate_inner` (`ConfigError::InvalidHedging`), and `AppConfig::hedging_to_domain_config`.
- **`STR-04` + deferred `GreeksComputer` `0.30` fallback:** Added `AttributionConfig::validate` in `cs-domain/src/hedging/mod.rs` (rejects `HistoricalAverageIV` and HV `window < 2`), called from `BacktestConfig::validate_inner` (`ConfigError::InvalidAttribution`), and rejected `historical_average_iv` in `cs-cli::config::app::parse_volatility_source`. Created `cs-position/src/attribution/valuation.rs` (`SnapshotValuator::resolve` + `evaluate`), replaced the two-pass `0.30`-fallback surface methods in `GreeksComputer` with single-pass fallback-free `evaluate_with_surface`, removed mutable `entry_vol`/`set_entry_vol` from `SnapshotCollector`, and wired `entry_iv: Option<f64>` into `compute_position_attribution` across all 4 callers.
- **`STR-10` (reusable payoff module):** Extracted `cs-domain/src/payoff.rs` (`wider_wing_width`, `unclamped_min/max_terminal_pnl_per_share`, `theoretical_max_loss_per_share`) and reused it across `StructuredTrade`, `StandardButterfly`, `IronButterfly`, `IronButterflyTrade`, `cs-strategy::vehicle::wing_geometry`, and legacy `IronButterfly`/`LongIronButterfly` settlement.
- **Verification:** All 12 red-phase tests failed before fixes and pass after; `fmt`, `test_check_dependencies.py` (9/9), `check_arch.sh` (0 warnings across 14 crates), `cs-domain` clippy (`-D warnings`), `guard: ok`, full workspace + `experimental-cli` (95) + `demo_smoke` (2): **925 passed, 0 failed, 16 ignored**. Reference run matches S01–S03 baseline (`$-94.96`).
