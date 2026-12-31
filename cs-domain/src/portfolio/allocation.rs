//! Stage 3 domain contracts: strategy screening, dependence matrices, and capital allocation.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::common::CalendarSeriesMode;
use super::pure_signal::ReturnBasisKind;
use super::risk_target::{EquityCurvePoint, SizedTradeRecord, SizingDecision};

/// Institutional capital allocation policy across qualified strategies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "policy", rename_all = "snake_case")]
pub enum AllocationPolicy {
    EqualWeight,
    InverseVolatility,
    EqualRiskContribution,
    ShrinkageMeanVariance { risk_aversion: f64 },
    CvarConstrained { alpha: f64, max_cvar: f64 },
}

pub const DEFAULT_MV_RISK_AVERSION: f64 = 2.0;
pub const DEFAULT_CVAR_ALPHA: f64 = 0.95;
pub const DEFAULT_CVAR_MAX_LOSS: f64 = 0.05;

impl AllocationPolicy {
    pub fn shrinkage_mean_variance_default() -> Self {
        Self::ShrinkageMeanVariance {
            risk_aversion: DEFAULT_MV_RISK_AVERSION,
        }
    }

    pub fn cvar_constrained_default() -> Self {
        Self::CvarConstrained {
            alpha: DEFAULT_CVAR_ALPHA,
            max_cvar: DEFAULT_CVAR_MAX_LOSS,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match *self {
            Self::EqualWeight | Self::InverseVolatility | Self::EqualRiskContribution => Ok(()),
            Self::ShrinkageMeanVariance { risk_aversion } => {
                if !risk_aversion.is_finite() || risk_aversion <= 0.0 {
                    return Err(format!(
                        "risk_aversion must be finite and > 0, got {risk_aversion}"
                    ));
                }
                Ok(())
            }
            Self::CvarConstrained { alpha, max_cvar } => {
                if !alpha.is_finite() || !(0.5..1.0).contains(&alpha) {
                    return Err(format!(
                        "CVaR alpha must be finite in [0.5, 1), got {alpha}"
                    ));
                }
                if !max_cvar.is_finite() || max_cvar <= 0.0 {
                    return Err(format!("max_cvar must be finite and > 0, got {max_cvar}"));
                }
                Ok(())
            }
        }
    }
}

/// Rebalance cadence for portfolio weight estimation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RebalanceCadence {
    Monthly,
    Quarterly,
    StaticDiagnostic,
}

/// Identifier pairing a signal and payoff vehicle as one allocatable strategy.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct StrategySpec {
    pub strategy_id: String,
    pub signal_name: String,
    pub vehicle_id: String,
}

impl StrategySpec {
    pub fn new(
        strategy_id: impl Into<String>,
        signal_name: impl Into<String>,
        vehicle_id: impl Into<String>,
    ) -> Result<Self, String> {
        let strategy_id = strategy_id.into();
        let signal_name = signal_name.into();
        let vehicle_id = vehicle_id.into();
        if strategy_id.trim().is_empty() {
            return Err("strategy_id must be non-empty".to_string());
        }
        if signal_name.trim().is_empty() {
            return Err("signal_name must be non-empty".to_string());
        }
        if vehicle_id.trim().is_empty() {
            return Err("vehicle_id must be non-empty".to_string());
        }
        Ok(Self {
            strategy_id,
            signal_name,
            vehicle_id,
        })
    }
}

/// Configurable Stage-1 qualification gates determining strategy eligibility for allocation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrategyScreeningConfig {
    pub min_clean_trades: usize,
    pub min_active_dates: usize,
    pub require_positive_net_mean: bool,
    pub require_positive_pure_print_mean: bool,
    pub min_psr: Option<f64>,
    pub min_dsr: Option<f64>,
    pub diagnostic_pass_all: bool,
}

impl Default for StrategyScreeningConfig {
    fn default() -> Self {
        Self {
            min_clean_trades: 30,
            min_active_dates: 10,
            require_positive_net_mean: true,
            require_positive_pure_print_mean: false,
            min_psr: None,
            min_dsr: None,
            diagnostic_pass_all: false,
        }
    }
}

impl StrategyScreeningConfig {
    pub fn validate(&self) -> Result<(), String> {
        if self.min_clean_trades == 0 {
            return Err("min_clean_trades must be >= 1".to_string());
        }
        if self.min_active_dates == 0 {
            return Err("min_active_dates must be >= 1".to_string());
        }
        if let Some(p) = self.min_psr {
            if !p.is_finite() || !(0.0..=1.0).contains(&p) {
                return Err(format!("min_psr must be finite in [0, 1], got {p}"));
            }
        }
        if let Some(d) = self.min_dsr {
            if !d.is_finite() || !(0.0..=1.0).contains(&d) {
                return Err(format!("min_dsr must be finite in [0, 1], got {d}"));
            }
        }
        Ok(())
    }
}

/// Per-strategy qualification outcome with explicit pass/fail reasons and warning tags.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrategyScreeningOutcome {
    pub strategy: StrategySpec,
    pub qualified: bool,
    pub reasons: Vec<String>,
    pub warnings: Vec<String>,
    pub n_clean: usize,
    pub n_active_dates: usize,
    pub net_mean_return: Option<f64>,
    pub pure_print_mean_return: Option<f64>,
    pub psr_vs_zero: Option<f64>,
    pub dsr: Option<f64>,
}

