//! Stage 1 domain contracts: pure signal evaluation on minimum-capital 1-contract unit economics.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};

use super::common::{CalendarSeriesMode, CostStressSpec, UnitHygieneFlag};

/// Return denominator basis for unit-level signal evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnBasisKind {
    MinCapital,
    UnderlyingNotional,
    ExpectedMove,
    MaxLoss,
}

/// Per-trade unit economics and return series derived for a single 1-contract lot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnitEconomics {
    pub trade_id: String,
    pub min_capital_floor: Option<Decimal>,
    pub notional_100x: f64,
    pub expected_move_100x: Option<f64>,
    pub min_capital_return: Option<f64>,
    pub notional_return: Option<f64>,
    pub expected_move_return: Option<f64>,
    pub max_loss_return: Option<f64>,
    pub hygiene_flags: Vec<UnitHygieneFlag>,
}

impl UnitEconomics {
    /// True when no hygiene exclusion flags are attached.
    pub fn is_clean(&self) -> bool {
        self.hygiene_flags.is_empty()
    }
}

/// Standard quantile grid for non-Gaussian return diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct QuantileSummary {
    pub p1: f64,
    pub p5: f64,
    pub p10: f64,
    pub p25: f64,
    pub p50: f64,
    pub p75: f64,
    pub p90: f64,
    pub p95: f64,
    pub p99: f64,
}

/// Complete empirical return distribution summary (preserving `r < -1.0` observations).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReturnDistribution {
    pub n: usize,
    pub win_n: usize,
    pub loss_n: usize,
    pub flat_n: usize,
    pub win_rate: f64,
    pub loss_rate: f64,
    pub mean: f64,
    pub median: f64,
    pub mean_win: Option<f64>,
    pub mean_loss: Option<f64>,
    pub median_win: Option<f64>,
    pub median_loss: Option<f64>,
    pub payoff_ratio: Option<f64>,
    pub trimmed_mean_5pct: f64,
    pub std: Option<f64>,
    pub mad: f64,
    pub downside_dev: Option<f64>,
    pub skewness: Option<f64>,
    pub excess_kurtosis: Option<f64>,
    pub quantiles: QuantileSummary,
    /// Loss magnitude at the 95% tail (positive number for left-tail losses).
    pub var_95: f64,
    /// Conditional mean loss magnitude beyond `var_95` (positive number for left-tail losses).
    pub cvar_95: f64,
    /// Loss magnitude at the 99% tail (positive number for left-tail losses).
    pub var_99: f64,
    /// Conditional mean loss magnitude beyond `var_99` (positive number for left-tail losses).
    pub cvar_99: f64,
    pub worst_trade: f64,
    pub best_trade: f64,
    pub gain_to_pain: Option<f64>,
    pub tail_ratio: Option<f64>,
    pub losses_beyond_min_capital_n: usize,
    pub per_trade_sharpe: Option<f64>,
    pub per_trade_sortino: Option<f64>,
    pub naive_t_stat: Option<f64>,
}

/// Empirical distribution of an underlying market mechanism metric relative to a threshold.
///
/// Mirrors `cs_investment_math::MechanismDistributionSummary` without coupling
/// `cs-domain` to `cs-analytics`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MechanismDistribution {
    pub n: usize,
    pub threshold: f64,
    pub above_n: usize,
    pub below_n: usize,
    pub equal_n: usize,
    pub pct_above: f64,
    pub pct_below: f64,
    pub mean: f64,
    pub median: f64,
    pub mean_above: Option<f64>,
    pub mean_below: Option<f64>,
    pub median_above: Option<f64>,
    pub median_below: Option<f64>,
    pub std: Option<f64>,
    pub mad: f64,
    pub skewness: Option<f64>,
    pub excess_kurtosis: Option<f64>,
    pub quantiles: QuantileSummary,
    pub min: f64,
    pub max: f64,
}

/// Overlapping-event and multiple-testing statistical inference summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InferenceSummary {
    pub entry_cluster_count: usize,
    pub exit_cluster_count: usize,
    pub entry_clustered_se: Option<f64>,
    pub exit_clustered_se: Option<f64>,
    pub date_clustered_t_stat: Option<f64>,
    pub effective_sample_size: usize,
    pub trial_count: usize,
    pub psr_vs_zero: Option<f64>,
    pub dsr: Option<f64>,
}

/// Hypothesis-first evaluation pairing a market mechanism distribution with conditional payoffs.
///
/// Mirrors `cs_investment_math::HypothesisEvaluationSummary` without coupling
/// `cs-domain` to `cs-analytics`.
/// When `expect_above == true`, the mechanism fires strictly above `threshold` (`v > threshold`);
/// when `expect_above == false`, it fires strictly below `threshold` (`v < threshold`).
/// Observations equal to `threshold` are classified as failed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HypothesisEvaluation {
    pub threshold: f64,
    pub expect_above: bool,
    pub mechanism_dist: MechanismDistribution,
    pub payoff_dist: ReturnDistribution,
    pub fired_n: usize,
    pub failed_n: usize,
    pub fired_rate: f64,
    pub payoff_when_fired: Option<ReturnDistribution>,
    pub payoff_when_failed: Option<ReturnDistribution>,
    pub inference: InferenceSummary,
}

/// One trading-day observation in an equal-unit calendar-time return series.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CalendarReturnPoint {
    pub date: NaiveDate,
    pub active_count: usize,
    pub active_ew_return: Option<f64>,
    pub slot_capacity_return: f64,
}

