//! Single-strategy target-risk simulation and equity sweeps.

use super::bisection::find_min_viable_equity;
use super::error::PortfolioError;
use super::metrics::{summarize_response_point, target_risk_scalar};
use super::pnl::{classify_series_mode, TradeCostOverride};
use super::schedule::SnapshotSchedule;
use super::state::{EntryBudgetPolicy, Portfolio, PortfolioConfig, PortfolioRunOutput};
use cs_domain::portfolio::{
    CalendarSeriesMode, CostStressSpec, EntryOrdering, EquityCurvePoint, ReturnBasisKind,
    RiskResponseCurve, RiskResponsePoint, RiskTargetPolicy, SizedTradeRecord, SizingDecision,
    TradeUnitSnapshot, UnitRiskMeasure,
};
use cs_domain::{HedgeCapitalBasis, TradingContext, TradingCostCalculator};
use cs_position::sizing::validate_policy_and_risk_measure;
use rust_decimal::Decimal;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const MIN_VIABLE_SKIP_LIMIT_PCT: f64 = 10.0;

const SINGLE_STRATEGY_ID: &str = "strategy";

/// Configuration for Stage 2 causal target-risk simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct RiskTargetConfig {
    pub policy: RiskTargetPolicy,
    pub unit_risk_measure: UnitRiskMeasure,
    pub entry_ordering: EntryOrdering,
    pub min_capital_floor: Decimal,
    pub include_hedge_pnl: bool,
    pub risk_free_rate: f64,
    /// When `Some`, overrides snapshot `trading_costs` using exact parametric cost scaling.
    pub cost_stress: Option<CostStressSpec>,
    pub hedge_capital_basis: HedgeCapitalBasis,
    pub hedge_margin_rate: f64,
}

impl Default for RiskTargetConfig {
    fn default() -> Self {
        Self {
            policy: RiskTargetPolicy::FixedFractionalRisk {
                risk_pct_per_trade: 0.02,
                max_open_risk_pct: 0.15,
                max_bpr_utilization: 0.60,
                max_single_trade_bpr_pct: 0.25,
                max_contracts_per_trade: None,
            },
            unit_risk_measure: UnitRiskMeasure::MaxLossOrMargin,
            entry_ordering: EntryOrdering::EqualSharePreAllocate,
            min_capital_floor: Decimal::from(50),
            include_hedge_pnl: true,
            risk_free_rate: cs_analytics::DEFAULT_RISK_FREE_RATE,
            cost_stress: None,
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: cs_domain::DEFAULT_HEDGE_MARGIN_RATE,
        }
    }
}

impl RiskTargetConfig {
    /// The defaults for `policy`, with the unit risk measure that policy sizes on.
    pub fn default_for_policy(policy: RiskTargetPolicy) -> Self {
        let unit_risk_measure = match policy {
            RiskTargetPolicy::TargetAnnualizedVol { .. } => UnitRiskMeasure::BsStressLoss,
            RiskTargetPolicy::FixedFractionalRisk { .. } | RiskTargetPolicy::BprCapped { .. } => {
                UnitRiskMeasure::MaxLossOrMargin
            }
        };
        Self {
            policy,
            unit_risk_measure,
            ..Self::default()
        }
    }

    pub fn validate(&self) -> Result<(), PortfolioError> {
        self.policy
            .validate()
            .map_err(PortfolioError::InvalidConfig)?;
        self.unit_risk_measure
            .validate()
            .map_err(PortfolioError::InvalidConfig)?;
        validate_policy_and_risk_measure(&self.policy, self.unit_risk_measure)
            .map_err(PortfolioError::InvalidConfig)?;
        if self.min_capital_floor <= Decimal::ZERO {
            return Err(PortfolioError::InvalidConfig(format!(
                "min_capital_floor must be > 0, got {}",
                self.min_capital_floor
            )));
        }
        if !self.risk_free_rate.is_finite() {
            return Err(PortfolioError::InvalidConfig(format!(
                "risk_free_rate must be finite, got {}",
                self.risk_free_rate
            )));
        }
        if let Some(spec) = &self.cost_stress {
            CostStressSpec::new(
                spec.label.clone(),
                spec.commission_per_leg_side,
                spec.half_spread_pct,
            )
            .map_err(PortfolioError::InvalidConfig)?;
        }
        Ok(())
    }
}

