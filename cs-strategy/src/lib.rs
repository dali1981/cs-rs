//! Pure options strategy definitions, strike selection, timing schedules, and entry rules.
//!
//! Depends ONLY on `cs-domain` and `cs-analytics` — completely blind to pricing models,
//! fill policies, hedging, margin, and backtest execution loops.

pub mod market_snapshot;
pub mod rules;
pub mod selection;
pub mod signal;
pub mod strategy;
pub mod surface_features;
pub mod timing;
pub mod vehicle;

pub use market_snapshot::{MarketSnapshot, PreparedData};
pub use rules::RuleEvaluator;
pub use selection::{
    ATMStrategy, DeltaScanMode, DeltaStrategy, StrikeSelector, SymmetricMultiLegSelector,
};
pub use signal::SignalSpec;
pub use strategy::{EntryMetrics, OptionsStrategy, StrategyContext, StrategyRejection};
pub use surface_features::{extract_surface_features, DEFAULT_RISK_FREE_RATE};
pub use timing::TimingStrategy;
pub use vehicle::{
    ComposedStrategy, ResolvedExpiries, ResolvedSlot, VehicleBuilder, VehicleSpec,
    CANONICAL_VEHICLE_IDS,
};