/// Calendar-time unit-book summary with explicit series provenance and HAC standard error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CalendarBookSummary {
    pub series_mode: CalendarSeriesMode,
    pub total_trading_days: usize,
    pub active_days: usize,
    pub activity_rate: f64,
    pub mean_concurrent: f64,
    pub peak_concurrent: usize,
    pub reference_concurrency: f64,
    pub active_day_ann_sharpe: Option<f64>,
    pub slot_capacity_ann_sharpe: Option<f64>,
    pub newey_west_se: Option<f64>,
    pub newey_west_t_stat: Option<f64>,
    pub newey_west_max_lag: usize,
    pub series: Vec<CalendarReturnPoint>,
}

/// Unit return summary under one parametric cost-stress specification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CostStressOutcome {
    pub spec: CostStressSpec,
    pub n_clean: usize,
    pub mean_min_capital_return: Option<f64>,
    pub median_min_capital_return: Option<f64>,
    pub per_trade_sharpe: Option<f64>,
    pub win_rate: Option<f64>,
}

/// Counts of hygiene exclusions applied to a candidate unit-trade stream.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HygieneAudit {
    pub total_trades: usize,
    pub clean_trades: usize,
    pub excluded_trades: usize,
    pub pure_print_clean_trades: usize,
    pub missing_min_capital_n: usize,
    pub below_min_capital_floor_n: usize,
    pub static_arb_violation_n: usize,
    pub zero_dte_exit_n: usize,
    pub invalid_spot_or_timing_n: usize,
    pub non_finite_pnl_n: usize,
}

fn default_breakeven_reference_commission() -> Decimal {
    dec!(0.65)
}

/// Configuration for Stage 1 pure signal evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PureSignalConfig {
    pub min_capital_floor: Decimal,
    pub include_hedge_pnl: bool,
    pub trial_count: usize,
    pub sr_variance_across_trials: Option<f64>,
    pub newey_west_max_lag: usize,
    /// Reference dollars-per-leg-side commission used for `breakeven_half_spread_pct`
    /// when `cost_ladder` does not contain a zero-spread positive-commission rung.
    #[serde(default = "default_breakeven_reference_commission")]
    pub breakeven_reference_commission: Decimal,
    pub cost_ladder: Vec<CostStressSpec>,
}

/// `f64` twin of `PureSignalConfig::default().min_capital_floor`, for front ends that take floats.
pub const DEFAULT_MIN_CAPITAL_FLOOR_F64: f64 = 50.0;

impl Default for PureSignalConfig {
    fn default() -> Self {
        Self {
            min_capital_floor: dec!(50),
            include_hedge_pnl: true,
            trial_count: 1,
            sr_variance_across_trials: None,
            newey_west_max_lag: 5,
            breakeven_reference_commission: default_breakeven_reference_commission(),
            cost_ladder: CostStressSpec::default_ladder(),
        }
    }
}

impl PureSignalConfig {
    /// Validate Stage 1 evaluation configuration.
    pub fn validate(&self) -> Result<(), String> {
        if self.min_capital_floor <= Decimal::ZERO {
            return Err(format!(
                "min_capital_floor must be > 0, got {}",
                self.min_capital_floor
            ));
        }
        if self.trial_count == 0 {
            return Err("trial_count must be >= 1".to_string());
        }
        if self.breakeven_reference_commission < Decimal::ZERO {
            return Err(format!(
                "breakeven_reference_commission must be >= 0, got {}",
                self.breakeven_reference_commission
            ));
        }
        if let Some(var) = self.sr_variance_across_trials {
            if !var.is_finite() || var < 0.0 {
                return Err(format!(
                    "sr_variance_across_trials must be finite and >= 0, got {var}"
                ));
            }
        }
        if self.cost_ladder.is_empty() {
            return Err("cost_ladder must be non-empty".to_string());
        }
        for spec in &self.cost_ladder {
            CostStressSpec::new(
                spec.label.clone(),
                spec.commission_per_leg_side,
                spec.half_spread_pct,
            )?;
        }
        Ok(())
    }
}

/// Complete Stage 1 pure signal evaluation report for one `(signal, vehicle)` stream.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PureSignalReport {
    pub signal_name: String,
    pub vehicle_id: String,
    pub min_capital_floor_threshold: Decimal,
    pub hygiene_audit: HygieneAudit,
    pub min_capital_dist: Option<ReturnDistribution>,
    pub notional_dist: Option<ReturnDistribution>,
    pub expected_move_dist: Option<ReturnDistribution>,
    pub max_loss_dist: Option<ReturnDistribution>,
    pub pure_print_min_capital_dist: Option<ReturnDistribution>,
    pub inference: InferenceSummary,
    pub calendar_book: Option<CalendarBookSummary>,
    pub cost_stress_outcomes: Vec<CostStressOutcome>,
    pub breakeven_half_spread_pct: Option<f64>,
    pub breakeven_dollars_per_leg_side: Option<f64>,
    pub unit_economics: Vec<UnitEconomics>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_capital_floor_default_matches_its_f64_twin() {
        assert_eq!(
            Decimal::try_from(DEFAULT_MIN_CAPITAL_FLOOR_F64).unwrap(),
            PureSignalConfig::default().min_capital_floor
        );
    }

    #[test]
    fn pure_signal_config_validation() {
        let cfg = PureSignalConfig::default();
        assert!(cfg.validate().is_ok());

        let mut bad = cfg.clone();
        bad.min_capital_floor = dec!(0);
        assert!(bad.validate().is_err());

        let mut bad = cfg.clone();
        bad.trial_count = 0;
        assert!(bad.validate().is_err());

        let mut bad = cfg.clone();
        bad.sr_variance_across_trials = Some(-0.1);
        assert!(bad.validate().is_err());

        let mut bad = cfg;
        bad.cost_ladder.clear();
        assert!(bad.validate().is_err());
    }
}
