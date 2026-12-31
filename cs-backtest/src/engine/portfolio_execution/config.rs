//! Inputs and output of a chronological portfolio run.

use std::collections::BTreeSet;

use cs_domain::portfolio::{
    CalendarSeriesMode, CostStressSpec, EntryOrdering, EquityCurvePoint, PortfolioRealizedMetrics,
    RebalanceWeightRecord, RiskResponsePoint, RiskTargetPolicy, SizedTradeRecord, SizingDecision,
    StrategyAttribution, UnitRiskMeasure, UnresolvedExitRecord,
};
use cs_domain::{HedgeCapitalBasis, StructuredTradeResult};
use cs_position::sizing::validate_policy_and_risk_measure;
use cs_strategy::{ComposedStrategy, SignalSpec, VehicleSpec};
use rust_decimal::Decimal;

use crate::backtest_use_case::TradeGenerationError;
use crate::portfolio::error::PortfolioError;
use crate::portfolio::state::PortfolioConfig;
use crate::portfolio::RiskTargetConfig;

/// One strategy's signal and vehicles inside a portfolio run.
#[derive(Clone)]
pub struct PortfolioStrategyStream {
    pub strategy_id: String,
    pub signal: SignalSpec,
    pub vehicles: Vec<VehicleSpec>,
    pub(super) entry_metrics_strategy: Option<ComposedStrategy>,
}

impl PortfolioStrategyStream {
    pub fn from_signal(
        strategy_id: impl Into<String>,
        signal: SignalSpec,
        vehicles: Vec<VehicleSpec>,
    ) -> Self {
        Self {
            strategy_id: strategy_id.into(),
            signal,
            vehicles,
            entry_metrics_strategy: None,
        }
    }

    /// A composed strategy keeps its entry-metric checks.
    pub fn from_composed(strategy_id: impl Into<String>, strategy: &ComposedStrategy) -> Self {
        Self {
            strategy_id: strategy_id.into(),
            signal: strategy.signal().clone(),
            vehicles: vec![strategy.vehicle().clone()],
            entry_metrics_strategy: Some(strategy.clone()),
        }
    }
}

