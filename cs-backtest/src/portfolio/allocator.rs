//! Multi-strategy walk-forward allocation over one shared portfolio ledger.

use super::dependence::{
    align_calendar_series, compute_dependence_matrix, filter_nonzero_variance_series,
};
use super::error::PortfolioError;
use super::error::{decimal_from_f64, money_f64};
use super::metrics::compute_realized_metrics;
use super::pnl::TradeCostOverride;
use super::schedule::SnapshotSchedule;
use super::screening::StrategyInput;
use super::screening::{
    active_date_bounds, apply_cost_stress_to_snapshot, evaluate_and_screen_strategies,
};
use super::state::{EntryBudgetPolicy, Portfolio, PortfolioConfig};
use super::weights::{
    active_rebalance_index, estimate_window_weights, rebalance_boundaries, zero_strategy_weights,
    WindowWeightContext,
};
use crate::evaluation::SignalEvaluator;
use chrono::NaiveDate;
use cs_domain::portfolio::{
    AllocationPolicy, CalendarSeriesMode, CostStressSpec, EntryOrdering, EquityCurvePoint,
    PortfolioAllocationReport, PureSignalConfig, PureSignalReport, RebalanceCadence,
    ReturnBasisKind, RiskTargetPolicy, SizedTradeRecord, SizingDecision, StrategyAttribution,
    StrategyScreeningConfig, UnitRiskMeasure,
};
use cs_domain::portfolio::{PortfolioAllocationResult, RebalanceWeightRecord};
use cs_domain::TradingCalendar;
use cs_position::sizing::validate_policy_and_risk_measure;
use rust_decimal::Decimal;
use std::collections::BTreeSet;

/// Configuration for Stage 3 multi-strategy capital allocation and unified ledger simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct PortfolioAllocatorConfig {
    pub policy: AllocationPolicy,
    pub rebalance_cadence: RebalanceCadence,
    pub target_ann_vol: f64,
    pub max_strategy_weight: Option<f64>,
    /// Maximum broker-level buying-power utilization as a fraction of total portfolio equity `E_t`.
    pub max_bpr_utilization: f64,
    /// Maximum single-trade buying-power allocation as a fraction of total portfolio equity `E_t`.
    pub max_single_trade_bpr_pct: f64,
    pub stress_to_sigma_divisor: f64,
    pub assumed_pairwise_corr: f64,
    pub max_contracts_per_trade: Option<u32>,
    pub unit_risk_measure: UnitRiskMeasure,
    pub entry_ordering: EntryOrdering,
    pub screening: StrategyScreeningConfig,
    /// Optional cost scenario applied uniformly to screening, calendar series, optimization, and ledger.
    pub cost_stress_spec: Option<CostStressSpec>,
    pub pure_signal_config: PureSignalConfig,
    pub risk_free_rate: f64,
    pub return_basis: ReturnBasisKind,
    pub min_cov_observations: usize,
    pub include_hedge_pnl: bool,
}

impl Default for PortfolioAllocatorConfig {
    fn default() -> Self {
        Self {
            policy: AllocationPolicy::EqualRiskContribution,
            rebalance_cadence: RebalanceCadence::Quarterly,
            target_ann_vol: 0.15,
            max_strategy_weight: None,
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct: 0.20,
            stress_to_sigma_divisor: 2.5,
            assumed_pairwise_corr: 0.35,
            max_contracts_per_trade: None,
            unit_risk_measure: UnitRiskMeasure::BsStressLoss,
            entry_ordering: EntryOrdering::EqualSharePreAllocate,
            screening: StrategyScreeningConfig::default(),
            cost_stress_spec: None,
            pure_signal_config: PureSignalConfig::default(),
            risk_free_rate: cs_analytics::DEFAULT_RISK_FREE_RATE,
            return_basis: ReturnBasisKind::MinCapital,
            min_cov_observations: 5,
            include_hedge_pnl: true,
        }
    }
}

