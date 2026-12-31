//! Stage 2 domain contracts: causal target-risk sizing, discrete 100-share lots, and response sweeps.

use chrono::{DateTime, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::common::CalendarSeriesMode;
use super::pure_signal::ReturnBasisKind;

/// Ex-ante unit risk estimator used to size 1-contract lots without look-ahead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnitRiskMeasure {
    BsStressLoss,
    MaxLossOrMargin,
    CausalRollingVol {
        window_trades: Option<usize>,
        min_closed_trades: usize,
    },
}

pub const DEFAULT_ROLLING_VOL_WINDOW: usize = 20;
pub const DEFAULT_ROLLING_VOL_MIN_CLOSED_TRADES: usize = 20;
pub const DEFAULT_ASSUMED_PAIRWISE_CORR: f64 = 0.35;
pub const DEFAULT_MAX_BPR_UTILIZATION: f64 = 0.80;
pub const DEFAULT_MAX_SINGLE_TRADE_BPR_PCT: f64 = 0.20;
pub const DEFAULT_STRESS_TO_SIGMA_DIVISOR: f64 = 2.5;
/// Fixed-fractional: open risk allowed, as a multiple of the per-trade risk.
pub const DEFAULT_OPEN_RISK_MULTIPLIER: f64 = 4.0;
/// BPR-capped: single-trade cap as a share of the utilization cap, and its floor.
pub const DEFAULT_BPR_SINGLE_TRADE_RATIO: f64 = 0.5;
pub const DEFAULT_BPR_SINGLE_TRADE_MIN_PCT: f64 = 0.01;

impl UnitRiskMeasure {
    pub fn causal_rolling_vol_default() -> Self {
        Self::CausalRollingVol {
            window_trades: Some(DEFAULT_ROLLING_VOL_WINDOW),
            min_closed_trades: DEFAULT_ROLLING_VOL_MIN_CLOSED_TRADES,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::BsStressLoss | Self::MaxLossOrMargin => Ok(()),
            Self::CausalRollingVol {
                window_trades,
                min_closed_trades,
            } => {
                if *min_closed_trades < 2 {
                    return Err(format!(
                        "min_closed_trades must be >= 2, got {min_closed_trades}"
                    ));
                }
                if let Some(w) = window_trades {
                    if *w < *min_closed_trades {
                        return Err(format!(
                            "window_trades ({w}) must be >= min_closed_trades ({min_closed_trades})"
                        ));
                    }
                }
                Ok(())
            }
        }
    }
}

/// Pluggable causal position-sizing policy operating on finite equity and discrete lots.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "policy", rename_all = "snake_case")]
pub enum RiskTargetPolicy {
    TargetAnnualizedVol {
        target_ann_vol: f64,
        assumed_pairwise_corr: f64,
        max_bpr_utilization: f64,
        max_single_trade_bpr_pct: f64,
        stress_to_sigma_divisor: f64,
        max_contracts_per_trade: Option<u32>,
    },
    FixedFractionalRisk {
        risk_pct_per_trade: f64,
        max_open_risk_pct: f64,
        max_bpr_utilization: f64,
        max_single_trade_bpr_pct: f64,
        max_contracts_per_trade: Option<u32>,
    },
    BprCapped {
        max_bpr_utilization: f64,
        max_single_trade_bpr_pct: f64,
        max_contracts_per_trade: Option<u32>,
    },
}

impl RiskTargetPolicy {
    pub fn preset_target_vol(target_ann_vol: f64) -> Self {
        Self::TargetAnnualizedVol {
            target_ann_vol,
            assumed_pairwise_corr: DEFAULT_ASSUMED_PAIRWISE_CORR,
            max_bpr_utilization: DEFAULT_MAX_BPR_UTILIZATION,
            max_single_trade_bpr_pct: DEFAULT_MAX_SINGLE_TRADE_BPR_PCT,
            stress_to_sigma_divisor: DEFAULT_STRESS_TO_SIGMA_DIVISOR,
            max_contracts_per_trade: None,
        }
    }

    pub fn preset_fixed_fractional(risk_pct_per_trade: f64) -> Self {
        Self::FixedFractionalRisk {
            risk_pct_per_trade,
            max_open_risk_pct: (risk_pct_per_trade * DEFAULT_OPEN_RISK_MULTIPLIER).min(1.0),
            max_bpr_utilization: DEFAULT_MAX_BPR_UTILIZATION,
            max_single_trade_bpr_pct: DEFAULT_MAX_SINGLE_TRADE_BPR_PCT,
            max_contracts_per_trade: None,
        }
    }

