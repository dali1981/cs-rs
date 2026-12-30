//! Live-capable causal portfolio: sizing, ledger, risk sweeps and allocation.

mod allocator;
mod batch_sizing;
mod bisection;
mod dependence;
pub(crate) mod error;
mod metrics;
pub(crate) mod pnl;
mod risk_sweep;
mod schedule;
mod screening;
mod state;
mod weights;

pub use allocator::{PortfolioAllocator, PortfolioAllocatorConfig};
pub use cs_domain::portfolio::{
    PortfolioAllocationResult, PortfolioRealizedMetrics, RebalanceWeightRecord,
};
pub use error::PortfolioError;
pub use risk_sweep::{RiskSimulationOutput, RiskTargetConfig, RiskTargetSimulator};
pub use screening::StrategyInput;
