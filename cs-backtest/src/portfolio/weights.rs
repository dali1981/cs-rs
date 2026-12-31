//! Rebalance boundaries and per-window weight estimation.

use super::dependence::AlignedSeries;
use super::error::decimal_from_f64;
use super::error::PortfolioError;
use super::pnl::TRADING_DAYS_PER_YEAR;
use chrono::{Datelike, NaiveDate};
use cs_domain::portfolio::RebalanceWeightRecord;
use cs_domain::portfolio::{AllocationPolicy, RebalanceCadence, StrategyWeight};
use cs_portfolio_math::{
    cvar_constrained_allocation, equal_risk_contribution, equal_weight, inverse_volatility,
    risk_contributions, shrinkage_mean_variance,
};
use rust_decimal::Decimal;
use std::collections::{BTreeMap, BTreeSet};

const WEIGHT_SUM_TOL: f64 = 1e-9;

pub(super) fn rebalance_boundaries(
    trading_days: &[NaiveDate],
    cadence: RebalanceCadence,
) -> Vec<NaiveDate> {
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

pub(super) fn portfolio_vol_and_dr(
    cov: &[Vec<f64>],
    weights: &[f64],
) -> (Option<f64>, Option<f64>) {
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

pub(super) fn optimize_weights(
    policy: &AllocationPolicy,
    returns_matrix: &[Vec<f64>],
    cov: &[Vec<f64>],
    max_strategy_weight: Option<f64>,
) -> Result<Vec<f64>, PortfolioError> {
    let m = cov.len();
    let raw = match policy {
        AllocationPolicy::EqualWeight => equal_weight(m, max_strategy_weight)?,
        AllocationPolicy::InverseVolatility => inverse_volatility(cov, max_strategy_weight)?,
        AllocationPolicy::EqualRiskContribution => {
            equal_risk_contribution(cov, max_strategy_weight)?
        }
        AllocationPolicy::ShrinkageMeanVariance { risk_aversion } => {
            shrinkage_mean_variance(returns_matrix, cov, *risk_aversion, max_strategy_weight)?
        }
        AllocationPolicy::CvarConstrained { alpha, max_cvar } => cvar_constrained_allocation(
            returns_matrix,
            cov,
            *alpha,
            *max_cvar,
            max_strategy_weight,
        )?,
    };

    let w_max = max_strategy_weight.unwrap_or(1.0);
    let mut sum = 0.0;
    let mut out = Vec::with_capacity(m);
    for wi in raw {
        if !wi.is_finite() || wi < -WEIGHT_SUM_TOL || wi > w_max + WEIGHT_SUM_TOL {
            return Err(PortfolioError::Optimization(format!(
                "optimizer produced out-of-bounds weight {wi}"
            )));
        }
        let clamped = wi.clamp(0.0, w_max);
        sum += clamped;
        out.push(clamped);
    }
    if sum > 1.0 + WEIGHT_SUM_TOL {
        return Err(PortfolioError::Optimization(format!(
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

pub(super) fn zero_strategy_weights(all_ids: &[String]) -> Vec<StrategyWeight> {
    all_ids
        .iter()
        .map(|id| StrategyWeight {
            strategy_id: id.clone(),
            weight: 0.0,
            allocated_equity: Decimal::ZERO,
            standalone_ann_vol: None,
            risk_contribution_pct: None,
        })
        .collect()
}

pub(super) struct WindowWeightContext<'a> {
    pub(super) rebalance_date: NaiveDate,
    pub(super) window_end_exclusive: Option<NaiveDate>,
    pub(super) initial_equity: Decimal,
    pub(super) policy: &'a AllocationPolicy,
    pub(super) max_strategy_weight: Option<f64>,
}

pub(super) fn estimate_window_weights(
    all_strategy_ids: &[String],
    aligned: Option<&AlignedSeries>,
    cov: Option<&[Vec<f64>]>,
    ctx: WindowWeightContext<'_>,
    warnings: &mut Vec<String>,
) -> Result<RebalanceWeightRecord, PortfolioError> {
    let WindowWeightContext {
        rebalance_date,
        window_end_exclusive,
        initial_equity,
        policy,
        max_strategy_weight,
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
            weights: zero_strategy_weights(all_strategy_ids),
            portfolio_ann_vol: None,
            diversification_ratio: None,
            cash_weight: 1.0,
        });
    };

    let sub_weights = optimize_weights(policy, &aligned.matrix, cov, max_strategy_weight)?;
    let rcs = risk_contributions(cov, &sub_weights).ok();
    let (portfolio_ann_vol, diversification_ratio) = portfolio_vol_and_dr(cov, &sub_weights);
    let weight_sum: f64 = sub_weights.iter().sum();
    let cash_weight = (1.0 - weight_sum).max(0.0);

    let mut by_id: BTreeMap<&str, StrategyWeight> = BTreeMap::new();
    for (idx, id) in aligned.strategy_ids.iter().enumerate() {
        let w = sub_weights[idx];
        let weight_dec = decimal_from_f64(w, "allocated_equity_weight")?;
        let allocated_equity =
            initial_equity
                .checked_mul(weight_dec)
                .ok_or(PortfolioError::NumericOverflow {
                    context: "allocated_equity",
                })?;
        let standalone_ann_vol = Some(cov[idx][idx].max(0.0).sqrt() * TRADING_DAYS_PER_YEAR.sqrt());
        let risk_contribution_pct = rcs.as_ref().map(|r| r[idx] * 100.0);
        by_id.insert(
            id.as_str(),
            StrategyWeight {
                strategy_id: id.clone(),
                weight: w,
                allocated_equity,
                standalone_ann_vol,
                risk_contribution_pct,
            },
        );
    }

    let weights: Vec<StrategyWeight> = all_strategy_ids
        .iter()
        .map(|id| {
            by_id.get(id.as_str()).cloned().unwrap_or(StrategyWeight {
                strategy_id: id.clone(),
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

/// Stamp each strategy's dollar allocation from the live equity at the rebalance.
pub(crate) fn stamp_rebalance_equity(
    record: &mut RebalanceWeightRecord,
    equity: Decimal,
) -> Result<(), PortfolioError> {
    for sw in &mut record.weights {
        let weight_dec = decimal_from_f64(sw.weight, "rebalance_strategy_weight")?;
        sw.allocated_equity =
            equity
                .checked_mul(weight_dec)
                .ok_or(PortfolioError::NumericOverflow {
                    context: "rebalance_allocated_equity",
                })?;
    }
    Ok(())
}

pub(crate) fn active_rebalance_index(
    history: &[RebalanceWeightRecord],
    date: NaiveDate,
) -> Option<usize> {
    history.iter().rposition(|r| r.rebalance_date <= date)
}
