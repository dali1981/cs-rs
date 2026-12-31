//! Discrete 100-multiplier integer contract sizing and contract-scaled transaction costs.

use cs_domain::decimal_to_f64;
use cs_domain::portfolio::{
    CostStressSpec, EntryUnitSnapshot, RiskEstimateSource, RiskTargetPolicy, SizingDecision,
    SkipReason, UnitRiskMeasure,
};
use cs_domain::{TradingContext, TradingCostCalculator};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;

use super::unit_risk::UnitRiskEstimate;

const TRADING_DAYS_PER_YEAR: f64 = 252.0;

/// Explicit causal budget state injected into `PositionSizer::decide`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SizingBudgetContext {
    pub equity: Decimal,
    pub available_bpr: Decimal,
    /// Remaining portfolio open-risk budget in dollars (used by `FixedFractionalRisk`).
    pub available_risk_budget: Option<f64>,
    /// Effective concurrent risk slots `K_eff = K_hat * (1 + (K_hat - 1) * rho)` (`>= 1.0`).
    pub effective_concurrent_slots: f64,
}

/// Validate compatibility between a `RiskTargetPolicy` and a `UnitRiskMeasure`.
///
/// Rejects `TargetAnnualizedVol` + `MaxLossOrMargin` because Reg-T margin has no well-defined
/// sigma divisor or `sqrt(H)` volatility scaling (`MaxLossOrMargin` belongs with
/// `FixedFractionalRisk` or `BprCapped`).
pub fn validate_policy_and_risk_measure(
    policy: &RiskTargetPolicy,
    measure: UnitRiskMeasure,
) -> Result<(), String> {
    if matches!(policy, RiskTargetPolicy::TargetAnnualizedVol { .. })
        && matches!(measure, UnitRiskMeasure::MaxLossOrMargin)
    {
        return Err(
            "TargetAnnualizedVol cannot be combined with UnitRiskMeasure::MaxLossOrMargin; use BsStressLoss or CausalRollingVol"
                .to_string(),
        );
    }
    Ok(())
}

/// Strictly discrete 100-multiplier integer contract sizer (`q_i in Z>=0`).
#[derive(Debug, Clone, Copy, Default)]
pub struct PositionSizer;