    pub fn preset_bpr_capped(max_bpr_utilization: f64) -> Self {
        // max/min rather than clamp: clamp panics on NaN, which validate() must get to reject.
        let max_single_trade_bpr_pct = (max_bpr_utilization * DEFAULT_BPR_SINGLE_TRADE_RATIO)
            .max(DEFAULT_BPR_SINGLE_TRADE_MIN_PCT.min(max_bpr_utilization))
            .min(max_bpr_utilization);
        Self::BprCapped {
            max_bpr_utilization,
            max_single_trade_bpr_pct,
            max_contracts_per_trade: None,
        }
    }

    /// Validate policy bounds and finiteness (no silent clamping).
    pub fn validate(&self) -> Result<(), String> {
        let validate_bpr = |max_bpr_util: f64,
                            max_single_bpr: f64,
                            max_contracts: Option<u32>|
         -> Result<(), String> {
            if max_contracts == Some(0) {
                return Err("max_contracts_per_trade must be >= 1 when specified".to_string());
            }
            if !max_bpr_util.is_finite() || !(0.0 < max_bpr_util && max_bpr_util <= 1.0) {
                return Err(format!(
                    "max_bpr_utilization must be finite in (0, 1], got {max_bpr_util}"
                ));
            }
            if !max_single_bpr.is_finite() || !(0.0 < max_single_bpr && max_single_bpr <= 1.0) {
                return Err(format!(
                    "max_single_trade_bpr_pct must be finite in (0, 1], got {max_single_bpr}"
                ));
            }
            if max_single_bpr > max_bpr_util {
                return Err(format!(
                    "max_single_trade_bpr_pct ({max_single_bpr}) cannot exceed max_bpr_utilization ({max_bpr_util})"
                ));
            }
            Ok(())
        };

        match *self {
            Self::TargetAnnualizedVol {
                target_ann_vol,
                assumed_pairwise_corr,
                max_bpr_utilization,
                max_single_trade_bpr_pct,
                stress_to_sigma_divisor,
                max_contracts_per_trade,
            } => {
                if !target_ann_vol.is_finite() || target_ann_vol <= 0.0 {
                    return Err(format!(
                        "target_ann_vol must be finite and > 0, got {target_ann_vol}"
                    ));
                }
                if !assumed_pairwise_corr.is_finite()
                    || !(0.0..=1.0).contains(&assumed_pairwise_corr)
                {
                    return Err(format!(
                        "assumed_pairwise_corr must be finite in [0, 1], got {assumed_pairwise_corr}"
                    ));
                }
                if !stress_to_sigma_divisor.is_finite() || stress_to_sigma_divisor <= 0.0 {
                    return Err(format!(
                        "stress_to_sigma_divisor must be finite and > 0, got {stress_to_sigma_divisor}"
                    ));
                }
                validate_bpr(
                    max_bpr_utilization,
                    max_single_trade_bpr_pct,
                    max_contracts_per_trade,
                )
            }
            Self::FixedFractionalRisk {
                risk_pct_per_trade,
                max_open_risk_pct,
                max_bpr_utilization,
                max_single_trade_bpr_pct,
                max_contracts_per_trade,
            } => {
                if !risk_pct_per_trade.is_finite()
                    || !(0.0 < risk_pct_per_trade && risk_pct_per_trade <= 1.0)
                {
                    return Err(format!(
                        "risk_pct_per_trade must be finite in (0, 1], got {risk_pct_per_trade}"
                    ));
                }
                if !max_open_risk_pct.is_finite()
                    || !(0.0 < max_open_risk_pct && max_open_risk_pct <= 1.0)
                {
                    return Err(format!(
                        "max_open_risk_pct must be finite in (0, 1], got {max_open_risk_pct}"
                    ));
                }
                if risk_pct_per_trade > max_open_risk_pct {
                    return Err(format!(
                        "risk_pct_per_trade ({risk_pct_per_trade}) cannot exceed max_open_risk_pct ({max_open_risk_pct})"
                    ));
                }
                validate_bpr(
                    max_bpr_utilization,
                    max_single_trade_bpr_pct,
                    max_contracts_per_trade,
                )
            }
            Self::BprCapped {
                max_bpr_utilization,
                max_single_trade_bpr_pct,
                max_contracts_per_trade,
            } => validate_bpr(
                max_bpr_utilization,
                max_single_trade_bpr_pct,
                max_contracts_per_trade,
            ),
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::TargetAnnualizedVol { .. } => "target_annualized_vol",
            Self::FixedFractionalRisk { .. } => "fixed_fractional_risk",
            Self::BprCapped { .. } => "bpr_capped",
        }
    }
}

