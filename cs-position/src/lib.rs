//! Position-level financial mechanics: dynamic delta hedging, PnL & cost settlement,
//! buying-power-reduction (BPR) timelines, and Greek attribution.
//!
//! Usable anywhere — backtests, campaigns, live position tools, or notebooks —
//! with zero dependency on `cs-strategy` or `cs-backtest`.

pub mod attribution;
pub mod hedging;
pub mod margin;
pub mod settlement;

pub use attribution::{
    compute_position_attribution, GreeksComputer, LegAttributionCalculator, SnapshotCollector,
};
pub use hedging::{
    simulate_with_hedging, simulate_with_hedging_prepriced, EntryPricingContext, HasDelta,
    HasGamma, HasIV, HedgePathInput, HedgedSimulationOutput, HedgingComparison, HedgingEngine,
    HedgingStats, RehedgeSchedule,
};
pub use margin::{build_bpr_timeline, BprPricingContext, HasBprTimeline};
pub use settlement::{
    validate_structured_entry, EntryChecks, ExecutableTrade, ExecutionConfig, ExecutionError,
    MinEntryCost, SimulationOutput,
};
