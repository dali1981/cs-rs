//! Stage 2: strictly causal event-time target-risk simulator and 2D risk-response sweep.

use super::batch_sizing::policy_limits;
use super::error::money_f64;
use super::error::InvestmentError;
use super::pnl::{classify_series_mode, TradeCostOverride};
use super::state::{
    EntryBudgetPolicy, Portfolio, PortfolioConfig, PortfolioRunOutput, SnapshotSchedule,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use cs_domain::investment::{
    BindingRegime, CalendarSeriesMode, CostStressSpec, EntryOrdering, EquityCurvePoint,
    ReturnBasisKind, RiskResponseCurve, RiskResponsePoint, RiskTargetPolicy, SizedTradeRecord,
    SizingDecision, SkipReason, TradeUnitSnapshot, UnitRiskMeasure,
};
use cs_domain::{HedgeCapitalBasis, TradingContext, TradingCostCalculator};
use cs_investment_math::{downside_deviation, mean, sample_std};
use cs_position::sizing::validate_policy_and_risk_measure;
use rust_decimal::Decimal;

const TRADING_DAYS_PER_YEAR: f64 = 252.0;
const SINGLE_STRATEGY_ID: &str = "strategy";
const MIN_VIABLE_SKIP_LIMIT_PCT: f64 = 10.0;
const MAX_BISECTION_EQUITY: Decimal = Decimal::from_parts(100_000_000, 0, 0, false, 0);

/// Configuration for Stage 2 causal target-risk simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct RiskTargetConfig {
    pub policy: RiskTargetPolicy,
    pub unit_risk_measure: UnitRiskMeasure,
    pub entry_ordering: EntryOrdering,
    pub min_capital_floor: Decimal,
    pub include_hedge_pnl: bool,
    pub risk_free_rate: f64,
    /// When `Some`, overrides snapshot `trading_costs` using exact parametric cost scaling.
    pub cost_stress: Option<CostStressSpec>,
    pub hedge_capital_basis: HedgeCapitalBasis,
    pub hedge_margin_rate: f64,
}

impl Default for RiskTargetConfig {
    fn default() -> Self {
        Self {
            policy: RiskTargetPolicy::FixedFractionalRisk {
                risk_pct_per_trade: 0.02,
                max_open_risk_pct: 0.15,
                max_bpr_utilization: 0.60,
                max_single_trade_bpr_pct: 0.25,
                max_contracts_per_trade: None,
            },
            unit_risk_measure: UnitRiskMeasure::MaxLossOrMargin,
            entry_ordering: EntryOrdering::EqualSharePreAllocate,
            min_capital_floor: Decimal::from(50),
            include_hedge_pnl: true,
            risk_free_rate: cs_analytics::DEFAULT_RISK_FREE_RATE,
            cost_stress: None,
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: cs_domain::DEFAULT_HEDGE_MARGIN_RATE,
        }
    }
}

impl RiskTargetConfig {
    pub fn validate(&self) -> Result<(), InvestmentError> {
        self.policy
            .validate()
            .map_err(InvestmentError::InvalidConfig)?;
        self.unit_risk_measure
            .validate()
            .map_err(InvestmentError::InvalidConfig)?;
        validate_policy_and_risk_measure(&self.policy, self.unit_risk_measure)
            .map_err(InvestmentError::InvalidConfig)?;
        if self.min_capital_floor <= Decimal::ZERO {
            return Err(InvestmentError::InvalidConfig(format!(
                "min_capital_floor must be > 0, got {}",
                self.min_capital_floor
            )));
        }
        if !self.risk_free_rate.is_finite() {
            return Err(InvestmentError::InvalidConfig(format!(
                "risk_free_rate must be finite, got {}",
                self.risk_free_rate
            )));
        }
        if let Some(spec) = &self.cost_stress {
            CostStressSpec::new(
                spec.label.clone(),
                spec.commission_per_leg_side,
                spec.half_spread_pct,
            )
            .map_err(InvestmentError::InvalidConfig)?;
        }
        Ok(())
    }
}

/// Complete output of one single-sleeve Stage 2 simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct RiskSimulationOutput {
    pub equity_curve: Vec<EquityCurvePoint>,
    pub sized_trades: Vec<SizedTradeRecord>,
    pub decisions: Vec<SizingDecision>,
    pub series_mode: CalendarSeriesMode,
    pub summary: RiskResponsePoint,
}

/// Strictly causal single-sleeve event-time target-risk simulator.
#[derive(Default)]
pub struct RiskTargetSimulator {
    cost_calculator: Option<Arc<dyn TradingCostCalculator>>,
    cost_contexts: Option<BTreeMap<String, (TradingContext, TradingContext)>>,
}

impl RiskTargetSimulator {
    /// Construct a simulator that applies a `TradingCostCalculator` with
    /// `TradingContext::with_contracts(q_i)` whenever `config.cost_stress` is `None`
    /// and leg-level `(entry_ctx, exit_ctx)` are supplied for a trade.
    pub fn with_cost_model(
        cost_calculator: Arc<dyn TradingCostCalculator>,
        cost_contexts: BTreeMap<String, (TradingContext, TradingContext)>,
    ) -> Self {
        Self {
            cost_calculator: Some(cost_calculator),
            cost_contexts: Some(cost_contexts),
        }
    }

