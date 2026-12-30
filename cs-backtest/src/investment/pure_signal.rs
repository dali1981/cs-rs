//! Stage 1: allocation-free pure signal evaluation on 1-contract minimum-capital unit economics.

use super::error::InvestmentError;
use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use cs_domain::investment::{
    CalendarBookSummary, CalendarReturnPoint, CalendarSeriesMode, CostStressOutcome,
    CostStressSpec, HygieneAudit, InferenceSummary, PureSignalConfig, PureSignalReport,
    QuantileSummary, ReturnDistribution, TradeUnitSnapshot, UnitEconomics, UnitHygieneFlag,
};
use cs_domain::{HedgeCapitalBasis, StructuredTradeResult, TradingCalendar, CONTRACT_MULTIPLIER};
use cs_investment_math::{
    compute_inference_summary, compute_return_distribution, mean, newey_west_se, sample_std,
    ReturnDistributionSummary,
};
use cs_position::sizing::{
    compute_expected_move_100x, compute_min_capital_floor, hygiene_flags_for_snapshot,
    stress_round_trip_cost_for_contracts, unit_snapshot_from_structured_result,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

const TRADING_DAYS_PER_YEAR: f64 = 252.0;

/// Allocation-free Stage 1 evaluator producing `PureSignalReport` with zero equity/risk dependency.
#[derive(Debug, Clone, Copy, Default)]
pub struct PureSignalEvaluator;

impl PureSignalEvaluator {
    /// Evaluate a single `(signal, vehicle)` stream of `TradeUnitSnapshot` records.
    ///
    /// Invariant: independent of account equity, target risk, or other sleeves (aside from the
    /// explicitly injected `config.trial_count` and `config.sr_variance_across_trials` for DSR).
    ///
    /// Hygiene contract (ADR-0014, D3):
    /// - This evaluator audits completed trades with `hygiene_flags_for_snapshot`, which reads
    ///   ex-post fields (`NonFinitePnl`, the realized peak capital floor from
    ///   `compute_min_capital_floor`, and exit-derived `has_static_arb_violation`).
    /// - Causal sizing and the ledger call only `entry_hygiene_flags_for_snapshot` and
    ///   `compute_entry_min_capital_floor`, so exit-side information never reaches entry decisions.
    /// - Walk-forward strategy screening runs this evaluator only on closed trades
    ///   (`exit_date < rebalance_date`).
    pub fn evaluate_snapshots(
        &self,
        snapshots: &[TradeUnitSnapshot],
        config: &PureSignalConfig,
    ) -> Result<PureSignalReport, InvestmentError> {
        config.validate().map_err(InvestmentError::InvalidConfig)?;
        for snap in snapshots {
            snap.validate().map_err(InvestmentError::InvalidInput)?;
        }
        validate_unique_trade_ids(snapshots)?;

        let (signal_name, vehicle_id) = infer_identity(snapshots)?;
        let mut hygiene_audit = HygieneAudit {
            total_trades: snapshots.len(),
            ..HygieneAudit::default()
        };

        let mut unit_economics = Vec::with_capacity(snapshots.len());
        let mut clean_pairs: Vec<(&TradeUnitSnapshot, Decimal, f64)> = Vec::new();
        let mut clean_cap_rets = Vec::new();
        let mut clean_not_rets = Vec::new();
        let mut clean_em_rets = Vec::new();
        let mut clean_ml_rets = Vec::new();
        let mut pure_print_cap_rets = Vec::new();
        let mut entry_clusters = Vec::new();
        let mut exit_clusters = Vec::new();

        for snap in snapshots {
            let flags = hygiene_flags_for_snapshot(
                snap,
                config.min_capital_floor,
                config.include_hedge_pnl,
            );
            record_hygiene_flags(&mut hygiene_audit, &flags);

            let c_min = compute_min_capital_floor(snap, config.include_hedge_pnl);
            let notional_100x = snap.spot_at_entry * f64::from(CONTRACT_MULTIPLIER);
            let expected_move_100x = compute_expected_move_100x(
                snap.spot_at_entry,
                snap.atm_iv_front,
                snap.hold_trading_days,
            );
            let unit_pnl_dec = unit_net_pnl(snap, config.include_hedge_pnl);
            let unit_pnl_f64 = unit_pnl_dec.to_f64().filter(|v| v.is_finite());

            let min_capital_return = match (unit_pnl_f64, c_min.and_then(|c| c.to_f64())) {
                (Some(pnl), Some(cap)) if cap.is_finite() && cap > 0.0 => finite_ratio(pnl / cap),
                _ => None,
            };
            let notional_return = match unit_pnl_f64 {
                Some(pnl) if notional_100x.is_finite() && notional_100x > 0.0 => {
                    finite_ratio(pnl / notional_100x)
                }
                _ => None,
            };
            let expected_move_return = match (unit_pnl_f64, expected_move_100x) {
                (Some(pnl), Some(em)) if em.is_finite() && em > 0.0 => finite_ratio(pnl / em),
                _ => None,
            };
            let max_loss_return = match (
                unit_pnl_f64,
                snap.theoretical_max_loss
                    .filter(|ml| *ml > Decimal::ZERO)
                    .and_then(|ml| ml.to_f64()),
            ) {
                (Some(pnl), Some(ml)) if ml.is_finite() && ml > 0.0 => finite_ratio(pnl / ml),
                _ => None,
            };

            let is_clean = flags.is_empty();
            if is_clean {
                hygiene_audit.clean_trades += 1;
                if snap.is_pure_print {
                    hygiene_audit.pure_print_clean_trades += 1;
                }
                if let (Some(cap_dec), Some(r_cap)) = (c_min, min_capital_return) {
                    clean_pairs.push((snap, cap_dec, r_cap));
                    clean_cap_rets.push(r_cap);
                    entry_clusters.push(epoch_day(snap.entry_date));
                    exit_clusters.push(epoch_day(snap.exit_date));
                    if snap.is_pure_print {
                        pure_print_cap_rets.push(r_cap);
                    }
                }
                if let Some(r_not) = notional_return {
                    clean_not_rets.push(r_not);
                }
                if let Some(r_em) = expected_move_return {
                    clean_em_rets.push(r_em);
                }
                if let Some(r_ml) = max_loss_return {
                    clean_ml_rets.push(r_ml);
                }
            } else {
                hygiene_audit.excluded_trades += 1;
            }

            unit_economics.push(UnitEconomics {
                trade_id: snap.trade_id.clone(),
                min_capital_floor: c_min,
                notional_100x,
                expected_move_100x,
                min_capital_return,
                notional_return,
                expected_move_return,
                max_loss_return,
                hygiene_flags: flags,
            });
        }

        let min_capital_summary = compute_return_distribution(&clean_cap_rets);
        let min_capital_dist = min_capital_summary.clone().map(map_dist);
        let notional_dist = compute_return_distribution(&clean_not_rets).map(map_dist);
        let expected_move_dist = compute_return_distribution(&clean_em_rets).map(map_dist);
        let max_loss_dist = compute_return_distribution(&clean_ml_rets).map(map_dist);
        let pure_print_min_capital_dist =
            compute_return_distribution(&pure_print_cap_rets).map(map_dist);

        let inference = build_inference(
            &clean_cap_rets,
            &entry_clusters,
            &exit_clusters,
            min_capital_summary.as_ref(),
            config,
        );

        let calendar_book = build_calendar_book(
            &clean_pairs,
            config.newey_west_max_lag,
            config.include_hedge_pnl,
        );
        let cost_inputs: Vec<UnitCostInput> = clean_pairs
            .iter()
            .map(|(snap, cap_dec, _)| UnitCostInput {
                base_pnl: unit_base_pnl_for_cost_ladder(snap, config.include_hedge_pnl),
                min_capital: *cap_dec,
                n_legs: snap.n_legs,
                gross_leg_premium_entry: snap.gross_leg_premium_entry,
                gross_leg_premium_exit: snap.gross_leg_premium_exit,
            })
            .collect();
        let cost_report = compute_cost_stress_report(
            &cost_inputs,
            &config.cost_ladder,
            config.breakeven_reference_commission,
        )?;
        let cost_stress_outcomes = cost_report
            .rungs
            .into_iter()
            .map(|rung| CostStressOutcome {
                spec: rung.spec,
                n_clean: rung.n_clean,
                mean_min_capital_return: rung.mean_return,
                median_min_capital_return: rung.median_return,
                per_trade_sharpe: rung.per_trade_sharpe,
                win_rate: rung.win_rate,
            })
            .collect();
        let breakeven_dollars_per_leg_side = cost_report.breakeven_dollars_per_leg_side;
        let breakeven_half_spread_pct = cost_report.breakeven_half_spread_pct;

        Ok(PureSignalReport {
            signal_name,
            vehicle_id,
            min_capital_floor_threshold: config.min_capital_floor,
            hygiene_audit,
            min_capital_dist,
            notional_dist,
            expected_move_dist,
            max_loss_dist,
            pure_print_min_capital_dist,
            inference,
            calendar_book,
            cost_stress_outcomes,
            breakeven_half_spread_pct,
            breakeven_dollars_per_leg_side,
            unit_economics,
        })
    }

    /// Convenience entry converting `&[StructuredTradeResult]` into snapshots before evaluating.
    pub fn evaluate_results(
        &self,
        results: &[StructuredTradeResult],
        hedge_basis: HedgeCapitalBasis,
        hedge_margin_rate: f64,
        risk_free_rate: f64,
        config: &PureSignalConfig,
    ) -> Result<PureSignalReport, InvestmentError> {
        let mut snapshots = Vec::with_capacity(results.len());
        for r in results {
            snapshots.push(
                unit_snapshot_from_structured_result(
                    r,
                    hedge_basis,
                    hedge_margin_rate,
                    risk_free_rate,
                )
                .map_err(InvestmentError::InvalidInput)?,
            );
        }
        self.evaluate_snapshots(&snapshots, config)
    }

    /// Evaluate multiple `(signal, vehicle)` snapshot streams jointly, computing the cross-trial
    /// sample variance of per-trade Sharpes and injecting `trial_count = groups.len()` plus
    /// `sr_variance_across_trials` so `dsr` reflects genuine multiple-testing deflation.
    pub fn evaluate_group_with_dsr(
        &self,
        groups: &[Vec<TradeUnitSnapshot>],
        base_config: &PureSignalConfig,
    ) -> Result<Vec<PureSignalReport>, InvestmentError> {
        base_config
            .validate()
            .map_err(InvestmentError::InvalidConfig)?;
        if groups.is_empty() {
            return Ok(Vec::new());
        }
        let mut prelim_cfg = base_config.clone();
        prelim_cfg.trial_count = groups.len().max(1);
        prelim_cfg.sr_variance_across_trials = None;

        let mut prelim_reports = Vec::with_capacity(groups.len());
        let mut sharpes = Vec::new();
        for group in groups {
            let rep = self.evaluate_snapshots(group, &prelim_cfg)?;
            if let Some(sr) = rep
                .min_capital_dist
                .as_ref()
                .and_then(|d| d.per_trade_sharpe)
                .filter(|v| v.is_finite())
            {
                sharpes.push(sr);
            }
            prelim_reports.push(rep);
        }

        let Some(sr_var) = cross_trial_sr_variance(&sharpes) else {
            return Ok(prelim_reports);
        };

        let mut dsr_cfg = prelim_cfg;
        dsr_cfg.sr_variance_across_trials = Some(sr_var);
        let mut final_reports = Vec::with_capacity(groups.len());
        for group in groups {
            final_reports.push(self.evaluate_snapshots(group, &dsr_cfg)?);
        }
        Ok(final_reports)
    }
}

/// Sample variance across `>= 2` finite per-trade Sharpe ratios for DSR multiple-testing adjustment.
pub fn cross_trial_sr_variance(sharpes: &[f64]) -> Option<f64> {
    if sharpes.len() < 2 || sharpes.iter().any(|s| !s.is_finite()) {
        return None;
    }
    let s = sample_std(sharpes)?;
    let var = s * s;
    var.is_finite().then_some(var)
}

fn validate_unique_trade_ids(snapshots: &[TradeUnitSnapshot]) -> Result<(), InvestmentError> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for snap in snapshots {
        if !seen.insert(snap.trade_id.as_str()) {
            return Err(InvestmentError::DuplicateTradeId {
                trade_id: snap.trade_id.clone(),
                context: "PureSignalEvaluator snapshot stream",
            });
        }
    }
    Ok(())
}

