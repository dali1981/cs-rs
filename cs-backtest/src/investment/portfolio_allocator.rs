//! Stage 3: sleeve screening, dependence estimation, walk-forward OOS allocation, and
//! unified multi-sleeve integer-lot portfolio simulation.

use super::error::InvestmentError;
use super::error::{decimal_from_f64, money_f64};
use cs_domain::investment::{
    PortfolioAllocationResult, PortfolioRealizedMetrics, RebalanceWeightRecord,
};
use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use cs_domain::datetime::EASTERN;
use cs_domain::investment::{
    AllocationPolicy, CalendarSeriesMode, CostStressSpec, DependenceMatrix, EntryOrdering,
    EquityCurvePoint, PortfolioAllocationReport, PureSignalConfig, PureSignalReport,
    RebalanceCadence, ReturnBasisKind, RiskTargetPolicy, SizedTradeRecord, SizingDecision,
    SkipReason, SleeveAttribution, SleeveScreeningConfig, SleeveScreeningOutcome, SleeveSpec,
    SleeveWeight, TradeUnitSnapshot, UnitRiskMeasure,
};
use cs_domain::TradingCalendar;
use cs_investment_math::{
    cvar_constrained_allocation, downside_correlation_matrix, downside_deviation,
    equal_risk_contribution, equal_weight, inverse_volatility, ledoit_wolf_constant_corr, mean,
    risk_contributions, sample_std, shrinkage_mean_variance,
};
use cs_position::sizing::{
    compute_entry_min_capital_floor, entry_hygiene_flags_for_snapshot,
    stress_round_trip_cost_for_contracts, validate_policy_and_risk_measure, ClosedUnitReturn,
    PositionSizer, SizingBudgetContext, UnitRiskEstimate, UnitRiskEstimator,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use super::pure_signal::{cross_trial_sr_variance, PureSignalEvaluator};

const TRADING_DAYS_PER_YEAR: f64 = 252.0;
const WEIGHT_SUM_TOL: f64 = 1e-9;
const MIN_VARIANCE_EPS: f64 = 1e-18;

/// Input bundle pairing a sleeve identity with its 1-contract snapshot stream.
#[derive(Debug, Clone, PartialEq)]
pub struct SleeveInput {
    pub spec: SleeveSpec,
    pub snapshots: Vec<TradeUnitSnapshot>,
}

/// Configuration for Stage 3 multi-sleeve capital allocation and unified ledger simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct PortfolioAllocatorConfig {
    pub policy: AllocationPolicy,
    pub rebalance_cadence: RebalanceCadence,
    pub target_ann_vol: f64,
    pub max_sleeve_weight: Option<f64>,
    /// Maximum broker-level buying-power utilization as a fraction of total portfolio equity `E_t`.
    pub max_bpr_utilization: f64,
    /// Maximum single-trade buying-power allocation as a fraction of total portfolio equity `E_t`.
    pub max_single_trade_bpr_pct: f64,
    pub stress_to_sigma_divisor: f64,
    pub assumed_pairwise_corr: f64,
    pub max_contracts_per_trade: Option<u32>,
    pub unit_risk_measure: UnitRiskMeasure,
    pub entry_ordering: EntryOrdering,
    pub screening: SleeveScreeningConfig,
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
            max_sleeve_weight: None,
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct: 0.20,
            stress_to_sigma_divisor: 2.5,
            assumed_pairwise_corr: 0.35,
            max_contracts_per_trade: None,
            unit_risk_measure: UnitRiskMeasure::BsStressLoss,
            entry_ordering: EntryOrdering::EqualSharePreAllocate,
            screening: SleeveScreeningConfig::default(),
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
    pub fn validate(&self) -> Result<(), InvestmentError> {
        self.policy
            .validate()
            .map_err(InvestmentError::InvalidConfig)?;
        self.screening
            .validate()
            .map_err(InvestmentError::InvalidConfig)?;
        self.unit_risk_measure
            .validate()
            .map_err(InvestmentError::InvalidConfig)?;
        self.pure_signal_config
            .validate()
            .map_err(InvestmentError::InvalidConfig)?;
        if self.return_basis != ReturnBasisKind::MinCapital {
            return Err(InvestmentError::InvalidConfig(format!(
                "PortfolioAllocator currently supports only ReturnBasisKind::MinCapital, got {:?}",
                self.return_basis
            )));
        }
        if !self.target_ann_vol.is_finite() || self.target_ann_vol <= 0.0 {
            return Err(InvestmentError::InvalidConfig(format!(
                "target_ann_vol must be finite and > 0, got {}",
                self.target_ann_vol
            )));
        }
        if let Some(w_max) = self.max_sleeve_weight {
            if !w_max.is_finite() || !(0.0 < w_max && w_max <= 1.0) {
                return Err(InvestmentError::InvalidConfig(format!(
                    "max_sleeve_weight must be finite in (0, 1], got {w_max}"
                )));
            }
        }
        if !self.max_bpr_utilization.is_finite()
            || !(0.0 < self.max_bpr_utilization && self.max_bpr_utilization <= 1.0)
        {
            return Err(InvestmentError::InvalidConfig(format!(
                "max_bpr_utilization must be finite in (0, 1], got {}",
                self.max_bpr_utilization
            )));
        }
        if !self.max_single_trade_bpr_pct.is_finite()
            || !(0.0 < self.max_single_trade_bpr_pct && self.max_single_trade_bpr_pct <= 1.0)
        {
            return Err(InvestmentError::InvalidConfig(format!(
                "max_single_trade_bpr_pct must be finite in (0, 1], got {}",
                self.max_single_trade_bpr_pct
            )));
        }
        if self.max_single_trade_bpr_pct > self.max_bpr_utilization {
            return Err(InvestmentError::InvalidConfig(format!(
                "max_single_trade_bpr_pct ({}) cannot exceed max_bpr_utilization ({})",
                self.max_single_trade_bpr_pct, self.max_bpr_utilization
            )));
        }
        if !self.stress_to_sigma_divisor.is_finite() || self.stress_to_sigma_divisor <= 0.0 {
            return Err(InvestmentError::InvalidConfig(format!(
                "stress_to_sigma_divisor must be finite and > 0, got {}",
                self.stress_to_sigma_divisor
            )));
        }
        if !self.assumed_pairwise_corr.is_finite()
            || !(0.0..=1.0).contains(&self.assumed_pairwise_corr)
        {
            return Err(InvestmentError::InvalidConfig(format!(
                "assumed_pairwise_corr must be finite in [0, 1], got {}",
                self.assumed_pairwise_corr
            )));
        }
        if self.max_contracts_per_trade == Some(0) {
            return Err(InvestmentError::InvalidConfig(
                "max_contracts_per_trade must be >= 1 when specified".to_string(),
            ));
        }
        if !self.risk_free_rate.is_finite() {
            return Err(InvestmentError::InvalidConfig(format!(
                "risk_free_rate must be finite, got {}",
                self.risk_free_rate
            )));
        }
        if self.min_cov_observations < 2 {
            return Err(InvestmentError::InvalidConfig(format!(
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
            .map_err(InvestmentError::InvalidConfig)?;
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
            .map_err(InvestmentError::InvalidConfig)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct AlignedSeries {
    sleeve_ids: Vec<String>,
    dates: Vec<NaiveDate>,
    matrix: Vec<Vec<f64>>,
    series_mode: CalendarSeriesMode,
}

#[derive(Debug, Clone)]
struct OpenPortfolioPosition<'a> {
    sleeve_id: String,
    snapshot: &'a TradeUnitSnapshot,
    contracts: u32,
    capital_committed: Decimal,
    scaled_net_pnl: Decimal,
    cum_mtm_booked: Decimal,
    has_marks: bool,
    mark_cursor: usize,
}

/// Stage 3 portfolio allocator combining causal sleeve screening, shrinkage dependence estimation,
/// walk-forward OOS weight optimization, and a unified broker-level integer-lot ledger.
#[derive(Debug, Clone, Copy, Default)]
pub struct PortfolioAllocator;

impl PortfolioAllocator {
    /// Allocate capital across candidate sleeves and simulate a unified integer-lot portfolio ledger.
    pub fn allocate(
        &self,
        sleeves: &[SleeveInput],
        initial_equity: Decimal,
        config: &PortfolioAllocatorConfig,
    ) -> Result<PortfolioAllocationResult, InvestmentError> {
        config.validate()?;
        if initial_equity <= Decimal::ZERO {
            return Err(InvestmentError::InvalidInput(format!(
                "initial_equity must be > 0, got {initial_equity}"
            )));
        }
        if sleeves.is_empty() {
            return Err(InvestmentError::InvalidInput(
                "sleeves must be non-empty".to_string(),
            ));
        }

        let mut seen_sleeve_ids: BTreeSet<&str> = BTreeSet::new();
        let mut seen_trade_ids: BTreeSet<&str> = BTreeSet::new();
        for sleeve in sleeves {
            if !seen_sleeve_ids.insert(sleeve.spec.sleeve_id.as_str()) {
                return Err(InvestmentError::DuplicateSleeveId {
                    sleeve_id: sleeve.spec.sleeve_id.clone(),
                });
            }
            for snap in &sleeve.snapshots {
                snap.validate().map_err(InvestmentError::InvalidInput)?;
                if !seen_trade_ids.insert(snap.trade_id.as_str()) {
                    return Err(InvestmentError::DuplicateTradeId {
                        trade_id: snap.trade_id.clone(),
                        context: "portfolio sleeves",
                    });
                }
            }
        }

        let mut ps_cfg = config.pure_signal_config.clone();
        ps_cfg.include_hedge_pnl = config.include_hedge_pnl;
        ps_cfg.trial_count = sleeves.len().max(1);
        if let Some(ref cost_spec) = config.cost_stress_spec {
            let exists = ps_cfg.cost_ladder.iter().any(|s| {
                s.commission_per_leg_side == cost_spec.commission_per_leg_side
                    && (s.half_spread_pct - cost_spec.half_spread_pct).abs() <= 1e-12
            });
            if !exists {
                ps_cfg.cost_ladder.push(cost_spec.clone());
            }
        }

        // Canonical sleeve order + upfront cost-stress adjustment so screening, calendar series,
        // covariance/MV/CVaR optimization, and unified ledger share one consistent return stream.
        let mut working_sleeves: Vec<SleeveInput> = sleeves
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
                Ok(SleeveInput {
                    spec: s.spec.clone(),
                    snapshots,
                })
            })
            .collect::<Result<Vec<_>, InvestmentError>>()?;
        working_sleeves.sort_by(|a, b| a.spec.sleeve_id.cmp(&b.spec.sleeve_id));

        let ordered_refs: Vec<&SleeveInput> = working_sleeves.iter().collect();
        let all_sleeve_ids: Vec<String> = ordered_refs
            .iter()
            .map(|s| s.spec.sleeve_id.clone())
            .collect();

        // Full-sample Stage-1 diagnostics with cross-trial SR variance for DSR.
        let evaluator = PureSignalEvaluator;
        let mut warnings: Vec<String> = Vec::new();
        let (full_reports, screening_outcomes) =
            evaluate_and_screen_sleeves(&evaluator, &ordered_refs, &ps_cfg, config)?;
        for o in &screening_outcomes {
            for w in &o.warnings {
                warnings.push(w.clone());
            }
        }

        // Compute calendar bounds & rebalance boundaries over ALL sleeves (never post-screened subset).
        let (start_date, end_date) = active_date_bounds(&ordered_refs);
        let trading_days: Vec<NaiveDate> = match (start_date, end_date) {
            (Some(lo), Some(hi)) => TradingCalendar::trading_days_between(lo, hi).collect(),
            _ => Vec::new(),
        };

        // Full-sample aligned series & dependence matrix (diagnostic summary + static mode).
        let full_qualified_ids: BTreeSet<&str> = screening_outcomes
            .iter()
            .filter(|o| o.qualified)
            .map(|o| o.sleeve.sleeve_id.as_str())
            .collect();
        let full_qualified_reports: Vec<(&str, &PureSignalReport)> = ordered_refs
            .iter()
            .filter(|s| full_qualified_ids.contains(s.spec.sleeve_id.as_str()))
            .filter_map(|s| {
                full_reports
                    .get(s.spec.sleeve_id.as_str())
                    .map(|r| (s.spec.sleeve_id.as_str(), r))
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
                &all_sleeve_ids,
                aligned_full_filtered.as_ref(),
                full_shrunk_cov.as_deref(),
                WindowWeightContext {
                    rebalance_date: boundaries.first().copied().unwrap_or(trading_days[0]),
                    window_end_exclusive: None,
                    initial_equity,
                    config,
                },
                &mut warnings,
            )?;
            rebalance_history.push(record);
        } else {
            // Strictly causal walk-forward loop: screen AND estimate weights on `< rebal_date` ONLY.
            let mut populated_oos_windows = 0usize;
            for &rebal_date in &boundaries {
                let prior_sleeves: Vec<SleeveInput> = ordered_refs
                    .iter()
                    .map(|s| SleeveInput {
                        spec: s.spec.clone(),
                        snapshots: s
                            .snapshots
                            .iter()
                            .filter(|snap| snap.exit_date < rebal_date)
                            .cloned()
                            .collect(),
                    })
                    .collect();
                let prior_refs: Vec<&SleeveInput> = prior_sleeves.iter().collect();
                let (window_reports, window_outcomes) =
                    evaluate_and_screen_sleeves(&evaluator, &prior_refs, &ps_cfg, config)?;

                let window_qual_ids: BTreeSet<&str> = window_outcomes
                    .iter()
                    .filter(|o| o.qualified)
                    .map(|o| o.sleeve.sleeve_id.as_str())
                    .collect();
                let mut trimmed_reports: Vec<(String, PureSignalReport)> = Vec::new();
                for s in &prior_refs {
                    if !window_qual_ids.contains(s.spec.sleeve_id.as_str()) {
                        continue;
                    }
                    if let Some(mut rep) = window_reports.get(s.spec.sleeve_id.as_str()).cloned() {
                        if let Some(ref mut cb) = rep.calendar_book {
                            cb.series.retain(|p| p.date < rebal_date);
                        }
                        trimmed_reports.push((s.spec.sleeve_id.clone(), rep));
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
                    &all_sleeve_ids,
                    window_aligned.as_ref(),
                    window_cov.as_deref(),
                    WindowWeightContext {
                        rebalance_date: rebal_date,
                        window_end_exclusive: Some(rebal_date),
                        initial_equity,
                        config,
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

        // Unified multi-sleeve event-time integer-lot ledger across ALL ordered sleeves
        // (each sleeve executes strictly during windows where its causal weight w_s > 0).
        let (equity_curve, sized_trades, decisions, attributions, final_equity) =
            simulate_unified_ledger(
                &ordered_refs,
                &mut rebalance_history,
                initial_equity,
                config,
            )?;

        let realized_metrics = compute_realized_metrics(initial_equity, &equity_curve)?;
        let latest = rebalance_history.last();
        let weights = latest.map_or_else(
            || zero_sleeve_weights(&all_sleeve_ids),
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

fn apply_cost_stress_to_snapshot(
    snap: &TradeUnitSnapshot,
    spec: &CostStressSpec,
) -> Result<TradeUnitSnapshot, InvestmentError> {
    let stressed_cost = stress_round_trip_cost_for_contracts(
        spec,
        snap.n_legs,
        snap.gross_leg_premium_entry,
        snap.gross_leg_premium_exit,
        1,
    )
    .map_err(InvestmentError::CostModel)?;
    let delta_cost = snap.trading_costs - stressed_cost;
    let mut out = snap.clone();
    out.trading_costs = stressed_cost;
    out.net_pnl = snap.gross_pnl - stressed_cost;
    out.total_pnl_with_hedge = snap.total_pnl_with_hedge.map(|t| t + delta_cost);
    if let Some(ref mut marks) = out.daily_marks {
        if let Some(exit_mark) = marks.iter_mut().rev().find(|m| m.date == out.exit_date) {
            exit_mark.daily_mtm_pnl += delta_cost;
            if let Some(ref mut opt_mtm) = exit_mark.option_daily_mtm_pnl {
                *opt_mtm += delta_cost;
            }
        }
    }
    Ok(out)
}

fn evaluate_and_screen_sleeves(
    evaluator: &PureSignalEvaluator,
    sleeves: &[&SleeveInput],
    ps_cfg: &PureSignalConfig,
    config: &PortfolioAllocatorConfig,
) -> Result<
    (
        BTreeMap<String, PureSignalReport>,
        Vec<SleeveScreeningOutcome>,
    ),
    InvestmentError,
> {
    let mut prelim_cfg = ps_cfg.clone();
    prelim_cfg.trial_count = sleeves.len().max(1);
    prelim_cfg.sr_variance_across_trials = None;

    let mut prelim_reports: BTreeMap<String, PureSignalReport> = BTreeMap::new();
    let mut sharpes = Vec::new();
    for sleeve in sleeves {
        if sleeve.snapshots.is_empty() {
            continue;
        }
        let rep = evaluator.evaluate_snapshots(&sleeve.snapshots, &prelim_cfg)?;
        if let Some(sr) = rep
            .min_capital_dist
            .as_ref()
            .and_then(|d| d.per_trade_sharpe)
            .filter(|v| v.is_finite())
        {
            sharpes.push(sr);
        }
        prelim_reports.insert(sleeve.spec.sleeve_id.clone(), rep);
    }

    let final_reports = if let Some(sr_var) = cross_trial_sr_variance(&sharpes) {
        let mut dsr_cfg = prelim_cfg;
        dsr_cfg.sr_variance_across_trials = Some(sr_var);
        let mut map = BTreeMap::new();
        for sleeve in sleeves {
            if sleeve.snapshots.is_empty() {
                continue;
            }
            let rep = evaluator.evaluate_snapshots(&sleeve.snapshots, &dsr_cfg)?;
            map.insert(sleeve.spec.sleeve_id.clone(), rep);
        }
        map
    } else {
        prelim_reports
    };

    let mut outcomes = Vec::with_capacity(sleeves.len());
    for sleeve in sleeves {
        let outcome = screen_from_report(
            sleeve,
            final_reports.get(sleeve.spec.sleeve_id.as_str()),
            config,
        );
        outcomes.push(outcome);
    }
    Ok((final_reports, outcomes))
}

fn screen_from_report(
    sleeve: &SleeveInput,
    report_opt: Option<&PureSignalReport>,
    config: &PortfolioAllocatorConfig,
) -> SleeveScreeningOutcome {
    let Some(report) = report_opt else {
        let reasons = vec!["no_trades".to_string()];
        let (qualified, warnings) = if config.screening.diagnostic_pass_all {
            (
                true,
                vec![format!(
                    "diagnostic_pass_all: sleeve '{}' retained despite failed gates: {}",
                    sleeve.spec.sleeve_id,
                    reasons.join("; ")
                )],
            )
        } else {
            (false, Vec::new())
        };
        return SleeveScreeningOutcome {
            sleeve: sleeve.spec.clone(),
            qualified,
            reasons,
            warnings,
            n_clean: 0,
            n_active_dates: 0,
            net_mean_return: None,
            pure_print_mean_return: None,
            psr_vs_zero: None,
            dsr: None,
        };
    };

    let n_clean = report.hygiene_audit.clean_trades;
    let n_active_dates = report.calendar_book.as_ref().map_or(0, |cb| cb.active_days);
    // Working snapshots already incorporate config.cost_stress_spec when present.
    let net_mean_return = report.min_capital_dist.as_ref().map(|d| d.mean);
    let pure_print_mean_return = report.pure_print_min_capital_dist.as_ref().map(|d| d.mean);
    let psr_vs_zero = report.inference.psr_vs_zero;
    let dsr = report.inference.dsr;

    let mut reasons = Vec::new();
    let gates = &config.screening;
    if n_clean < gates.min_clean_trades {
        reasons.push(format!(
            "n_clean ({n_clean}) < min_clean_trades ({})",
            gates.min_clean_trades
        ));
    }
    if n_active_dates < gates.min_active_dates {
        reasons.push(format!(
            "n_active_dates ({n_active_dates}) < min_active_dates ({})",
            gates.min_active_dates
        ));
    }
    if gates.require_positive_net_mean {
        match net_mean_return {
            Some(m) if m > 0.0 => {}
            Some(m) => reasons.push(format!(
                "net_mean_return ({m:.6}) <= 0 under configured cost scenario"
            )),
            None => reasons.push("net_mean_return unavailable".to_string()),
        }
    }
    if gates.require_positive_pure_print_mean {
        match pure_print_mean_return {
            Some(m) if m > 0.0 => {}
            Some(m) => reasons.push(format!("pure_print_mean_return ({m:.6}) <= 0")),
            None => reasons.push("pure_print_mean_return unavailable".to_string()),
        }
    }
    if let Some(min_psr) = gates.min_psr {
        match psr_vs_zero {
            Some(p) if p >= min_psr => {}
            Some(p) => reasons.push(format!("psr_vs_zero ({p:.4}) < min_psr ({min_psr:.4})")),
            None => reasons.push(format!("psr_vs_zero unavailable (< min_psr {min_psr:.4})")),
        }
    }
    if let Some(min_dsr) = gates.min_dsr {
        match dsr {
            Some(d) if d >= min_dsr => {}
            Some(d) => reasons.push(format!("dsr ({d:.4}) < min_dsr ({min_dsr:.4})")),
            None => reasons.push(format!("dsr unavailable (< min_dsr {min_dsr:.4})")),
        }
    }

    let (qualified, warnings) = if reasons.is_empty() {
        (true, Vec::new())
    } else if gates.diagnostic_pass_all {
        (
            true,
            vec![format!(
                "diagnostic_pass_all: sleeve '{}' retained despite failed gates: {}",
                sleeve.spec.sleeve_id,
                reasons.join("; ")
            )],
        )
    } else {
        (false, Vec::new())
    };

    SleeveScreeningOutcome {
        sleeve: sleeve.spec.clone(),
        qualified,
        reasons,
        warnings,
        n_clean,
        n_active_dates,
        net_mean_return,
        pure_print_mean_return,
        psr_vs_zero,
        dsr,
    }
}

fn active_date_bounds(sleeves: &[&SleeveInput]) -> (Option<NaiveDate>, Option<NaiveDate>) {
    let mut min_d: Option<NaiveDate> = None;
    let mut max_d: Option<NaiveDate> = None;
    for sleeve in sleeves {
        for snap in &sleeve.snapshots {
            min_d = Some(min_d.map_or(snap.entry_date, |d| d.min(snap.entry_date)));
            max_d = Some(max_d.map_or(snap.exit_date, |d| d.max(snap.exit_date)));
        }
    }
    (min_d, max_d)
}

fn align_calendar_series(reports: &[(&str, &PureSignalReport)]) -> Option<AlignedSeries> {
    if reports.is_empty() {
        return None;
    }

    let mut sleeve_ids = Vec::with_capacity(reports.len());
    let mut maps: Vec<BTreeMap<NaiveDate, f64>> = Vec::with_capacity(reports.len());
    let mut union_dates: BTreeSet<NaiveDate> = BTreeSet::new();
    let mut mode_acc: Option<CalendarSeriesMode> = None;

    for &(sleeve_id, report) in reports {
        let Some(cb) = report.calendar_book.as_ref() else {
            continue;
        };
        if cb.series.is_empty() {
            continue;
        }
        sleeve_ids.push(sleeve_id.to_string());
        mode_acc = Some(match mode_acc {
            None => cb.series_mode,
            Some(prev) if prev == cb.series_mode => prev,
            Some(_) => CalendarSeriesMode::Mixed,
        });
        let mut day_map = BTreeMap::new();
        for pt in &cb.series {
            if pt.slot_capacity_return.is_finite() {
                day_map.insert(pt.date, pt.slot_capacity_return);
                union_dates.insert(pt.date);
            }
        }
        maps.push(day_map);
    }

    if sleeve_ids.is_empty() || union_dates.is_empty() {
        return None;
    }

    let series_mode = mode_acc.unwrap_or(CalendarSeriesMode::Mixed);
    let dates: Vec<NaiveDate> = union_dates.into_iter().collect();
    let mut matrix = Vec::with_capacity(dates.len());
    for &d in &dates {
        let row: Vec<f64> = maps
            .iter()
            .map(|m| m.get(&d).copied().unwrap_or(0.0))
            .collect();
        matrix.push(row);
    }

    Some(AlignedSeries {
        sleeve_ids,
        dates,
        matrix,
        series_mode,
    })
}

fn filter_nonzero_variance_series(
    aligned: &AlignedSeries,
    context_label: &str,
) -> (Option<AlignedSeries>, Vec<String>) {
    let t = aligned.matrix.len();
    if t < 2 {
        return (None, Vec::new());
    }
    let m = aligned.sleeve_ids.len();
    let mut keep_indices = Vec::new();
    let mut warnings = Vec::new();

    for j in 0..m {
        let col: Vec<f64> = aligned.matrix.iter().map(|row| row[j]).collect();
        let mu = col.iter().sum::<f64>() / t as f64;
        let mle_var = col.iter().map(|v| (v - mu) * (v - mu)).sum::<f64>() / t as f64;
        if mle_var > MIN_VARIANCE_EPS {
            keep_indices.push(j);
        } else {
            warnings.push(format!(
                "{context_label}: sleeve '{}' has zero variance ({mle_var:.3e}); excluded from covariance estimation (weight 0.0).",
                aligned.sleeve_ids[j]
            ));
        }
    }

    if keep_indices.is_empty() {
        return (None, warnings);
    }

    let sleeve_ids: Vec<String> = keep_indices
        .iter()
        .map(|&j| aligned.sleeve_ids[j].clone())
        .collect();
    let matrix: Vec<Vec<f64>> = aligned
        .matrix
        .iter()
        .map(|row| keep_indices.iter().map(|&j| row[j]).collect())
        .collect();

    (
        Some(AlignedSeries {
            sleeve_ids,
            dates: aligned.dates.clone(),
            matrix,
            series_mode: aligned.series_mode,
        }),
        warnings,
    )
}

fn compute_dependence_matrix(
    aligned: &AlignedSeries,
) -> Result<(DependenceMatrix, Vec<Vec<f64>>), InvestmentError> {
    let lw = ledoit_wolf_constant_corr(&aligned.matrix)?;
    let downside = downside_correlation_matrix(&aligned.matrix)?;
    let shrunk = lw.shrunk_covariance.clone();
    Ok((
        DependenceMatrix {
            sleeve_ids: aligned.sleeve_ids.clone(),
            n_observations: aligned.dates.len(),
            shrinkage_intensity: lw.shrinkage_intensity,
            sample_covariance: lw.sample_covariance,
            shrunk_covariance: lw.shrunk_covariance,
            correlation: lw.correlation,
            downside_correlation: downside,
        },
        shrunk,
    ))
}

fn rebalance_boundaries(trading_days: &[NaiveDate], cadence: RebalanceCadence) -> Vec<NaiveDate> {
    let Some(&first) = trading_days.first() else {
        return Vec::new();
    };
    match cadence {
        RebalanceCadence::StaticDiagnostic => vec![first],
        RebalanceCadence::Monthly => {
            let mut seen = BTreeSet::new();
            let mut out = Vec::new();
            for &d in trading_days {
                if seen.insert((d.year(), d.month())) {
                    out.push(d);
                }
            }
            out
        }
        RebalanceCadence::Quarterly => {
            let mut seen = BTreeSet::new();
            let mut out = Vec::new();
            for &d in trading_days {
                let q = (d.month() - 1) / 3;
                if seen.insert((d.year(), q)) {
                    out.push(d);
                }
            }
            out
        }
    }
}

fn portfolio_vol_and_dr(cov: &[Vec<f64>], weights: &[f64]) -> (Option<f64>, Option<f64>) {
    let m = cov.len();
    if weights.len() != m {
        return (None, None);
    }
    let weighted_vol_sum: f64 = (0..m).map(|i| weights[i] * cov[i][i].max(0.0).sqrt()).sum();
    let mut port_var = 0.0;
    for i in 0..m {
        for j in 0..m {
            port_var += weights[i] * weights[j] * cov[i][j];
        }
    }
    if !port_var.is_finite() || port_var <= 1e-24 {
        return (None, None);
    }
    let port_vol_daily = port_var.sqrt();
    let port_ann_vol = port_vol_daily * TRADING_DAYS_PER_YEAR.sqrt();
    let dr = (weighted_vol_sum / port_vol_daily).max(1.0);
    (
        port_ann_vol.is_finite().then_some(port_ann_vol),
        dr.is_finite().then_some(dr),
    )
}

fn optimize_weights(
    policy: &AllocationPolicy,
    returns_matrix: &[Vec<f64>],
    cov: &[Vec<f64>],
    max_sleeve_weight: Option<f64>,
) -> Result<Vec<f64>, InvestmentError> {
    let m = cov.len();
    let raw = match policy {
        AllocationPolicy::EqualWeight => equal_weight(m, max_sleeve_weight)?,
        AllocationPolicy::InverseVolatility => inverse_volatility(cov, max_sleeve_weight)?,
        AllocationPolicy::EqualRiskContribution => equal_risk_contribution(cov, max_sleeve_weight)?,
        AllocationPolicy::ShrinkageMeanVariance { risk_aversion } => {
            shrinkage_mean_variance(returns_matrix, cov, *risk_aversion, max_sleeve_weight)?
        }
        AllocationPolicy::CvarConstrained { alpha, max_cvar } => {
            cvar_constrained_allocation(returns_matrix, cov, *alpha, *max_cvar, max_sleeve_weight)?
        }
    };

    let w_max = max_sleeve_weight.unwrap_or(1.0);
    let mut sum = 0.0;
    let mut out = Vec::with_capacity(m);
    for wi in raw {
        if !wi.is_finite() || wi < -WEIGHT_SUM_TOL || wi > w_max + WEIGHT_SUM_TOL {
            return Err(InvestmentError::Optimization(format!(
                "optimizer produced out-of-bounds weight {wi}"
            )));
        }
        let clamped = wi.clamp(0.0, w_max);
        sum += clamped;
        out.push(clamped);
    }
    if sum > 1.0 + WEIGHT_SUM_TOL {
        return Err(InvestmentError::Optimization(format!(
            "optimizer produced leverage weight sum {sum} > 1.0"
        )));
    }
    if sum > 1.0 {
        for wi in &mut out {
            *wi /= sum;
        }
    }
    Ok(out)
}

fn zero_sleeve_weights(all_ids: &[String]) -> Vec<SleeveWeight> {
    all_ids
        .iter()
        .map(|id| SleeveWeight {
            sleeve_id: id.clone(),
            weight: 0.0,
            allocated_equity: Decimal::ZERO,
            standalone_ann_vol: None,
            risk_contribution_pct: None,
        })
        .collect()
}

struct WindowWeightContext<'a> {
    rebalance_date: NaiveDate,
    window_end_exclusive: Option<NaiveDate>,
    initial_equity: Decimal,
    config: &'a PortfolioAllocatorConfig,
}

fn estimate_window_weights(
    all_sleeve_ids: &[String],
    aligned: Option<&AlignedSeries>,
    cov: Option<&[Vec<f64>]>,
    ctx: WindowWeightContext<'_>,
    warnings: &mut Vec<String>,
) -> Result<RebalanceWeightRecord, InvestmentError> {
    let WindowWeightContext {
        rebalance_date,
        window_end_exclusive,
        initial_equity,
        config,
    } = ctx;

    let (Some(aligned), Some(cov)) = (aligned, cov) else {
        if let Some(end_excl) = window_end_exclusive {
            warnings.push(format!(
                "Walk-forward window at {rebalance_date}: insufficient qualified history strictly before {end_excl}; holding cash."
            ));
        } else {
            warnings.push(format!(
                "Rebalance at {rebalance_date}: covariance unavailable; holding cash."
            ));
        }
        return Ok(RebalanceWeightRecord {
            rebalance_date,
            window_end_exclusive,
            n_observations: aligned.map_or(0, |a| a.dates.len()),
            weights: zero_sleeve_weights(all_sleeve_ids),
            portfolio_ann_vol: None,
            diversification_ratio: None,
            cash_weight: 1.0,
        });
    };

    let sub_weights = optimize_weights(
        &config.policy,
        &aligned.matrix,
        cov,
        config.max_sleeve_weight,
    )?;
    let rcs = risk_contributions(cov, &sub_weights).ok();
    let (portfolio_ann_vol, diversification_ratio) = portfolio_vol_and_dr(cov, &sub_weights);
    let weight_sum: f64 = sub_weights.iter().sum();
    let cash_weight = (1.0 - weight_sum).max(0.0);

    let mut by_id: BTreeMap<&str, SleeveWeight> = BTreeMap::new();
    for (idx, id) in aligned.sleeve_ids.iter().enumerate() {
        let w = sub_weights[idx];
        let weight_dec = decimal_from_f64(w, "allocated_equity_weight")?;
        let allocated_equity =
            initial_equity
                .checked_mul(weight_dec)
                .ok_or(InvestmentError::NumericOverflow {
                    context: "allocated_equity",
                })?;
        let standalone_ann_vol = Some(cov[idx][idx].max(0.0).sqrt() * TRADING_DAYS_PER_YEAR.sqrt());
        let risk_contribution_pct = rcs.as_ref().map(|r| r[idx] * 100.0);
        by_id.insert(
            id.as_str(),
            SleeveWeight {
                sleeve_id: id.clone(),
                weight: w,
                allocated_equity,
                standalone_ann_vol,
                risk_contribution_pct,
            },
        );
    }

    let weights: Vec<SleeveWeight> = all_sleeve_ids
        .iter()
        .map(|id| {
            by_id.get(id.as_str()).cloned().unwrap_or(SleeveWeight {
                sleeve_id: id.clone(),
                weight: 0.0,
                allocated_equity: Decimal::ZERO,
                standalone_ann_vol: None,
                risk_contribution_pct: None,
            })
        })
        .collect();

    Ok(RebalanceWeightRecord {
        rebalance_date,
        window_end_exclusive,
        n_observations: aligned.dates.len(),
        weights,
        portfolio_ann_vol,
        diversification_ratio,
        cash_weight,
    })
}

fn can_use_marks(snap: &TradeUnitSnapshot, include_hedge_pnl: bool) -> bool {
    let Some(marks) = snap.daily_marks.as_ref().filter(|m| !m.is_empty()) else {
        return false;
    };
    if include_hedge_pnl {
        return true;
    }
    let has_opt_breakdown = marks.iter().all(|m| m.option_daily_mtm_pnl.is_some());
    let has_nonzero_hedge = marks.iter().any(|m| m.hedge_cum_pnl != Decimal::ZERO)
        || snap.hedge_pnl.is_some_and(|h| h != Decimal::ZERO)
        || snap.total_pnl_with_hedge.is_some_and(|t| t != snap.net_pnl);
    has_opt_breakdown || !has_nonzero_hedge
}

fn active_rebalance_index(history: &[RebalanceWeightRecord], date: NaiveDate) -> Option<usize> {
    history.iter().rposition(|r| r.rebalance_date <= date)
}

fn unit_pnl(snap: &TradeUnitSnapshot, include_hedge_pnl: bool) -> Decimal {
    if include_hedge_pnl {
        snap.total_pnl_with_hedge.unwrap_or(snap.net_pnl)
    } else {
        snap.net_pnl
    }
}

fn scale_trade_pnl(
    snap: &TradeUnitSnapshot,
    contracts: u32,
    include_hedge_pnl: bool,
) -> (Decimal, Decimal, Decimal) {
    let q = Decimal::from(contracts);
    let unit_net = unit_pnl(snap, include_hedge_pnl);
    let unit_gross = if include_hedge_pnl {
        unit_net + snap.trading_costs
    } else {
        snap.gross_pnl
    };
    let scaled_gross = unit_gross * q;
    let scaled_costs = (unit_gross - unit_net) * q;
    (scaled_gross, scaled_costs, unit_net * q)
}

struct SleeveLedgerStats {
    realized_pnl: Decimal,
    trades_executed: usize,
    trades_skipped_min_lot: usize,
    trades_skipped_bpr: usize,
}

fn simulate_unified_ledger(
    all_sleeves: &[&SleeveInput],
    rebalance_history: &mut [RebalanceWeightRecord],
    initial_equity: Decimal,
    config: &PortfolioAllocatorConfig,
) -> Result<
    (
        Vec<EquityCurvePoint>,
        Vec<SizedTradeRecord>,
        Vec<SizingDecision>,
        Vec<SleeveAttribution>,
        Decimal,
    ),
    InvestmentError,
> {
    let risk_estimator =
        UnitRiskEstimator::new(config.risk_free_rate).map_err(InvestmentError::InvalidConfig)?;
    let sizer = PositionSizer;

    let mut exits_by_ts: BTreeMap<DateTime<Utc>, Vec<String>> = BTreeMap::new();
    let mut entries_by_ts: BTreeMap<DateTime<Utc>, BTreeMap<String, Vec<&TradeUnitSnapshot>>> =
        BTreeMap::new();
    let mut all_timestamps: BTreeSet<DateTime<Utc>> = BTreeSet::new();
    let mut min_date: Option<NaiveDate> = None;
    let mut max_date: Option<NaiveDate> = None;

    for sleeve in all_sleeves {
        for snap in &sleeve.snapshots {
            entries_by_ts
                .entry(snap.entry_time)
                .or_default()
                .entry(sleeve.spec.sleeve_id.clone())
                .or_default()
                .push(snap);
            exits_by_ts
                .entry(snap.exit_time)
                .or_default()
                .push(snap.trade_id.clone());
            all_timestamps.insert(snap.entry_time);
            all_timestamps.insert(snap.exit_time);
            min_date = Some(min_date.map_or(snap.entry_date, |d| d.min(snap.entry_date)));
            max_date = Some(max_date.map_or(snap.exit_date, |d| d.max(snap.exit_date)));
        }
    }

    let mut all_dates: BTreeSet<NaiveDate> = match (min_date, max_date) {
        (Some(lo), Some(hi)) => TradingCalendar::trading_days_between(lo, hi).collect(),
        _ => BTreeSet::new(),
    };
    for ts in &all_timestamps {
        all_dates.insert(ts.with_timezone(&EASTERN).date_naive());
    }

    let mut equity = initial_equity;
    let mut peak_equity = initial_equity;
    let mut prev_eod_equity = initial_equity;
    let mut stamped_rebals: Vec<bool> = vec![false; rebalance_history.len()];
    let mut open_positions: BTreeMap<String, OpenPortfolioPosition<'_>> = BTreeMap::new();
    let mut pending_history: BTreeMap<String, (String, ClosedUnitReturn)> = BTreeMap::new();
    let mut closed_by_sleeve: BTreeMap<String, Vec<ClosedUnitReturn>> = BTreeMap::new();
    let mut sleeve_stats: BTreeMap<String, SleeveLedgerStats> = all_sleeves
        .iter()
        .map(|s| {
            (
                s.spec.sleeve_id.clone(),
                SleeveLedgerStats {
                    realized_pnl: Decimal::ZERO,
                    trades_executed: 0,
                    trades_skipped_min_lot: 0,
                    trades_skipped_bpr: 0,
                },
            )
        })
        .collect();

    let mut decisions: Vec<SizingDecision> = Vec::new();
    let mut sized_trades: Vec<SizedTradeRecord> = Vec::new();
    let mut equity_curve: Vec<EquityCurvePoint> = Vec::with_capacity(all_dates.len());
    let mut ts_iter = all_timestamps.into_iter().peekable();

    for &date in &all_dates {
        // Stamp live rebalance equity when reaching each rebalance boundary for the first time.
        if let Some(idx) = active_rebalance_index(rebalance_history, date) {
            if !stamped_rebals[idx] {
                for sw in &mut rebalance_history[idx].weights {
                    let weight_dec = decimal_from_f64(sw.weight, "rebalance_strategy_weight")?;
                    sw.allocated_equity =
                        equity
                            .checked_mul(weight_dec)
                            .ok_or(InvestmentError::NumericOverflow {
                                context: "rebalance_allocated_equity",
                            })?;
                }
                stamped_rebals[idx] = true;
            }
        }

        while let Some(&ts) = ts_iter.peek() {
            if ts.with_timezone(&EASTERN).date_naive() > date {
                break;
            }
            ts_iter.next();

            // 1. Process ALL EXITS first across all sleeves (sorted by trade_id).
            if let Some(exiting_ids) = exits_by_ts.get(&ts) {
                let mut sorted_exits = exiting_ids.clone();
                sorted_exits.sort();
                for id in sorted_exits {
                    if let Some(pos) = open_positions.remove(&id) {
                        let delta = pos.scaled_net_pnl - pos.cum_mtm_booked;
                        equity += delta;
                        if let Some(st) = sleeve_stats.get_mut(&pos.sleeve_id) {
                            st.realized_pnl += delta;
                        }
                    }
                    if let Some((sleeve_id, hist)) = pending_history.remove(&id) {
                        closed_by_sleeve.entry(sleeve_id).or_default().push(hist);
                    }
                }
            }

            // 2. Process ENTRIES grouped by canonical sleeve order.
            //    Zero-duration trade P&L is deferred until all sleeves at `ts` finish sizing
            //    so multi-sleeve simultaneous entries remain strictly permutation-symmetric.
            if let Some(entries_by_sleeve) = entries_by_ts.get(&ts) {
                let active_rebal = active_rebalance_index(rebalance_history, date)
                    .map(|idx| &rebalance_history[idx]);
                let weight_map: BTreeMap<&str, &SleeveWeight> = active_rebal
                    .map(|r| {
                        r.weights
                            .iter()
                            .map(|sw| (sw.sleeve_id.as_str(), sw))
                            .collect()
                    })
                    .unwrap_or_default();
                let sum_w: f64 = active_rebal
                    .map(|r| r.weights.iter().map(|sw| sw.weight).sum())
                    .unwrap_or(0.0);
                let port_ann_vol = active_rebal.and_then(|r| r.portfolio_ann_vol);

                let equity_f64 = money_f64(equity, "equity")?.max(0.0);
                let global_bpr_used: f64 = open_positions
                    .values()
                    .map(|p| money_f64(p.capital_committed, "bpr_used"))
                    .sum::<Result<f64, _>>()?;
                let global_bpr_cap = equity_f64 * config.max_bpr_utilization;
                let global_rem_bpr = (global_bpr_cap - global_bpr_used).max(0.0);

                let mut sleeve_bpr_used: BTreeMap<&str, f64> = BTreeMap::new();
                for pos in open_positions.values() {
                    *sleeve_bpr_used.entry(pos.sleeve_id.as_str()).or_insert(0.0) +=
                        money_f64(pos.capital_committed, "sleeve_bpr_used")?;
                }
                let raw_sleeve_rem: BTreeMap<String, f64> = entries_by_sleeve
                    .keys()
                    .map(|sid| {
                        let w = weight_map.get(sid.as_str()).map_or(0.0, |sw| sw.weight);
                        let cap = global_bpr_cap * w;
                        let used = sleeve_bpr_used.get(sid.as_str()).copied().unwrap_or(0.0);
                        (sid.clone(), (cap - used).max(0.0))
                    })
                    .collect();
                let sum_raw_rem: f64 = raw_sleeve_rem.values().sum();
                let pool_scale = if sum_raw_rem > global_rem_bpr && sum_raw_rem > 0.0 {
                    global_rem_bpr / sum_raw_rem
                } else {
                    1.0
                };

                let mut batch_zero_dur_pnl = Decimal::ZERO;

                for (sleeve_id, snaps) in entries_by_sleeve {
                    let mut sorted_batch = snaps.clone();
                    sorted_batch.sort_by(|a, b| {
                        a.symbol
                            .cmp(&b.symbol)
                            .then_with(|| a.trade_id.cmp(&b.trade_id))
                    });

                    let sw_opt = weight_map.get(sleeve_id.as_str()).copied();
                    let w_s = sw_opt.map_or(0.0, |sw| sw.weight);
                    let weight_dec = decimal_from_f64(w_s, "strategy_weight")?;
                    let sleeve_equity =
                        equity
                            .checked_mul(weight_dec)
                            .ok_or(InvestmentError::NumericOverflow {
                                context: "strategy_equity",
                            })?;
                    let sleeve_avail_bpr_f64 =
                        raw_sleeve_rem.get(sleeve_id).copied().unwrap_or(0.0) * pool_scale;
                    let sleeve_avail_bpr =
                        decimal_from_f64(sleeve_avail_bpr_f64, "strategy_avail_bpr")?;

                    // Portfolio Risk Overlay (C4):
                    //   sigma_s^target = (sum_j w_j) * sigma_port^* * (sigma_s / sigma_port)
                    // Preserves exact ERC/IVP/MV/CVaR risk-contribution ratios and deleverages linearly when sum_w < 1.
                    let sleeve_target_vol =
                        match (port_ann_vol, sw_opt.and_then(|sw| sw.standalone_ann_vol)) {
                            (Some(pv), Some(sv)) if pv > 1e-12 && sv > 0.0 && sum_w > 0.0 => {
                                sum_w * config.target_ann_vol * (sv / pv)
                            }
                            _ => config.target_ann_vol * sum_w.max(1e-12),
                        };
                    // Scale single-trade BPR cap consistently as a fraction of total portfolio equity E_t (m3).
                    let sleeve_single_bpr_pct = if w_s > 0.0 {
                        (config.max_single_trade_bpr_pct / w_s).min(config.max_bpr_utilization)
                    } else {
                        config.max_single_trade_bpr_pct
                    };
                    let sleeve_policy = RiskTargetPolicy::TargetAnnualizedVol {
                        target_ann_vol: sleeve_target_vol.max(1e-12),
                        assumed_pairwise_corr: config.assumed_pairwise_corr,
                        max_bpr_utilization: config.max_bpr_utilization,
                        max_single_trade_bpr_pct: sleeve_single_bpr_pct,
                        stress_to_sigma_divisor: config.stress_to_sigma_divisor,
                        max_contracts_per_trade: config.max_contracts_per_trade,
                    };
                    let sleeve_open_count = open_positions
                        .values()
                        .filter(|p| p.sleeve_id == *sleeve_id)
                        .count();
                    let prior_closed = closed_by_sleeve
                        .get(sleeve_id)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);

                    let prepared: Vec<(
                        &TradeUnitSnapshot,
                        bool,
                        Option<Decimal>,
                        Option<UnitRiskEstimate>,
                    )> = sorted_batch
                        .iter()
                        .map(|&snap| {
                            let flags = entry_hygiene_flags_for_snapshot(
                                snap,
                                config.pure_signal_config.min_capital_floor,
                            );
                            let is_clean = flags.is_empty();
                            let min_cap = compute_entry_min_capital_floor(snap);
                            let est = if is_clean {
                                risk_estimator.estimate_from_snapshot(
                                    snap,
                                    config.unit_risk_measure,
                                    min_cap,
                                    prior_closed,
                                )
                            } else {
                                None
                            };
                            (snap, is_clean, min_cap, est)
                        })
                        .collect();

                    let k_hat =
                        (sleeve_open_count + prepared.iter().filter(|p| p.1).count()).max(1) as f64;
                    let k_eff = k_hat * (1.0 + (k_hat - 1.0) * config.assumed_pairwise_corr);

                    let batch_decisions = if w_s <= 0.0 || sleeve_equity <= Decimal::ZERO {
                        prepared
                            .iter()
                            .map(|&(snap, is_clean, min_cap, est)| {
                                let skip_reason = if !is_clean {
                                    Some(SkipReason::HygieneExcluded)
                                } else {
                                    Some(SkipReason::ZeroAllocationWeight)
                                };
                                let dec = SizingDecision {
                                    trade_id: snap.trade_id.clone(),
                                    entry_time: snap.entry_time,
                                    equity_at_entry: sleeve_equity,
                                    unit_min_capital: min_cap,
                                    unit_risk_estimate: est.map(|e| e.amount),
                                    risk_estimate_source: est.map(|e| e.source),
                                    continuous_contracts: Some(0.0),
                                    risk_limited_contracts: 0,
                                    bpr_limited_contracts: 0,
                                    final_contracts: 0,
                                    skip_reason,
                                };
                                (snap, dec, min_cap, is_clean)
                            })
                            .collect::<Vec<_>>()
                    } else {
                        size_sleeve_batch(
                            &prepared,
                            &sleeve_policy,
                            &sizer,
                            sleeve_equity,
                            sleeve_avail_bpr,
                            k_eff,
                            config.entry_ordering,
                        )
                    };

                    for (snap, decision, unit_min_cap, is_entry_clean) in batch_decisions {
                        let q = decision.final_contracts;
                        let unit_history = if is_entry_clean {
                            unit_min_cap.and_then(|c_min| {
                                let pnl_f = unit_pnl(snap, config.include_hedge_pnl).to_f64()?;
                                let cap_f = c_min.to_f64()?;
                                (pnl_f.is_finite() && cap_f.is_finite() && cap_f > 0.0).then_some(
                                    ClosedUnitReturn {
                                        unit_return: pnl_f / cap_f,
                                        hold_trading_days: snap.hold_trading_days,
                                    },
                                )
                            })
                        } else {
                            None
                        };

                        if let Some(st) = sleeve_stats.get_mut(sleeve_id) {
                            match decision.skip_reason {
                                None if q > 0 => st.trades_executed += 1,
                                Some(SkipReason::MinLotExceedsRiskBudget) => {
                                    st.trades_skipped_min_lot += 1;
                                }
                                Some(SkipReason::InsufficientBpr) => {
                                    st.trades_skipped_bpr += 1;
                                }
                                _ => {}
                            }
                        }

                        if q > 0 {
                            let c_min = unit_min_cap.ok_or_else(|| {
                                InvestmentError::MissingRequiredField {
                                    field: "unit_min_capital",
                                    trade_id: snap.trade_id.clone(),
                                }
                            })?;
                            let (scaled_gross, scaled_costs, scaled_net) =
                                scale_trade_pnl(snap, q, config.include_hedge_pnl);
                            let capital_committed = c_min * Decimal::from(q);

                            sized_trades.push(SizedTradeRecord {
                                trade_id: snap.trade_id.clone(),
                                symbol: snap.symbol.clone(),
                                vehicle_id: snap.vehicle_id.clone(),
                                entry_time: snap.entry_time,
                                exit_time: snap.exit_time,
                                decision: decision.clone(),
                                scaled_gross_pnl: scaled_gross,
                                scaled_trading_costs: scaled_costs,
                                scaled_net_pnl: scaled_net,
                                capital_committed,
                            });

                            if snap.exit_time == ts {
                                batch_zero_dur_pnl += scaled_net;
                                if let Some(st) = sleeve_stats.get_mut(sleeve_id) {
                                    st.realized_pnl += scaled_net;
                                }
                                if let Some(hist) = unit_history {
                                    closed_by_sleeve
                                        .entry(sleeve_id.clone())
                                        .or_default()
                                        .push(hist);
                                }
                            } else {
                                let has_marks = can_use_marks(snap, config.include_hedge_pnl);
                                open_positions.insert(
                                    snap.trade_id.clone(),
                                    OpenPortfolioPosition {
                                        sleeve_id: sleeve_id.clone(),
                                        snapshot: snap,
                                        contracts: q,
                                        capital_committed,
                                        scaled_net_pnl: scaled_net,
                                        cum_mtm_booked: Decimal::ZERO,
                                        has_marks,
                                        mark_cursor: 0,
                                    },
                                );
                                if let Some(hist) = unit_history {
                                    pending_history
                                        .insert(snap.trade_id.clone(), (sleeve_id.clone(), hist));
                                }
                            }
                        } else if let Some(hist) = unit_history {
                            if snap.exit_time == ts {
                                closed_by_sleeve
                                    .entry(sleeve_id.clone())
                                    .or_default()
                                    .push(hist);
                            } else {
                                pending_history
                                    .insert(snap.trade_id.clone(), (sleeve_id.clone(), hist));
                            }
                        }
                        decisions.push(decision);
                    }
                }

                // Apply deferred zero-duration realized P&L after all sleeves at `ts` finished sizing.
                equity += batch_zero_dur_pnl;
            }
        }

        // Book daily MTM marks across all open positions.
        for pos in open_positions.values_mut() {
            if !pos.has_marks {
                continue;
            }
            if let Some(marks) = pos.snapshot.daily_marks.as_ref() {
                while pos.mark_cursor < marks.len() && marks[pos.mark_cursor].date <= date {
                    let mark = &marks[pos.mark_cursor];
                    let unit_mtm = if config.include_hedge_pnl {
                        mark.daily_mtm_pnl
                    } else {
                        mark.option_daily_mtm_pnl.unwrap_or(mark.daily_mtm_pnl)
                    };
                    let mtm = unit_mtm * Decimal::from(pos.contracts);
                    equity += mtm;
                    pos.cum_mtm_booked += mtm;
                    if let Some(st) = sleeve_stats.get_mut(&pos.sleeve_id) {
                        st.realized_pnl += mtm;
                    }
                    pos.mark_cursor += 1;
                }
            }
        }

        if TradingCalendar::is_trading_day(date) || all_dates.len() == 1 {
            if equity > peak_equity {
                peak_equity = equity;
            }
            let prev_f = money_f64(prev_eod_equity, "prev_eod_equity")?;
            let eq_f = money_f64(equity, "equity")?;
            let daily_return = if prev_f > 0.0 {
                Some((eq_f - prev_f) / prev_f)
            } else {
                None
            };
            let peak_f = money_f64(peak_equity, "peak_equity")?;
            let drawdown_pct = if peak_f > 0.0 {
                ((peak_f - eq_f) / peak_f * 100.0).max(0.0)
            } else {
                0.0
            };
            let bpr_used: Decimal = open_positions.values().map(|p| p.capital_committed).sum();
            let bpr_utilization_pct = if eq_f > 0.0 {
                money_f64(bpr_used, "bpr_used")? / eq_f * 100.0
            } else {
                0.0
            };
            equity_curve.push(EquityCurvePoint {
                date,
                equity,
                daily_return,
                drawdown_pct,
                open_positions: open_positions.len(),
                bpr_used,
                bpr_utilization_pct,
            });
            prev_eod_equity = equity;
        }
    }

    decisions.sort_by(|a, b| {
        a.entry_time
            .cmp(&b.entry_time)
            .then_with(|| a.trade_id.cmp(&b.trade_id))
    });
    sized_trades.sort_by(|a, b| {
        a.entry_time
            .cmp(&b.entry_time)
            .then_with(|| a.trade_id.cmp(&b.trade_id))
    });

    let init_f = money_f64(initial_equity, "initial_equity")?.max(1e-12);
    let attributions: Vec<SleeveAttribution> = all_sleeves
        .iter()
        .map(|s| {
            let st = sleeve_stats
                .get(s.spec.sleeve_id.as_str())
                .expect("sleeve stats initialized");
            let contrib_pct = money_f64(st.realized_pnl, "realized_pnl")? / init_f * 100.0;
            Ok(SleeveAttribution {
                sleeve_id: s.spec.sleeve_id.clone(),
                realized_pnl: st.realized_pnl,
                contribution_to_return_pct: contrib_pct,
                trades_executed: st.trades_executed,
                trades_skipped_min_lot: st.trades_skipped_min_lot,
                trades_skipped_bpr: st.trades_skipped_bpr,
            })
        })
        .collect::<Result<_, InvestmentError>>()?;

    Ok((equity_curve, sized_trades, decisions, attributions, equity))
}

fn size_sleeve_batch<'a>(
    prepared: &[(
        &'a TradeUnitSnapshot,
        bool,
        Option<Decimal>,
        Option<UnitRiskEstimate>,
    )],
    policy: &RiskTargetPolicy,
    sizer: &PositionSizer,
    sleeve_equity: Decimal,
    sleeve_avail_bpr: Decimal,
    k_eff: f64,
    ordering: EntryOrdering,
) -> Vec<(&'a TradeUnitSnapshot, SizingDecision, Option<Decimal>, bool)> {
    match ordering {
        EntryOrdering::EqualSharePreAllocate => {
            let n_elig = prepared.iter().filter(|p| p.1 && p.2.is_some()).count();
            let share_bpr = if n_elig > 0 {
                sleeve_avail_bpr / Decimal::from(n_elig as u64)
            } else {
                Decimal::ZERO
            };
            let mut results = Vec::with_capacity(prepared.len());
            let mut used_bpr = Decimal::ZERO;
            for &(snap, is_clean, min_cap, est) in prepared {
                let budget = SizingBudgetContext {
                    equity: sleeve_equity,
                    available_bpr: share_bpr,
                    available_risk_budget: None,
                    effective_concurrent_slots: k_eff,
                };
                let dec = sizer.decide(policy, snap, is_clean, min_cap, est, budget);
                if dec.final_contracts > 0 {
                    if let Some(c_min) = min_cap {
                        used_bpr += c_min * Decimal::from(dec.final_contracts);
                    }
                }
                results.push((snap, dec, min_cap, is_clean, est));
            }
            let mut rem_bpr = (sleeve_avail_bpr - used_bpr).max(Decimal::ZERO);
            if rem_bpr > Decimal::ZERO {
                let mut retry_indices: Vec<usize> = results
                    .iter()
                    .enumerate()
                    .filter(|(_, (_, dec, _, clean, _))| {
                        *clean && dec.skip_reason == Some(SkipReason::InsufficientBpr)
                    })
                    .map(|(i, _)| i)
                    .collect();
                retry_indices.sort_by(|&ia, &ib| {
                    let ca = results[ia].2.unwrap_or(Decimal::MAX);
                    let cb = results[ib].2.unwrap_or(Decimal::MAX);
                    ca.cmp(&cb)
                        .then_with(|| results[ia].0.trade_id.cmp(&results[ib].0.trade_id))
                });
                for idx in retry_indices {
                    let (snap, dec, min_cap, _, est) = &mut results[idx];
                    let budget = SizingBudgetContext {
                        equity: sleeve_equity,
                        available_bpr: rem_bpr,
                        available_risk_budget: None,
                        effective_concurrent_slots: k_eff,
                    };
                    let retry = sizer.decide(policy, snap, true, *min_cap, *est, budget);
                    if retry.final_contracts > 0 {
                        if let Some(c_min) = *min_cap {
                            rem_bpr = (rem_bpr - c_min * Decimal::from(retry.final_contracts))
                                .max(Decimal::ZERO);
                        }
                        *dec = retry;
                    }
                }
            }
            results
                .into_iter()
                .map(|(s, d, c, cl, _)| (s, d, c, cl))
                .collect()
        }
        EntryOrdering::Alphabetical | EntryOrdering::EntryScoreDesc => {
            let mut ordered = prepared.to_vec();
            if ordering == EntryOrdering::EntryScoreDesc {
                ordered.sort_by(|a, b| {
                    let sa = a.0.entry_score.unwrap_or(f64::NEG_INFINITY);
                    let sb = b.0.entry_score.unwrap_or(f64::NEG_INFINITY);
                    sb.total_cmp(&sa)
                        .then_with(|| a.0.symbol.cmp(&b.0.symbol))
                        .then_with(|| a.0.trade_id.cmp(&b.0.trade_id))
                });
            }
            let mut rem_bpr = sleeve_avail_bpr.max(Decimal::ZERO);
            let mut out = Vec::with_capacity(ordered.len());
            for (snap, is_clean, min_cap, est) in ordered {
                let budget = SizingBudgetContext {
                    equity: sleeve_equity,
                    available_bpr: rem_bpr,
                    available_risk_budget: None,
                    effective_concurrent_slots: k_eff,
                };
                let dec = sizer.decide(policy, snap, is_clean, min_cap, est, budget);
                if dec.final_contracts > 0 {
                    if let Some(c_min) = min_cap {
                        rem_bpr = (rem_bpr - c_min * Decimal::from(dec.final_contracts))
                            .max(Decimal::ZERO);
                    }
                }
                out.push((snap, dec, min_cap, is_clean));
            }
            out
        }
    }
}

fn compute_realized_metrics(
    initial_equity: Decimal,
    equity_curve: &[EquityCurvePoint],
) -> Result<PortfolioRealizedMetrics, InvestmentError> {
    let init_f = money_f64(initial_equity, "initial_equity")?;
    let final_f = match equity_curve.last() {
        Some(p) => money_f64(p.equity, "final_equity")?,
        None => init_f,
    };
    let total_return_pct = if init_f > 0.0 {
        (final_f - init_f) / init_f * 100.0
    } else {
        0.0
    };
    let daily_rets: Vec<f64> = equity_curve
        .iter()
        .filter_map(|p| p.daily_return)
        .filter(|r| r.is_finite())
        .collect();
    let ann_vol = sample_std(&daily_rets).map(|s| s * TRADING_DAYS_PER_YEAR.sqrt());
    let n_days = daily_rets.len();
    let cagr = if n_days > 0 && init_f > 0.0 && final_f > 0.0 {
        let v = (final_f / init_f).powf(TRADING_DAYS_PER_YEAR / n_days as f64) - 1.0;
        v.is_finite().then_some(v)
    } else {
        None
    };
    let ann_sharpe = match (mean(&daily_rets), sample_std(&daily_rets)) {
        (Some(mu), Some(s)) if s > 1e-12 * (1.0 + mu.abs()) => {
            let sr = (mu / s) * TRADING_DAYS_PER_YEAR.sqrt();
            sr.is_finite().then_some(sr)
        }
        _ => None,
    };
    let sortino = match (mean(&daily_rets), downside_deviation(&daily_rets, 0.0)) {
        (Some(mu), Some(dd)) if dd > 1e-12 * (1.0 + mu.abs()) => {
            let so = (mu / dd) * TRADING_DAYS_PER_YEAR.sqrt();
            so.is_finite().then_some(so)
        }
        _ => None,
    };
    let max_drawdown_pct = equity_curve
        .iter()
        .map(|p| p.drawdown_pct)
        .fold(0.0_f64, f64::max);
    let calmar = cagr.and_then(|c| {
        if max_drawdown_pct > 1e-9 {
            let ratio = (c * 100.0) / max_drawdown_pct;
            ratio.is_finite().then_some(ratio)
        } else {
            None
        }
    });
    let worst_day_pct = daily_rets
        .iter()
        .copied()
        .reduce(f64::min)
        .map(|w| w * 100.0);
    let mean_bpr_util_pct = if equity_curve.is_empty() {
        0.0
    } else {
        equity_curve
            .iter()
            .map(|p| p.bpr_utilization_pct)
            .sum::<f64>()
            / equity_curve.len() as f64
    };
    let peak_bpr_util_pct = equity_curve
        .iter()
        .map(|p| p.bpr_utilization_pct)
        .fold(0.0_f64, f64::max);

    Ok(PortfolioRealizedMetrics {
        total_return_pct,
        cagr,
        ann_vol,
        ann_sharpe,
        sortino,
        calmar,
        max_drawdown_pct,
        worst_day_pct,
        mean_bpr_util_pct,
        peak_bpr_util_pct,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use cs_domain::{StructureKind, TradeDirection};

    fn make_snap(
        id: &str,
        vehicle: &str,
        symbol: &str,
        entry_date: NaiveDate,
        exit_date: NaiveDate,
        gross_pnl: Decimal,
        cap_req: Decimal,
        stress: f64,
    ) -> TradeUnitSnapshot {
        let entry = Utc
            .with_ymd_and_hms(
                entry_date.year(),
                entry_date.month(),
                entry_date.day(),
                15,
                0,
                0,
            )
            .unwrap();
        let exit = Utc
            .with_ymd_and_hms(
                exit_date.year(),
                exit_date.month(),
                exit_date.day(),
                19,
                55,
                0,
            )
            .unwrap();
        let costs = Decimal::new(260, 2);
        TradeUnitSnapshot {
            trade_id: id.to_string(),
            signal_name: "pre_earn".to_string(),
            vehicle_id: vehicle.to_string(),
            symbol: symbol.to_string(),
            structure_kind: StructureKind::Straddle,
            direction: TradeDirection::Short,
            entry_time: entry,
            exit_time: exit,
            entry_date,
            exit_date,
            hold_trading_days: TradingCalendar::trading_days_count(entry_date, exit_date).max(1)
                as u32,
            n_legs: 2,
            spot_at_entry: 150.0,
            atm_iv_front: Some(0.40),
            entry_net_cost: Decimal::from(-800),
            gross_leg_premium_entry: Some(Decimal::from(800)),
            gross_leg_premium_exit: Some(Decimal::from(600)),
            capital_required_val: Some(cap_req),
            entry_initial_margin: Some(cap_req),
            theoretical_max_loss: None,
            hedge_capital: Some(Decimal::ZERO),
            gross_pnl,
            trading_costs: costs,
            net_pnl: gross_pnl - costs,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            has_static_arb_violation: false,
            entry_static_arb_violation: false,
            is_0dte_exit: false,
            is_pure_print: true,
            ex_ante_stress_loss: Some(stress),
            entry_score: Some(1.3),
            daily_marks: None,
        }
    }

    fn build_two_quarter_sleeves() -> Vec<SleeveInput> {
        let mut s1 = Vec::new();
        let mut s2 = Vec::new();
        let q1_days: Vec<NaiveDate> = TradingCalendar::trading_days_between(
            NaiveDate::from_ymd_opt(2025, 1, 6).unwrap(),
            NaiveDate::from_ymd_opt(2025, 3, 25).unwrap(),
        )
        .collect();
        let q2_days: Vec<NaiveDate> = TradingCalendar::trading_days_between(
            NaiveDate::from_ymd_opt(2025, 4, 2).unwrap(),
            NaiveDate::from_ymd_opt(2025, 6, 20).unwrap(),
        )
        .collect();
        let all: Vec<NaiveDate> = q1_days.into_iter().chain(q2_days).collect();
        for (i, pair) in all.chunks(3).enumerate() {
            if pair.len() < 2 {
                continue;
            }
            let d0 = pair[0];
            let d1 = pair[pair.len() - 1];
            let pnl1 = if i % 3 == 0 {
                Decimal::from(-120)
            } else {
                Decimal::from(210 + (i as i64 % 5) * 15)
            };
            let pnl2 = if i % 4 == 0 {
                Decimal::from(-90)
            } else {
                Decimal::from(160 + ((i * 2) as i64 % 5) * 20)
            };
            s1.push(make_snap(
                &format!("s1_{i}"),
                "straddle-short",
                "AAPL",
                d0,
                d1,
                pnl1,
                Decimal::from(2000),
                1100.0,
            ));
            s2.push(make_snap(
                &format!("s2_{i}"),
                "iron-butterfly-short",
                "MSFT",
                d0,
                d1,
                pnl2,
                Decimal::from(1500),
                900.0,
            ));
        }
        vec![
            SleeveInput {
                spec: SleeveSpec::new("sleeve_a", "pre_earn", "straddle-short").unwrap(),
                snapshots: s1,
            },
            SleeveInput {
                spec: SleeveSpec::new("sleeve_b", "pre_earn", "iron-butterfly-short").unwrap(),
                snapshots: s2,
            },
        ]
    }

    #[test]
    fn walk_forward_active_screening_zero_look_ahead_and_dsr_populated() {
        let base_sleeves = build_two_quarter_sleeves();
        let mut perturbed = base_sleeves.clone();
        let q2_start = NaiveDate::from_ymd_opt(2025, 4, 1).unwrap();
        // Destroy sleeve_a's Q2 returns so full-sample net mean turns deeply negative.
        // Under causal walk-forward screening, Q2 weights estimated strictly on Q1 MUST stay bit-identical!
        for snap in &mut perturbed[0].snapshots {
            if snap.exit_date >= q2_start {
                snap.gross_pnl = Decimal::from(-9999);
                snap.net_pnl = Decimal::from(-9999) - snap.trading_costs;
            }
        }

        let cfg = PortfolioAllocatorConfig {
            policy: AllocationPolicy::EqualRiskContribution,
            rebalance_cadence: RebalanceCadence::Quarterly,
            screening: SleeveScreeningConfig {
                min_clean_trades: 5,
                min_active_dates: 5,
                require_positive_net_mean: true,
                diagnostic_pass_all: false,
                ..Default::default()
            },
            ..Default::default()
        };

        let r_base = PortfolioAllocator
            .allocate(&base_sleeves, Decimal::from(500_000), &cfg)
            .unwrap();
        let r_pert = PortfolioAllocator
            .allocate(&perturbed, Decimal::from(500_000), &cfg)
            .unwrap();

        assert!(!r_base.report.is_in_sample_only);
        assert!(!r_pert.report.is_in_sample_only);
        let q2_base = &r_base.rebalance_history[1];
        let q2_pert = &r_pert.rebalance_history[1];
        assert_eq!(q2_base.rebalance_date, q2_pert.rebalance_date);
        assert_eq!(q2_base.weights, q2_pert.weights);
        assert_eq!(q2_base.portfolio_ann_vol, q2_pert.portfolio_ann_vol);
        assert_eq!(q2_base.diversification_ratio, q2_pert.diversification_ratio);
        assert!(q2_base.weights.iter().all(|w| w.weight > 0.0));

        // Cross-trial DSR must be populated and strictly deflated below PSR across the 2 sleeves (M3).
        // (sleeve_a has a tied 2-point left tail whose Fisher G2+3 violates Pearson's bound, so PSR/DSR
        // is rightly None for it while still exercising tied-tail CVaR handling end-to-end.)
        let sb = r_base
            .report
            .screening_outcomes
            .iter()
            .find(|o| o.sleeve.sleeve_id == "sleeve_b")
            .unwrap();
        assert!(
            sb.psr_vs_zero.is_some() && sb.dsr.is_some(),
            "expected PSR and DSR on sleeve_b, got {sb:?}"
        );
        assert!(
            sb.dsr.unwrap() < sb.psr_vs_zero.unwrap(),
            "expected DSR ({:?}) < PSR ({:?})",
            sb.dsr,
            sb.psr_vs_zero
        );

        // Q1 warm-up window skips cleanly as ZeroAllocationWeight (NOT InsufficientBpr, M2).
        assert_eq!(r_base.rebalance_history[0].cash_weight, 1.0);
        assert!(r_base
            .decisions
            .iter()
            .any(|d| d.skip_reason == Some(SkipReason::ZeroAllocationWeight)));
    }

    #[test]
    fn max_loss_or_margin_rejected_and_flat_sleeve_excluded_cleanly() {
        let bad_cfg = PortfolioAllocatorConfig {
            unit_risk_measure: UnitRiskMeasure::MaxLossOrMargin,
            ..Default::default()
        };
        assert!(matches!(
            bad_cfg.validate(),
            Err(InvestmentError::InvalidConfig(_))
        ));

        // Flat / zero-variance sleeve alongside active sleeves (C5).
        let mut sleeves = build_two_quarter_sleeves();
        let flat_snaps: Vec<TradeUnitSnapshot> = sleeves[0]
            .snapshots
            .iter()
            .map(|s| {
                let mut f = s.clone();
                f.trade_id = format!("flat_{}", s.trade_id);
                f.vehicle_id = "flat-veh".to_string();
                f.gross_pnl = Decimal::from(100) + f.trading_costs;
                f.net_pnl = Decimal::from(100);
                f
            })
            .collect();
        let flat_snaps_varied: Vec<TradeUnitSnapshot> = flat_snaps
            .into_iter()
            .map(|mut f| {
                // Zero-return sleeve (net_pnl = 0 on every trade -> exactly zero variance!).
                f.gross_pnl = f.trading_costs;
                f.net_pnl = Decimal::ZERO;
                f
            })
            .collect();
        sleeves.push(SleeveInput {
            spec: SleeveSpec::new("sleeve_flat", "pre_earn", "flat-veh").unwrap(),
            snapshots: flat_snaps_varied,
        });

        let cfg = PortfolioAllocatorConfig {
            policy: AllocationPolicy::EqualRiskContribution,
            rebalance_cadence: RebalanceCadence::StaticDiagnostic,
            screening: SleeveScreeningConfig {
                min_clean_trades: 5,
                min_active_dates: 5,
                require_positive_net_mean: false,
                diagnostic_pass_all: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let res = PortfolioAllocator
            .allocate(&sleeves, Decimal::from(250_000), &cfg)
            .unwrap();
        let flat_w = res
            .report
            .weights
            .iter()
            .find(|w| w.sleeve_id == "sleeve_flat")
            .unwrap();
        assert_eq!(flat_w.weight, 0.0);
        assert!(res
            .report
            .warnings
            .iter()
            .any(|w| w.contains("sleeve_flat") && w.contains("zero variance")));
        assert!(res.report.dependence_matrix.is_some());
    }

    #[test]
    fn heterogeneous_vol_erc_overlay_and_mv_and_cvar_end_to_end() {
        let mut sleeves = build_two_quarter_sleeves();
        // Make sleeve_a ~3x higher volatility than sleeve_b.
        for snap in &mut sleeves[0].snapshots {
            snap.gross_pnl *= Decimal::from(3);
            snap.net_pnl = snap.gross_pnl - snap.trading_costs;
        }
        for policy in [
            AllocationPolicy::EqualRiskContribution,
            AllocationPolicy::ShrinkageMeanVariance { risk_aversion: 3.0 },
            AllocationPolicy::CvarConstrained {
                alpha: 0.90,
                max_cvar: 0.10,
            },
        ] {
            let cfg = PortfolioAllocatorConfig {
                policy: policy.clone(),
                rebalance_cadence: RebalanceCadence::StaticDiagnostic,
                target_ann_vol: 0.15,
                screening: SleeveScreeningConfig {
                    min_clean_trades: 5,
                    min_active_dates: 5,
                    require_positive_net_mean: false,
                    diagnostic_pass_all: true,
                    ..Default::default()
                },
                ..Default::default()
            };
            let res = PortfolioAllocator
                .allocate(&sleeves, Decimal::from(500_000), &cfg)
                .unwrap();
            let sum_w: f64 = res.report.weights.iter().map(|w| w.weight).sum();
            assert!(sum_w <= 1.0 + 1e-9, "policy={policy:?} sum_w={sum_w}");
            if matches!(policy, AllocationPolicy::EqualRiskContribution) {
                let rcs: Vec<f64> = res
                    .report
                    .weights
                    .iter()
                    .filter_map(|w| w.risk_contribution_pct)
                    .collect();
                assert_eq!(rcs.len(), 2);
                assert!((rcs[0] - 50.0).abs() < 1e-6);
                assert!((rcs[1] - 50.0).abs() < 1e-6);
                // High-vol sleeve_a must get smaller weight than low-vol sleeve_b.
                let wa = res
                    .report
                    .weights
                    .iter()
                    .find(|w| w.sleeve_id == "sleeve_a")
                    .unwrap()
                    .weight;
                let wb = res
                    .report
                    .weights
                    .iter()
                    .find(|w| w.sleeve_id == "sleeve_b")
                    .unwrap()
                    .weight;
                assert!(wb > wa, "expected wb ({wb}) > wa ({wa})");
                assert!(res.rebalance_history[0].portfolio_ann_vol.is_some());
            }
            // Conservation: sum of realized P&L across sleeves == final - initial.
            let sum_pnl: Decimal = res.report.attributions.iter().map(|a| a.realized_pnl).sum();
            assert_eq!(sum_pnl, res.report.final_equity - res.report.initial_equity);
        }
    }

    #[test]
    fn multi_sleeve_zero_duration_simultaneous_entry_symmetry() {
        let day1 = NaiveDate::from_ymd_opt(2025, 2, 3).unwrap();
        let day2 = NaiveDate::from_ymd_opt(2025, 2, 5).unwrap();
        let ts_same = Utc.with_ymd_and_hms(2025, 2, 6, 15, 0, 0).unwrap();

        let make_pair = |id_prefix: &str, veh: &str| {
            let mut z = make_snap(
                &format!("{id_prefix}_z"),
                veh,
                "AAPL",
                ts_same.date_naive(),
                ts_same.date_naive(),
                Decimal::from(5000),
                Decimal::from(1000),
                500.0,
            );
            z.entry_time = ts_same;
            z.exit_time = ts_same;
            vec![
                make_snap(
                    &format!("{id_prefix}_1"),
                    veh,
                    "AAPL",
                    day1,
                    day1,
                    Decimal::from(100),
                    Decimal::from(1000),
                    500.0,
                ),
                make_snap(
                    &format!("{id_prefix}_2"),
                    veh,
                    "MSFT",
                    day2,
                    day2,
                    Decimal::from(300),
                    Decimal::from(1000),
                    500.0,
                ),
                z,
            ]
        };

        let s1 = vec![
            SleeveInput {
                spec: SleeveSpec::new("a", "pre_earn", "straddle-short").unwrap(),
                snapshots: make_pair("a", "straddle-short"),
            },
            SleeveInput {
                spec: SleeveSpec::new("b", "pre_earn", "iron-butterfly-short").unwrap(),
                snapshots: make_pair("b", "iron-butterfly-short"),
            },
        ];
        let mut s2 = s1.clone();
        s2.reverse();
        for sl in &mut s2 {
            sl.snapshots.reverse();
        }
        let cfg = PortfolioAllocatorConfig {
            policy: AllocationPolicy::EqualWeight,
            rebalance_cadence: RebalanceCadence::StaticDiagnostic,
            screening: SleeveScreeningConfig {
                min_clean_trades: 1,
                min_active_dates: 1,
                require_positive_net_mean: false,
                diagnostic_pass_all: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let r1 = PortfolioAllocator
            .allocate(&s1, Decimal::from(50_000), &cfg)
            .unwrap();
        let r2 = PortfolioAllocator
            .allocate(&s2, Decimal::from(50_000), &cfg)
            .unwrap();
        assert_eq!(r1.decisions, r2.decisions);
        assert_eq!(r1.report.final_equity, r2.report.final_equity);
        // Zero-duration trades sharing timestamp see identical equity at entry.
        let z_a = r1.decisions.iter().find(|d| d.trade_id == "a_z").unwrap();
        let z_b = r1.decisions.iter().find(|d| d.trade_id == "b_z").unwrap();
        assert_eq!(z_a.equity_at_entry, z_b.equity_at_entry);
    }

    #[test]
    fn single_quarter_sets_is_in_sample_only_and_emits_warning() {
        let mut sleeves = build_two_quarter_sleeves();
        let cutoff = NaiveDate::from_ymd_opt(2025, 3, 31).unwrap();
        for sleeve in &mut sleeves {
            sleeve.snapshots.retain(|s| s.exit_date <= cutoff);
        }
        let cfg = PortfolioAllocatorConfig {
            policy: AllocationPolicy::InverseVolatility,
            rebalance_cadence: RebalanceCadence::Quarterly,
            screening: SleeveScreeningConfig {
                min_clean_trades: 5,
                min_active_dates: 5,
                require_positive_net_mean: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let res = PortfolioAllocator
            .allocate(&sleeves, Decimal::from(250_000), &cfg)
            .unwrap();
        assert!(res.report.is_in_sample_only);
        assert!(res
            .report
            .warnings
            .iter()
            .any(|w| w.contains("IN-SAMPLE ONLY")));
    }

    #[test]
    fn cost_stress_spec_applies_consistently_to_screening_and_ledger() {
        let sleeves = build_two_quarter_sleeves();
        let high_cost = CostStressSpec::new("harsh", Decimal::from(80), 0.15).unwrap();
        let cfg = PortfolioAllocatorConfig {
            policy: AllocationPolicy::EqualWeight,
            rebalance_cadence: RebalanceCadence::StaticDiagnostic,
            cost_stress_spec: Some(high_cost),
            screening: SleeveScreeningConfig {
                min_clean_trades: 5,
                min_active_dates: 5,
                require_positive_net_mean: true,
                diagnostic_pass_all: false,
                ..Default::default()
            },
            ..Default::default()
        };
        let res = PortfolioAllocator
            .allocate(&sleeves, Decimal::from(200_000), &cfg)
            .unwrap();
        // Harsh cost stress turns every sleeve's mean return negative -> both fail screening!
        assert!(res
            .report
            .screening_outcomes
            .iter()
            .all(|o| !o.qualified && o.net_mean_return.is_some_and(|m| m < 0.0)));
        assert_eq!(res.report.final_equity, Decimal::from(200_000));
    }

    #[test]
    fn bad_sleeve_inputs_are_typed() {
        let cfg = PortfolioAllocatorConfig::default();
        let equity = Decimal::from(100_000);
        assert!(matches!(
            PortfolioAllocator.allocate(&[], equity, &cfg),
            Err(InvestmentError::InvalidInput(_))
        ));
        let sleeve = SleeveInput {
            spec: SleeveSpec::new("a", "sig", "veh").unwrap(),
            snapshots: Vec::new(),
        };
        assert!(matches!(
            PortfolioAllocator.allocate(&[sleeve.clone(), sleeve], equity, &cfg),
            Err(InvestmentError::DuplicateSleeveId { .. })
        ));
    }

    #[test]
    fn allocate_returns_numeric_overflow_when_avail_bpr_exceeds_decimal_max() {
        let day = |d| NaiveDate::from_ymd_opt(2025, 1, d).unwrap();
        let snap = |id, entry, exit, pnl: i64| {
            make_snap(
                id,
                "straddle-short",
                "AAPL",
                day(entry),
                day(exit),
                Decimal::from(pnl),
                Decimal::from(2500),
                1500.0,
            )
        };
        let strategy = SleeveInput {
            spec: SleeveSpec::new("a", "pre_earn", "straddle-short").unwrap(),
            snapshots: vec![snap("t1", 6, 8, 200), snap("t2", 9, 13, -100)],
        };
        let cfg = PortfolioAllocatorConfig {
            policy: AllocationPolicy::EqualWeight,
            rebalance_cadence: RebalanceCadence::StaticDiagnostic,
            max_bpr_utilization: 1.0,
            max_single_trade_bpr_pct: 1.0,
            screening: SleeveScreeningConfig {
                min_clean_trades: 1,
                min_active_dates: 2,
                require_positive_net_mean: false,
                diagnostic_pass_all: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let res = PortfolioAllocator.allocate(&[strategy], Decimal::MAX, &cfg);
        assert!(
            matches!(
                res,
                Err(InvestmentError::NumericOverflow {
                    context: "strategy_avail_bpr"
                })
            ),
            "{res:?}"
        );
    }
}