/// Complete output of one single-strategy Stage 2 simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct RiskSimulationOutput {
    pub equity_curve: Vec<EquityCurvePoint>,
    pub sized_trades: Vec<SizedTradeRecord>,
    pub decisions: Vec<SizingDecision>,
    pub series_mode: CalendarSeriesMode,
    pub summary: RiskResponsePoint,
}

/// Strictly causal single-strategy event-time target-risk simulator.
#[derive(Default)]
pub struct RiskTargetSimulator {
    cost_calculator: Option<Arc<dyn TradingCostCalculator>>,
    cost_contexts: Option<BTreeMap<String, (TradingContext, TradingContext)>>,
}

impl RiskTargetSimulator {
    /// Construct a simulator that applies a `TradingCostCalculator` with
    /// `TradingContext::with_contracts(q_i)` whenever `config.cost_stress` is `None`
    /// and leg-level `(entry_ctx, exit_ctx)` are supplied for a trade.
    pub fn with_cost_model(
        cost_calculator: Arc<dyn TradingCostCalculator>,
        cost_contexts: BTreeMap<String, (TradingContext, TradingContext)>,
    ) -> Self {
        Self {
            cost_calculator: Some(cost_calculator),
            cost_contexts: Some(cost_contexts),
        }
    }

    /// Run a strictly causal discrete-lot simulation for one `(policy, initial_equity)` pair.
    ///
    /// Guarantees:
    /// - Exits are always processed BEFORE entries at identical timestamps.
    /// - Zero-duration trades (`entry_time == exit_time`) settle immediately at `ts` without leaking.
    /// - Zero look-ahead: `CausalRollingVol` sees strictly closed prior entry-eligible trades
    ///   (`exit_time <= t`) regardless of execution status, normalized by `sqrt(hold_trading_days)`.
    /// - Entry sizing and BPR reservation use strictly entry-observable hygiene and margin fields.
    /// - Zero fractional contracts (`final_contracts: u32`).
    /// - Under `EqualSharePreAllocate`, simultaneous-entry results are invariant to input row order.
    pub fn simulate(
        &self,
        snapshots: &[TradeUnitSnapshot],
        initial_equity: Decimal,
        config: &RiskTargetConfig,
    ) -> Result<RiskSimulationOutput, PortfolioError> {
        config.validate()?;
        if initial_equity <= Decimal::ZERO {
            return Err(PortfolioError::InvalidInput(format!(
                "initial_equity must be > 0, got {initial_equity}"
            )));
        }
        let mut seen_ids: BTreeSet<&str> = BTreeSet::new();
        for snap in snapshots {
            snap.validate().map_err(PortfolioError::InvalidInput)?;
            if !seen_ids.insert(snap.trade_id.as_str()) {
                return Err(PortfolioError::DuplicateTradeId {
                    trade_id: snap.trade_id.clone(),
                    context: "RiskTargetSimulator snapshot stream",
                });
            }
        }

        let series_mode = classify_series_mode(snapshots, config.include_hedge_pnl);
        let mut portfolio = Portfolio::new(
            initial_equity,
            &[SINGLE_STRATEGY_ID],
            PortfolioConfig {
                unit_risk_measure: config.unit_risk_measure,
                entry_ordering: config.entry_ordering,
                min_capital_floor: config.min_capital_floor,
                include_hedge_pnl: config.include_hedge_pnl,
                risk_free_rate: config.risk_free_rate,
            },
        )?;
        let schedule = SnapshotSchedule::from_single_strategy(SINGLE_STRATEGY_ID, snapshots);
        let budget = EntryBudgetPolicy::SingleStrategy {
            policy: &config.policy,
        };
        let cost_override = TradeCostOverride {
            cost_stress: config.cost_stress.as_ref(),
            cost_calculator: self.cost_calculator.as_deref(),
            cost_contexts: self.cost_contexts.as_ref(),
        };
        for &date in schedule.dates() {
            portfolio.step_day(&schedule, date, &budget, &cost_override)?;
        }
        let PortfolioRunOutput {
            final_equity,
            equity_curve,
            sized_trades,
            decisions,
            strategy_stats: _,
            unresolved_exits,
        } = portfolio.into_output();

        let summary = summarize_response_point(
            &config.policy,
            initial_equity,
            final_equity,
            &equity_curve,
            &decisions,
            series_mode,
            unresolved_exits.len(),
        )?;

        Ok(RiskSimulationOutput {
            equity_curve,
            sized_trades,
            decisions,
            series_mode,
            summary,
        })
    }

