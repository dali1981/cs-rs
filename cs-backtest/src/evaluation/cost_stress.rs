//! Parametric cost-stress ladder and exact breakeven solvers.

use crate::portfolio::error::PortfolioError;
use cs_domain::portfolio::CostStressSpec;
use cs_portfolio_math::compute_return_distribution;
use cs_position::sizing::stress_round_trip_cost_for_contracts;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

pub(super) fn finite_ratio(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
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
/// Shared by `SignalEvaluator::evaluate_snapshots` and Python FFI (`cs-python`).
pub fn compute_cost_stress_report(
    items: &[UnitCostInput],
    cost_ladder: &[CostStressSpec],
    breakeven_reference_commission: Decimal,
) -> Result<CostStressReport, PortfolioError> {
    if cost_ladder.is_empty() {
        return Err(PortfolioError::InvalidConfig(
            "cost_ladder must be non-empty".to_string(),
        ));
    }
    if breakeven_reference_commission < Decimal::ZERO {
        return Err(PortfolioError::InvalidConfig(format!(
            "breakeven_reference_commission must be >= 0, got {breakeven_reference_commission}"
        )));
    }
    for spec in cost_ladder {
        CostStressSpec::new(
            spec.label.clone(),
            spec.commission_per_leg_side,
            spec.half_spread_pct,
        )
        .map_err(PortfolioError::InvalidConfig)?;
    }
    for item in items {
        if item.n_legs == 0 {
            return Err(PortfolioError::InvalidInput(
                "UnitCostInput n_legs must be >= 1".to_string(),
            ));
        }
        if item.min_capital <= Decimal::ZERO {
            return Err(PortfolioError::InvalidInput(format!(
                "UnitCostInput min_capital must be > 0, got {}",
                item.min_capital
            )));
        }
        if let Some(p) = item.gross_leg_premium_entry {
            if p < Decimal::ZERO {
                return Err(PortfolioError::InvalidInput(format!(
                    "UnitCostInput gross_leg_premium_entry must be >= 0, got {p}"
                )));
            }
        }
        if let Some(p) = item.gross_leg_premium_exit {
            if p < Decimal::ZERO {
                return Err(PortfolioError::InvalidInput(format!(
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
                Err(err) => return Err(PortfolioError::CostModel(err)),
            };
            let stressed_pnl =
                item.base_pnl
                    .checked_sub(cost)
                    .ok_or(PortfolioError::NumericOverflow {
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
    use crate::evaluation::signal::tests::make_snap;
    use crate::evaluation::SignalEvaluator;
    use cs_domain::portfolio::PureSignalConfig;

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

        // 3. Exact parity with SignalEvaluator::evaluate_snapshots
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
        let eval_rep = SignalEvaluator.evaluate_snapshots(&snaps, &cfg).unwrap();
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
}
