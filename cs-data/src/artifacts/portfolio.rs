//! Tidy writers for the Stage 1–3 portfolio reports.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use cs_domain::portfolio::{
    EquityCurvePoint, PortfolioAllocationResult, PortfolioRealizedMetrics, PureSignalReport,
    RebalanceWeightRecord, RiskResponseCurve,
};
use polars::prelude::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::Serialize;

use super::{validate_output_extension, write_atomic, write_parquet_atomic, ArtifactError, Result};

pub(super) fn dec_to_f64(d: Decimal, field: &str) -> Result<f64> {
    let val = d
        .to_f64()
        .ok_or_else(|| parse_err!("non-representable Decimal for {field}: {d}"))?;
    ensure!(val.is_finite(), "non-finite Decimal for {field}: {d}");
    Ok(val)
}

fn opt_dec_to_f64(d: Option<Decimal>, field: &str) -> Result<Option<f64>> {
    match d {
        Some(v) => Ok(Some(dec_to_f64(v, field)?)),
        None => Ok(None),
    }
}

pub(super) fn derived_sibling_path(base: &Path, suffix: &str) -> Result<PathBuf> {
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| parse_err!("output path '{}' has no valid file stem", base.display()))?;
    let ext = base
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("parquet");
    Ok(base.with_file_name(format!("{stem}_{suffix}.{ext}")))
}