    /// Sweep a 2D grid of `(policy × initial_equity)` coordinates and compute `min_viable_equity_90pct`.
    pub fn simulate_curve(
        &self,
        snapshots: &[TradeUnitSnapshot],
        policies: &[RiskTargetPolicy],
        initial_equities: &[Decimal],
        base_config: &RiskTargetConfig,
    ) -> Result<RiskResponseCurve, PortfolioError> {
        if policies.is_empty() {
            return Err(PortfolioError::InvalidConfig(
                "policies must be non-empty".to_string(),
            ));
        }
        let first_disc = std::mem::discriminant(&policies[0]);
        for p in &policies[1..] {
            if std::mem::discriminant(p) != first_disc {
                return Err(PortfolioError::InvalidConfig(format!(
                    "simulate_curve cannot mix RiskTargetPolicy variants: '{}' and '{}'",
                    policies[0].label(),
                    p.label()
                )));
            }
        }
        if initial_equities.is_empty() {
            return Err(PortfolioError::InvalidInput(
                "initial_equities must be non-empty".to_string(),
            ));
        }
        let mut sorted_equities = initial_equities.to_vec();
        sorted_equities.sort();
        if sorted_equities[0] <= Decimal::ZERO {
            return Err(PortfolioError::InvalidInput(
                "all initial_equities must be > 0".to_string(),
            ));
        }

        let signal_name = snapshots
            .first()
            .map(|s| s.signal_name.clone())
            .unwrap_or_else(|| "empty".to_string());
        let vehicle_id = snapshots
            .first()
            .map(|s| s.vehicle_id.clone())
            .unwrap_or_else(|| "empty".to_string());
        let policy_label = policies[0].label().to_string();

        let mut points = Vec::with_capacity(policies.len() * sorted_equities.len());
        let mut min_viable_equity_90pct = Vec::with_capacity(policies.len());

        for policy in policies {
            let mut cfg = base_config.clone();
            cfg.policy = policy.clone();
            let target = target_risk_scalar(policy);

            let mut grid_outcomes: Vec<(Decimal, bool, usize)> =
                Vec::with_capacity(sorted_equities.len());

            for &eq in &sorted_equities {
                let out = self.simulate(snapshots, eq, &cfg)?;
                let passes = passes_min_lot(&out.summary);
                grid_outcomes.push((eq, passes, out.summary.trades_evaluated));
                points.push(out.summary);
            }

            let min_viable = find_min_viable_equity(&grid_outcomes, |eq| {
                let out = self.simulate(snapshots, eq, &cfg)?;
                Ok(passes_min_lot(&out.summary))
            })?;
            min_viable_equity_90pct.push((target, min_viable));
        }

        Ok(RiskResponseCurve {
            signal_name,
            vehicle_id,
            policy_label,
            reference_return_basis: ReturnBasisKind::MinCapital,
            unit_risk_measure: base_config.unit_risk_measure,
            entry_ordering: base_config.entry_ordering,
            points,
            min_viable_equity_90pct,
        })
    }
}

/// A grid point is viable when trades were evaluated and few were skipped for minimum lot.
fn passes_min_lot(point: &RiskResponsePoint) -> bool {
    point.trades_evaluated > 0 && point.skip_rate_min_lot_pct < MIN_VIABLE_SKIP_LIMIT_PCT
}

#[cfg(test)]
#[path = "risk_sweep_tests.rs"]
mod tests;