impl PositionSizer {
    /// Compute an integer contract sizing decision with explicit skip attribution.
    ///
    /// Guarantees:
    /// - ZERO fractional contracts ever returned (`final_contracts: u32`).
    /// - Enforces `min(floor(q_risk), floor(avail_bpr / C_min), floor(single_trade_cap / C_min), max_contracts)`.
    /// - Emits explicit `SkipReason` whenever `final_contracts == 0`.
    pub fn decide(
        &self,
        policy: &RiskTargetPolicy,
        snapshot: &EntryUnitSnapshot,
        is_hygiene_clean: bool,
        min_capital: Option<Decimal>,
        risk_estimate: Option<UnitRiskEstimate>,
        budget: SizingBudgetContext,
    ) -> SizingDecision {
        let base_decision =
            |skip_reason: SkipReason,
             continuous_contracts: Option<f64>,
             risk_limited_contracts: u32,
             bpr_limited_contracts: u32| SizingDecision {
                trade_id: snapshot.trade_id.clone(),
                entry_time: snapshot.entry_time,
                equity_at_entry: budget.equity,
                unit_min_capital: min_capital,
                unit_risk_estimate: risk_estimate.map(|r| r.amount),
                risk_estimate_source: risk_estimate.map(|r| r.source),
                continuous_contracts,
                risk_limited_contracts,
                bpr_limited_contracts,
                final_contracts: 0,
                skip_reason: Some(skip_reason),
            };

        if !is_hygiene_clean {
            return base_decision(SkipReason::HygieneExcluded, None, 0, 0);
        }

        let Some(c_min) = min_capital.filter(|c| *c > Decimal::ZERO) else {
            return base_decision(SkipReason::HygieneExcluded, None, 0, 0);
        };
        let Some(equity_f64) = budget.equity.to_f64().filter(|v| v.is_finite()) else {
            return base_decision(SkipReason::InsufficientBpr, None, 0, 0);
        };
        let Some(c_min_f64) = c_min.to_f64().filter(|v| v.is_finite() && *v > 0.0) else {
            return base_decision(SkipReason::HygieneExcluded, None, 0, 0);
        };

        if budget.equity <= Decimal::ZERO {
            return base_decision(SkipReason::InsufficientBpr, None, 0, 0);
        }

        let (max_single_trade_bpr_pct, max_contracts_per_trade) = match *policy {
            RiskTargetPolicy::TargetAnnualizedVol {
                max_single_trade_bpr_pct,
                max_contracts_per_trade,
                ..
            } => (max_single_trade_bpr_pct, max_contracts_per_trade),
            RiskTargetPolicy::FixedFractionalRisk {
                max_single_trade_bpr_pct,
                max_contracts_per_trade,
                ..
            } => (max_single_trade_bpr_pct, max_contracts_per_trade),
            RiskTargetPolicy::BprCapped {
                max_single_trade_bpr_pct,
                max_contracts_per_trade,
                ..
            } => (max_single_trade_bpr_pct, max_contracts_per_trade),
        };

        if max_contracts_per_trade == Some(0) {
            return base_decision(SkipReason::MaxContractsZero, None, 0, 0);
        }

        let single_trade_bpr_cap = equity_f64 * max_single_trade_bpr_pct;
        let Some(avail_bpr_f64) = decimal_to_f64(budget.available_bpr) else {
            return base_decision(SkipReason::InsufficientBpr, None, 0, 0);
        };
        let avail_bpr_f64 = avail_bpr_f64.max(0.0);
        let bpr_budget = avail_bpr_f64.min(single_trade_bpr_cap).max(0.0);
        let q_bpr = floor_to_u32(bpr_budget / c_min_f64);

        let (continuous_contracts, q_risk) = match *policy {
            RiskTargetPolicy::TargetAnnualizedVol {
                target_ann_vol,
                stress_to_sigma_divisor,
                ..
            } => {
                let Some(est) = risk_estimate.filter(|r| r.amount.is_finite() && r.amount > 0.0)
                else {
                    return base_decision(SkipReason::MissingRiskEstimate, None, 0, q_bpr);
                };
                if !target_ann_vol.is_finite()
                    || target_ann_vol <= 0.0
                    || !stress_to_sigma_divisor.is_finite()
                    || stress_to_sigma_divisor <= 0.0
                {
                    return base_decision(SkipReason::MissingRiskEstimate, None, 0, q_bpr);
                }
                let unit_sigma = if est.source == RiskEstimateSource::CausalRollingVol {
                    est.amount
                } else {
                    est.amount / stress_to_sigma_divisor
                };
                if !unit_sigma.is_finite() || unit_sigma <= 0.0 {
                    return base_decision(SkipReason::MissingRiskEstimate, None, 0, q_bpr);
                }
                let k_eff = budget.effective_concurrent_slots.max(1.0);
                let hold = f64::from(snapshot.hold_trading_days.max(1));
                let target_daily_dollar_vol =
                    (target_ann_vol / TRADING_DAYS_PER_YEAR.sqrt()) * equity_f64;
                let trade_sigma_target = target_daily_dollar_vol * (hold / k_eff).sqrt();
                let q_star = (trade_sigma_target / unit_sigma).max(0.0);
                if !q_star.is_finite() {
                    return base_decision(SkipReason::MissingRiskEstimate, None, 0, q_bpr);
                }
                (q_star, floor_to_u32(q_star))
            }
            RiskTargetPolicy::FixedFractionalRisk {
                risk_pct_per_trade, ..
            } => {
                let Some(est) = risk_estimate.filter(|r| r.amount.is_finite() && r.amount > 0.0)
                else {
                    return base_decision(SkipReason::MissingRiskEstimate, None, 0, q_bpr);
                };
                if !risk_pct_per_trade.is_finite() || risk_pct_per_trade <= 0.0 {
                    return base_decision(SkipReason::MissingRiskEstimate, None, 0, q_bpr);
                }
                let per_trade_budget = risk_pct_per_trade * equity_f64;
                let effective_budget = match budget.available_risk_budget {
                    Some(avail) => per_trade_budget.min(avail.max(0.0)),
                    None => per_trade_budget,
                };
                let q_star = (effective_budget / est.amount).max(0.0);
                if !q_star.is_finite() {
                    return base_decision(SkipReason::MissingRiskEstimate, None, 0, q_bpr);
                }
                (q_star, floor_to_u32(q_star))
            }
            RiskTargetPolicy::BprCapped { .. } => (bpr_budget / c_min_f64, q_bpr),
        };

        let raw_final = q_risk.min(q_bpr);
        let final_contracts = raw_final.min(max_contracts_per_trade.unwrap_or(u32::MAX));
        let skip_reason = if final_contracts == 0 {
            if q_risk == 0 {
                Some(SkipReason::MinLotExceedsRiskBudget)
            } else if q_bpr == 0 {
                Some(SkipReason::InsufficientBpr)
            } else {
                Some(SkipReason::MaxContractsZero)
            }
        } else {
            None
        };

        SizingDecision {
            trade_id: snapshot.trade_id.clone(),
            entry_time: snapshot.entry_time,
            equity_at_entry: budget.equity,
            unit_min_capital: Some(c_min),
            unit_risk_estimate: risk_estimate.map(|r| r.amount),
            risk_estimate_source: risk_estimate.map(|r| r.source),
            continuous_contracts: Some(continuous_contracts),
            risk_limited_contracts: q_risk,
            bpr_limited_contracts: q_bpr,
            final_contracts,
            skip_reason,
        }
    }
}