/// Write Stage 1 pure signal reports to Parquet (plus `_cost_ladder` & `_calendar_series` sidecars) or JSON.
pub fn write_pure_signal_reports(
    reports: &[PureSignalReport],
    output_path: &Path,
    drop_counts: Option<&BTreeMap<String, usize>>,
) -> Result<()> {
    let is_parquet = validate_output_extension(output_path, "--output")?;
    if let Some(drops) = drop_counts {
        let unique_signals: HashSet<&str> =
            reports.iter().map(|r| r.signal_name.as_str()).collect();
        ensure!(
            unique_signals.len() <= 1,
            "--drops cannot be attributed per signal when evaluating multiple signals ({} found); \
             MatrixDropRow has no signal_name column",
            unique_signals.len()
        );
        if !drops.is_empty() && !reports.is_empty() {
            let matched = reports
                .iter()
                .filter(|r| drops.contains_key(&r.vehicle_id))
                .count();
            if matched == 0 {
                tracing::warn!(
                    "--drops file ({} vehicle_id entries) matched 0 of {} evaluated vehicles",
                    drops.len(),
                    reports.len()
                );
            }
        }
    }
    let fill_stats: Vec<(Option<u64>, Option<u64>, Option<f64>)> = reports
        .iter()
        .map(|r| match drop_counts {
            Some(drops) => {
                let dropped = *drops.get(&r.vehicle_id).unwrap_or(&0) as u64;
                let executed = r.hygiene_audit.total_trades as u64;
                let opportunities = executed + dropped;
                let fill_rate_pct =
                    (opportunities > 0).then(|| 100.0 * executed as f64 / opportunities as f64);
                (Some(dropped), Some(opportunities), fill_rate_pct)
            }
            None => (None, None, None),
        })
        .collect();

    if !is_parquet {
        let json = match drop_counts {
            None => serde_json::to_vec_pretty(reports)?,
            Some(_) => {
                let mut enriched = Vec::with_capacity(reports.len());
                for (rep, &(dropped_n, opportunities_n, fill_rate_pct)) in
                    reports.iter().zip(fill_stats.iter())
                {
                    let mut obj = serde_json::to_value(rep)?;
                    if let Some(map) = obj.as_object_mut() {
                        map.insert("dropped_n".to_string(), serde_json::json!(dropped_n));
                        map.insert(
                            "opportunities_n".to_string(),
                            serde_json::json!(opportunities_n),
                        );
                        map.insert(
                            "fill_rate_pct".to_string(),
                            serde_json::json!(fill_rate_pct),
                        );
                    }
                    enriched.push(obj);
                }
                serde_json::to_vec_pretty(&enriched)?
            }
        };
        write_atomic(output_path, json)?;
        return Ok(());
    }

    let mut summary_df = DataFrame::new(vec![
        Series::new(
            "signal_name",
            reports
                .iter()
                .map(|r| r.signal_name.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "vehicle_id",
            reports
                .iter()
                .map(|r| r.vehicle_id.as_str())
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "min_capital_floor_threshold",
            reports
                .iter()
                .map(|r| dec_to_f64(r.min_capital_floor_threshold, "min_capital_floor_threshold"))
                .collect::<Result<Vec<_>>>()?,
        ),
        Series::new(
            "total_trades",
            reports
                .iter()
                .map(|r| r.hygiene_audit.total_trades as u64)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "dropped_n",
            fill_stats.iter().map(|s| s.0).collect::<Vec<_>>(),
        ),
        Series::new(
            "opportunities_n",
            fill_stats.iter().map(|s| s.1).collect::<Vec<_>>(),
        ),
        Series::new(
            "fill_rate_pct",
            fill_stats.iter().map(|s| s.2).collect::<Vec<_>>(),
        ),
        Series::new(
            "clean_trades",
            reports
                .iter()
                .map(|r| r.hygiene_audit.clean_trades as u64)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "excluded_trades",
            reports
                .iter()
                .map(|r| r.hygiene_audit.excluded_trades as u64)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_clean_trades",
            reports
                .iter()
                .map(|r| r.hygiene_audit.pure_print_clean_trades as u64)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "win_n",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.win_n as u64))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "loss_n",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.loss_n as u64))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "flat_n",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.flat_n as u64))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "mean_ret",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.mean))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "median_ret",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.median))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "win_rate",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.win_rate))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "loss_rate",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.loss_rate))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "mean_win",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.mean_win))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "mean_loss",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.mean_loss))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "median_win",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.median_win))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "median_loss",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.median_loss))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "payoff_ratio",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.payoff_ratio))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "gain_to_pain",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.gain_to_pain))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "std_ret",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.std))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "skewness",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.skewness))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "excess_kurtosis",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.excess_kurtosis))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "cvar_95",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().map(|d| d.cvar_95))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "per_trade_sharpe",
            reports
                .iter()
                .map(|r| r.min_capital_dist.as_ref().and_then(|d| d.per_trade_sharpe))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_mean_ret",
            reports
                .iter()
                .map(|r| r.pure_print_min_capital_dist.as_ref().map(|d| d.mean))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_median_ret",
            reports
                .iter()
                .map(|r| r.pure_print_min_capital_dist.as_ref().map(|d| d.median))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_win_n",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .map(|d| d.win_n as u64)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_loss_n",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .map(|d| d.loss_n as u64)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_flat_n",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .map(|d| d.flat_n as u64)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_win_rate",
            reports
                .iter()
                .map(|r| r.pure_print_min_capital_dist.as_ref().map(|d| d.win_rate))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_loss_rate",
            reports
                .iter()
                .map(|r| r.pure_print_min_capital_dist.as_ref().map(|d| d.loss_rate))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_mean_win",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.mean_win)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_mean_loss",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.mean_loss)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_median_win",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.median_win)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_median_loss",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.median_loss)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_payoff_ratio",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.payoff_ratio)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "pure_print_gain_to_pain",
            reports
                .iter()
                .map(|r| {
                    r.pure_print_min_capital_dist
                        .as_ref()
                        .and_then(|d| d.gain_to_pain)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "date_clustered_t_stat",
            reports
                .iter()
                .map(|r| r.inference.date_clustered_t_stat)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "psr_vs_zero",
            reports
                .iter()
                .map(|r| r.inference.psr_vs_zero)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "dsr",
            reports.iter().map(|r| r.inference.dsr).collect::<Vec<_>>(),
        ),
        Series::new(
            "calendar_series_mode",
            reports
                .iter()
                .map(|r| r.calendar_book.as_ref().map(|c| c.series_mode.as_str()))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "active_days",
            reports
                .iter()
                .map(|r| r.calendar_book.as_ref().map(|c| c.active_days as u64))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "slot_capacity_ann_sharpe",
            reports
                .iter()
                .map(|r| {
                    r.calendar_book
                        .as_ref()
                        .and_then(|c| c.slot_capacity_ann_sharpe)
                })
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "newey_west_t_stat",
            reports
                .iter()
                .map(|r| r.calendar_book.as_ref().and_then(|c| c.newey_west_t_stat))
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "breakeven_half_spread_pct",
            reports
                .iter()
                .map(|r| r.breakeven_half_spread_pct)
                .collect::<Vec<_>>(),
        ),
        Series::new(
            "breakeven_dollars_per_leg_side",
            reports
                .iter()
                .map(|r| r.breakeven_dollars_per_leg_side)
                .collect::<Vec<_>>(),
        ),
    ])?;
    write_parquet_atomic(&mut summary_df, output_path)?;

    // Sidecar 1: cost ladder
    let mut cl_signal = Vec::new();
    let mut cl_vehicle = Vec::new();
    let mut cl_label = Vec::new();
    let mut cl_comm = Vec::new();
    let mut cl_hs = Vec::new();
    let mut cl_n = Vec::new();
    let mut cl_mean = Vec::new();
    let mut cl_median = Vec::new();
    let mut cl_sharpe = Vec::new();
    let mut cl_win = Vec::new();
    for r in reports {
        for o in &r.cost_stress_outcomes {
            cl_signal.push(r.signal_name.as_str());
            cl_vehicle.push(r.vehicle_id.as_str());
            cl_label.push(o.spec.label.as_str());
            cl_comm.push(dec_to_f64(
                o.spec.commission_per_leg_side,
                "commission_per_leg_side",
            )?);
            cl_hs.push(o.spec.half_spread_pct);
            cl_n.push(o.n_clean as u64);
            cl_mean.push(o.mean_min_capital_return);
            cl_median.push(o.median_min_capital_return);
            cl_sharpe.push(o.per_trade_sharpe);
            cl_win.push(o.win_rate);
        }
    }
    let mut cost_df = DataFrame::new(vec![
        Series::new("signal_name", cl_signal),
        Series::new("vehicle_id", cl_vehicle),
        Series::new("label", cl_label),
        Series::new("commission_per_leg_side", cl_comm),
        Series::new("half_spread_pct", cl_hs),
        Series::new("n_clean", cl_n),
        Series::new("mean_min_capital_return", cl_mean),
        Series::new("median_min_capital_return", cl_median),
        Series::new("per_trade_sharpe", cl_sharpe),
        Series::new("win_rate", cl_win),
    ])?;
    write_parquet_atomic(
        &mut cost_df,
        &derived_sibling_path(output_path, "cost_ladder")?,
    )?;

    // Sidecar 2: calendar series
    let mut cal_signal = Vec::new();
    let mut cal_vehicle = Vec::new();
    let mut cal_mode = Vec::new();
    let mut cal_date = Vec::new();
    let mut cal_active = Vec::new();
    let mut cal_ew = Vec::new();
    let mut cal_slot = Vec::new();
    for r in reports {
        if let Some(cb) = &r.calendar_book {
            for pt in &cb.series {
                cal_signal.push(r.signal_name.as_str());
                cal_vehicle.push(r.vehicle_id.as_str());
                cal_mode.push(cb.series_mode.as_str());
                cal_date.push(pt.date.format("%Y-%m-%d").to_string());
                cal_active.push(pt.active_count as u64);
                cal_ew.push(pt.active_ew_return);
                cal_slot.push(pt.slot_capacity_return);
            }
        }
    }
    let mut cal_df = DataFrame::new(vec![
        Series::new("signal_name", cal_signal),
        Series::new("vehicle_id", cal_vehicle),
        Series::new("series_mode", cal_mode),
        Series::new("date", cal_date),
        Series::new("active_count", cal_active),
        Series::new("active_ew_return", cal_ew),
        Series::new("slot_capacity_return", cal_slot),
    ])?;
    write_parquet_atomic(
        &mut cal_df,
        &derived_sibling_path(output_path, "calendar_series")?,
    )?;

    Ok(())
}