impl PortfolioAllocatorConfig {
    /// Validate allocator configuration bounds and policy/risk-measure compatibility.
    pub fn validate(&self) -> Result<(), PortfolioError> {
        self.policy
            .validate()
            .map_err(PortfolioError::InvalidConfig)?;
        self.screening
            .validate()
            .map_err(PortfolioError::InvalidConfig)?;
        self.unit_risk_measure
            .validate()
            .map_err(PortfolioError::InvalidConfig)?;
        self.pure_signal_config
            .validate()
            .map_err(PortfolioError::InvalidConfig)?;
        if self.return_basis != ReturnBasisKind::MinCapital {
            return Err(PortfolioError::InvalidConfig(format!(
                "PortfolioAllocator currently supports only ReturnBasisKind::MinCapital, got {:?}",
                self.return_basis
            )));
        }
        if !self.target_ann_vol.is_finite() || self.target_ann_vol <= 0.0 {
            return Err(PortfolioError::InvalidConfig(format!(
                "target_ann_vol must be finite and > 0, got {}",
                self.target_ann_vol
            )));
        }
        if let Some(w_max) = self.max_strategy_weight {
            if !w_max.is_finite() || !(0.0 < w_max && w_max <= 1.0) {
                return Err(PortfolioError::InvalidConfig(format!(
                    "max_strategy_weight must be finite in (0, 1], got {w_max}"
                )));
            }
        }
        if !self.max_bpr_utilization.is_finite()
            || !(0.0 < self.max_bpr_utilization && self.max_bpr_utilization <= 1.0)
        {
            return Err(PortfolioError::InvalidConfig(format!(
                "max_bpr_utilization must be finite in (0, 1], got {}",
                self.max_bpr_utilization
            )));
        }
        if !self.max_single_trade_bpr_pct.is_finite()
            || !(0.0 < self.max_single_trade_bpr_pct && self.max_single_trade_bpr_pct <= 1.0)
        {
            return Err(PortfolioError::InvalidConfig(format!(
                "max_single_trade_bpr_pct must be finite in (0, 1], got {}",
                self.max_single_trade_bpr_pct
            )));
        }
        if self.max_single_trade_bpr_pct > self.max_bpr_utilization {
            return Err(PortfolioError::InvalidConfig(format!(
                "max_single_trade_bpr_pct ({}) cannot exceed max_bpr_utilization ({})",
                self.max_single_trade_bpr_pct, self.max_bpr_utilization
            )));
        }
        if !self.stress_to_sigma_divisor.is_finite() || self.stress_to_sigma_divisor <= 0.0 {
            return Err(PortfolioError::InvalidConfig(format!(
                "stress_to_sigma_divisor must be finite and > 0, got {}",
                self.stress_to_sigma_divisor
            )));
        }
        if !self.assumed_pairwise_corr.is_finite()
            || !(0.0..=1.0).contains(&self.assumed_pairwise_corr)
        {
            return Err(PortfolioError::InvalidConfig(format!(
                "assumed_pairwise_corr must be finite in [0, 1], got {}",
                self.assumed_pairwise_corr
            )));
        }
        if self.max_contracts_per_trade == Some(0) {
            return Err(PortfolioError::InvalidConfig(
                "max_contracts_per_trade must be >= 1 when specified".to_string(),
            ));
        }
        if !self.risk_free_rate.is_finite() {
            return Err(PortfolioError::InvalidConfig(format!(
                "risk_free_rate must be finite, got {}",
                self.risk_free_rate
            )));
        }
        if self.min_cov_observations < 2 {
            return Err(PortfolioError::InvalidConfig(format!(
                "min_cov_observations must be >= 2, got {}",
                self.min_cov_observations
            )));
        }
        if let Some(spec) = &self.cost_stress_spec {
            CostStressSpec::new(
                spec.label.clone(),
                spec.commission_per_leg_side,
                spec.half_spread_pct,
            )
            .map_err(PortfolioError::InvalidConfig)?;
        }
        let template_policy = RiskTargetPolicy::TargetAnnualizedVol {
            target_ann_vol: self.target_ann_vol,
            assumed_pairwise_corr: self.assumed_pairwise_corr,
            max_bpr_utilization: self.max_bpr_utilization,
            max_single_trade_bpr_pct: self.max_single_trade_bpr_pct,
            stress_to_sigma_divisor: self.stress_to_sigma_divisor,
            max_contracts_per_trade: self.max_contracts_per_trade,
        };
        validate_policy_and_risk_measure(&template_policy, self.unit_risk_measure)
            .map_err(PortfolioError::InvalidConfig)?;
        Ok(())
    }
}