fn infer_identity(snapshots: &[TradeUnitSnapshot]) -> Result<(String, String), InvestmentError> {
    let Some(first) = snapshots.first() else {
        return Ok(("empty".to_string(), "empty".to_string()));
    };
    for snap in &snapshots[1..] {
        if snap.signal_name != first.signal_name {
            return Err(InvestmentError::MixedIdentity {
                field: "signal_name",
                expected: first.signal_name.clone(),
                found: snap.signal_name.clone(),
            });
        }
        if snap.vehicle_id != first.vehicle_id {
            return Err(InvestmentError::MixedIdentity {
                field: "vehicle_id",
                expected: first.vehicle_id.clone(),
                found: snap.vehicle_id.clone(),
            });
        }
    }
    Ok((first.signal_name.clone(), first.vehicle_id.clone()))
}

fn record_hygiene_flags(audit: &mut HygieneAudit, flags: &[UnitHygieneFlag]) {
    for flag in flags {
        match flag {
            UnitHygieneFlag::MissingMinCapital => audit.missing_min_capital_n += 1,
            UnitHygieneFlag::BelowMinCapitalFloor => audit.below_min_capital_floor_n += 1,
            UnitHygieneFlag::StaticArbViolation => audit.static_arb_violation_n += 1,
            UnitHygieneFlag::ZeroDteExit => audit.zero_dte_exit_n += 1,
            UnitHygieneFlag::InvalidSpotOrTiming => audit.invalid_spot_or_timing_n += 1,
            UnitHygieneFlag::NonFinitePnl => audit.non_finite_pnl_n += 1,
        }
    }
}