fn floor_to_u32(x: f64) -> u32 {
    if !x.is_finite() || x <= 0.0 {
        return 0;
    }
    let floored = x.floor();
    if floored >= f64::from(u32::MAX) {
        u32::MAX
    } else {
        floored as u32
    }
}

/// Compute contract-scaled round-trip transaction cost via `TradingCostCalculator`.
pub fn scale_trading_costs_with_calculator(
    calculator: &dyn TradingCostCalculator,
    entry_ctx: &TradingContext,
    exit_ctx: &TradingContext,
    contracts: u32,
) -> Decimal {
    if contracts == 0 {
        return Decimal::ZERO;
    }
    let scaled_entry = entry_ctx.clone().with_contracts(contracts);
    let scaled_exit = exit_ctx.clone().with_contracts(contracts);
    calculator
        .round_trip_cost(&scaled_entry, &scaled_exit)
        .total
}

/// Compute parametric round-trip cost for `contracts` integer lots under a `CostStressSpec`.
///
/// Rejects negative gross leg premiums, Decimal overflow, or missing premiums when
/// `spec.half_spread_pct > 0.0` (never substitutes zero slippage silently).
pub fn stress_round_trip_cost_for_contracts(
    spec: &CostStressSpec,
    n_legs: usize,
    gross_leg_premium_entry: Option<Decimal>,
    gross_leg_premium_exit: Option<Decimal>,
    contracts: u32,
) -> Result<Decimal, String> {
    if let Some(p) = gross_leg_premium_entry {
        if p < Decimal::ZERO {
            return Err(format!("gross_leg_premium_entry must be >= 0, got {p}"));
        }
    }
    if let Some(p) = gross_leg_premium_exit {
        if p < Decimal::ZERO {
            return Err(format!("gross_leg_premium_exit must be >= 0, got {p}"));
        }
    }
    if contracts == 0 {
        return Ok(Decimal::ZERO);
    }
    let leg_sides = u64::try_from(n_legs)
        .ok()
        .and_then(|n| n.checked_mul(2))
        .ok_or_else(|| format!("n_legs overflow computing round-trip leg sides: {n_legs}"))?;
    let comm_unit = spec
        .commission_per_leg_side
        .checked_mul(Decimal::from(leg_sides))
        .ok_or_else(|| "Decimal overflow computing round-trip commission".to_string())?;
    let spread_unit = if spec.half_spread_pct == 0.0 {
        Decimal::ZERO
    } else {
        let entry_prem = gross_leg_premium_entry.ok_or_else(|| {
            "missing gross_leg_premium_entry for non-zero half-spread".to_string()
        })?;
        let exit_prem = gross_leg_premium_exit
            .ok_or_else(|| "missing gross_leg_premium_exit for non-zero half-spread".to_string())?;
        let hs = Decimal::try_from(spec.half_spread_pct)
            .map_err(|e| format!("half_spread_pct out of Decimal range: {e}"))?;
        entry_prem
            .checked_add(exit_prem)
            .and_then(|sum| sum.checked_mul(hs))
            .ok_or_else(|| "Decimal overflow computing half-spread cost".to_string())?
    };
    comm_unit
        .checked_add(spread_unit)
        .and_then(|unit| unit.checked_mul(Decimal::from(contracts)))
        .ok_or_else(|| "Decimal overflow scaling stressed round-trip cost".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use cs_domain::portfolio::TradeUnitSnapshot;
    use cs_domain::PerShare;
    use cs_domain::{StructureKind, TradeDirection};

    fn snap(hold_days: u32) -> TradeUnitSnapshot {
        let entry = chrono::Utc.with_ymd_and_hms(2025, 8, 1, 19, 55, 0).unwrap();
        let exit = chrono::Utc.with_ymd_and_hms(2025, 8, 6, 19, 55, 0).unwrap();
        TradeUnitSnapshot {
            trade_id: "t1".to_string(),
            signal_name: "sig".to_string(),
            vehicle_id: "straddle-short".to_string(),
            symbol: "NVDA".to_string(),
            structure_kind: StructureKind::Straddle,
            direction: TradeDirection::Short,
            entry_time: entry,
            exit_time: exit,
            entry_date: entry.date_naive(),
            exit_date: exit.date_naive(),
            hold_trading_days: hold_days,
            n_legs: 2,
            spot_at_entry: 150.0,
            atm_iv_front: Some(0.50),
            entry_net_cost: Decimal::from(-1000),
            gross_leg_premium_entry: Some(Decimal::from(1000)),
            gross_leg_premium_exit: Some(Decimal::from(600)),
            capital_required_val: Some(Decimal::from(3000)),
            entry_initial_margin: Some(Decimal::from(3000)),
            theoretical_max_loss: None,
            hedge_capital: Some(Decimal::ZERO),
            gross_pnl: Decimal::from(400),
            trading_costs: Decimal::new(260, 2),
            net_pnl: Decimal::new(39740, 2),
            hedge_pnl: None,
            total_pnl_with_hedge: None,
            has_static_arb_violation: false,
            entry_static_arb_violation: false,
            is_0dte_exit: false,
            is_pure_print: true,
            ex_ante_stress_loss: Some(2000.0),
            entry_score: None,
            daily_marks: None,
        }
    }

    #[test]
    fn small_equity_skips_with_min_lot_and_large_equity_scales_discretely() {
        let sizer = PositionSizer;
        let policy = RiskTargetPolicy::FixedFractionalRisk {
            risk_pct_per_trade: 0.02,
            max_open_risk_pct: 0.20,
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct: 0.20,
            max_contracts_per_trade: None,
        };
        let s = snap(3).to_entry_snapshot();
        let est = Some(UnitRiskEstimate {
            amount: 2000.0,
            source: RiskEstimateSource::BsStressLoss,
        });

        // $5,000 equity * 2% = $100 risk budget < $2,000 1-lot risk -> MinLotExceedsRiskBudget
        let small = sizer.decide(
            &policy,
            &s,
            true,
            Some(Decimal::from(3000)),
            est,
            SizingBudgetContext {
                equity: Decimal::from(5000),
                available_bpr: Decimal::from(4000),
                available_risk_budget: Some(1000.0),
                effective_concurrent_slots: 1.0,
            },
        );
        assert_eq!(small.final_contracts, 0);
        assert_eq!(small.skip_reason, Some(SkipReason::MinLotExceedsRiskBudget));

        // BPR binds when risk allows >= 1 lot but BPR < C_min
        let bpr_skip = sizer.decide(
            &policy,
            &s,
            true,
            Some(Decimal::from(3000)),
            est,
            SizingBudgetContext {
                equity: Decimal::from(200000),
                available_bpr: Decimal::from(2500),
                available_risk_budget: Some(40000.0),
                effective_concurrent_slots: 1.0,
            },
        );
        assert_eq!(bpr_skip.final_contracts, 0);
        assert!(bpr_skip.risk_limited_contracts >= 1);
        assert_eq!(bpr_skip.bpr_limited_contracts, 0);
        assert_eq!(bpr_skip.skip_reason, Some(SkipReason::InsufficientBpr));

        // $1,000,000 equity * 2% = $20,000 / $2,000 = 10 contracts (BPR cap: $200k / $3k = 66)
        let big = sizer.decide(
            &policy,
            &s,
            true,
            Some(Decimal::from(3000)),
            est,
            SizingBudgetContext {
                equity: Decimal::from(1000000),
                available_bpr: Decimal::from(800000),
                available_risk_budget: Some(200000.0),
                effective_concurrent_slots: 1.0,
            },
        );
        assert_eq!(big.final_contracts, 10);
        assert_eq!(big.risk_limited_contracts, 10);
        assert_eq!(big.bpr_limited_contracts, 66);
        assert_eq!(big.skip_reason, None);
    }

    #[test]
    fn stress_cost_scaling_rejects_missing_negative_and_overflow_inputs() {
        let spec = CostStressSpec::new("hs1", Decimal::new(65, 2), 0.01).unwrap();
        let cost = stress_round_trip_cost_for_contracts(
            &spec,
            2,
            Some(Decimal::from(1000)),
            Some(Decimal::from(600)),
            3,
        )
        .unwrap();
        // Unit: 0.65*4 + 1600*0.01 = 2.60 + 16.00 = 18.60 -> * 3 = 55.80
        assert_eq!(cost, Decimal::new(5580, 2));
        assert!(
            stress_round_trip_cost_for_contracts(&spec, 2, None, Some(Decimal::from(600)), 1)
                .is_err()
        );
        // Rejects negative gross premiums even when half_spread_pct == 0 or contracts == 0
        let zero_hs = CostStressSpec::new("hs0", Decimal::new(65, 2), 0.0).unwrap();
        assert!(stress_round_trip_cost_for_contracts(
            &zero_hs,
            2,
            Some(Decimal::from(-10)),
            Some(Decimal::from(600)),
            1,
        )
        .is_err());
        assert!(stress_round_trip_cost_for_contracts(
            &spec,
            2,
            Some(Decimal::from(100)),
            Some(Decimal::from(-1)),
            0,
        )
        .is_err());
        // Rejects Decimal overflow cleanly instead of panicking
        assert!(stress_round_trip_cost_for_contracts(
            &spec,
            2,
            Some(Decimal::MAX),
            Some(Decimal::MAX),
            1,
        )
        .is_err());
        assert!(stress_round_trip_cost_for_contracts(
            &zero_hs,
            2,
            Some(Decimal::ZERO),
            Some(Decimal::ZERO),
            u32::MAX,
        )
        .is_ok());
    }

    #[test]
    fn scale_trading_costs_with_ibkr_calculator_applies_min_and_cap() {
        use cs_domain::trading_costs::models::CommissionModel;
        use cs_domain::{LegContext, StructureKind};

        let calc = CommissionModel::ibkr(); // $0.65/contract, max $10/leg, min $1/order
        let ts = chrono::Utc.with_ymd_and_hms(2025, 8, 1, 19, 55, 0).unwrap();
        let leg = LegContext {
            price: PerShare::new(Decimal::from(5)),
            iv: Some(0.30),
            is_long: false,
        };
        let entry_ctx = TradingContext::new(
            vec![leg.clone(), leg],
            "NVDA".to_string(),
            150.0,
            ts,
            StructureKind::Straddle,
        );
        let exit_ctx = entry_ctx.clone();

        // q = 1: per-leg = 0.65 * 2 = 1.30/side -> 2.60 round-trip
        assert_eq!(
            scale_trading_costs_with_calculator(&calc, &entry_ctx, &exit_ctx, 1),
            Decimal::new(260, 2)
        );
        // q = 20: per-leg = min(0.65 * 20 = 13, 10) = 10 -> 20/side -> 40 round-trip (non-linear cap!)
        assert_eq!(
            scale_trading_costs_with_calculator(&calc, &entry_ctx, &exit_ctx, 20),
            Decimal::from(40)
        );
        // q = 50: still capped at $10/leg -> 40 round-trip
        assert_eq!(
            scale_trading_costs_with_calculator(&calc, &entry_ctx, &exit_ctx, 50),
            Decimal::from(40)
        );
        // Single-leg q = 1 hits $1.00 minimum per order -> $2.00 round-trip
        let single_ctx = TradingContext::new(
            vec![LegContext {
                price: PerShare::new(Decimal::from(5)),
                iv: Some(0.30),
                is_long: false,
            }],
            "NVDA".to_string(),
            150.0,
            ts,
            StructureKind::Straddle,
        );
        assert_eq!(
            scale_trading_costs_with_calculator(&calc, &single_ctx, &single_ctx, 1),
            Decimal::from(2)
        );
        assert_eq!(
            scale_trading_costs_with_calculator(&calc, &entry_ctx, &exit_ctx, 0),
            Decimal::ZERO
        );
    }

    #[test]
    fn target_ann_vol_rejects_max_loss_or_margin_measure() {
        let vol_policy = RiskTargetPolicy::TargetAnnualizedVol {
            target_ann_vol: 0.15,
            assumed_pairwise_corr: 0.35,
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct: 0.25,
            stress_to_sigma_divisor: 2.5,
            max_contracts_per_trade: None,
        };
        assert!(
            validate_policy_and_risk_measure(&vol_policy, UnitRiskMeasure::MaxLossOrMargin)
                .is_err()
        );
        assert!(
            validate_policy_and_risk_measure(&vol_policy, UnitRiskMeasure::BsStressLoss).is_ok()
        );
    }
}