/// Stage 3 portfolio allocator combining causal strategy screening, shrinkage dependence estimation,
/// walk-forward OOS weight optimization, and a unified broker-level integer-lot ledger.
#[derive(Debug, Clone, Copy, Default)]
pub struct PortfolioAllocator;

impl PortfolioAllocator {
    /// Allocate capital across candidate strategies and simulate a unified integer-lot portfolio ledger.
    pub fn allocate(
        &self,
        strategies: &[StrategyInput],
        initial_equity: Decimal,
        config: &PortfolioAllocatorConfig,
    ) -> Result<PortfolioAllocationResult, PortfolioError> {
        config.validate()?;
        if initial_equity <= Decimal::ZERO {
            return Err(PortfolioError::InvalidInput(format!(
                "initial_equity must be > 0, got {initial_equity}"
            )));
        }
        if strategies.is_empty() {
            return Err(PortfolioError::InvalidInput(
                "strategies must be non-empty".to_string(),
            ));
        }

        let mut seen_strategy_ids: BTreeSet<&str> = BTreeSet::new();
        let mut seen_trade_ids: BTreeSet<&str> = BTreeSet::new();
        for strategy in strategies {
            if !seen_strategy_ids.insert(strategy.spec.strategy_id.as_str()) {
                return Err(PortfolioError::DuplicateStrategyId {
                    strategy_id: strategy.spec.strategy_id.clone(),
                });
            }
            for snap in &strategy.snapshots {
                snap.validate().map_err(PortfolioError::InvalidInput)?;
                if !seen_trade_ids.insert(snap.trade_id.as_str()) {
                    return Err(PortfolioError::DuplicateTradeId {
                        trade_id: snap.trade_id.clone(),
                        context: "portfolio strategies",
                    });
                }
            }
        }

        let mut ps_cfg = config.pure_signal_config.clone();
        ps_cfg.include_hedge_pnl = config.include_hedge_pnl;
        ps_cfg.trial_count = strategies.len().max(1);
        if let Some(ref cost_spec) = config.cost_stress_spec {
            let exists = ps_cfg.cost_ladder.iter().any(|s| {
                s.commission_per_leg_side == cost_spec.commission_per_leg_side
                    && (s.half_spread_pct - cost_spec.half_spread_pct).abs() <= 1e-12
            });
            if !exists {
                ps_cfg.cost_ladder.push(cost_spec.clone());
            }
        }

        // Canonical strategy order + upfront cost-stress adjustment so screening, calendar series,
        // covariance/MV/CVaR optimization, and unified ledger share one consistent return stream.
        let mut working_strategies: Vec<StrategyInput> = strategies
            .iter()
            .map(|s| {
                let snapshots = match &config.cost_stress_spec {
                    Some(spec) => s
                        .snapshots
                        .iter()
                        .map(|snap| apply_cost_stress_to_snapshot(snap, spec))
                        .collect::<Result<Vec<_>, _>>()?,
                    None => s.snapshots.clone(),
                };
                Ok(StrategyInput {
                    spec: s.spec.clone(),
                    snapshots,
                })
            })
            .collect::<Result<Vec<_>, PortfolioError>>()?;
        working_strategies.sort_by(|a, b| a.spec.strategy_id.cmp(&b.spec.strategy_id));

        let ordered_refs: Vec<&StrategyInput> = working_strategies.iter().collect();
        let all_strategy_ids: Vec<String> = ordered_refs
            .iter()
            .map(|s| s.spec.strategy_id.clone())
            .collect();

        // Full-sample Stage-1 diagnostics with cross-trial SR variance for DSR.
        let evaluator = SignalEvaluator;
        let mut warnings: Vec<String> = Vec::new();
        let (full_reports, screening_outcomes) =
            evaluate_and_screen_strategies(&evaluator, &ordered_refs, &ps_cfg, &config.screening)?;
        for o in &screening_outcomes {
            for w in &o.warnings {
                warnings.push(w.clone());
            }
        }

        // Compute calendar bounds & rebalance boundaries over ALL strategies (never post-screened subset).
        let (start_date, end_date) = active_date_bounds(&ordered_refs);
        let trading_days: Vec<NaiveDate> = match (start_date, end_date) {
            (Some(lo), Some(hi)) => TradingCalendar::trading_days_between(lo, hi).collect(),
            _ => Vec::new(),
        };

        // Full-sample aligned series & dependence matrix (diagnostic summary + static mode).
        let full_qualified_ids: BTreeSet<&str> = screening_outcomes
            .iter()
            .filter(|o| o.qualified)
            .map(|o| o.strategy.strategy_id.as_str())
            .collect();
        let full_qualified_reports: Vec<(&str, &PureSignalReport)> = ordered_refs
            .iter()
            .filter(|s| full_qualified_ids.contains(s.spec.strategy_id.as_str()))
            .filter_map(|s| {
                full_reports
                    .get(s.spec.strategy_id.as_str())
                    .map(|r| (s.spec.strategy_id.as_str(), r))
            })
            .collect();
        let aligned_full_raw = align_calendar_series(&full_qualified_reports);
        let series_mode = aligned_full_raw
            .as_ref()
            .map_or(CalendarSeriesMode::CohortRealized, |a| a.series_mode);
        let (aligned_full_filtered, full_flat_warnings) = match aligned_full_raw.as_ref() {
            Some(raw) => filter_nonzero_variance_series(raw, "Full-sample"),
            None => (None, Vec::new()),
        };
        warnings.extend(full_flat_warnings);
        let (dependence_matrix, full_shrunk_cov) = match aligned_full_filtered.as_ref() {
            Some(aligned) if aligned.dates.len() >= 2 => match compute_dependence_matrix(aligned) {
                Ok((dep, shrunk)) => (Some(dep), Some(shrunk)),
                Err(e) => {
                    warnings.push(format!("Full-sample dependence matrix unavailable: {e}"));
                    (None, None)
                }
            },
            _ => (None, None),
        };

        // Walk-forward vs static-diagnostic mode determination.
        let boundaries = rebalance_boundaries(&trading_days, config.rebalance_cadence);
        let mut is_in_sample_only = match config.rebalance_cadence {
            RebalanceCadence::StaticDiagnostic => true,
            RebalanceCadence::Monthly | RebalanceCadence::Quarterly => boundaries.len() < 2,
        };

        let mut rebalance_history: Vec<RebalanceWeightRecord> = Vec::new();
        if trading_days.is_empty() {
            warnings.push(
                "No trades with calendar history; portfolio remains in 100% cash.".to_string(),
            );
        } else if is_in_sample_only {
            warnings.push(
                "IN-SAMPLE ONLY: fewer than 2 rebalance windows available (or static_diagnostic mode); \
                 weights are estimated on the full sample and are NOT out-of-sample."
                    .to_string(),
            );
            let record = estimate_window_weights(
                &all_strategy_ids,
                aligned_full_filtered.as_ref(),
                full_shrunk_cov.as_deref(),
                WindowWeightContext {
                    rebalance_date: boundaries.first().copied().unwrap_or(trading_days[0]),
                    window_end_exclusive: None,
                    initial_equity,
                    policy: &config.policy,
                    max_strategy_weight: config.max_strategy_weight,
                },
                &mut warnings,
            )?;
            rebalance_history.push(record);
        } else {
            // Strictly causal walk-forward loop: screen AND estimate weights on `< rebal_date` ONLY.
            let mut populated_oos_windows = 0usize;
            for &rebal_date in &boundaries {
                let prior_strategies: Vec<StrategyInput> = ordered_refs
                    .iter()
                    .map(|s| StrategyInput {
                        spec: s.spec.clone(),
                        snapshots: s
                            .snapshots
                            .iter()
                            .filter(|snap| snap.exit_date < rebal_date)
                            .cloned()
                            .collect(),
                    })
                    .collect();
                let prior_refs: Vec<&StrategyInput> = prior_strategies.iter().collect();
                let (window_reports, window_outcomes) = evaluate_and_screen_strategies(
                    &evaluator,
                    &prior_refs,
                    &ps_cfg,
                    &config.screening,
                )?;

                let window_qual_ids: BTreeSet<&str> = window_outcomes
                    .iter()
                    .filter(|o| o.qualified)
                    .map(|o| o.strategy.strategy_id.as_str())
                    .collect();
                let mut trimmed_reports: Vec<(String, PureSignalReport)> = Vec::new();
                for s in &prior_refs {
                    if !window_qual_ids.contains(s.spec.strategy_id.as_str()) {
                        continue;
                    }
                    if let Some(mut rep) = window_reports.get(s.spec.strategy_id.as_str()).cloned()
                    {
                        if let Some(ref mut cb) = rep.calendar_book {
                            cb.series.retain(|p| p.date < rebal_date);
                        }
                        trimmed_reports.push((s.spec.strategy_id.clone(), rep));
                    }
                }
                let refs: Vec<(&str, &PureSignalReport)> = trimmed_reports
                    .iter()
                    .map(|(id, rep)| (id.as_str(), rep))
                    .collect();
                let window_aligned_raw = align_calendar_series(&refs);
                let (window_aligned, flat_warnings) = match window_aligned_raw.as_ref() {
                    Some(raw) => {
                        filter_nonzero_variance_series(raw, &format!("Rebalance {rebal_date}"))
                    }
                    None => (None, Vec::new()),
                };
                warnings.extend(flat_warnings);

                let window_cov = match window_aligned.as_ref() {
                    Some(a) if a.dates.len() >= config.min_cov_observations => {
                        match compute_dependence_matrix(a) {
                            Ok((_, shrunk)) => Some(shrunk),
                            Err(e) => {
                                warnings.push(format!(
                                    "Rebalance {rebal_date}: covariance unavailable on < {rebal_date} history ({e}); holding cash."
                                ));
                                None
                            }
                        }
                    }
                    _ => None,
                };
                let record = estimate_window_weights(
                    &all_strategy_ids,
                    window_aligned.as_ref(),
                    window_cov.as_deref(),
                    WindowWeightContext {
                        rebalance_date: rebal_date,
                        window_end_exclusive: Some(rebal_date),
                        initial_equity,
                        policy: &config.policy,
                        max_strategy_weight: config.max_strategy_weight,
                    },
                    &mut warnings,
                )?;
                if record.weights.iter().any(|w| w.weight > 0.0) {
                    populated_oos_windows += 1;
                }
                rebalance_history.push(record);
            }

            if populated_oos_windows == 0 {
                is_in_sample_only = true;
                warnings.push(
                    "IN-SAMPLE ONLY: 0 walk-forward rebalance windows met screening & covariance requirements; \
                     portfolio stayed in cash across all out-of-sample windows."
                        .to_string(),
                );
            }
        }

        // Unified multi-strategy event-time integer-lot ledger across ALL ordered strategies
        // (each strategy executes strictly during windows where its causal weight w_s > 0).
        let (equity_curve, sized_trades, decisions, attributions, final_equity) =
            run_portfolio_ledger(
                &ordered_refs,
                &mut rebalance_history,
                initial_equity,
                config,
            )?;

        let realized_metrics =
            compute_realized_metrics(initial_equity, final_equity, &equity_curve)?;
        let latest = rebalance_history.last();
        let weights = latest.map_or_else(
            || zero_strategy_weights(&all_strategy_ids),
            |r| r.weights.clone(),
        );
        let diversification_ratio = latest.and_then(|r| r.diversification_ratio);
        let cash_weight = latest.map_or(1.0, |r| r.cash_weight);

        let report = PortfolioAllocationReport {
            policy: config.policy.clone(),
            rebalance_cadence: config.rebalance_cadence,
            return_basis: config.return_basis,
            is_in_sample_only,
            warnings,
            initial_equity,
            final_equity,
            target_ann_vol: config.target_ann_vol,
            diversification_ratio,
            cash_weight,
            start_date,
            end_date,
            series_mode,
            screening_outcomes,
            dependence_matrix,
            weights,
            attributions,
            equity_curve,
        };

        Ok(PortfolioAllocationResult {
            report,
            rebalance_history,
            sized_trades,
            decisions,
            realized_metrics,
        })
    }
}

