//! Stage 1 signal evaluation: hygiene audit, unit returns, inference, calendar book.

use super::cost_stress::{compute_cost_stress_report, finite_ratio, UnitCostInput};
use crate::portfolio::error::PortfolioError;
use crate::portfolio::pnl::TRADING_DAYS_PER_YEAR;
use crate::portfolio::pnl::{
    can_use_marks, classify_series_mode, unit_daily_mtm, unit_gross_pnl, unit_net_pnl,
};
use chrono::NaiveDate;
use cs_domain::portfolio::{
    CalendarBookSummary, CalendarReturnPoint, CostStressOutcome, HygieneAudit, InferenceSummary,
    PureSignalConfig, PureSignalReport, QuantileSummary, ReturnDistribution, TradeUnitSnapshot,
    UnitEconomics, UnitHygieneFlag,
};
use cs_domain::{HedgeCapitalBasis, StructuredTradeResult, TradingCalendar, CONTRACT_MULTIPLIER};
use cs_portfolio_math::{
    compute_inference_summary, compute_return_distribution, mean, newey_west_se, sample_std,
    ReturnDistributionSummary,
};
use cs_position::sizing::{
    compute_expected_move_100x, compute_min_capital_floor, hygiene_flags_for_snapshot,
    unit_snapshot_from_structured_result,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use std::collections::{BTreeMap, BTreeSet};

/// Allocation-free Stage 1 evaluator producing `PureSignalReport` with zero equity/risk dependency.
#[derive(Debug, Clone, Copy, Default)]
pub struct SignalEvaluator;

impl SignalEvaluator {
    /// Evaluate a single `(signal, vehicle)` stream of `TradeUnitSnapshot` records.
    ///
    /// Invariant: independent of account equity, target risk, or other strategies (aside from the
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
    ) -> Result<PureSignalReport, PortfolioError> {
        config.validate().map_err(PortfolioError::InvalidConfig)?;
        for snap in snapshots {
            snap.validate().map_err(PortfolioError::InvalidInput)?;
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
                base_pnl: unit_gross_pnl(snap, config.include_hedge_pnl),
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
    ) -> Result<PureSignalReport, PortfolioError> {
        let mut snapshots = Vec::with_capacity(results.len());
        for r in results {
            snapshots.push(
                unit_snapshot_from_structured_result(
                    r,
                    hedge_basis,
                    hedge_margin_rate,
                    risk_free_rate,
                )
                .map_err(PortfolioError::InvalidInput)?,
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
    ) -> Result<Vec<PureSignalReport>, PortfolioError> {
        base_config
            .validate()
            .map_err(PortfolioError::InvalidConfig)?;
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

fn validate_unique_trade_ids(snapshots: &[TradeUnitSnapshot]) -> Result<(), PortfolioError> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for snap in snapshots {
        if !seen.insert(snap.trade_id.as_str()) {
            return Err(PortfolioError::DuplicateTradeId {
                trade_id: snap.trade_id.clone(),
                context: "SignalEvaluator snapshot stream",
            });
        }
    }
    Ok(())
}

fn infer_identity(snapshots: &[TradeUnitSnapshot]) -> Result<(String, String), PortfolioError> {
    let Some(first) = snapshots.first() else {
        return Ok(("empty".to_string(), "empty".to_string()));
    };
    for snap in &snapshots[1..] {
        if snap.signal_name != first.signal_name {
            return Err(PortfolioError::MixedIdentity {
                field: "signal_name",
                expected: first.signal_name.clone(),
                found: snap.signal_name.clone(),
            });
        }
        if snap.vehicle_id != first.vehicle_id {
            return Err(PortfolioError::MixedIdentity {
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

    let mut min_date = clean_pairs[0].0.entry_date;
    let mut max_date = clean_pairs[0].0.exit_date;

    for (snap, _, _) in clean_pairs {
        min_date = min_date.min(snap.entry_date);
        max_date = max_date.max(snap.exit_date);
    }

    let series_mode = classify_series_mode(
        clean_pairs.iter().map(|(snap, _, _)| *snap),
        include_hedge_pnl,
    );

    let mut day_sums: BTreeMap<NaiveDate, (usize, f64)> = BTreeMap::new();
    for (snap, cap_dec, unit_ret) in clean_pairs {
        let Some(cap_f64) = cap_dec.to_f64().filter(|v| v.is_finite() && *v > 0.0) else {
            continue;
        };
        if can_use_marks(snap, include_hedge_pnl) {
            if let Some(marks) = snap.daily_marks.as_ref() {
                for mark in marks {
                    let mtm_dec = unit_daily_mtm(mark, include_hedge_pnl);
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

#[cfg(test)]
#[path = "signal_tests.rs"]
pub(super) mod tests;