fn unit_net_pnl(snap: &TradeUnitSnapshot, include_hedge_pnl: bool) -> Decimal {
    if include_hedge_pnl {
        snap.total_pnl_with_hedge.unwrap_or(snap.net_pnl)
    } else {
        snap.net_pnl
    }
}

/// Unit P&L BEFORE option transaction costs (for parametric `CostStressSpec` ladder evaluation).
///
/// Preserves realized hedge P&L/cost when `include_hedge_pnl == true`.
fn unit_base_pnl_for_cost_ladder(snap: &TradeUnitSnapshot, include_hedge_pnl: bool) -> Decimal {
    if include_hedge_pnl {
        snap.total_pnl_with_hedge.unwrap_or(snap.net_pnl) + snap.trading_costs
    } else {
        snap.gross_pnl
    }
}

fn finite_ratio(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}

fn epoch_day(date: NaiveDate) -> i64 {
    i64::from(chrono::Datelike::num_days_from_ce(&date))
}

fn map_dist(s: ReturnDistributionSummary) -> ReturnDistribution {
    ReturnDistribution {
        n: s.n,
        win_n: s.win_n,
        loss_n: s.loss_n,
        flat_n: s.flat_n,
        win_rate: s.win_rate,
        loss_rate: s.loss_rate,
        mean: s.mean,
        median: s.median,
        mean_win: s.mean_win,
        mean_loss: s.mean_loss,
        median_win: s.median_win,
        median_loss: s.median_loss,
        payoff_ratio: s.payoff_ratio,
        trimmed_mean_5pct: s.trimmed_mean_5pct,
        std: s.std,
        mad: s.mad,
        downside_dev: s.downside_dev,
        skewness: s.skewness,
        excess_kurtosis: s.excess_kurtosis,
        quantiles: QuantileSummary {
            p1: s.quantiles.p1,
            p5: s.quantiles.p5,
            p10: s.quantiles.p10,
            p25: s.quantiles.p25,
            p50: s.quantiles.p50,
            p75: s.quantiles.p75,
            p90: s.quantiles.p90,
            p95: s.quantiles.p95,
            p99: s.quantiles.p99,
        },
        var_95: s.var_95,
        cvar_95: s.cvar_95,
        var_99: s.var_99,
        cvar_99: s.cvar_99,
        worst_trade: s.worst_trade,
        best_trade: s.best_trade,
        gain_to_pain: s.gain_to_pain,
        tail_ratio: s.tail_ratio,
        losses_beyond_min_capital_n: s.losses_beyond_min_capital_n,
        per_trade_sharpe: s.per_trade_sharpe,
        per_trade_sortino: s.per_trade_sortino,
        naive_t_stat: s.naive_t_stat,
    }
}

fn build_inference(
    returns: &[f64],
    entry_clusters: &[i64],
    exit_clusters: &[i64],
    dist: Option<&ReturnDistributionSummary>,
    config: &PureSignalConfig,
) -> InferenceSummary {
    let s = compute_inference_summary(
        returns,
        entry_clusters,
        exit_clusters,
        dist,
        config.trial_count,
        config.sr_variance_across_trials,
    );
    InferenceSummary {
        entry_cluster_count: s.entry_cluster_count,
        exit_cluster_count: s.exit_cluster_count,
        entry_clustered_se: s.entry_clustered_se,
        exit_clustered_se: s.exit_clustered_se,
        date_clustered_t_stat: s.date_clustered_t_stat,
        effective_sample_size: s.effective_sample_size,
        trial_count: s.trial_count,
        psr_vs_zero: s.psr_vs_zero,
        dsr: s.dsr,
    }
}

