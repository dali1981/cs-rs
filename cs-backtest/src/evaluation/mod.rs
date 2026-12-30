//! Offline research diagnostics over completed unit trades.

mod cost_stress;
mod signal;

pub use cost_stress::{
    compute_cost_stress_report, CostStressReport, CostStressRungSummary, UnitCostInput,
};
pub use signal::{cross_trial_sr_variance, SignalEvaluator};
