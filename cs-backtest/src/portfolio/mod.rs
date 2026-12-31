//! Live-capable causal portfolio: sizing, ledger, risk sweeps and allocation.

mod allocator;
mod batch_sizing;
mod bisection;
mod dependence;
pub(crate) mod error;
pub(crate) mod metrics;
pub(crate) mod pnl;
mod risk_sweep;
pub(crate) mod schedule;
mod screening;
pub(crate) mod state;
pub(crate) mod weights;

pub use allocator::{PortfolioAllocator, PortfolioAllocatorConfig};
pub use cs_domain::portfolio::{
    PortfolioAllocationResult, PortfolioRealizedMetrics, RebalanceWeightRecord,
};
pub use error::PortfolioError;
pub use risk_sweep::{RiskSimulationOutput, RiskTargetConfig, RiskTargetSimulator};
pub use screening::StrategyInput;