/// Write Stage 2 risk-response curves (2D grid + `min_viable_equity_90pct`) to Parquet or JSON.
pub fn write_risk_response_curves(curves: &[RiskResponseCurve], output_path: &Path) -> Result<()> {
    let is_parquet = validate_output_extension(output_path, "--output")?;
    if !is_parquet {
        let json = serde_json::to_vec_pretty(curves)?;
        write_atomic(output_path, json)?;
        return Ok(());
    }

    let mut signal_name = Vec::new();
    let mut vehicle_id = Vec::new();
    let mut policy = Vec::new();
    let mut target_risk = Vec::new();
    let mut initial_equity = Vec::new();
    let mut final_equity = Vec::new();
    let mut realized_ann_vol = Vec::new();
    let mut vol_tracking_ratio = Vec::new();
    let mut cagr = Vec::new();
    let mut total_return_pct = Vec::new();
    let mut ann_sharpe = Vec::new();
    let mut sortino = Vec::new();
    let mut calmar = Vec::new();
    let mut max_drawdown_pct = Vec::new();
    let mut worst_day_pct = Vec::new();
    let mut trades_evaluated = Vec::new();
    let mut trades_executed = Vec::new();
    let mut trades_unresolved_exit = Vec::new();
    let mut skip_rate_min_lot_pct = Vec::new();
    let mut skip_rate_bpr_pct = Vec::new();
    let mut mean_contracts = Vec::new();
    let mut mean_bpr_util_pct = Vec::new();
    let mut peak_bpr_util_pct = Vec::new();
    let mut binding_regime = Vec::new();
    let mut series_mode = Vec::new();
    let mut min_viable_equity_90pct = Vec::new();

    for c in curves {
        for p in &c.points {
            let mve = c
                .min_viable_equity_90pct
                .iter()
                .find(|(t, _)| (*t - p.target_risk).abs() <= 1e-12)
                .map(|(_, eq)| opt_dec_to_f64(*eq, "min_viable_equity_90pct"))
                .transpose()?
                .flatten();
            signal_name.push(c.signal_name.as_str());
            vehicle_id.push(c.vehicle_id.as_str());
            policy.push(c.policy_label.as_str());
            target_risk.push(p.target_risk);
            initial_equity.push(dec_to_f64(p.initial_equity, "initial_equity")?);
            final_equity.push(dec_to_f64(p.final_equity, "final_equity")?);
            realized_ann_vol.push(p.realized_ann_vol);
            vol_tracking_ratio.push(p.vol_tracking_ratio);
            cagr.push(p.cagr);
            total_return_pct.push(p.total_return_pct);
            ann_sharpe.push(p.ann_sharpe);
            sortino.push(p.sortino);
            calmar.push(p.calmar);
            max_drawdown_pct.push(p.max_drawdown_pct);
            worst_day_pct.push(p.worst_day_pct);
            trades_evaluated.push(p.trades_evaluated as u64);
            trades_executed.push(p.trades_executed as u64);
            trades_unresolved_exit.push(p.trades_unresolved_exit as u64);
            skip_rate_min_lot_pct.push(p.skip_rate_min_lot_pct);
            skip_rate_bpr_pct.push(p.skip_rate_bpr_pct);
            mean_contracts.push(p.mean_contracts);
            mean_bpr_util_pct.push(p.mean_bpr_util_pct);
            peak_bpr_util_pct.push(p.peak_bpr_util_pct);
            binding_regime.push(format!("{:?}", p.binding_regime));
            series_mode.push(p.series_mode.as_str());
            min_viable_equity_90pct.push(mve);
        }
    }

    let mut df = DataFrame::new(vec![
        Series::new("signal_name", signal_name),
        Series::new("vehicle_id", vehicle_id),
        Series::new("policy", policy),
        Series::new("target_risk", target_risk),
        Series::new("initial_equity", initial_equity),
        Series::new("final_equity", final_equity),
        Series::new("realized_ann_vol", realized_ann_vol),
        Series::new("vol_tracking_ratio", vol_tracking_ratio),
        Series::new("cagr", cagr),
        Series::new("total_return_pct", total_return_pct),
        Series::new("ann_sharpe", ann_sharpe),
        Series::new("sortino", sortino),
        Series::new("calmar", calmar),
        Series::new("max_drawdown_pct", max_drawdown_pct),
        Series::new("worst_day_pct", worst_day_pct),
        Series::new("trades_evaluated", trades_evaluated),
        Series::new("trades_executed", trades_executed),
        Series::new("trades_unresolved_exit", trades_unresolved_exit),
        Series::new("skip_rate_min_lot_pct", skip_rate_min_lot_pct),
        Series::new("skip_rate_bpr_pct", skip_rate_bpr_pct),
        Series::new("mean_contracts", mean_contracts),
        Series::new("mean_bpr_util_pct", mean_bpr_util_pct),
        Series::new("peak_bpr_util_pct", peak_bpr_util_pct),
        Series::new("binding_regime", binding_regime),
        Series::new("series_mode", series_mode),
        Series::new("min_viable_equity_90pct", min_viable_equity_90pct),
    ])?;
    write_parquet_atomic(&mut df, output_path)
}