/// How the capital pool is split between the streams.
#[derive(Debug, Clone, PartialEq)]
pub enum PortfolioAllocationMode {
    SingleStrategy {
        policy: RiskTargetPolicy,
    },
    WeightedAllocation {
        rebalance_history: Vec<RebalanceWeightRecord>,
        target_ann_vol: f64,
        max_bpr_utilization: f64,
        max_single_trade_bpr_pct: f64,
        stress_to_sigma_divisor: f64,
        assumed_pairwise_corr: f64,
        max_contracts_per_trade: Option<u32>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct PortfolioExecutionConfig {
    /// Dollars.
    pub initial_equity: Decimal,
    pub mode: PortfolioAllocationMode,
    pub unit_risk_measure: UnitRiskMeasure,
    pub entry_ordering: EntryOrdering,
    /// Dollars per contract.
    pub min_capital_floor: Decimal,
    pub include_hedge_pnl: bool,
    pub risk_free_rate: f64,
    pub cost_stress: Option<CostStressSpec>,
    pub hedge_capital_basis: HedgeCapitalBasis,
    pub hedge_margin_rate: f64,
}

impl PortfolioExecutionConfig {
    pub fn from_risk_target(initial_equity: Decimal, config: &RiskTargetConfig) -> Self {
        Self {
            initial_equity,
            mode: PortfolioAllocationMode::SingleStrategy {
                policy: config.policy.clone(),
            },
            unit_risk_measure: config.unit_risk_measure,
            entry_ordering: config.entry_ordering,
            min_capital_floor: config.min_capital_floor,
            include_hedge_pnl: config.include_hedge_pnl,
            risk_free_rate: config.risk_free_rate,
            cost_stress: config.cost_stress.clone(),
            hedge_capital_basis: config.hedge_capital_basis,
            hedge_margin_rate: config.hedge_margin_rate,
        }
    }

    /// Reject anything the run could not honour, before any data is read.
    pub fn validate(&self, strategies: &[PortfolioStrategyStream]) -> Result<(), PortfolioError> {
        let invalid = |msg: String| Err(PortfolioError::InvalidConfig(msg));
        let mut ids = BTreeSet::new();
        for stream in strategies {
            if stream.strategy_id.trim().is_empty() || !ids.insert(stream.strategy_id.as_str()) {
                return invalid(format!(
                    "strategy ids must be non-empty and unique, got '{}'",
                    stream.strategy_id
                ));
            }
            if stream.vehicles.is_empty() {
                return invalid(format!("strategy '{}' has no vehicles", stream.strategy_id));
            }
        }
        if ids.is_empty() {
            return invalid("at least one strategy stream is required".to_string());
        }
        if self.initial_equity <= Decimal::ZERO {
            return invalid(format!(
                "initial_equity must be > 0, got {}",
                self.initial_equity
            ));
        }
        if !self.hedge_margin_rate.is_finite() || self.hedge_margin_rate < 0.0 {
            return invalid(format!(
                "hedge_margin_rate must be finite and >= 0, got {}",
                self.hedge_margin_rate
            ));
        }
        self.portfolio_config().validate()?;
        if let Some(spec) = &self.cost_stress {
            CostStressSpec::new(
                spec.label.clone(),
                spec.commission_per_leg_side,
                spec.half_spread_pct,
            )
            .map_err(PortfolioError::InvalidConfig)?;
        }
        let policy = match &self.mode {
            PortfolioAllocationMode::SingleStrategy { policy } => {
                if strategies.len() != 1 {
                    return invalid(format!(
                        "SingleStrategy needs exactly one stream, got {}",
                        strategies.len()
                    ));
                }
                policy.clone()
            }
            PortfolioAllocationMode::WeightedAllocation {
                rebalance_history,
                target_ann_vol,
                max_bpr_utilization,
                max_single_trade_bpr_pct,
                stress_to_sigma_divisor,
                assumed_pairwise_corr,
                max_contracts_per_trade,
            } => {
                if !rebalance_history
                    .windows(2)
                    .all(|w| w[0].rebalance_date < w[1].rebalance_date)
                {
                    return invalid("rebalance_history dates must strictly increase".to_string());
                }
                for record in rebalance_history {
                    let mut weighted = BTreeSet::new();
                    for weight in &record.weights {
                        if !ids.contains(weight.strategy_id.as_str())
                            || !weighted.insert(weight.strategy_id.as_str())
                            || !weight.weight.is_finite()
                            || weight.weight < 0.0
                        {
                            return invalid(format!(
                                "rebalance weight {} for '{}' on {} must be the one finite non-negative weight of a known strategy",
                                weight.weight, weight.strategy_id, record.rebalance_date
                            ));
                        }
                    }
                }
                RiskTargetPolicy::TargetAnnualizedVol {
                    target_ann_vol: *target_ann_vol,
                    assumed_pairwise_corr: *assumed_pairwise_corr,
                    max_bpr_utilization: *max_bpr_utilization,
                    max_single_trade_bpr_pct: *max_single_trade_bpr_pct,
                    stress_to_sigma_divisor: *stress_to_sigma_divisor,
                    max_contracts_per_trade: *max_contracts_per_trade,
                }
            }
        };
        policy.validate().map_err(PortfolioError::InvalidConfig)?;
        validate_policy_and_risk_measure(&policy, self.unit_risk_measure)
            .map_err(PortfolioError::InvalidConfig)
    }

    pub(super) fn portfolio_config(&self) -> PortfolioConfig {
        PortfolioConfig {
            unit_risk_measure: self.unit_risk_measure,
            entry_ordering: self.entry_ordering,
            min_capital_floor: self.min_capital_floor,
            include_hedge_pnl: self.include_hedge_pnl,
            risk_free_rate: self.risk_free_rate,
        }
    }
}

/// Outcome of one chronological portfolio run.
///
/// `total_opportunities == dropped_events.len() + decisions.len()`, and every sized decision is
/// either in `sized_trades` or in `unresolved_exits`.
#[derive(Debug)]
pub struct PortfolioBacktestResult {
    pub initial_equity: Decimal,
    pub final_equity: Decimal,
    pub equity_curve: Vec<EquityCurvePoint>,
    pub sized_trades: Vec<SizedTradeRecord>,
    pub decisions: Vec<SizingDecision>,
    pub unresolved_exits: Vec<UnresolvedExitRecord>,
    pub attributions: Vec<StrategyAttribution>,
    pub realized_metrics: PortfolioRealizedMetrics,
    pub series_mode: CalendarSeriesMode,
    /// `Some` for `SingleStrategy` runs.
    pub summary: Option<RiskResponsePoint>,
    /// Weighted runs: the input records with live equity stamped at each rebalance.
    pub rebalance_history: Vec<RebalanceWeightRecord>,
    /// The 1-contract results of the sized trades that settled.
    pub executed_results: Vec<StructuredTradeResult>,
    /// Entry-phase failures, by vehicle id. None of these opened a position.
    pub dropped_events: Vec<(String, TradeGenerationError)>,
    pub total_opportunities: usize,
}

impl PortfolioBacktestResult {
    pub fn has_unresolved_exits(&self) -> bool {
        !self.unresolved_exits.is_empty()
    }
}