/// Drive the shared `Portfolio` over every strategy, stamping live equity on each rebalance.
fn run_portfolio_ledger(
    all_strategies: &[&StrategyInput],
    rebalance_history: &mut [RebalanceWeightRecord],
    initial_equity: Decimal,
    config: &PortfolioAllocatorConfig,
) -> Result<
    (
        Vec<EquityCurvePoint>,
        Vec<SizedTradeRecord>,
        Vec<SizingDecision>,
        Vec<StrategyAttribution>,
        Decimal,
    ),
    PortfolioError,
> {
    let strategy_ids: Vec<&str> = all_strategies
        .iter()
        .map(|s| s.spec.strategy_id.as_str())
        .collect();
    let mut portfolio = Portfolio::new(
        initial_equity,
        &strategy_ids,
        PortfolioConfig {
            unit_risk_measure: config.unit_risk_measure,
            entry_ordering: config.entry_ordering,
            min_capital_floor: config.pure_signal_config.min_capital_floor,
            include_hedge_pnl: config.include_hedge_pnl,
            risk_free_rate: config.risk_free_rate,
            // Snapshots already carry the stressed costs.
        },
    )?;
    let schedule = SnapshotSchedule::from_strategy_streams(
        all_strategies
            .iter()
            .map(|s| (s.spec.strategy_id.as_str(), s.snapshots.as_slice())),
    );
    let mut stamped_rebals: Vec<bool> = vec![false; rebalance_history.len()];
    for &date in schedule.dates() {
        let active = active_rebalance_index(rebalance_history, date);
        // Stamp live rebalance equity when reaching each rebalance boundary for the first time.
        if let Some(idx) = active {
            if !stamped_rebals[idx] {
                for sw in &mut rebalance_history[idx].weights {
                    let weight_dec = decimal_from_f64(sw.weight, "rebalance_strategy_weight")?;
                    sw.allocated_equity = portfolio.equity().checked_mul(weight_dec).ok_or(
                        PortfolioError::NumericOverflow {
                            context: "rebalance_allocated_equity",
                        },
                    )?;
                }
                stamped_rebals[idx] = true;
            }
        }
        let budget = EntryBudgetPolicy::WeightedAllocation {
            active_rebalance: active.map(|idx| &rebalance_history[idx]),
            target_ann_vol: config.target_ann_vol,
            max_bpr_utilization: config.max_bpr_utilization,
            max_single_trade_bpr_pct: config.max_single_trade_bpr_pct,
            stress_to_sigma_divisor: config.stress_to_sigma_divisor,
            assumed_pairwise_corr: config.assumed_pairwise_corr,
            max_contracts_per_trade: config.max_contracts_per_trade,
        };
        portfolio.step_day(&schedule, date, &budget, &TradeCostOverride::NONE)?;
    }
    let out = portfolio.into_output();

    let init_f = money_f64(initial_equity, "initial_equity")?.max(1e-12);
    let attributions: Vec<StrategyAttribution> = all_strategies
        .iter()
        .map(|s| {
            let id = &s.spec.strategy_id;
            let st = out.strategy_stats.get(id).ok_or_else(|| {
                PortfolioError::InvalidInput(format!("no ledger statistics for strategy '{id}'"))
            })?;
            let contrib_pct = money_f64(st.realized_pnl, "realized_pnl")? / init_f * 100.0;
            Ok(StrategyAttribution {
                strategy_id: id.clone(),
                realized_pnl: st.realized_pnl,
                contribution_to_return_pct: contrib_pct,
                trades_executed: st.trades_executed,
                trades_skipped_min_lot: st.trades_skipped_min_lot,
                trades_skipped_bpr: st.trades_skipped_bpr,
            })
        })
        .collect::<Result<_, PortfolioError>>()?;

    Ok((
        out.equity_curve,
        out.sized_trades,
        out.decisions,
        attributions,
        out.final_equity,
    ))
}

#[cfg(test)]
#[path = "allocator_tests.rs"]
mod tests;
