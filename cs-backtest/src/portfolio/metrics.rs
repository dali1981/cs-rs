//! Daily equity-curve realized metrics and risk-sweep point summaries.

use super::batch_sizing::policy_limits;
use super::error::money_f64;
use super::error::PortfolioError;
use super::pnl::TRADING_DAYS_PER_YEAR;
use super::state::StrategyLedgerStats;
use cs_domain::portfolio::{
    BindingRegime, CalendarSeriesMode, EquityCurvePoint, RiskResponsePoint, RiskTargetPolicy,
    SizingDecision, SkipReason,
};
use cs_domain::portfolio::{PortfolioRealizedMetrics, StrategyAttribution};
use cs_portfolio_math::{downside_deviation, mean, sample_std};
use rust_decimal::Decimal;
use std::collections::BTreeMap;

/// Realized metrics of a daily equity curve.
pub(crate) fn compute_realized_metrics(
    initial_equity: Decimal,
    final_equity: Decimal,
    equity_curve: &[EquityCurvePoint],
) -> Result<PortfolioRealizedMetrics, PortfolioError> {
    let init_f = money_f64(initial_equity, "initial_equity")?;
    let final_f = money_f64(final_equity, "final_equity")?;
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

pub(super) fn target_risk_scalar(policy: &RiskTargetPolicy) -> f64 {
    match *policy {
        RiskTargetPolicy::TargetAnnualizedVol { target_ann_vol, .. } => target_ann_vol,
        RiskTargetPolicy::FixedFractionalRisk {
            risk_pct_per_trade, ..
        } => risk_pct_per_trade,
        RiskTargetPolicy::BprCapped {
            max_bpr_utilization,
            ..
        } => max_bpr_utilization,
    }
}

pub(crate) fn summarize_response_point(
    policy: &RiskTargetPolicy,
    initial_equity: Decimal,
    final_equity: Decimal,
    equity_curve: &[EquityCurvePoint],
    decisions: &[SizingDecision],
    series_mode: CalendarSeriesMode,
    unresolved_exits: usize,
) -> Result<RiskResponsePoint, PortfolioError> {
    let target_risk = target_risk_scalar(policy);
    let m = compute_realized_metrics(initial_equity, final_equity, equity_curve)?;
    let vol_tracking_ratio = match policy {
        RiskTargetPolicy::TargetAnnualizedVol { target_ann_vol, .. } if *target_ann_vol > 0.0 => {
            m.ann_vol.map(|rv| rv / target_ann_vol)
        }
        _ => None,
    };

    let clean_decisions: Vec<&SizingDecision> = decisions
        .iter()
        .filter(|d| d.skip_reason != Some(SkipReason::HygieneExcluded))
        .collect();
    let trades_evaluated = clean_decisions.len();
    let executed_decisions: Vec<&&SizingDecision> = clean_decisions
        .iter()
        .filter(|d| d.final_contracts > 0)
        .collect();
    // Contract statistics cover every sized decision; only settled trades count as executed.
    let sized = executed_decisions.len();
    let trades_executed = sized.saturating_sub(unresolved_exits);
    let min_lot_skips = clean_decisions
        .iter()
        .filter(|d| d.skip_reason == Some(SkipReason::MinLotExceedsRiskBudget))
        .count();
    let bpr_skips = clean_decisions
        .iter()
        .filter(|d| d.skip_reason == Some(SkipReason::InsufficientBpr))
        .count();
    let denom = trades_evaluated.max(1) as f64;
    let skip_rate_min_lot_pct = min_lot_skips as f64 / denom * 100.0;
    let skip_rate_bpr_pct = bpr_skips as f64 / denom * 100.0;

    let mean_contracts = if sized == 0 {
        0.0
    } else {
        executed_decisions
            .iter()
            .map(|d| f64::from(d.final_contracts))
            .sum::<f64>()
            / sized as f64
    };
    let binding_regime = if skip_rate_min_lot_pct >= 25.0 {
        BindingRegime::MinLotQuantized
    } else if skip_rate_bpr_pct >= 15.0
        || m.peak_bpr_util_pct >= policy_limits(policy).max_bpr_utilization * 100.0 - 1.0
    {
        BindingRegime::BprSaturated
    } else if m.total_return_pct < 0.0 && m.ann_vol.is_some_and(|rv| rv > 0.35) {
        BindingRegime::OverKellyDrag
    } else {
        BindingRegime::LinearRiskTargeted
    };

    Ok(RiskResponsePoint {
        target_risk,
        initial_equity,
        final_equity,
        realized_ann_vol: m.ann_vol,
        vol_tracking_ratio,
        cagr: m.cagr,
        total_return_pct: m.total_return_pct,
        ann_sharpe: m.ann_sharpe,
        sortino: m.sortino,
        calmar: m.calmar,
        max_drawdown_pct: m.max_drawdown_pct,
        worst_day_pct: m.worst_day_pct,
        trades_evaluated,
        trades_executed,
        skip_rate_min_lot_pct,
        skip_rate_bpr_pct,
        mean_contracts,
        mean_bpr_util_pct: m.mean_bpr_util_pct,
        peak_bpr_util_pct: m.peak_bpr_util_pct,
        binding_regime,
        series_mode,
        trades_unresolved_exit: unresolved_exits,
    })
}

/// Per-strategy attribution rows from the ledger statistics, in `strategy_ids` order.
pub(crate) fn build_strategy_attributions(
    strategy_ids: &[&str],
    stats: &BTreeMap<String, StrategyLedgerStats>,
    initial_equity: Decimal,
) -> Result<Vec<StrategyAttribution>, PortfolioError> {
    let init_f = money_f64(initial_equity, "initial_equity")?.max(1e-12);
    strategy_ids
        .iter()
        .map(|&id| {
            let st = stats.get(id).ok_or_else(|| {
                PortfolioError::InvalidInput(format!("no ledger statistics for strategy '{id}'"))
            })?;
            let contrib_pct = money_f64(st.realized_pnl, "realized_pnl")? / init_f * 100.0;
            Ok(StrategyAttribution {
                strategy_id: id.to_string(),
                realized_pnl: st.realized_pnl,
                contribution_to_return_pct: contrib_pct,
                trades_executed: st.trades_executed,
                trades_skipped_min_lot: st.trades_skipped_min_lot,
                trades_skipped_bpr: st.trades_skipped_bpr,
                trades_unresolved_exit: st.trades_unresolved_exit,
            })
        })
        .collect()
}

#[cfg(test)]
#[path = "metrics_tests.rs"]
mod tests;
