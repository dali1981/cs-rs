//! Dynamic delta/gamma hedging engine, delta providers, schedule, and analytics.

pub mod analytics;
pub mod delta_providers;
pub mod engine;
pub mod schedule;

pub use analytics::{HedgingComparison, HedgingStats};
pub use engine::{
    simulate_with_hedging, simulate_with_hedging_prepriced, EntryPricingContext, HasDelta,
    HasGamma, HasIV, HedgePathInput, HedgedSimulationOutput, HedgingEngine,
};
pub use schedule::RehedgeSchedule;