/// Ordering rule for trades sharing an identical entry timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryOrdering {
    EqualSharePreAllocate,
    Alphabetical,
    EntryScoreDesc,
}

/// Explicit reason why a signal resulted in `0` integer contracts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    MinLotExceedsRiskBudget,
    InsufficientBpr,
    HygieneExcluded,
    MissingRiskEstimate,
    MaxContractsZero,
    ZeroAllocationWeight,
}

/// Provenance tag identifying how `unit_risk_estimate` was obtained at entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskEstimateSource {
    BsStressLoss,
    MaxLoss,
    RegTMargin,
    CausalRollingVol,
    WarmupStress,
}

/// Audit record for one discrete sizing decision at entry time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SizingDecision {
    pub trade_id: String,
    pub entry_time: DateTime<Utc>,
    pub equity_at_entry: Decimal,
    pub unit_min_capital: Option<Decimal>,
    pub unit_risk_estimate: Option<f64>,
    pub risk_estimate_source: Option<RiskEstimateSource>,
    pub continuous_contracts: Option<f64>,
    pub risk_limited_contracts: u32,
    pub bpr_limited_contracts: u32,
    pub final_contracts: u32,
    pub skip_reason: Option<SkipReason>,
}

/// A sized (`q > 0`) position whose lifecycle failed after entry. Its capital stays reserved
/// until the scheduled exit and no P&L is booked, so it is never a `SizedTradeRecord`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnresolvedExitRecord {
    pub strategy_id: String,
    pub trade_id: String,
    pub symbol: String,
    pub vehicle_id: String,
    pub entry_time: DateTime<Utc>,
    pub scheduled_exit_time: DateTime<Utc>,
    pub decision: SizingDecision,
    /// Dollars.
    pub capital_committed: Decimal,
    pub reason: String,
    pub details: Option<String>,
    pub phase: String,
}

/// Realized trade record scaled to integer contracts `decision.final_contracts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SizedTradeRecord {
    pub trade_id: String,
    pub symbol: String,
    pub vehicle_id: String,
    pub entry_time: DateTime<Utc>,
    pub exit_time: DateTime<Utc>,
    pub decision: SizingDecision,
    pub scaled_gross_pnl: Decimal,
    pub scaled_trading_costs: Decimal,
    pub scaled_net_pnl: Decimal,
    pub capital_committed: Decimal,
}

/// Daily equity, drawdown, and buying-power utilization point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EquityCurvePoint {
    pub date: NaiveDate,
    pub equity: Decimal,
    pub daily_return: Option<f64>,
    pub drawdown_pct: f64,
    pub open_positions: usize,
    pub bpr_used: Decimal,
    pub bpr_utilization_pct: f64,
}

/// Dominant constraint regime observed across a `(target_risk, initial_equity)` simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BindingRegime {
    MinLotQuantized,
    LinearRiskTargeted,
    BprSaturated,
    OverKellyDrag,
}

/// Metrics emitted at one `(target_risk, initial_equity)` coordinate of a response sweep.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiskResponsePoint {
    pub target_risk: f64,
    pub initial_equity: Decimal,
    pub final_equity: Decimal,
    pub realized_ann_vol: Option<f64>,
    pub vol_tracking_ratio: Option<f64>,
    pub cagr: Option<f64>,
    pub total_return_pct: f64,
    pub ann_sharpe: Option<f64>,
    pub sortino: Option<f64>,
    pub calmar: Option<f64>,
    pub max_drawdown_pct: f64,
    pub worst_day_pct: Option<f64>,
    pub trades_evaluated: usize,
    pub trades_executed: usize,
    pub skip_rate_min_lot_pct: f64,
    pub skip_rate_bpr_pct: f64,
    pub mean_contracts: f64,
    pub mean_bpr_util_pct: f64,
    pub peak_bpr_util_pct: f64,
    pub binding_regime: BindingRegime,
    pub series_mode: CalendarSeriesMode,
    /// Sized trades whose exit could not be settled.
    #[serde(default)]
    pub trades_unresolved_exit: usize,
}

