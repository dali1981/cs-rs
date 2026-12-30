# S01 — `cs-domain` & `cs-strategy` Decoupling

- **Implements Spec:** [`SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md`](../../../specs/SPEC-signal-structure-decoupling-and-hypothesis-diagnostics.md) (§4, §5)
- **Status Tracker:** [`../STATUS.md`](../STATUS.md)
- **Status:** Done

## Scope
1. `cs-domain/src/value_objects/structure_spec.rs`: `WingWidthSpec`, `StructureKind`, `SurfaceFeatureSnapshot`.
2. `cs-domain/src/entities/structured_trade.rs`: `VerticalSpread`, `StandardButterfly`, `StructuredTrade` (`impl CompositeTrade`), exact piecewise-linear `theoretical_max_loss_per_share` & `unclamped_min_terminal_pnl_per_share`.
3. `cs-domain/src/entities/structured_result.rs`: `LegExecutionRecord`, `StructuredTradeResult` (`TradeResult`, `HasAccounting`, `ApplyCosts`, `HasTradingCost`, `ToPnlRecord`).
4. `cs-strategy/src/signal.rs`, `cs-strategy/src/vehicle.rs`, `cs-strategy/src/surface_features.rs`.
5. Unit tests in `cs-domain` and `cs-strategy`.

## Verification
- `cargo test -p cs-domain -p cs-strategy --no-fail-fast`
- `cargo clippy -p cs-domain --offline -- -D warnings`
- `PYO3_PYTHON=/opt/homebrew/bin/python3.13 bash scripts/check.sh fast`