#[derive(Serialize)]
pub(super) struct RebalanceWeightJsonRow {
    rebalance_date: String,
    window_end_exclusive: Option<String>,
    n_observations: usize,
    diversification_ratio: Option<f64>,
    cash_weight: f64,
    weights: Vec<cs_domain::portfolio::StrategyWeight>,
}

#[derive(Serialize)]
pub(super) struct RealizedMetricsJson {
    total_return_pct: f64,
    cagr: Option<f64>,
    ann_vol: Option<f64>,
    ann_sharpe: Option<f64>,
    sortino: Option<f64>,
    calmar: Option<f64>,
    max_drawdown_pct: f64,
    worst_day_pct: Option<f64>,
    mean_bpr_util_pct: f64,
    peak_bpr_util_pct: f64,
}

impl From<&RebalanceWeightRecord> for RebalanceWeightJsonRow {
    fn from(r: &RebalanceWeightRecord) -> Self {
        Self {
            rebalance_date: r.rebalance_date.format("%Y-%m-%d").to_string(),
            window_end_exclusive: r
                .window_end_exclusive
                .map(|d| d.format("%Y-%m-%d").to_string()),
            n_observations: r.n_observations,
            diversification_ratio: r.diversification_ratio,
            cash_weight: r.cash_weight,
            weights: r.weights.clone(),
        }
    }
}