    /// Run a strictly causal discrete-lot simulation for one `(policy, initial_equity)` pair.
    ///
    /// Guarantees:
    /// - Exits are always processed BEFORE entries at identical timestamps.
    /// - Zero-duration trades (`entry_time == exit_time`) settle immediately at `ts` without leaking.
    /// - Zero look-ahead: `CausalRollingVol` sees strictly closed prior entry-eligible trades
    ///   (`exit_time <= t`) regardless of execution status, normalized by `sqrt(hold_trading_days)`.
    /// - Entry sizing and BPR reservation use strictly entry-observable hygiene and margin fields.
    /// - Zero fractional contracts (`final_contracts: u32`).
    /// - Under `EqualSharePreAllocate`, simultaneous-entry results are invariant to input row order.
    pub fn simulate(
        &self,
        snapshots: &[TradeUnitSnapshot],
        initial_equity: Decimal,
        config: &RiskTargetConfig,
    ) -> Result<RiskSimulationOutput, InvestmentError> {
        config.validate()?;
        if initial_equity <= Decimal::ZERO {
            return Err(InvestmentError::InvalidInput(format!(
                "initial_equity must be > 0, got {initial_equity}"
            )));
        }
        let mut seen_ids: BTreeSet<&str> = BTreeSet::new();
        for snap in snapshots {
            snap.validate().map_err(InvestmentError::InvalidInput)?;
            if !seen_ids.insert(snap.trade_id.as_str()) {
                return Err(InvestmentError::DuplicateTradeId {
                    trade_id: snap.trade_id.clone(),
                    context: "RiskTargetSimulator snapshot stream",
                });
            }
        }

        let series_mode = classify_series_mode(snapshots, config.include_hedge_pnl);
        let mut portfolio = Portfolio::new(
            initial_equity,
            &[SINGLE_STRATEGY_ID],
            PortfolioConfig {
                unit_risk_measure: config.unit_risk_measure,
                entry_ordering: config.entry_ordering,
                min_capital_floor: config.min_capital_floor,
                include_hedge_pnl: config.include_hedge_pnl,
                risk_free_rate: config.risk_free_rate,
            },
        )?;
        let schedule = SnapshotSchedule::from_single_strategy(SINGLE_STRATEGY_ID, snapshots);
        let budget = EntryBudgetPolicy::SingleStrategy {
            policy: &config.policy,
        };
        let cost_override = TradeCostOverride {
            cost_stress: config.cost_stress.as_ref(),
            cost_calculator: self.cost_calculator.as_deref(),
            cost_contexts: self.cost_contexts.as_ref(),
        };
        for &date in schedule.dates() {
            portfolio.step_day(&schedule, date, &budget, &cost_override)?;
        }
        let PortfolioRunOutput {
            final_equity,
            equity_curve,
            sized_trades,
            decisions,
            strategy_stats: _,
        } = portfolio.into_output();

        let summary = summarize_response_point(
            &config.policy,
            initial_equity,
            final_equity,
            &equity_curve,
            &decisions,
            series_mode,
        )?;

        Ok(RiskSimulationOutput {
            equity_curve,
            sized_trades,
            decisions,
            series_mode,
            summary,
        })
    }

    /// Sweep a 2D grid of `(policy × initial_equity)` coordinates and compute `min_viable_equity_90pct`.
    pub fn simulate_curve(
        &self,
        snapshots: &[TradeUnitSnapshot],
        policies: &[RiskTargetPolicy],
        initial_equities: &[Decimal],
        base_config: &RiskTargetConfig,
    ) -> Result<RiskResponseCurve, InvestmentError> {
        if policies.is_empty() {
            return Err(InvestmentError::InvalidConfig(
                "policies must be non-empty".to_string(),
            ));
        }
        let first_disc = std::mem::discriminant(&policies[0]);
        for p in &policies[1..] {
            if std::mem::discriminant(p) != first_disc {
                return Err(InvestmentError::InvalidConfig(format!(
                    "simulate_curve cannot mix RiskTargetPolicy variants: '{}' and '{}'",
                    policies[0].label(),
                    p.label()
                )));
            }
        }
        if initial_equities.is_empty() {
            return Err(InvestmentError::InvalidInput(
                "initial_equities must be non-empty".to_string(),
            ));
        }
        let mut sorted_equities = initial_equities.to_vec();
        sorted_equities.sort();
        if sorted_equities[0] <= Decimal::ZERO {
            return Err(InvestmentError::InvalidInput(
                "all initial_equities must be > 0".to_string(),
            ));
        }

        let signal_name = snapshots
            .first()
            .map(|s| s.signal_name.clone())
            .unwrap_or_else(|| "empty".to_string());
        let vehicle_id = snapshots
            .first()
            .map(|s| s.vehicle_id.clone())
            .unwrap_or_else(|| "empty".to_string());
        let policy_label = policies[0].label().to_string();

        let mut points = Vec::with_capacity(policies.len() * sorted_equities.len());
        let mut min_viable_equity_90pct = Vec::with_capacity(policies.len());

        for policy in policies {
            let mut cfg = base_config.clone();
            cfg.policy = policy.clone();
            let target = target_risk_scalar(policy);

            let mut grid_outcomes: Vec<(Decimal, bool, usize)> =
                Vec::with_capacity(sorted_equities.len());

            for &eq in &sorted_equities {
                let out = self.simulate(snapshots, eq, &cfg)?;
                let passes = out.summary.trades_evaluated > 0
                    && out.summary.skip_rate_min_lot_pct < MIN_VIABLE_SKIP_LIMIT_PCT;
                grid_outcomes.push((eq, passes, out.summary.trades_evaluated));
                points.push(out.summary);
            }

            let min_viable = find_min_viable_equity(self, snapshots, &cfg, &grid_outcomes)?;
            min_viable_equity_90pct.push((target, min_viable));
        }

        Ok(RiskResponseCurve {
            signal_name,
            vehicle_id,
            policy_label,
            reference_return_basis: ReturnBasisKind::MinCapital,
            unit_risk_measure: base_config.unit_risk_measure,
            entry_ordering: base_config.entry_ordering,
            points,
            min_viable_equity_90pct,
        })
    }
}