/// Shrinkage covariance, full-sample correlation, and downside tail correlation across strategies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DependenceMatrix {
    pub strategy_ids: Vec<String>,
    pub n_observations: usize,
    pub shrinkage_intensity: f64,
    pub sample_covariance: Vec<Vec<f64>>,
    pub shrunk_covariance: Vec<Vec<f64>>,
    pub correlation: Vec<Vec<f64>>,
    pub downside_correlation: Vec<Vec<Option<f64>>>,
}

/// Allocated weight and ex-ante risk share for one strategy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrategyWeight {
    pub strategy_id: String,
    pub weight: f64,
    pub allocated_equity: Decimal,
    pub standalone_ann_vol: Option<f64>,
    pub risk_contribution_pct: Option<f64>,
}

/// Realized P&L and execution attribution for one strategy in the unified ledger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrategyAttribution {
    pub strategy_id: String,
    pub realized_pnl: Decimal,
    pub contribution_to_return_pct: f64,
    pub trades_executed: usize,
    pub trades_skipped_min_lot: usize,
    pub trades_skipped_bpr: usize,
    /// Sized trades whose exit could not be settled.
    #[serde(default)]
    pub trades_unresolved_exit: usize,
}

/// Complete Stage 3 multi-strategy capital allocation and ledger report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortfolioAllocationReport {
    pub policy: AllocationPolicy,
    pub rebalance_cadence: RebalanceCadence,
    pub return_basis: ReturnBasisKind,
    pub is_in_sample_only: bool,
    pub warnings: Vec<String>,
    pub initial_equity: Decimal,
    pub final_equity: Decimal,
    pub target_ann_vol: f64,
    pub diversification_ratio: Option<f64>,
    pub cash_weight: f64,
    pub start_date: Option<NaiveDate>,
    pub end_date: Option<NaiveDate>,
    pub series_mode: CalendarSeriesMode,
    pub screening_outcomes: Vec<StrategyScreeningOutcome>,
    pub dependence_matrix: Option<DependenceMatrix>,
    pub weights: Vec<StrategyWeight>,
    pub attributions: Vec<StrategyAttribution>,
    pub equity_curve: Vec<EquityCurvePoint>,
}

/// Estimated portfolio weights recorded at one rebalance boundary.
#[derive(Debug, Clone, PartialEq)]
pub struct RebalanceWeightRecord {
    pub rebalance_date: NaiveDate,
    pub window_end_exclusive: Option<NaiveDate>,
    pub n_observations: usize,
    pub weights: Vec<StrategyWeight>,
    pub portfolio_ann_vol: Option<f64>,
    pub diversification_ratio: Option<f64>,
    pub cash_weight: f64,
}

/// Realized daily equity curve metrics for the unified multi-strategy portfolio ledger.
#[derive(Debug, Clone, PartialEq)]
pub struct PortfolioRealizedMetrics {
    pub total_return_pct: f64,
    pub cagr: Option<f64>,
    pub ann_vol: Option<f64>,
    pub ann_sharpe: Option<f64>,
    pub sortino: Option<f64>,
    pub calmar: Option<f64>,
    pub max_drawdown_pct: f64,
    pub worst_day_pct: Option<f64>,
    pub mean_bpr_util_pct: f64,
    pub peak_bpr_util_pct: f64,
}

/// Full Stage 3 output pairing the domain report with rebalance history, realized metrics, and trade records.
#[derive(Debug, Clone, PartialEq)]
pub struct PortfolioAllocationResult {
    pub report: PortfolioAllocationReport,
    pub rebalance_history: Vec<RebalanceWeightRecord>,
    pub sized_trades: Vec<SizedTradeRecord>,
    pub decisions: Vec<SizingDecision>,
    pub realized_metrics: PortfolioRealizedMetrics,
}

#[cfg(test)]
mod tests {
    #[test]
    fn allocation_presets_pin_their_values_and_validate() {
        use super::AllocationPolicy as A;
        let mv = A::shrinkage_mean_variance_default();
        let cvar = A::cvar_constrained_default();
        assert_eq!(mv, A::ShrinkageMeanVariance { risk_aversion: 2.0 });
        assert_eq!(
            cvar,
            A::CvarConstrained {
                alpha: 0.95,
                max_cvar: 0.05
            }
        );
        mv.validate().expect("preset is valid");
        cvar.validate().expect("preset is valid");
    }

    use super::*;

    #[test]
    fn allocation_policy_and_strategy_validation() {
        assert!(AllocationPolicy::EqualWeight.validate().is_ok());
        assert!(AllocationPolicy::InverseVolatility.validate().is_ok());
        assert!(AllocationPolicy::EqualRiskContribution.validate().is_ok());
        assert!(
            AllocationPolicy::ShrinkageMeanVariance { risk_aversion: 2.0 }
                .validate()
                .is_ok()
        );
        assert!(
            AllocationPolicy::ShrinkageMeanVariance { risk_aversion: 0.0 }
                .validate()
                .is_err()
        );
        assert!(AllocationPolicy::CvarConstrained {
            alpha: 0.95,
            max_cvar: 0.05,
        }
        .validate()
        .is_ok());
        assert!(AllocationPolicy::CvarConstrained {
            alpha: 0.4,
            max_cvar: 0.05,
        }
        .validate()
        .is_err());
        assert!(AllocationPolicy::CvarConstrained {
            alpha: 0.95,
            max_cvar: 0.0,
        }
        .validate()
        .is_err());

        assert!(StrategySpec::new("s1", "sig", "veh").is_ok());
        assert!(StrategySpec::new("", "sig", "veh").is_err());
        assert!(StrategyScreeningConfig::default().validate().is_ok());
        assert!(StrategyScreeningConfig {
            min_psr: Some(1.2),
            ..Default::default()
        }
        .validate()
        .is_err());
    }
}
