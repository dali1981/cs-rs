//! Stage 1 evaluation, cost stress and cross-trial screening of candidate strategies.

use super::error::PortfolioError;
use crate::evaluation::{cross_trial_sr_variance, SignalEvaluator};
use chrono::NaiveDate;
use cs_domain::portfolio::{
    CostStressSpec, PureSignalConfig, PureSignalReport, StrategyScreeningConfig,
    StrategyScreeningOutcome, StrategySpec, TradeUnitSnapshot,
};
use cs_position::sizing::stress_round_trip_cost_for_contracts;
use std::collections::BTreeMap;

/// Input bundle pairing a strategy identity with its 1-contract snapshot stream.
#[derive(Debug, Clone, PartialEq)]
pub struct StrategyInput {
    pub spec: StrategySpec,
    pub snapshots: Vec<TradeUnitSnapshot>,
}

pub(super) fn apply_cost_stress_to_snapshot(
    snap: &TradeUnitSnapshot,
    spec: &CostStressSpec,
) -> Result<TradeUnitSnapshot, PortfolioError> {
    let stressed_cost = stress_round_trip_cost_for_contracts(
        spec,
        snap.n_legs,
        snap.gross_leg_premium_entry,
        snap.gross_leg_premium_exit,
        1,
    )
    .map_err(PortfolioError::CostModel)?;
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

pub(super) fn evaluate_and_screen_strategies(
    evaluator: &SignalEvaluator,
    strategies: &[&StrategyInput],
    ps_cfg: &PureSignalConfig,
    screening: &StrategyScreeningConfig,
) -> Result<
    (
        BTreeMap<String, PureSignalReport>,
        Vec<StrategyScreeningOutcome>,
    ),
    PortfolioError,
> {
    let mut prelim_cfg = ps_cfg.clone();
    prelim_cfg.trial_count = strategies.len().max(1);
    prelim_cfg.sr_variance_across_trials = None;

    let mut prelim_reports: BTreeMap<String, PureSignalReport> = BTreeMap::new();
    let mut sharpes = Vec::new();
    for strategy in strategies {
        if strategy.snapshots.is_empty() {
            continue;
        }
        let rep = evaluator.evaluate_snapshots(&strategy.snapshots, &prelim_cfg)?;
        if let Some(sr) = rep
            .min_capital_dist
            .as_ref()
            .and_then(|d| d.per_trade_sharpe)
            .filter(|v| v.is_finite())
        {
            sharpes.push(sr);
        }
        prelim_reports.insert(strategy.spec.strategy_id.clone(), rep);
    }

    let final_reports = if let Some(sr_var) = cross_trial_sr_variance(&sharpes) {
        let mut dsr_cfg = prelim_cfg;
        dsr_cfg.sr_variance_across_trials = Some(sr_var);
        let mut map = BTreeMap::new();
        for strategy in strategies {
            if strategy.snapshots.is_empty() {
                continue;
            }
            let rep = evaluator.evaluate_snapshots(&strategy.snapshots, &dsr_cfg)?;
            map.insert(strategy.spec.strategy_id.clone(), rep);
        }
        map
    } else {
        prelim_reports
    };

    let mut outcomes = Vec::with_capacity(strategies.len());
    for strategy in strategies {
        let outcome = screen_from_report(
            strategy,
            final_reports.get(strategy.spec.strategy_id.as_str()),
            screening,
        );
        outcomes.push(outcome);
    }
    Ok((final_reports, outcomes))
}

fn screen_from_report(
    strategy: &StrategyInput,
    report_opt: Option<&PureSignalReport>,
    gates: &StrategyScreeningConfig,
) -> StrategyScreeningOutcome {
    let Some(report) = report_opt else {
        let reasons = vec!["no_trades".to_string()];
        let (qualified, warnings) = if gates.diagnostic_pass_all {
            (
                true,
                vec![format!(
                    "diagnostic_pass_all: strategy '{}' retained despite failed gates: {}",
                    strategy.spec.strategy_id,
                    reasons.join("; ")
                )],
            )
        } else {
            (false, Vec::new())
        };
        return StrategyScreeningOutcome {
            strategy: strategy.spec.clone(),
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
                "diagnostic_pass_all: strategy '{}' retained despite failed gates: {}",
                strategy.spec.strategy_id,
                reasons.join("; ")
            )],
        )
    } else {
        (false, Vec::new())
    };

    StrategyScreeningOutcome {
        strategy: strategy.spec.clone(),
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

pub(super) fn active_date_bounds(
    strategies: &[&StrategyInput],
) -> (Option<NaiveDate>, Option<NaiveDate>) {
    let mut min_d: Option<NaiveDate> = None;
    let mut max_d: Option<NaiveDate> = None;
    for strategy in strategies {
        for snap in &strategy.snapshots {
            min_d = Some(min_d.map_or(snap.entry_date, |d| d.min(snap.entry_date)));
            max_d = Some(max_d.map_or(snap.exit_date, |d| d.max(snap.exit_date)));
        }
    }
    (min_d, max_d)
}