impl From<&PortfolioRealizedMetrics> for RealizedMetricsJson {
    fn from(rm: &PortfolioRealizedMetrics) -> Self {
        Self {
            total_return_pct: rm.total_return_pct,
            cagr: rm.cagr,
            ann_vol: rm.ann_vol,
            ann_sharpe: rm.ann_sharpe,
            sortino: rm.sortino,
            calmar: rm.calmar,
            max_drawdown_pct: rm.max_drawdown_pct,
            worst_day_pct: rm.worst_day_pct,
            mean_bpr_util_pct: rm.mean_bpr_util_pct,
            peak_bpr_util_pct: rm.peak_bpr_util_pct,
        }
    }
}

#[derive(Serialize)]
struct PortfolioAllocationJson<'a> {
    report: &'a cs_domain::portfolio::PortfolioAllocationReport,
    rebalance_history: Vec<RebalanceWeightJsonRow>,
    realized_metrics: RealizedMetricsJson,
}

/// Write Stage 3 portfolio allocation report to Parquet (with `_strategies`, `_correlations`,
/// `_weights`, and `_equity_curve` sidecars) or JSON.
pub fn write_portfolio_allocation_result(
    result: &PortfolioAllocationResult,
    output_path: &Path,
) -> Result<()> {
    let is_parquet = validate_output_extension(output_path, "--output")?;
    let rep = &result.report;
    let rm = &result.realized_metrics;

    if !is_parquet {
        let payload = PortfolioAllocationJson {
            report: rep,
            rebalance_history: result.rebalance_history.iter().map(Into::into).collect(),
            realized_metrics: rm.into(),
        };
        let json = serde_json::to_vec_pretty(&payload)?;
        write_atomic(output_path, json)?;
        return Ok(());
    }

    let policy_str = format!("{:?}", rep.policy);
    let cadence_str = format!("{:?}", rep.rebalance_cadence);
    let warnings_joined = if rep.warnings.is_empty() {
        None
    } else {
        Some(rep.warnings.join(" | "))
    };
    let mut summary_df = DataFrame::new(vec![
        Series::new("policy", vec![policy_str.as_str()]),
        Series::new("rebalance_cadence", vec![cadence_str.as_str()]),
        Series::new("is_in_sample_only", vec![rep.is_in_sample_only]),
        Series::new("series_mode", vec![rep.series_mode.as_str()]),
        Series::new(
            "initial_equity",
            vec![dec_to_f64(rep.initial_equity, "initial_equity")?],
        ),
        Series::new(
            "final_equity",
            vec![dec_to_f64(rep.final_equity, "final_equity")?],
        ),
        Series::new("target_ann_vol", vec![rep.target_ann_vol]),
        Series::new("diversification_ratio", vec![rep.diversification_ratio]),
        Series::new("cash_weight", vec![rep.cash_weight]),
        Series::new(
            "start_date",
            vec![rep.start_date.map(|d| d.format("%Y-%m-%d").to_string())],
        ),
        Series::new(
            "end_date",
            vec![rep.end_date.map(|d| d.format("%Y-%m-%d").to_string())],
        ),
        Series::new("total_return_pct", vec![rm.total_return_pct]),
        Series::new("cagr", vec![rm.cagr]),
        Series::new("ann_vol", vec![rm.ann_vol]),
        Series::new("ann_sharpe", vec![rm.ann_sharpe]),
        Series::new("sortino", vec![rm.sortino]),
        Series::new("calmar", vec![rm.calmar]),
        Series::new("max_drawdown_pct", vec![rm.max_drawdown_pct]),
        Series::new("worst_day_pct", vec![rm.worst_day_pct]),
        Series::new("mean_bpr_util_pct", vec![rm.mean_bpr_util_pct]),
        Series::new("peak_bpr_util_pct", vec![rm.peak_bpr_util_pct]),
        Series::new("warnings", vec![warnings_joined]),
    ])?;
    write_parquet_atomic(&mut summary_df, output_path)?;

    // Sidecar 1: strategies (screening + latest weights + attribution)
    let mut sl_id = Vec::new();
    let mut sl_veh = Vec::new();
    let mut sl_qual = Vec::new();
    let mut sl_reasons = Vec::new();
    let mut sl_n_clean = Vec::new();
    let mut sl_net_mean = Vec::new();
    let mut sl_weight = Vec::new();
    let mut sl_alloc_eq = Vec::new();
    let mut sl_ann_vol = Vec::new();
    let mut sl_rc_pct = Vec::new();
    let mut sl_pnl = Vec::new();
    let mut sl_contrib = Vec::new();
    let mut sl_exec = Vec::new();
    let mut sl_skip_lot = Vec::new();
    let mut sl_skip_bpr = Vec::new();
    let mut sl_unresolved = Vec::new();
    for s in &rep.screening_outcomes {
        let w = rep
            .weights
            .iter()
            .find(|x| x.strategy_id == s.strategy.strategy_id);
        let a = rep
            .attributions
            .iter()
            .find(|x| x.strategy_id == s.strategy.strategy_id);
        sl_id.push(s.strategy.strategy_id.as_str());
        sl_veh.push(s.strategy.vehicle_id.as_str());
        sl_qual.push(s.qualified);
        sl_reasons.push((!s.reasons.is_empty()).then(|| s.reasons.join("; ")));
        sl_n_clean.push(s.n_clean as u64);
        sl_net_mean.push(s.net_mean_return);
        sl_weight.push(w.map_or(0.0, |x| x.weight));
        sl_alloc_eq.push(match w {
            Some(x) => dec_to_f64(x.allocated_equity, "allocated_equity")?,
            None => 0.0,
        });
        sl_ann_vol.push(w.and_then(|x| x.standalone_ann_vol));
        sl_rc_pct.push(w.and_then(|x| x.risk_contribution_pct));
        sl_pnl.push(match a {
            Some(x) => dec_to_f64(x.realized_pnl, "realized_pnl")?,
            None => 0.0,
        });
        sl_contrib.push(a.map_or(0.0, |x| x.contribution_to_return_pct));
        sl_exec.push(a.map_or(0, |x| x.trades_executed as u64));
        sl_skip_lot.push(a.map_or(0, |x| x.trades_skipped_min_lot as u64));
        sl_skip_bpr.push(a.map_or(0, |x| x.trades_skipped_bpr as u64));
        sl_unresolved.push(a.map_or(0, |x| x.trades_unresolved_exit as u64));
    }
    let mut strategies_df = DataFrame::new(vec![
        Series::new("strategy_id", sl_id),
        Series::new("vehicle_id", sl_veh),
        Series::new("qualified", sl_qual),
        Series::new("reasons", sl_reasons),
        Series::new("n_clean", sl_n_clean),
        Series::new("net_mean_return", sl_net_mean),
        Series::new("weight", sl_weight),
        Series::new("allocated_equity", sl_alloc_eq),
        Series::new("standalone_ann_vol", sl_ann_vol),
        Series::new("risk_contribution_pct", sl_rc_pct),
        Series::new("realized_pnl", sl_pnl),
        Series::new("contribution_to_return_pct", sl_contrib),
        Series::new("trades_executed", sl_exec),
        Series::new("trades_skipped_min_lot", sl_skip_lot),
        Series::new("trades_skipped_bpr", sl_skip_bpr),
        Series::new("trades_unresolved_exit", sl_unresolved),
    ])?;
    write_parquet_atomic(
        &mut strategies_df,
        &derived_sibling_path(output_path, "strategies")?,
    )?;

    // Sidecar 2: correlations (full & downside)
    let mut c_a = Vec::new();
    let mut c_b = Vec::new();
    let mut c_sample_cov = Vec::new();
    let mut c_shrunk_cov = Vec::new();
    let mut c_corr = Vec::new();
    let mut c_down = Vec::new();
    if let Some(dm) = &rep.dependence_matrix {
        for (i, id_i) in dm.strategy_ids.iter().enumerate() {
            for (j, id_j) in dm.strategy_ids.iter().enumerate() {
                c_a.push(id_i.as_str());
                c_b.push(id_j.as_str());
                c_sample_cov.push(dm.sample_covariance[i][j]);
                c_shrunk_cov.push(dm.shrunk_covariance[i][j]);
                c_corr.push(dm.correlation[i][j]);
                c_down.push(dm.downside_correlation[i][j]);
            }
        }
    }
    let mut corr_df = DataFrame::new(vec![
        Series::new("strategy_a", c_a),
        Series::new("strategy_b", c_b),
        Series::new("sample_cov", c_sample_cov),
        Series::new("shrunk_cov", c_shrunk_cov),
        Series::new("correlation", c_corr),
        Series::new("downside_correlation", c_down),
    ])?;
    write_parquet_atomic(
        &mut corr_df,
        &derived_sibling_path(output_path, "correlations")?,
    )?;

    // Sidecar 3: rebalance weights history
    let mut w_date = Vec::new();
    let mut w_end_excl = Vec::new();
    let mut w_nobs = Vec::new();
    let mut w_id = Vec::new();
    let mut w_wt = Vec::new();
    let mut w_eq = Vec::new();
    let mut w_vol = Vec::new();
    let mut w_rc = Vec::new();
    let mut w_dr = Vec::new();
    let mut w_cash = Vec::new();
    for rec in &result.rebalance_history {
        let d_str = rec.rebalance_date.format("%Y-%m-%d").to_string();
        let ex_str = rec
            .window_end_exclusive
            .map(|d| d.format("%Y-%m-%d").to_string());
        for sw in &rec.weights {
            w_date.push(d_str.clone());
            w_end_excl.push(ex_str.clone());
            w_nobs.push(rec.n_observations as u64);
            w_id.push(sw.strategy_id.as_str());
            w_wt.push(sw.weight);
            w_eq.push(dec_to_f64(sw.allocated_equity, "allocated_equity")?);
            w_vol.push(sw.standalone_ann_vol);
            w_rc.push(sw.risk_contribution_pct);
            w_dr.push(rec.diversification_ratio);
            w_cash.push(rec.cash_weight);
        }
    }
    let mut weights_df = DataFrame::new(vec![
        Series::new("rebalance_date", w_date),
        Series::new("window_end_exclusive", w_end_excl),
        Series::new("n_observations", w_nobs),
        Series::new("strategy_id", w_id),
        Series::new("weight", w_wt),
        Series::new("allocated_equity", w_eq),
        Series::new("standalone_ann_vol", w_vol),
        Series::new("risk_contribution_pct", w_rc),
        Series::new("diversification_ratio", w_dr),
        Series::new("cash_weight", w_cash),
    ])?;
    write_parquet_atomic(
        &mut weights_df,
        &derived_sibling_path(output_path, "weights")?,
    )?;

    // Sidecar 4: daily equity & BPR curve
    write_equity_curve_parquet(
        &rep.equity_curve,
        &derived_sibling_path(output_path, "equity_curve")?,
    )?;

    Ok(())
}

