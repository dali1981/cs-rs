//! Pure investment-process mathematics: return distributions and portfolio allocation.
//!
//! A leaf crate: it depends on no other workspace crate.

pub mod error;
pub mod portfolio_math;
pub mod return_distribution;

pub use error::InvestmentMathError;
pub use portfolio_math::{
    cvar_constrained_allocation, downside_correlation_matrix, equal_risk_contribution,
    equal_weight, inverse_volatility, ledoit_wolf_constant_corr, portfolio_empirical_cvar,
    risk_contributions, shrinkage_mean_variance, ShrinkageCovResult,
};
pub use return_distribution::{
    compute_date_clustered_inference, compute_inference_summary, compute_mechanism_distribution,
    compute_return_distribution, conservative_date_clustered_t_stat, date_clustered_se,
    date_clustered_t_stat, deflated_sharpe_ratio, downside_deviation, empirical_cvar,
    empirical_var, evaluate_hypothesis_mechanism, excess_kurtosis, gain_to_pain, mad, mean, median,
    newey_west_se, probabilistic_sharpe_ratio, quantile, sample_skewness, sample_std, tail_ratio,
    trimmed_mean, ConservativeClusterInference, DateClusteredInferenceSummary,
    HypothesisEvaluationSummary, MechanismDistributionSummary, QuantileSummary,
    ReturnDistributionSummary,
};