/// Build the calendar-time unit-book return series.
///
/// Note: in `CalendarSeriesMode::CohortRealized` mode, trade returns are booked on `exit_date`,
/// so `activity_rate` and concurrency metrics reflect exit clustering rather than holding-period overlap.
/// In `DailyMtm` mode, round-trip transaction costs are booked on `exit_date`.
fn build_calendar_book(
    clean_pairs: &[(&TradeUnitSnapshot, Decimal, f64)],
    newey_west_max_lag: usize,
    include_hedge_pnl: bool,
) -> Option<CalendarBookSummary> {
    if clean_pairs.is_empty() {
        return None;
    }

    let can_use_marks = |snap: &TradeUnitSnapshot| -> bool {
        let Some(marks) = snap.daily_marks.as_ref().filter(|m| !m.is_empty()) else {
            return false;
        };
        if include_hedge_pnl {
            return true;
        }
        // Option-only mode requires option_daily_mtm_pnl whenever hedge P&L is non-zero.
        let has_opt_breakdown = marks.iter().all(|m| m.option_daily_mtm_pnl.is_some());
        let has_nonzero_hedge = marks.iter().any(|m| m.hedge_cum_pnl != Decimal::ZERO)
            || snap.hedge_pnl.is_some_and(|h| h != Decimal::ZERO)
            || snap.total_pnl_with_hedge.is_some_and(|t| t != snap.net_pnl);
        has_opt_breakdown || !has_nonzero_hedge
    };

    let mut with_marks = 0usize;
    let mut without_marks = 0usize;
    let mut min_date = clean_pairs[0].0.entry_date;
    let mut max_date = clean_pairs[0].0.exit_date;

    for (snap, _, _) in clean_pairs {
        min_date = min_date.min(snap.entry_date);
        max_date = max_date.max(snap.exit_date);
        if can_use_marks(snap) {
            with_marks += 1;
        } else {
            without_marks += 1;
        }
    }

    let series_mode = match (with_marks > 0, without_marks > 0) {
        (true, false) => CalendarSeriesMode::DailyMtm,
        (false, true) => CalendarSeriesMode::CohortRealized,
        (true, true) => CalendarSeriesMode::Mixed,
        (false, false) => return None,
    };

    let mut day_sums: BTreeMap<NaiveDate, (usize, f64)> = BTreeMap::new();
    for (snap, cap_dec, unit_ret) in clean_pairs {
        let Some(cap_f64) = cap_dec.to_f64().filter(|v| v.is_finite() && *v > 0.0) else {
            continue;
        };
        if can_use_marks(snap) {
            if let Some(marks) = snap.daily_marks.as_ref() {
                for mark in marks {
                    let mtm_dec = if include_hedge_pnl {
                        mark.daily_mtm_pnl
                    } else {
                        mark.option_daily_mtm_pnl.unwrap_or(mark.daily_mtm_pnl)
                    };
                    // Skip synthetic zero-hour entry baseline on multi-day trades so active-day
                    // equal-weight Sharpe is not diluted by an unelapsed day-0 mark.
                    if snap.entry_date < snap.exit_date
                        && mark.date == snap.entry_date
                        && mtm_dec == Decimal::ZERO
                    {
                        continue;
                    }
                    if let Some(mtm_f64) = mtm_dec.to_f64() {
                        let r = mtm_f64 / cap_f64;
                        if r.is_finite() {
                            let entry = day_sums.entry(mark.date).or_insert((0, 0.0));
                            entry.0 += 1;
                            entry.1 += r;
                        }
                    }
                }
            }
        } else {
            let entry = day_sums.entry(snap.exit_date).or_insert((0, 0.0));
            entry.0 += 1;
            entry.1 += *unit_ret;
        }
    }

    let trading_days: Vec<NaiveDate> =
        TradingCalendar::trading_days_between(min_date, max_date).collect();
    if trading_days.is_empty() {
        return None;
    }

    let mut active_counts: Vec<usize> = day_sums
        .values()
        .map(|(c, _)| *c)
        .filter(|c| *c > 0)
        .collect();
    active_counts.sort_unstable();

    let reference_concurrency = if active_counts.is_empty() {
        1.0
    } else {
        let mid = active_counts.len() / 2;
        if active_counts.len() % 2 == 1 {
            active_counts[mid] as f64
        } else {
            (active_counts[mid - 1] + active_counts[mid]) as f64 / 2.0
        }
        .max(1.0)
    };

    let peak_concurrent = active_counts.last().copied().unwrap_or(0);
    let active_days = active_counts.len();
    let total_trading_days = trading_days.len();
    let mean_concurrent = if active_days == 0 {
        0.0
    } else {
        active_counts.iter().sum::<usize>() as f64 / active_days as f64
    };
    let activity_rate = active_days as f64 / total_trading_days as f64;

    let mut series = Vec::with_capacity(total_trading_days);
    let mut active_ew_series = Vec::with_capacity(active_days);
    let mut slot_series = Vec::with_capacity(total_trading_days);

    for date in trading_days {
        match day_sums.get(&date) {
            Some(&(count, sum_r)) if count > 0 => {
                let ew = sum_r / count as f64;
                let slot = sum_r / reference_concurrency;
                active_ew_series.push(ew);
                slot_series.push(slot);
                series.push(CalendarReturnPoint {
                    date,
                    active_count: count,
                    active_ew_return: Some(ew),
                    slot_capacity_return: slot,
                });
            }
            _ => {
                slot_series.push(0.0);
                series.push(CalendarReturnPoint {
                    date,
                    active_count: 0,
                    active_ew_return: None,
                    slot_capacity_return: 0.0,
                });
            }
        }
    }

    let ann_sharpe = |vals: &[f64]| -> Option<f64> {
        let mu = mean(vals)?;
        let s = sample_std(vals)?;
        if s <= 1e-12 * (1.0 + mu.abs()) {
            return None;
        }
        let sr = (mu / s) * TRADING_DAYS_PER_YEAR.sqrt();
        sr.is_finite().then_some(sr)
    };

    let active_day_ann_sharpe = ann_sharpe(&active_ew_series);
    let slot_capacity_ann_sharpe = ann_sharpe(&slot_series);
    let nw_se = newey_west_se(&slot_series, newey_west_max_lag);
    let nw_t = match (mean(&slot_series), nw_se) {
        (Some(mu), Some(se)) if se > 1e-12 * (1.0 + mu.abs()) => finite_ratio(mu / se),
        _ => None,
    };

    Some(CalendarBookSummary {
        series_mode,
        total_trading_days,
        active_days,
        activity_rate,
        mean_concurrent,
        peak_concurrent,
        reference_concurrency,
        active_day_ann_sharpe,
        slot_capacity_ann_sharpe,
        newey_west_se: nw_se,
        newey_west_t_stat: nw_t,
        newey_west_max_lag,
        series,
    })
}

/// Unit-lot inputs for parametric cost-stress ladder and breakeven calculations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitCostInput {
    pub base_pnl: Decimal,
    pub min_capital: Decimal,
    pub n_legs: usize,
    pub gross_leg_premium_entry: Option<Decimal>,
    pub gross_leg_premium_exit: Option<Decimal>,
}

/// Detailed rung outcome for parametric cost-stress sensitivity (including win/loss metrics).
#[derive(Debug, Clone, PartialEq)]
pub struct CostStressRungSummary {
    pub spec: CostStressSpec,
    pub n_clean: usize,
    pub mean_return: Option<f64>,
    pub median_return: Option<f64>,
    pub win_rate: Option<f64>,
    pub mean_win: Option<f64>,
    pub mean_loss: Option<f64>,
    pub payoff_ratio: Option<f64>,
    pub per_trade_sharpe: Option<f64>,
}

/// Complete parametric cost-stress ladder and exact breakeven cost summary.
#[derive(Debug, Clone, PartialEq)]
pub struct CostStressReport {
    pub rungs: Vec<CostStressRungSummary>,
    pub breakeven_half_spread_pct: Option<f64>,
    pub breakeven_dollars_per_leg_side: Option<f64>,
}

/// Compute parametric cost-stress rungs and exact breakeven commission / half-spread.
///
/// Shared by `PureSignalEvaluator::evaluate_snapshots` and Python FFI (`cs-python`).
pub fn compute_cost_stress_report(
    items: &[UnitCostInput],
    cost_ladder: &[CostStressSpec],
    breakeven_reference_commission: Decimal,
) -> Result<CostStressReport, InvestmentError> {
    if cost_ladder.is_empty() {
        return Err(InvestmentError::InvalidConfig(
            "cost_ladder must be non-empty".to_string(),
        ));
    }
    if breakeven_reference_commission < Decimal::ZERO {
        return Err(InvestmentError::InvalidConfig(format!(
            "breakeven_reference_commission must be >= 0, got {breakeven_reference_commission}"
        )));
    }
    for spec in cost_ladder {
        CostStressSpec::new(
            spec.label.clone(),
            spec.commission_per_leg_side,
            spec.half_spread_pct,
        )
        .map_err(InvestmentError::InvalidConfig)?;
    }
    for item in items {
        if item.n_legs == 0 {
            return Err(InvestmentError::InvalidInput(
                "UnitCostInput n_legs must be >= 1".to_string(),
            ));
        }
        if item.min_capital <= Decimal::ZERO {
            return Err(InvestmentError::InvalidInput(format!(
                "UnitCostInput min_capital must be > 0, got {}",
                item.min_capital
            )));
        }
        if let Some(p) = item.gross_leg_premium_entry {
            if p < Decimal::ZERO {
                return Err(InvestmentError::InvalidInput(format!(
                    "UnitCostInput gross_leg_premium_entry must be >= 0, got {p}"
                )));
            }
        }
        if let Some(p) = item.gross_leg_premium_exit {
            if p < Decimal::ZERO {
                return Err(InvestmentError::InvalidInput(format!(
                    "UnitCostInput gross_leg_premium_exit must be >= 0, got {p}"
                )));
            }
        }
    }

    let mut rungs = Vec::with_capacity(cost_ladder.len());
    for spec in cost_ladder {
        let mut rets = Vec::with_capacity(items.len());
        let mut complete = true;
        for item in items {
            let cost = match stress_round_trip_cost_for_contracts(
                spec,
                item.n_legs,
                item.gross_leg_premium_entry,
                item.gross_leg_premium_exit,
                1,
            ) {
                Ok(c) => c,
                Err(err) if err.contains("missing gross_leg_premium_") => {
                    complete = false;
                    break;
                }
                Err(err) => return Err(InvestmentError::CostModel(err)),
            };
            let stressed_pnl =
                item.base_pnl
                    .checked_sub(cost)
                    .ok_or(InvestmentError::NumericOverflow {
                        context: "stressed trade P&L",
                    })?;
            match (stressed_pnl.to_f64(), item.min_capital.to_f64()) {
                (Some(p), Some(c)) if p.is_finite() && c.is_finite() && c > 0.0 => {
                    rets.push(p / c);
                }
                _ => {
                    complete = false;
                    break;
                }
            }
        }

        if !complete || rets.is_empty() {
            rungs.push(CostStressRungSummary {
                spec: spec.clone(),
                n_clean: 0,
                mean_return: None,
                median_return: None,
                win_rate: None,
                mean_win: None,
                mean_loss: None,
                payoff_ratio: None,
                per_trade_sharpe: None,
            });
            continue;
        }

        let dist = compute_return_distribution(&rets);
        rungs.push(CostStressRungSummary {
            spec: spec.clone(),
            n_clean: rets.len(),
            mean_return: dist.as_ref().map(|d| d.mean),
            median_return: dist.as_ref().map(|d| d.median),
            win_rate: dist.as_ref().map(|d| d.win_rate),
            mean_win: dist.as_ref().and_then(|d| d.mean_win),
            mean_loss: dist.as_ref().and_then(|d| d.mean_loss),
            payoff_ratio: dist.as_ref().and_then(|d| d.payoff_ratio),
            per_trade_sharpe: dist.as_ref().and_then(|d| d.per_trade_sharpe),
        });
    }

    let breakeven_dollars_per_leg_side = compute_breakeven_commission(items);
    let breakeven_half_spread_pct =
        compute_breakeven_half_spread(items, cost_ladder, breakeven_reference_commission);

    Ok(CostStressReport {
        rungs,
        breakeven_half_spread_pct,
        breakeven_dollars_per_leg_side,
    })
}