pub(super) fn write_equity_curve_parquet(
    equity_curve: &[EquityCurvePoint],
    output_path: &Path,
) -> Result<()> {
    let mut eq_date = Vec::new();
    let mut eq_val = Vec::new();
    let mut eq_ret = Vec::new();
    let mut eq_dd = Vec::new();
    let mut eq_open = Vec::new();
    let mut eq_bpr = Vec::new();
    let mut eq_bpr_pct = Vec::new();
    for pt in equity_curve {
        eq_date.push(pt.date.format("%Y-%m-%d").to_string());
        eq_val.push(dec_to_f64(pt.equity, "equity")?);
        eq_ret.push(pt.daily_return);
        eq_dd.push(pt.drawdown_pct);
        eq_open.push(pt.open_positions as u64);
        eq_bpr.push(dec_to_f64(pt.bpr_used, "bpr_used")?);
        eq_bpr_pct.push(pt.bpr_utilization_pct);
    }
    let mut eq_df = DataFrame::new(vec![
        Series::new("date", eq_date),
        Series::new("equity", eq_val),
        Series::new("daily_return", eq_ret),
        Series::new("drawdown_pct", eq_dd),
        Series::new("open_positions", eq_open),
        Series::new("bpr_used", eq_bpr),
        Series::new("bpr_utilization_pct", eq_bpr_pct),
    ])?;
    write_parquet_atomic(&mut eq_df, output_path)
}
