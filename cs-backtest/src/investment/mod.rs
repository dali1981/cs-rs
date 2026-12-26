//! Isolated investment-process simulation stages (`pure_signal`, `risk_target`, `portfolio_allocator`).

pub mod portfolio_allocator;
pub mod pure_signal;
pub mod risk_target;

pub use portfolio_allocator::{
    PortfolioAllocationResult, PortfolioAllocator, PortfolioAllocatorConfig,
    PortfolioRealizedMetrics, RebalanceWeightRecord, SleeveInput,
};
pub use pure_signal::{
    compute_cost_stress_report, cross_trial_sr_variance, CostStressReport, CostStressRungSummary,
    PureSignalEvaluator, UnitCostInput,
};
pub use risk_target::{RiskSimulationOutput, RiskTargetConfig, RiskTargetSimulator};
