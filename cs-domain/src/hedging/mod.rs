//! Delta hedging: configuration, position accounting, execution loop and attribution settings.

mod attribution;
mod config;
mod metrics;
pub mod policy;
mod position;
mod state;

pub use attribution::{AttributionConfig, SnapshotTimes, VolatilitySource};
pub use config::{
    DeltaComputation, HedgeCapitalBasis, HedgeConfig, HedgeStrategy, DEFAULT_HEDGE_MARGIN_RATE,
};
pub use metrics::{realized_vol_over_sessions, RealizedVolatilityMetrics};
pub use policy::{HedgePolicyError, RehedgePolicy};
pub use position::{HedgeAction, HedgePosition, HedgeTradeDetail};
pub use state::{DeltaProvider, GenericHedgeState, HedgeError};
