//! Isolated investment-process simulation stages (`pure_signal`, `risk_target`, `portfolio_allocator`).

pub(crate) mod batch_sizing;
pub mod error;
pub(crate) mod pnl;
pub mod portfolio_allocator;
pub mod pure_signal;
pub mod risk_target;
pub(crate) mod state;

pub use cs_domain::investment::{
    PortfolioAllocationResult, PortfolioRealizedMetrics, RebalanceWeightRecord,
};
pub use error::InvestmentError;
pub use portfolio_allocator::{PortfolioAllocator, PortfolioAllocatorConfig, SleeveInput};
pub use pure_signal::{
    compute_cost_stress_report, cross_trial_sr_variance, CostStressReport, CostStressRungSummary,
    PureSignalEvaluator, UnitCostInput,
};
pub use risk_target::{RiskSimulationOutput, RiskTargetConfig, RiskTargetSimulator};