fn find_min_viable_equity(
    sim: &RiskTargetSimulator,
    snapshots: &[TradeUnitSnapshot],
    cfg: &RiskTargetConfig,
    grid_outcomes: &[(Decimal, bool, usize)],
) -> Result<Option<Decimal>, InvestmentError> {
    if snapshots.is_empty() || grid_outcomes.iter().all(|(_, _, eval)| *eval == 0) {
        return Ok(None);
    }

    let passes_at = |eq: Decimal| -> Result<bool, InvestmentError> {
        let out = sim.simulate(snapshots, eq, cfg)?;
        Ok(out.summary.trades_evaluated > 0
            && out.summary.skip_rate_min_lot_pct < MIN_VIABLE_SKIP_LIMIT_PCT)
    };

    let last_failing = grid_outcomes
        .iter()
        .rev()
        .find(|(_, passes, _)| !*passes)
        .map(|(eq, _, _)| *eq);
    let first_passing = grid_outcomes
        .iter()
        .find(|(_, passes, _)| *passes)
        .map(|(eq, _, _)| *eq);

    let (mut lo, mut hi) = match (last_failing, first_passing) {
        // Every tested equity passed; check whether $1,000 already passes.
        (None, Some(h)) => {
            let floor = Decimal::from(1000).min(h);
            if passes_at(floor)? {
                return Ok(Some(floor));
            }
            (floor, h)
        }
        // Standard bracket: highest failure strictly below a higher passing point.
        (Some(f), Some(p)) if f < p => (f, p),
        // Non-monotonic grid (a higher equity failed after a lower equity passed):
        // find a passing grid point above `f`, or probe upward above `f`.
        (Some(f), Some(_)) => {
            if let Some((next_p, _, _)) = grid_outcomes
                .iter()
                .find(|(eq, passes, _)| *eq > f && *passes)
            {
                (f, *next_p)
            } else {
                let Some(found) = probe_upward(f, &passes_at)? else {
                    return Ok(None);
                };
                found
            }
        }
        // Nothing on the grid passed: probe upward from the highest failing equity.
        (Some(f), None) => {
            let Some(found) = probe_upward(f, &passes_at)? else {
                return Ok(None);
            };
            found
        }
        (None, None) => return Ok(None),
    };

    if hi <= lo {
        return Ok(Some(hi));
    }

    for _ in 0..24 {
        if hi - lo <= Decimal::ONE {
            break;
        }
        let mid = ((lo + hi) / Decimal::from(2)).round();
        if mid <= lo || mid >= hi {
            break;
        }
        if passes_at(mid)? {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Ok(Some(hi))
}

fn probe_upward<F>(
    start_failing: Decimal,
    passes_at: &F,
) -> Result<Option<(Decimal, Decimal)>, InvestmentError>
where
    F: Fn(Decimal) -> Result<bool, InvestmentError>,
{
    let mut lo = start_failing;
    let mut probe = lo * Decimal::from(2);
    while probe <= MAX_BISECTION_EQUITY {
        if passes_at(probe)? {
            return Ok(Some((lo, probe)));
        }
        lo = probe;
        probe *= Decimal::from(2);
    }
    Ok(None)
}

fn target_risk_scalar(policy: &RiskTargetPolicy) -> f64 {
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

fn summarize_response_point(
    policy: &RiskTargetPolicy,
    initial_equity: Decimal,
    final_equity: Decimal,
    equity_curve: &[EquityCurvePoint],
    decisions: &[SizingDecision],
    series_mode: CalendarSeriesMode,
) -> Result<RiskResponsePoint, InvestmentError> {
    let target_risk = target_risk_scalar(policy);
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
    let realized_ann_vol = sample_std(&daily_rets).map(|s| s * TRADING_DAYS_PER_YEAR.sqrt());
    let vol_tracking_ratio = match policy {
        RiskTargetPolicy::TargetAnnualizedVol { target_ann_vol, .. } if *target_ann_vol > 0.0 => {
            realized_ann_vol.map(|rv| rv / target_ann_vol)
        }
        _ => None,
    };

    let n_days = daily_rets.len();
    let cagr = if n_days > 0 && init_f > 0.0 && final_f > 0.0 {
        let val = (final_f / init_f).powf(TRADING_DAYS_PER_YEAR / n_days as f64) - 1.0;
        val.is_finite().then_some(val)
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

    let clean_decisions: Vec<&SizingDecision> = decisions
        .iter()
        .filter(|d| d.skip_reason != Some(SkipReason::HygieneExcluded))
        .collect();
    let trades_evaluated = clean_decisions.len();
    let executed_decisions: Vec<&&SizingDecision> = clean_decisions
        .iter()
        .filter(|d| d.final_contracts > 0)
        .collect();
    let trades_executed = executed_decisions.len();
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

    let mean_contracts = if trades_executed == 0 {
        0.0
    } else {
        executed_decisions
            .iter()
            .map(|d| f64::from(d.final_contracts))
            .sum::<f64>()
            / trades_executed as f64
    };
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

    let binding_regime = if skip_rate_min_lot_pct >= 25.0 {
        BindingRegime::MinLotQuantized
    } else if skip_rate_bpr_pct >= 15.0
        || peak_bpr_util_pct >= policy_limits(policy).max_bpr_utilization * 100.0 - 1.0
    {
        BindingRegime::BprSaturated
    } else if total_return_pct < 0.0 && realized_ann_vol.is_some_and(|rv| rv > 0.35) {
        BindingRegime::OverKellyDrag
    } else {
        BindingRegime::LinearRiskTargeted
    };

    Ok(RiskResponsePoint {
        target_risk,
        initial_equity,
        final_equity,
        realized_ann_vol,
        vol_tracking_ratio,
        cagr,
        total_return_pct,
        ann_sharpe,
        sortino,
        calmar,
        max_drawdown_pct,
        worst_day_pct,
        trades_evaluated,
        trades_executed,
        skip_rate_min_lot_pct,
        skip_rate_bpr_pct,
        mean_contracts,
        mean_bpr_util_pct,
        peak_bpr_util_pct,
        binding_regime,
        series_mode,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone};
    use cs_domain::PerShare;
    use cs_domain::{StructureKind, TradeDirection};

    fn make_trade(
        id: &str,
        symbol: &str,
        entry_day: u32,
        exit_day: u32,
        gross_pnl: Decimal,
        cap_req: Decimal,
        stress: f64,
    ) -> TradeUnitSnapshot {
        let entry = chrono::Utc
            .with_ymd_and_hms(2025, 8, entry_day, 19, 55, 0)
            .unwrap();
        let exit = chrono::Utc
            .with_ymd_and_hms(2025, 8, exit_day, 19, 55, 0)
            .unwrap();
        let costs = Decimal::new(260, 2);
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

    fn base_config() -> RiskTargetConfig {
        RiskTargetConfig {
            policy: RiskTargetPolicy::TargetAnnualizedVol {
                target_ann_vol: 0.15,
                assumed_pairwise_corr: 0.35,
                max_bpr_utilization: 0.80,
                max_single_trade_bpr_pct: 0.25,
                stress_to_sigma_divisor: 2.5,
                max_contracts_per_trade: None,
            },
            unit_risk_measure: UnitRiskMeasure::BsStressLoss,
            entry_ordering: EntryOrdering::EqualSharePreAllocate,
            min_capital_floor: Decimal::from(50),
            include_hedge_pnl: true,
            risk_free_rate: 0.05,
            cost_stress: None,
            hedge_capital_basis: HedgeCapitalBasis::PeakMargin,
            hedge_margin_rate: 0.5,
        }
    }

    #[test]
    fn zero_look_ahead_future_perturbation_leaves_early_decisions_identical() {
        let sim = RiskTargetSimulator::default();
        let cfg = RiskTargetConfig {
            unit_risk_measure: UnitRiskMeasure::CausalRollingVol {
                window_trades: None,
                min_closed_trades: 2,
            },
            ..base_config()
        };

        let base_snaps = vec![
            make_trade(
                "t1",
                "AAPL",
                4,
                11, // still open on Aug 8
                Decimal::from(200),
                Decimal::from(2500),
                1500.0,
            ),
            make_trade(
                "t2",
                "MSFT",
                6,
                11, // still open on Aug 8
                Decimal::from(-100),
                Decimal::from(2500),
                1500.0,
            ),
            make_trade(
                "t3",
                "NVDA",
                8,
                11,
                Decimal::from(300),
                Decimal::from(2500),
                1500.0,
            ),
            make_trade(
                "t4",
                "META",
                12,
                14,
                Decimal::from(400),
                Decimal::from(2500),
                1500.0,
            ),
        ];
        let mut perturbed = base_snaps.clone();
        // Perturb open trades' exit-only fields (must NOT leak into Aug 8 entry sizing!).
        perturbed[0].net_pnl = Decimal::from(-99999);
        perturbed[0].total_pnl_with_hedge = Some(Decimal::from(-99999));
        perturbed[0].has_static_arb_violation = true;
        perturbed[0].capital_required_val = Some(Decimal::from(50000));
        perturbed[0].hedge_capital = Some(Decimal::from(25000));
        perturbed[1].has_static_arb_violation = true;
        perturbed[1].capital_required_val = Some(Decimal::from(40000));
        // Massively perturb future trade t4 (after t3 entry on Aug 8).
        perturbed[3].gross_pnl = Decimal::from(-50000);
        perturbed[3].net_pnl = Decimal::new(-5000260, 2);
        perturbed[3].ex_ante_stress_loss = Some(25000.0);

        let cutoff = chrono::Utc
            .with_ymd_and_hms(2025, 8, 8, 23, 59, 59)
            .unwrap();
        let out_base = sim
            .simulate(&base_snaps, Decimal::from(500000), &cfg)
            .unwrap();
        let out_pert = sim
            .simulate(&perturbed, Decimal::from(500000), &cfg)
            .unwrap();

        let d_base: Vec<_> = out_base
            .decisions
            .iter()
            .filter(|d| d.entry_time <= cutoff)
            .collect();
        let d_pert: Vec<_> = out_pert
            .decisions
            .iter()
            .filter(|d| d.entry_time <= cutoff)
            .collect();
        assert_eq!(d_base, d_pert);
    }

    #[test]
    fn simultaneous_entry_equal_share_is_permutation_symmetric() {
        let sim = RiskTargetSimulator::default();
        let cfg = base_config();
        let t_a = make_trade(
            "t_a",
            "AAPL",
            4,
            6,
            Decimal::from(250),
            Decimal::from(3000),
            1800.0,
        );
        let t_b = make_trade(
            "t_b",
            "MSFT",
            4,
            6,
            Decimal::from(-100),
            Decimal::from(3000),
            1800.0,
        );
        let t_c = make_trade(
            "t_c",
            "ZTS",
            4,
            6,
            Decimal::from(400),
            Decimal::from(3000),
            1800.0,
        );

        let out_1 = sim
            .simulate(
                &[t_a.clone(), t_b.clone(), t_c.clone()],
                Decimal::from(25000),
                &cfg,
            )
            .unwrap();
        let out_2 = sim
            .simulate(&[t_c, t_a, t_b], Decimal::from(25000), &cfg)
            .unwrap();

        assert_eq!(out_1.decisions, out_2.decisions);
        assert_eq!(out_1.sized_trades, out_2.sized_trades);
        assert_eq!(out_1.summary.final_equity, out_2.summary.final_equity);
    }

    #[test]
    fn integer_lot_realism_small_vs_large_equity_and_curve_sweep() {
        let sim = RiskTargetSimulator::default();
        let cfg = RiskTargetConfig {
            policy: RiskTargetPolicy::FixedFractionalRisk {
                risk_pct_per_trade: 0.02,
                max_open_risk_pct: 0.20,
                max_bpr_utilization: 0.80,
                max_single_trade_bpr_pct: 0.20,
                max_contracts_per_trade: None,
            },
            ..base_config()
        };
        let snaps = vec![
            make_trade(
                "t1",
                "AAPL",
                4,
                6,
                Decimal::from(300),
                Decimal::from(4000),
                2500.0,
            ),
            make_trade(
                "t2",
                "MSFT",
                7,
                11,
                Decimal::from(200),
                Decimal::from(4000),
                2500.0,
            ),
        ];

        // At $5k equity, 2% risk = $100 < $2500 stress -> 100% MinLot skips!
        let small = sim.simulate(&snaps, Decimal::from(5000), &cfg).unwrap();
        assert_eq!(small.summary.trades_executed, 0);
        assert_eq!(small.summary.skip_rate_min_lot_pct, 100.0);
        assert_eq!(small.summary.binding_regime, BindingRegime::MinLotQuantized);

        // At $10M equity, 0% MinLot skips, strictly integer lots
        let large = sim.simulate(&snaps, Decimal::from(10000000), &cfg).unwrap();
        assert_eq!(large.summary.skip_rate_min_lot_pct, 0.0);
        assert_eq!(large.summary.trades_executed, 2);
        assert!(large.summary.mean_contracts >= 1.0);

        // Sweep finds exact min_viable_equity_90pct near $125,000 ($125k * 2% = $2500)
        let curve = sim
            .simulate_curve(
                &snaps,
                &[cfg.policy.clone()],
                &[
                    Decimal::from(5000),
                    Decimal::from(50000),
                    Decimal::from(500000),
                ],
                &cfg,
            )
            .unwrap();
        assert_eq!(curve.points.len(), 3);
        let min_eq = curve.min_viable_equity_90pct[0].1.unwrap();
        assert!(
            min_eq >= Decimal::from(124999) && min_eq <= Decimal::from(125005),
            "got {min_eq}"
        );
    }

    #[test]
    fn zero_duration_trade_settles_immediately_without_leaking() {
        let sim = RiskTargetSimulator::default();
        let cfg = RiskTargetConfig {
            policy: RiskTargetPolicy::BprCapped {
                max_bpr_utilization: 0.80,
                max_single_trade_bpr_pct: 0.50,
                max_contracts_per_trade: Some(2),
            },
            ..base_config()
        };
        let zd = make_trade(
            "zd1",
            "AAPL",
            4,
            4,
            Decimal::from(100),
            Decimal::from(2000),
            1000.0,
        );
        let out = sim
            .simulate(&[zd.clone()], Decimal::from(50000), &cfg)
            .unwrap();
        assert_eq!(out.sized_trades.len(), 1);
        assert_eq!(out.sized_trades[0].decision.final_contracts, 2);
        // Zero open positions and zero BPR committed after the entry/exit timestamp.
        assert_eq!(out.equity_curve.last().unwrap().open_positions, 0);
        assert_eq!(out.equity_curve.last().unwrap().bpr_used, Decimal::ZERO);
        let expected_final = Decimal::from(50000) + zd.net_pnl * Decimal::from(2);
        assert_eq!(out.summary.final_equity, expected_final);
    }

    #[test]
    fn include_hedge_pnl_false_excludes_hedge_mtm_without_exit_jump() {
        use cs_domain::position::DailyMarkSnapshot;

        let sim = RiskTargetSimulator::default();
        let cfg = RiskTargetConfig {
            include_hedge_pnl: false,
            policy: RiskTargetPolicy::BprCapped {
                max_bpr_utilization: 0.80,
                max_single_trade_bpr_pct: 0.50,
                max_contracts_per_trade: Some(1),
            },
            ..base_config()
        };
        let mut t = make_trade(
            "h1",
            "AAPL",
            4,
            6,
            Decimal::from(200),
            Decimal::from(2000),
            1000.0,
        );
        t.hedge_pnl = Some(Decimal::from(800));
        t.total_pnl_with_hedge = Some(t.net_pnl + Decimal::from(800));
        t.daily_marks = Some(vec![
            DailyMarkSnapshot {
                date: t.entry_date,
                spot: 150.0,
                option_mark_value: Decimal::from(-800),
                hedge_cum_pnl: Decimal::ZERO,
                daily_mtm_pnl: Decimal::ZERO,
                option_daily_mtm_pnl: Some(Decimal::ZERO),
                bpr_required: Some(Decimal::from(2000)),
            },
            DailyMarkSnapshot {
                date: NaiveDate::from_ymd_opt(2025, 8, 5).unwrap(),
                spot: 152.0,
                option_mark_value: Decimal::from(-700),
                hedge_cum_pnl: Decimal::from(500),
                daily_mtm_pnl: Decimal::from(600),
                option_daily_mtm_pnl: Some(Decimal::from(100)),
                bpr_required: Some(Decimal::from(2000)),
            },
            DailyMarkSnapshot {
                date: t.exit_date,
                spot: 153.0,
                option_mark_value: Decimal::from(-600),
                hedge_cum_pnl: Decimal::from(800),
                daily_mtm_pnl: Decimal::new(39740, 2),
                option_daily_mtm_pnl: Some(Decimal::new(9740, 2)),
                bpr_required: Some(Decimal::from(2000)),
            },
        ]);

        let out = sim
            .simulate(&[t.clone()], Decimal::from(50000), &cfg)
            .unwrap();
        assert_eq!(out.series_mode, CalendarSeriesMode::DailyMtm);
        // Day 2 (Aug 5) booked ONLY option MTM (+100), not +600.
        assert_eq!(out.equity_curve[1].equity, Decimal::from(50100));
        // Day 3 (Aug 6) booked exact option exit (+97.40), zero jump from hedge unwind.
        assert_eq!(out.equity_curve[2].equity, Decimal::from(50000) + t.net_pnl);
        assert_eq!(out.summary.final_equity, Decimal::from(50000) + t.net_pnl);
    }

    #[test]
    fn duplicate_trade_id_and_policy_measure_mismatch_rejected() {
        let sim = RiskTargetSimulator::default();
        let cfg = base_config();
        let t1 = make_trade(
            "dup",
            "AAPL",
            4,
            6,
            Decimal::from(100),
            Decimal::from(2000),
            1000.0,
        );
        let t2 = make_trade(
            "dup",
            "MSFT",
            4,
            6,
            Decimal::from(100),
            Decimal::from(2000),
            1000.0,
        );
        assert!(sim.simulate(&[t1, t2], Decimal::from(50000), &cfg).is_err());

        let bad_combo = RiskTargetConfig {
            unit_risk_measure: UnitRiskMeasure::MaxLossOrMargin,
            ..base_config()
        };
        assert!(sim.simulate(&[], Decimal::from(50000), &bad_combo).is_err());
    }

    #[test]
    fn pass2_water_filling_reallocates_unused_risk_and_bpr_cheapest_first() {
        let sim = RiskTargetSimulator::default();
        let cfg = RiskTargetConfig {
            policy: RiskTargetPolicy::FixedFractionalRisk {
                risk_pct_per_trade: 0.05,
                max_open_risk_pct: 0.06,
                max_bpr_utilization: 0.80,
                max_single_trade_bpr_pct: 0.80,
                max_contracts_per_trade: None,
            },
            entry_ordering: EntryOrdering::EqualSharePreAllocate,
            ..base_config()
        };
        // Equity $100k: total_avail_risk = $6,000, per-trade cap = $5,000.
        // 3 simultaneous trades -> share_risk = $2,000 each!
        // t_exp (AAPL, cap $10k, risk $3k) -> skipped in Pass 1 (2k < 3k).
        // t_mid (MSFT, cap $6k, risk $3k)  -> skipped in Pass 1 (2k < 3k).
        // t_cheap (ZTS, cap $4k, risk $3k) -> skipped in Pass 1 (2k < 3k).
        // Pass 2 sorts cheapest min_capital first: ZTS ($4k), MSFT ($6k), AAPL ($10k)
        // ZTS gets 1 lot ($3k risk), MSFT gets 1 lot ($3k risk), AAPL gets 0 (risk exhausted).
        let t_aapl = make_trade(
            "t_aapl",
            "AAPL",
            4,
            6,
            Decimal::from(100),
            Decimal::from(10000),
            3000.0,
        );
        let t_msft = make_trade(
            "t_msft",
            "MSFT",
            4,
            6,
            Decimal::from(100),
            Decimal::from(6000),
            3000.0,
        );
        let t_zts = make_trade(
            "t_zts",
            "ZTS",
            4,
            6,
            Decimal::from(100),
            Decimal::from(4000),
            3000.0,
        );

        let out_1 = sim
            .simulate(
                &[t_aapl.clone(), t_msft.clone(), t_zts.clone()],
                Decimal::from(100000),
                &cfg,
            )
            .unwrap();
        let out_2 = sim
            .simulate(&[t_zts, t_aapl, t_msft], Decimal::from(100000), &cfg)
            .unwrap();
        assert_eq!(out_1.decisions, out_2.decisions);

        let by_id: BTreeMap<&str, u32> = out_1
            .decisions
            .iter()
            .map(|d| (d.trade_id.as_str(), d.final_contracts))
            .collect();
        assert_eq!(by_id["t_zts"], 1);
        assert_eq!(by_id["t_msft"], 1);
        assert_eq!(by_id["t_aapl"], 0);
    }

    #[test]
    fn causal_rolling_vol_history_is_equity_path_independent() {
        let sim = RiskTargetSimulator::default();
        let cfg = RiskTargetConfig {
            unit_risk_measure: UnitRiskMeasure::CausalRollingVol {
                window_trades: None,
                min_closed_trades: 2,
            },
            ..base_config()
        };
        let snaps = vec![
            make_trade(
                "t1",
                "AAPL",
                4,
                5,
                Decimal::from(250),
                Decimal::from(2500),
                2000.0,
            ),
            make_trade(
                "t2",
                "MSFT",
                6,
                7,
                Decimal::from(-150),
                Decimal::from(2500),
                2000.0,
            ),
            make_trade(
                "t3",
                "NVDA",
                8,
                11,
                Decimal::from(300),
                Decimal::from(2500),
                2000.0,
            ),
        ];

        // At $5k equity, t1 & t2 are skipped (q=0), yet t3 MUST still see CausalRollingVol!
        let small = sim.simulate(&snaps, Decimal::from(5000), &cfg).unwrap();
        let big = sim.simulate(&snaps, Decimal::from(1000000), &cfg).unwrap();
        let d3_small = small.decisions.iter().find(|d| d.trade_id == "t3").unwrap();
        let d3_big = big.decisions.iter().find(|d| d.trade_id == "t3").unwrap();
        assert_eq!(
            d3_small.risk_estimate_source,
            Some(cs_domain::investment::RiskEstimateSource::CausalRollingVol)
        );
        assert_eq!(d3_small.risk_estimate_source, d3_big.risk_estimate_source);
        assert_eq!(d3_small.unit_risk_estimate, d3_big.unit_risk_estimate);
    }

    #[test]
    fn simulate_with_cost_calculator_applies_ibkr_cap() {
        use cs_domain::trading_costs::models::CommissionModel;
        use cs_domain::{LegContext, StructureKind};

        let t = make_trade(
            "t1",
            "NVDA",
            4,
            6,
            Decimal::from(500),
            Decimal::from(1000),
            1000.0,
        );
        let ts = t.entry_time;
        let leg = LegContext {
            price: PerShare::new(Decimal::from(4)),
            iv: Some(0.40),
            is_long: false,
        };
        let ctx = TradingContext::new(
            vec![leg.clone(), leg],
            "NVDA".to_string(),
            150.0,
            ts,
            StructureKind::Straddle,
        );
        let sim = RiskTargetSimulator::with_cost_model(
            Arc::new(CommissionModel::ibkr()),
            BTreeMap::from([(t.trade_id.clone(), (ctx.clone(), ctx))]),
        );
        let cfg = RiskTargetConfig {
            policy: RiskTargetPolicy::BprCapped {
                max_bpr_utilization: 0.80,
                max_single_trade_bpr_pct: 0.50,
                max_contracts_per_trade: Some(25),
            },
            ..base_config()
        };
        let out = sim.simulate(&[t], Decimal::from(100000), &cfg).unwrap();
        assert_eq!(out.sized_trades[0].decision.final_contracts, 25);
        // Linear $2.60 * 25 would be $65; IBKR caps at $10/leg/side -> $40 round-trip!
        assert_eq!(out.sized_trades[0].scaled_trading_costs, Decimal::from(40));
    }

    #[test]
    fn simulate_with_cost_calculator_on_hedged_trade_does_not_double_count() {
        use cs_domain::trading_costs::models::CommissionModel;
        use cs_domain::{LegContext, StructureKind};

        // Option gross +500, option costs 2.60 -> option net +497.40
        // Hedge gross +200, hedge cost 5.00 -> hedge net +195.00 -> total_pnl_with_hedge = +692.40
        let mut t = make_trade(
            "h_cost",
            "NVDA",
            4,
            6,
            Decimal::from(500),
            Decimal::from(1000),
            1000.0,
        );
        t.hedge_pnl = Some(Decimal::from(200));
        t.hedge_capital = Some(Decimal::from(500));
        t.total_pnl_with_hedge = Some(Decimal::new(69240, 2)); // 497.40 + 200 - 5

        let leg = LegContext {
            price: PerShare::new(Decimal::from(4)),
            iv: Some(0.40),
            is_long: false,
        };
        let ctx = TradingContext::new(
            vec![leg.clone(), leg],
            "NVDA".to_string(),
            150.0,
            t.entry_time,
            StructureKind::Straddle,
        );
        let sim = RiskTargetSimulator::with_cost_model(
            Arc::new(CommissionModel::ibkr()),
            BTreeMap::from([(t.trade_id.clone(), (ctx.clone(), ctx))]),
        );

        // include_hedge_pnl = true, q = 25 -> IBKR capped option costs = $40
        // unit_gross = 692.40 + 2.60 = 695.00 (= 500 opt gross + 195 hedge net)
        // scaled_gross = 695 * 25 = 17,375; scaled_net = 17,375 - 40 = 17,335 (NO double-count!)
        let cfg_hedged = RiskTargetConfig {
            include_hedge_pnl: true,
            policy: RiskTargetPolicy::BprCapped {
                max_bpr_utilization: 0.80,
                max_single_trade_bpr_pct: 0.50,
                max_contracts_per_trade: Some(25),
            },
            ..base_config()
        };
        let out_h = sim
            .simulate(&[t.clone()], Decimal::from(100000), &cfg_hedged)
            .unwrap();
        let rec_h = &out_h.sized_trades[0];
        assert_eq!(rec_h.decision.final_contracts, 25);
        assert_eq!(rec_h.scaled_gross_pnl, Decimal::from(17375));
        assert_eq!(rec_h.scaled_trading_costs, Decimal::from(40));
        assert_eq!(rec_h.scaled_net_pnl, Decimal::from(17335));
        assert_eq!(out_h.summary.final_equity, Decimal::from(117335));

        // include_hedge_pnl = false, q = 25 -> option-only gross 500 * 25 = 12,500; net = 12,460
        let cfg_opt = RiskTargetConfig {
            include_hedge_pnl: false,
            ..cfg_hedged
        };
        let out_o = sim.simulate(&[t], Decimal::from(100000), &cfg_opt).unwrap();
        let rec_o = &out_o.sized_trades[0];
        assert_eq!(rec_o.decision.final_contracts, 25);
        assert_eq!(rec_o.scaled_gross_pnl, Decimal::from(12500));
        assert_eq!(rec_o.scaled_trading_costs, Decimal::from(40));
        assert_eq!(rec_o.scaled_net_pnl, Decimal::from(12460));
        assert_eq!(out_o.summary.final_equity, Decimal::from(112460));
    }

    #[test]
    fn entry_score_desc_and_curve_edge_cases() {
        let sim = RiskTargetSimulator::default();
        let cfg = RiskTargetConfig {
            entry_ordering: EntryOrdering::EntryScoreDesc,
            policy: RiskTargetPolicy::BprCapped {
                max_bpr_utilization: 0.50,
                max_single_trade_bpr_pct: 0.50,
                max_contracts_per_trade: Some(1),
            },
            ..base_config()
        };
        let mut low_score = make_trade(
            "t_a",
            "AAPL",
            4,
            6,
            Decimal::from(100),
            Decimal::from(5000),
            1000.0,
        );
        low_score.entry_score = Some(1.0);
        let mut high_score = make_trade(
            "t_z",
            "ZTS",
            4,
            6,
            Decimal::from(100),
            Decimal::from(5000),
            1000.0,
        );
        high_score.entry_score = Some(2.5);

        // Equity $10k * 50% = $5k BPR -> only highest entry_score (ZTS) executes.
        let out = sim
            .simulate(&[low_score, high_score], Decimal::from(10000), &cfg)
            .unwrap();
        let by_id: BTreeMap<&str, u32> = out
            .decisions
            .iter()
            .map(|d| (d.trade_id.as_str(), d.final_contracts))
            .collect();
        assert_eq!(by_id["t_z"], 1);
        assert_eq!(by_id["t_a"], 0);

        // Mixed policy variants rejected by simulate_curve.
        let mixed_err = sim.simulate_curve(
            &[],
            &[
                cfg.policy.clone(),
                RiskTargetPolicy::FixedFractionalRisk {
                    risk_pct_per_trade: 0.02,
                    max_open_risk_pct: 0.20,
                    max_bpr_utilization: 0.80,
                    max_single_trade_bpr_pct: 0.20,
                    max_contracts_per_trade: None,
                },
            ],
            &[Decimal::from(10000)],
            &cfg,
        );
        assert!(mixed_err.is_err());

        // 100% hygiene-excluded stream -> trades_evaluated == 0 -> Ok(None).
        let mut dirty = make_trade(
            "d1",
            "BAD",
            4,
            6,
            Decimal::from(100),
            Decimal::from(10),
            1000.0,
        );
        dirty.entry_initial_margin = Some(Decimal::from(10));
        let dirty_curve = sim
            .simulate_curve(
                &[dirty],
                &[cfg.policy.clone()],
                &[Decimal::from(50000)],
                &cfg,
            )
            .unwrap();
        assert_eq!(dirty_curve.min_viable_equity_90pct[0].1, None);

        // Non-monotonic find_min_viable_equity handles last_failing > first_passing safely.
        let clean = make_trade(
            "c1",
            "AAPL",
            4,
            6,
            Decimal::from(100),
            Decimal::from(2000),
            1000.0,
        );
        let non_mono = find_min_viable_equity(
            &sim,
            &[clean],
            &cfg,
            &[
                (Decimal::from(1000), true, 1),
                (Decimal::from(3000), false, 1),
            ],
        )
        .unwrap();
        // Probing upward from 3000 finds 4000 (50% * 4000 = 2000 -> passes!)
        assert_eq!(non_mono, Some(Decimal::from(4000)));
    }

    #[test]
    fn target_ann_vol_large_equity_converges_without_min_lot_skips() {
        let sim = RiskTargetSimulator::default();
        let cfg = base_config();
        // Build 20 sequential 1-day trades alternating +/-10% on $2500 margin with $250 stress
        // (1-sigma = $250 / 2.5 = $100/lot = 4%/day -> ann vol matches sizing target cleanly).
        let mut snaps = Vec::new();
        let dates = [
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 8),
            (8, 11),
            (11, 12),
            (12, 13),
            (13, 14),
            (14, 15),
            (15, 18),
            (18, 19),
            (19, 20),
            (20, 21),
            (21, 22),
            (22, 25),
            (25, 26),
            (26, 27),
            (27, 28),
            (28, 29),
        ];
        for (i, &(e, x)) in dates.iter().enumerate() {
            let pnl = if i % 2 == 0 {
                Decimal::from(100)
            } else {
                Decimal::from(-100)
            };
            let mut t = make_trade(
                &format!("tv{i}"),
                "AAPL",
                e,
                x,
                pnl,
                Decimal::from(2500),
                250.0,
            );
            t.trading_costs = Decimal::ZERO;
            t.net_pnl = pnl;
            snaps.push(t);
        }

        let large = sim.simulate(&snaps, Decimal::from(5000000), &cfg).unwrap();
        assert_eq!(large.summary.skip_rate_min_lot_pct, 0.0);
        assert_eq!(large.summary.trades_executed, snaps.len());
        let ratio = large.summary.vol_tracking_ratio.unwrap();
        assert!(
            ratio > 0.7 && ratio < 1.3,
            "expected TargetAnnualizedVol vol_tracking_ratio near 1.0, got {ratio}"
        );
    }

    #[test]
    fn default_config_is_valid_and_bad_inputs_are_typed() {
        let cfg = RiskTargetConfig::default();
        assert_eq!(cfg.validate(), Ok(()));
        let sim = RiskTargetSimulator::default();
        assert!(matches!(
            sim.simulate(&[], Decimal::ZERO, &cfg),
            Err(InvestmentError::InvalidInput(_))
        ));
        let bad = RiskTargetConfig {
            min_capital_floor: Decimal::ZERO,
            ..cfg
        };
        assert!(matches!(
            sim.simulate(&[], Decimal::from(50_000), &bad),
            Err(InvestmentError::InvalidConfig(_))
        ));
    }

    fn avail_bpr_config() -> RiskTargetConfig {
        RiskTargetConfig {
            policy: RiskTargetPolicy::TargetAnnualizedVol {
                target_ann_vol: 0.15,
                assumed_pairwise_corr: 0.35,
                max_bpr_utilization: 1.0,
                max_single_trade_bpr_pct: 1.0,
                stress_to_sigma_divisor: 2.5,
                max_contracts_per_trade: None,
            },
            ..base_config()
        }
    }

    fn clean_trade() -> TradeUnitSnapshot {
        make_trade(
            "t1",
            "AAPL",
            4,
            8,
            Decimal::from(200),
            Decimal::from(2500),
            1500.0,
        )
    }

    #[test]
    fn simulate_returns_numeric_overflow_when_avail_bpr_exceeds_decimal_max() {
        let res = RiskTargetSimulator::default().simulate(
            &[clean_trade()],
            Decimal::MAX,
            &avail_bpr_config(),
        );
        assert!(
            matches!(
                res,
                Err(InvestmentError::NumericOverflow {
                    context: "total_avail_bpr"
                })
            ),
            "{res:?}"
        );
    }

    #[test]
    fn simulate_propagates_cost_stress_error_in_causal_history_even_when_skipped() {
        let snap = TradeUnitSnapshot {
            gross_leg_premium_entry: None,
            ..clean_trade()
        };
        let cfg = RiskTargetConfig {
            cost_stress: Some(CostStressSpec::new("hs", Decimal::ZERO, 0.01).unwrap()),
            ..base_config()
        };
        let res = RiskTargetSimulator::default().simulate(&[snap], Decimal::from(100), &cfg);
        assert!(matches!(res, Err(InvestmentError::CostModel(_))), "{res:?}");
    }

    #[test]
    fn max_bisection_equity_is_exact_decimal_constant() {
        assert_eq!(MAX_BISECTION_EQUITY, Decimal::from(100_000_000));
    }
}