/// Exact dollars-per-leg-side commission at which mean unit return crosses zero (`half_spread_pct == 0`).
fn compute_breakeven_commission(items: &[UnitCostInput]) -> Option<f64> {
    if items.is_empty() {
        return None;
    }
    let mut num = 0.0;
    let mut den = 0.0;
    for item in items {
        let base = item.base_pnl.to_f64()?;
        let cap = item.min_capital.to_f64()?;
        if !base.is_finite() || !cap.is_finite() || cap <= 0.0 {
            return None;
        }
        num += base / cap;
        den += (2 * item.n_legs) as f64 / cap;
    }
    if !num.is_finite() || !den.is_finite() || den <= 0.0 {
        return None;
    }
    finite_ratio(num / den)
}

/// Exact half-spread fraction at which mean unit return crosses zero using the zero-spread
/// positive-commission rung from `cost_ladder`, or `breakeven_reference_commission`
/// when no such rung is present.
fn compute_breakeven_half_spread(
    items: &[UnitCostInput],
    cost_ladder: &[CostStressSpec],
    breakeven_reference_commission: Decimal,
) -> Option<f64> {
    if items.is_empty() {
        return None;
    }
    let base_comm = cost_ladder
        .iter()
        .find(|s| s.half_spread_pct == 0.0 && s.commission_per_leg_side > Decimal::ZERO)
        .map(|s| s.commission_per_leg_side)
        .unwrap_or(breakeven_reference_commission);

    let mut num = 0.0;
    let mut den = 0.0;
    for item in items {
        let entry_prem_dec = item.gross_leg_premium_entry?;
        let exit_prem_dec = item.gross_leg_premium_exit?;
        if entry_prem_dec < Decimal::ZERO || exit_prem_dec < Decimal::ZERO {
            return None;
        }
        let entry_prem = entry_prem_dec.to_f64()?;
        let exit_prem = exit_prem_dec.to_f64()?;
        let base = item.base_pnl.to_f64()?;
        let leg_sides = u64::try_from(item.n_legs).ok()?.checked_mul(2)?;
        let comm = base_comm.checked_mul(Decimal::from(leg_sides))?.to_f64()?;
        let cap = item.min_capital.to_f64()?;
        if !base.is_finite()
            || !comm.is_finite()
            || !entry_prem.is_finite()
            || !exit_prem.is_finite()
            || !cap.is_finite()
            || cap <= 0.0
        {
            return None;
        }
        num += (base - comm) / cap;
        den += (entry_prem + exit_prem) / cap;
    }
    if !num.is_finite() || !den.is_finite() || den <= 0.0 {
        return None;
    }
    finite_ratio(num / den)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use cs_domain::investment::CostStressSpec;
    use cs_domain::position::DailyMarkSnapshot;
    use cs_domain::{StructureKind, TradeDirection};

    fn make_snap(
        id: &str,
        symbol: &str,
        entry_day: u32,
        exit_day: u32,
        gross_pnl: Decimal,
        cap_req: Decimal,
        is_pure_print: bool,
        with_marks: bool,
    ) -> TradeUnitSnapshot {
        let entry = chrono::Utc
            .with_ymd_and_hms(2025, 8, entry_day, 19, 55, 0)
            .unwrap();
        let exit = chrono::Utc
            .with_ymd_and_hms(2025, 8, exit_day, 19, 55, 0)
            .unwrap();
        let trading_costs = Decimal::new(260, 2);
        let net_pnl = gross_pnl - trading_costs;
        let daily_marks = with_marks.then(|| {
            vec![
                DailyMarkSnapshot {
                    date: entry.date_naive(),
                    spot: 100.0,
                    option_mark_value: Decimal::from(-800),
                    hedge_cum_pnl: Decimal::from(0),
                    daily_mtm_pnl: Decimal::from(0),
                    option_daily_mtm_pnl: Some(Decimal::from(0)),
                    bpr_required: Some(cap_req),
                },
                DailyMarkSnapshot {
                    date: exit.date_naive(),
                    spot: 101.0,
                    option_mark_value: Decimal::from(-800) + gross_pnl,
                    hedge_cum_pnl: Decimal::from(0),
                    daily_mtm_pnl: net_pnl,
                    option_daily_mtm_pnl: Some(net_pnl),
                    bpr_required: Some(cap_req),
                },
            ]
        });
        TradeUnitSnapshot {
            trade_id: id.to_string(),
            signal_name: "earnings_pre".to_string(),
            vehicle_id: "straddle-short".to_string(),
            symbol: symbol.to_string(),
            structure_kind: StructureKind::Straddle,
            direction: TradeDirection::Short,
            entry_time: entry,
            exit_time: exit,
            entry_date: entry.date_naive(),
            exit_date: exit.date_naive(),
            hold_trading_days: (exit_day - entry_day).max(1),
            n_legs: 2,
            spot_at_entry: 100.0,
            atm_iv_front: Some(0.40),
            entry_net_cost: Decimal::from(-800),
            gross_leg_premium_entry: Some(Decimal::from(800)),
            gross_leg_premium_exit: Some(Decimal::from(600)),
            capital_required_val: Some(cap_req),
            entry_initial_margin: Some(cap_req),
            theoretical_max_loss: None,
            hedge_capital: Some(Decimal::ZERO),
            gross_pnl,
            trading_costs,
            net_pnl,
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            has_static_arb_violation: false,
            entry_static_arb_violation: false,
            is_0dte_exit: false,
            is_pure_print,
            ex_ante_stress_loss: Some(1200.0),
            entry_score: Some(1.4),
            daily_marks,
        }
    }

    #[test]
    fn pure_signal_hygiene_split_and_exact_breakeven_half_spread() {
        let eval = PureSignalEvaluator;
        let mut dirty_floor = make_snap(
            "d1",
            "BAD",
            4,
            6,
            Decimal::from(100),
            Decimal::from(20),
            true,
            false,
        );
        dirty_floor.capital_required_val = Some(Decimal::from(20));
        let mut dirty_arb = make_snap(
            "d2",
            "ARB",
            4,
            6,
            Decimal::from(50),
            Decimal::from(2000),
            true,
            false,
        );
        dirty_arb.has_static_arb_violation = true;

        let snaps = vec![
            make_snap(
                "t1",
                "AAPL",
                4,
                6,
                Decimal::from(200),
                Decimal::from(2000),
                true,
                false,
            ),
            make_snap(
                "t2",
                "MSFT",
                5,
                7,
                Decimal::from(100),
                Decimal::from(2000),
                true,
                false,
            ),
            make_snap(
                "t3",
                "NVDA",
                6,
                8,
                Decimal::from(-50),
                Decimal::from(2000),
                false,
                false,
            ),
            make_snap(
                "t4",
                "META",
                7,
                11,
                Decimal::from(150),
                Decimal::from(2000),
                true,
                false,
            ),
            dirty_floor,
            dirty_arb,
        ];
        let cfg = PureSignalConfig::default();
        let report = eval.evaluate_snapshots(&snaps, &cfg).unwrap();

        assert_eq!(report.hygiene_audit.total_trades, 6);
        assert_eq!(report.hygiene_audit.clean_trades, 4);
        assert_eq!(report.hygiene_audit.excluded_trades, 2);
        assert_eq!(report.hygiene_audit.pure_print_clean_trades, 3);
        assert_eq!(report.hygiene_audit.below_min_capital_floor_n, 1);
        assert_eq!(report.hygiene_audit.static_arb_violation_n, 1);
        assert_eq!(
            report.calendar_book.as_ref().unwrap().series_mode,
            CalendarSeriesMode::CohortRealized
        );
        assert_eq!(report.min_capital_dist.as_ref().unwrap().n, 4);
        assert_eq!(report.pure_print_min_capital_dist.as_ref().unwrap().n, 3);

        // Verify exact breakeven half-spread yields mean return == 0.0
        let be_hs = report.breakeven_half_spread_pct.unwrap();
        assert!(be_hs > 0.0);
        let be_cfg = PureSignalConfig {
            cost_ladder: vec![CostStressSpec::new("be", Decimal::new(65, 2), be_hs).unwrap()],
            ..cfg.clone()
        };
        let be_report = eval.evaluate_snapshots(&snaps, &be_cfg).unwrap();
        let mean_at_be = be_report.cost_stress_outcomes[0]
            .mean_min_capital_return
            .unwrap();
        assert!(
            mean_at_be.abs() < 1e-10,
            "expected mean return 0 at breakeven half-spread, got {mean_at_be}"
        );

        // Verify exact breakeven commission yields mean return == 0.0
        let be_comm = report.breakeven_dollars_per_leg_side.unwrap();
        let comm_mean: f64 = [
            Decimal::from(200),
            Decimal::from(100),
            Decimal::from(-50),
            Decimal::from(150),
        ]
        .iter()
        .map(|g| (g.to_f64().unwrap() - be_comm * 4.0) / 2000.0)
        .sum::<f64>()
            / 4.0;
        assert!(
            comm_mean.abs() < 1e-12,
            "expected mean return 0 at breakeven commission, got {comm_mean}"
        );

        // Daily MTM mode detected when clean trades have daily_marks
        let mtm_snaps = vec![
            make_snap(
                "m1",
                "AAPL",
                4,
                6,
                Decimal::from(200),
                Decimal::from(2000),
                true,
                true,
            ),
            make_snap(
                "m2",
                "MSFT",
                5,
                7,
                Decimal::from(-40),
                Decimal::from(2000),
                true,
                true,
            ),
        ];
        let mtm_report = eval.evaluate_snapshots(&mtm_snaps, &cfg).unwrap();
        assert_eq!(
            mtm_report.calendar_book.as_ref().unwrap().series_mode,
            CalendarSeriesMode::DailyMtm
        );
    }

    #[test]
    fn pure_signal_rejects_duplicate_ids_and_mixed_signals() {
        let eval = PureSignalEvaluator;
        let cfg = PureSignalConfig::default();

        let t1 = make_snap(
            "dup",
            "AAPL",
            4,
            6,
            Decimal::from(100),
            Decimal::from(2000),
            true,
            false,
        );
        let t2 = make_snap(
            "dup",
            "MSFT",
            4,
            6,
            Decimal::from(100),
            Decimal::from(2000),
            true,
            false,
        );
        assert!(matches!(
            eval.evaluate_snapshots(&[t1.clone(), t2], &cfg),
            Err(InvestmentError::DuplicateTradeId { .. })
        ));

        let mut other_sig = make_snap(
            "t2",
            "MSFT",
            4,
            6,
            Decimal::from(100),
            Decimal::from(2000),
            true,
            false,
        );
        other_sig.signal_name = "different_signal".to_string();
        assert!(matches!(
            eval.evaluate_snapshots(&[t1, other_sig], &cfg),
            Err(InvestmentError::MixedIdentity {
                field: "signal_name",
                ..
            })
        ));
    }

    #[test]
    fn pure_signal_include_hedge_pnl_false_uses_option_only_daily_mtm() {
        let eval = PureSignalEvaluator;
        let mut hedged = make_snap(
            "h1",
            "AAPL",
            4,
            6,
            Decimal::from(200),
            Decimal::from(2000),
            true,
            false,
        );
        hedged.hedge_pnl = Some(Decimal::from(500));
        hedged.total_pnl_with_hedge = Some(hedged.net_pnl + Decimal::from(500));
        hedged.daily_marks = Some(vec![
            DailyMarkSnapshot {
                date: hedged.entry_date,
                spot: 100.0,
                option_mark_value: Decimal::from(-800),
                hedge_cum_pnl: Decimal::ZERO,
                daily_mtm_pnl: Decimal::ZERO,
                option_daily_mtm_pnl: Some(Decimal::ZERO),
                bpr_required: Some(Decimal::from(2000)),
            },
            DailyMarkSnapshot {
                date: NaiveDate::from_ymd_opt(2025, 8, 5).unwrap(),
                spot: 102.0,
                option_mark_value: Decimal::from(-700),
                hedge_cum_pnl: Decimal::from(300),
                daily_mtm_pnl: Decimal::from(400), // 100 opt + 300 hedge
                option_daily_mtm_pnl: Some(Decimal::from(100)),
                bpr_required: Some(Decimal::from(2000)),
            },
            DailyMarkSnapshot {
                date: hedged.exit_date,
                spot: 103.0,
                option_mark_value: Decimal::from(-600),
                hedge_cum_pnl: Decimal::from(500),
                daily_mtm_pnl: Decimal::new(29740, 2), // 97.40 opt + 200 hedge
                option_daily_mtm_pnl: Some(Decimal::new(9740, 2)),
                bpr_required: Some(Decimal::from(2000)),
            },
        ]);

        let cfg = PureSignalConfig {
            include_hedge_pnl: false,
            ..PureSignalConfig::default()
        };
        let report = eval.evaluate_snapshots(&[hedged.clone()], &cfg).unwrap();
        let book = report.calendar_book.as_ref().unwrap();
        assert_eq!(book.series_mode, CalendarSeriesMode::DailyMtm);
        let sum_ret: f64 = book.series.iter().map(|p| p.slot_capacity_return).sum();
        let expected_opt_ret = hedged.net_pnl.to_f64().unwrap() / 2000.0;
        assert!(
            (sum_ret - expected_opt_ret).abs() < 1e-10,
            "expected option-only sum {expected_opt_ret}, got {sum_ret}"
        );

        // Option-only denominator excludes hedge_capital when include_hedge_pnl == false
        let mut hedged_with_cap = make_snap(
            "hc1",
            "AAPL",
            4,
            6,
            Decimal::from(200),
            Decimal::from(2000),
            true,
            false,
        );
        hedged_with_cap.hedge_capital = Some(Decimal::from(8000));
        hedged_with_cap.hedge_pnl = Some(Decimal::from(500));
        hedged_with_cap.total_pnl_with_hedge = Some(hedged_with_cap.net_pnl + Decimal::from(500));
        let opt_only_rep = eval
            .evaluate_snapshots(&[hedged_with_cap.clone()], &cfg)
            .unwrap();
        assert_eq!(
            opt_only_rep.unit_economics[0].min_capital_floor,
            Some(Decimal::from(2000))
        );
        let expected_opt_cap_ret = hedged_with_cap.net_pnl.to_f64().unwrap() / 2000.0;
        assert!(
            (opt_only_rep.unit_economics[0].min_capital_return.unwrap() - expected_opt_cap_ret)
                .abs()
                < 1e-12
        );

        // Flat-PnL hedge with non-zero hedge cost (total_pnl_with_hedge != net_pnl) without
        // option_daily_mtm_pnl falls back to CohortRealized under include_hedge_pnl == false.
        let mut flat_hedge = make_snap(
            "fh1",
            "AAPL",
            4,
            6,
            Decimal::from(200),
            Decimal::from(2000),
            true,
            true,
        );
        flat_hedge.hedge_pnl = Some(Decimal::ZERO);
        flat_hedge.total_pnl_with_hedge = Some(flat_hedge.net_pnl - Decimal::from(5));
        for m in flat_hedge.daily_marks.as_mut().unwrap() {
            m.option_daily_mtm_pnl = None;
        }
        let flat_hedge_rep = eval.evaluate_snapshots(&[flat_hedge], &cfg).unwrap();
        assert_eq!(
            flat_hedge_rep.calendar_book.as_ref().unwrap().series_mode,
            CalendarSeriesMode::CohortRealized
        );

        // Hand-crafted hedged mark WITHOUT option_daily_mtm_pnl falls back to CohortRealized cleanly
        let mut legacy = hedged;
        for m in legacy.daily_marks.as_mut().unwrap() {
            m.option_daily_mtm_pnl = None;
        }
        let legacy_report = eval.evaluate_snapshots(&[legacy], &cfg).unwrap();
        assert_eq!(
            legacy_report.calendar_book.as_ref().unwrap().series_mode,
            CalendarSeriesMode::CohortRealized
        );
    }

    #[test]
    fn pure_signal_hygiene_flags_losses_beyond_min_capital_and_mixed_mode() {
        let eval = PureSignalEvaluator;
        let cfg = PureSignalConfig::default();

        let mut zero_dte = make_snap(
            "z1",
            "AAPL",
            4,
            6,
            Decimal::from(100),
            Decimal::from(2000),
            true,
            false,
        );
        zero_dte.is_0dte_exit = true;

        let mut missing_cap = make_snap(
            "m1",
            "MSFT",
            4,
            6,
            Decimal::from(100),
            Decimal::from(2000),
            true,
            false,
        );
        missing_cap.capital_required_val = None;

        let mut zero_cap = make_snap(
            "zcap",
            "NVDA",
            4,
            6,
            Decimal::from(100),
            Decimal::from(2000),
            true,
            false,
        );
        zero_cap.capital_required_val = Some(Decimal::ZERO);

        let clean_mtm = make_snap(
            "c1",
            "META",
            4,
            6,
            Decimal::from(200),
            Decimal::from(2000),
            true,
            true,
        );
        // Loss exceeding min capital (short gap-through: -2500 on 2000 margin)
        let clean_cohort_loss = make_snap(
            "c2",
            "AMZN",
            5,
            7,
            Decimal::from(-2500),
            Decimal::from(2000),
            true,
            false,
        );

        let report = eval
            .evaluate_snapshots(
                &[
                    zero_dte,
                    missing_cap,
                    zero_cap,
                    clean_mtm,
                    clean_cohort_loss,
                ],
                &cfg,
            )
            .unwrap();
        assert_eq!(report.hygiene_audit.zero_dte_exit_n, 1);
        assert_eq!(report.hygiene_audit.missing_min_capital_n, 2);
        assert_eq!(report.hygiene_audit.clean_trades, 2);
        assert_eq!(
            report
                .min_capital_dist
                .as_ref()
                .unwrap()
                .losses_beyond_min_capital_n,
            1
        );
        assert_eq!(
            report.calendar_book.as_ref().unwrap().series_mode,
            CalendarSeriesMode::Mixed
        );

        // NonFinitePnl check: Decimal cannot hold NaN/Inf, so valid Decimals record 0 non-finite flags.
        assert_eq!(report.hygiene_audit.non_finite_pnl_n, 0);
        // Custom breakeven_reference_commission respected when cost_ladder has only zero-commission rung.
        let custom_cfg = PureSignalConfig {
            breakeven_reference_commission: Decimal::from(2),
            cost_ladder: vec![CostStressSpec::new("gross", Decimal::ZERO, 0.0).unwrap()],
            ..cfg
        };
        let custom_report = eval
            .evaluate_snapshots(
                &[make_snap(
                    "b1",
                    "AAPL",
                    4,
                    6,
                    Decimal::from(100),
                    Decimal::from(2000),
                    true,
                    false,
                )],
                &custom_cfg,
            )
            .unwrap();
        // base = 100, comm = 2 * 4 = 8, prem sum = 1400 -> be_hs = (100 - 8) / 1400
        let expected_be = 92.0 / 1400.0;
        assert!((custom_report.breakeven_half_spread_pct.unwrap() - expected_be).abs() < 1e-12);
    }

    #[test]
    fn compute_cost_stress_report_edge_cases_validation_and_parity() {
        let ladder = CostStressSpec::default_ladder();
        let ref_comm = Decimal::new(65, 2);

        // 1. Missing gross premiums: hs == 0 populates, hs > 0 returns n_clean == 0,
        //    breakeven_half_spread_pct is None, breakeven_dollars_per_leg_side is Some.
        let missing_prem = vec![
            UnitCostInput {
                base_pnl: Decimal::from(200),
                min_capital: Decimal::from(2000),
                n_legs: 2,
                gross_leg_premium_entry: None,
                gross_leg_premium_exit: Some(Decimal::from(600)),
            },
            UnitCostInput {
                base_pnl: Decimal::from(-40),
                min_capital: Decimal::from(2000),
                n_legs: 2,
                gross_leg_premium_entry: Some(Decimal::from(800)),
                gross_leg_premium_exit: Some(Decimal::from(500)),
            },
        ];
        let rep_missing = compute_cost_stress_report(&missing_prem, &ladder, ref_comm).unwrap();
        assert_eq!(rep_missing.rungs[0].n_clean, 2);
        assert_eq!(rep_missing.rungs[1].n_clean, 2);
        assert_eq!(rep_missing.rungs[2].n_clean, 0);
        assert!(rep_missing.rungs[2].mean_return.is_none());
        assert!(rep_missing.breakeven_half_spread_pct.is_none());
        assert!((rep_missing.breakeven_dollars_per_leg_side.unwrap() - 20.0).abs() < 1e-12);

        // 2. Rejects n_legs == 0, min_capital <= 0, negative gross premiums, and Decimal overflow
        let base_item = UnitCostInput {
            base_pnl: Decimal::from(100),
            min_capital: Decimal::from(1000),
            n_legs: 2,
            gross_leg_premium_entry: Some(Decimal::from(500)),
            gross_leg_premium_exit: Some(Decimal::from(400)),
        };
        let mut bad_legs = base_item;
        bad_legs.n_legs = 0;
        assert!(compute_cost_stress_report(&[bad_legs], &ladder, ref_comm).is_err());

        let mut bad_cap = base_item;
        bad_cap.min_capital = Decimal::ZERO;
        assert!(compute_cost_stress_report(&[bad_cap], &ladder, ref_comm).is_err());

        let mut neg_entry = base_item;
        neg_entry.gross_leg_premium_entry = Some(Decimal::from(-1));
        assert!(compute_cost_stress_report(&[neg_entry], &ladder, ref_comm).is_err());

        let mut neg_exit = base_item;
        neg_exit.gross_leg_premium_exit = Some(Decimal::from(-1));
        assert!(compute_cost_stress_report(&[neg_exit], &ladder, ref_comm).is_err());

        let mut overflow_item = base_item;
        overflow_item.gross_leg_premium_entry = Some(Decimal::MAX);
        overflow_item.gross_leg_premium_exit = Some(Decimal::MAX);
        assert!(compute_cost_stress_report(&[overflow_item], &ladder, ref_comm).is_err());

        let mut overflow_sub = base_item;
        overflow_sub.base_pnl = Decimal::MIN;
        assert!(compute_cost_stress_report(&[overflow_sub], &ladder, ref_comm).is_err());

        // 3. Exact parity with PureSignalEvaluator::evaluate_snapshots
        let snaps = vec![
            make_snap(
                "p1",
                "AAPL",
                4,
                6,
                Decimal::from(200),
                Decimal::from(2000),
                true,
                false,
            ),
            make_snap(
                "p2",
                "MSFT",
                5,
                7,
                Decimal::from(-50),
                Decimal::from(2000),
                true,
                false,
            ),
        ];
        let cfg = PureSignalConfig::default();
        let eval_rep = PureSignalEvaluator
            .evaluate_snapshots(&snaps, &cfg)
            .unwrap();
        let direct_items: Vec<UnitCostInput> = snaps
            .iter()
            .map(|s| UnitCostInput {
                base_pnl: s.net_pnl + s.trading_costs,
                min_capital: s.capital_required_val.unwrap(),
                n_legs: s.n_legs,
                gross_leg_premium_entry: s.gross_leg_premium_entry,
                gross_leg_premium_exit: s.gross_leg_premium_exit,
            })
            .collect();
        let direct_rep = compute_cost_stress_report(
            &direct_items,
            &cfg.cost_ladder,
            cfg.breakeven_reference_commission,
        )
        .unwrap();
        assert_eq!(
            eval_rep.breakeven_half_spread_pct,
            direct_rep.breakeven_half_spread_pct
        );
        assert_eq!(
            eval_rep.breakeven_dollars_per_leg_side,
            direct_rep.breakeven_dollars_per_leg_side
        );
        assert_eq!(eval_rep.cost_stress_outcomes.len(), direct_rep.rungs.len());
        for (a, b) in eval_rep
            .cost_stress_outcomes
            .iter()
            .zip(direct_rep.rungs.iter())
        {
            assert_eq!(a.n_clean, b.n_clean);
            assert_eq!(a.mean_min_capital_return, b.mean_return);
            assert_eq!(a.median_min_capital_return, b.median_return);
            assert_eq!(a.win_rate, b.win_rate);
            assert_eq!(a.per_trade_sharpe, b.per_trade_sharpe);
        }
    }

    #[test]
    fn exit_side_hygiene_flag_audits_in_stage1_without_leaking_into_causal_sizing() {
        let snap = TradeUnitSnapshot {
            has_static_arb_violation: true,
            ..make_snap(
                "t1",
                "AAPL",
                4,
                8,
                Decimal::from(200),
                Decimal::from(2000),
                true,
                false,
            )
        };

        let report = PureSignalEvaluator
            .evaluate_snapshots(std::slice::from_ref(&snap), &PureSignalConfig::default())
            .unwrap();
        assert_eq!(report.hygiene_audit.static_arb_violation_n, 1);
        assert_eq!(report.hygiene_audit.excluded_trades, 1);
        assert_eq!(report.hygiene_audit.clean_trades, 0);

        assert!(
            cs_position::sizing::entry_hygiene_flags_for_snapshot(&snap, Decimal::from(50))
                .is_empty()
        );

        let out = crate::investment::risk_target::RiskTargetSimulator::default()
            .simulate(
                &[snap],
                Decimal::from(100_000),
                &crate::investment::risk_target::RiskTargetConfig::default(),
            )
            .unwrap();
        assert_eq!(out.decisions[0].skip_reason, None);
        assert!(out.decisions[0].final_contracts > 0);
    }
}