/// Full 2D target-risk vs. equity response surface and minimum viable equity threshold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RiskResponseCurve {
    pub signal_name: String,
    pub vehicle_id: String,
    pub policy_label: String,
    pub reference_return_basis: ReturnBasisKind,
    pub unit_risk_measure: UnitRiskMeasure,
    pub entry_ordering: EntryOrdering,
    pub points: Vec<RiskResponsePoint>,
    /// Minimum tested equity at which `< 10%` of clean signals are skipped due to min-lot floor.
    pub min_viable_equity_90pct: Vec<(f64, Option<Decimal>)>,
}

#[cfg(test)]
mod tests {
    #[test]
    fn research_presets_pin_their_values_and_validate() {
        use super::{RiskTargetPolicy as P, UnitRiskMeasure as U};
        assert_eq!(
            U::causal_rolling_vol_default(),
            U::CausalRollingVol {
                window_trades: Some(20),
                min_closed_trades: 20
            }
        );
        let vol = P::preset_target_vol(0.15);
        assert_eq!(
            vol,
            P::TargetAnnualizedVol {
                target_ann_vol: 0.15,
                assumed_pairwise_corr: 0.35,
                max_bpr_utilization: 0.80,
                max_single_trade_bpr_pct: 0.20,
                stress_to_sigma_divisor: 2.5,
                max_contracts_per_trade: None,
            }
        );
        // Open risk is 4x the per-trade risk, capped at all of equity.
        for (risk, open) in [(0.05, 0.2), (0.5, 1.0)] {
            assert_eq!(
                P::preset_fixed_fractional(risk),
                P::FixedFractionalRisk {
                    risk_pct_per_trade: risk,
                    max_open_risk_pct: open,
                    max_bpr_utilization: 0.80,
                    max_single_trade_bpr_pct: 0.20,
                    max_contracts_per_trade: None,
                }
            );
        }
        // Half the utilization cap, floored at 1% but never above the cap itself.
        for (cap, single) in [(0.5, 0.25), (0.015, 0.01), (0.005, 0.005)] {
            assert_eq!(
                P::preset_bpr_capped(cap),
                P::BprCapped {
                    max_bpr_utilization: cap,
                    max_single_trade_bpr_pct: single,
                    max_contracts_per_trade: None,
                }
            );
        }
        for policy in [
            vol,
            P::preset_fixed_fractional(0.05),
            P::preset_bpr_capped(0.5),
        ] {
            policy.validate().expect("preset is a valid policy");
        }
        U::causal_rolling_vol_default()
            .validate()
            .expect("preset is a valid measure");
    }

    use super::*;

    #[test]
    fn risk_target_policy_validation() {
        let vol = RiskTargetPolicy::TargetAnnualizedVol {
            target_ann_vol: 0.15,
            assumed_pairwise_corr: 0.35,
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct: 0.20,
            stress_to_sigma_divisor: 2.5,
            max_contracts_per_trade: Some(100),
        };
        assert!(vol.validate().is_ok());

        let bad_vol = RiskTargetPolicy::TargetAnnualizedVol {
            target_ann_vol: 0.0,
            assumed_pairwise_corr: 0.35,
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct: 0.20,
            stress_to_sigma_divisor: 2.5,
            max_contracts_per_trade: None,
        };
        assert!(bad_vol.validate().is_err());

        let bad_single = RiskTargetPolicy::BprCapped {
            max_bpr_utilization: 0.50,
            max_single_trade_bpr_pct: 0.60,
            max_contracts_per_trade: None,
        };
        assert!(bad_single.validate().is_err());

        let bad_zero_cap = RiskTargetPolicy::BprCapped {
            max_bpr_utilization: 0.50,
            max_single_trade_bpr_pct: 0.20,
            max_contracts_per_trade: Some(0),
        };
        assert!(bad_zero_cap.validate().is_err());

        let bad_frac = RiskTargetPolicy::FixedFractionalRisk {
            risk_pct_per_trade: 0.05,
            max_open_risk_pct: 0.04,
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct: 0.20,
            max_contracts_per_trade: None,
        };
        assert!(bad_frac.validate().is_err());
    }

    #[test]
    fn unit_risk_measure_validation() {
        assert!(UnitRiskMeasure::BsStressLoss.validate().is_ok());
        assert!(UnitRiskMeasure::CausalRollingVol {
            window_trades: Some(20),
            min_closed_trades: 20,
        }
        .validate()
        .is_ok());
        assert!(UnitRiskMeasure::CausalRollingVol {
            window_trades: Some(10),
            min_closed_trades: 20,
        }
        .validate()
        .is_err());
        assert!(UnitRiskMeasure::CausalRollingVol {
            window_trades: None,
            min_closed_trades: 1,
        }
        .validate()
        .is_err());
    }
}
