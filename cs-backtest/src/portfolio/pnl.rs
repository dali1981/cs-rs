//! Single owner of unit and contract-scaled trade P&L and of daily-mark eligibility.

use std::collections::BTreeMap;

use cs_domain::portfolio::{CalendarSeriesMode, CostStressSpec, TradeUnitSnapshot};
use cs_domain::{DailyMarkSnapshot, TradingContext, TradingCostCalculator};
use cs_position::sizing::{
    scale_trading_costs_with_calculator, stress_round_trip_cost_for_contracts,
};
use rust_decimal::Decimal;

use super::error::PortfolioError;

/// Annualisation basis shared by evaluation, weights and realized metrics.
pub(crate) const TRADING_DAYS_PER_YEAR: f64 = 252.0;

/// USD totals for all contracts of one trade.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ScaledTradePnl {
    pub gross: Decimal,
    pub costs: Decimal,
    pub net: Decimal,
}

/// How to reprice costs: `cost_stress` wins over the calculator; neither means linear scaling.
#[derive(Clone, Copy)]
pub(crate) struct TradeCostOverride<'a> {
    pub cost_stress: Option<&'a CostStressSpec>,
    pub cost_calculator: Option<&'a dyn TradingCostCalculator>,
    pub cost_contexts: Option<&'a BTreeMap<String, (TradingContext, TradingContext)>>,
}

impl TradeCostOverride<'_> {
    pub(crate) const NONE: TradeCostOverride<'static> = TradeCostOverride {
        cost_stress: None,
        cost_calculator: None,
        cost_contexts: None,
    };
}

/// Whether a trade's daily marks can be booked under the requested hedge treatment.
pub(crate) fn can_use_marks(snap: &TradeUnitSnapshot, include_hedge_pnl: bool) -> bool {
    let Some(marks) = snap.daily_marks.as_ref().filter(|m| !m.is_empty()) else {
        return false;
    };
    if include_hedge_pnl {
        return true;
    }
    // Option-only mode needs option_daily_mtm_pnl whenever hedge P&L is non-zero.
    let has_opt_breakdown = marks.iter().all(|m| m.option_daily_mtm_pnl.is_some());
    let has_nonzero_hedge = marks.iter().any(|m| m.hedge_cum_pnl != Decimal::ZERO)
        || snap.hedge_pnl.is_some_and(|h| h != Decimal::ZERO)
        || snap.total_pnl_with_hedge.is_some_and(|t| t != snap.net_pnl);
    has_opt_breakdown || !has_nonzero_hedge
}

pub(crate) fn classify_series_mode<'a>(
    snaps: impl IntoIterator<Item = &'a TradeUnitSnapshot>,
    include_hedge_pnl: bool,
) -> CalendarSeriesMode {
    let (mut with_marks, mut without_marks) = (false, false);
    for snap in snaps {
        if can_use_marks(snap, include_hedge_pnl) {
            with_marks = true;
        } else {
            without_marks = true;
        }
    }
    match (with_marks, without_marks) {
        (true, false) => CalendarSeriesMode::DailyMtm,
        (true, true) => CalendarSeriesMode::Mixed,
        (false, true) | (false, false) => CalendarSeriesMode::CohortRealized,
    }
}

/// One contract's realized P&L after costs.
pub(crate) fn unit_net_pnl(snap: &TradeUnitSnapshot, include_hedge_pnl: bool) -> Decimal {
    if include_hedge_pnl {
        snap.total_pnl_with_hedge.unwrap_or(snap.net_pnl)
    } else {
        snap.net_pnl
    }
}

/// One contract's P&L before option transaction costs; keeps realized hedge P&L when included.
pub(crate) fn unit_gross_pnl(snap: &TradeUnitSnapshot, include_hedge_pnl: bool) -> Decimal {
    if include_hedge_pnl {
        unit_net_pnl(snap, true) + snap.trading_costs
    } else {
        snap.gross_pnl
    }
}

pub(crate) fn unit_daily_mtm(mark: &DailyMarkSnapshot, include_hedge_pnl: bool) -> Decimal {
    if include_hedge_pnl {
        mark.daily_mtm_pnl
    } else {
        mark.option_daily_mtm_pnl.unwrap_or(mark.daily_mtm_pnl)
    }
}

pub(crate) fn scale_trade_pnl(
    snap: &TradeUnitSnapshot,
    contracts: u32,
    include_hedge_pnl: bool,
    cost_override: &TradeCostOverride<'_>,
) -> Result<ScaledTradePnl, PortfolioError> {
    let q = Decimal::from(contracts);
    let gross = unit_gross_pnl(snap, include_hedge_pnl) * q;
    let repriced = match cost_override.cost_stress {
        Some(spec) => Some(
            stress_round_trip_cost_for_contracts(
                spec,
                snap.n_legs,
                snap.gross_leg_premium_entry,
                snap.gross_leg_premium_exit,
                contracts,
            )
            .map_err(PortfolioError::CostModel)?,
        ),
        None => cost_override
            .cost_calculator
            .zip(
                cost_override
                    .cost_contexts
                    .and_then(|m| m.get(&snap.trade_id)),
            )
            .map(|(calc, (entry, exit))| {
                scale_trading_costs_with_calculator(calc, entry, exit, contracts)
            }),
    };
    Ok(match repriced {
        Some(costs) => ScaledTradePnl {
            gross,
            costs,
            net: gross - costs,
        },
        None => {
            let net = unit_net_pnl(snap, include_hedge_pnl) * q;
            ScaledTradePnl {
                gross,
                costs: gross - net,
                net,
            }
        }
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use cs_domain::trading_costs::models::CommissionModel;
    use cs_domain::{LegContext, PerShare, StructureKind, TradeDirection};

    /// A clean short straddle: entry Aug `entry_day`, exit Aug `exit_day` 2025, 19:55 UTC.
    pub(crate) fn snap(
        id: &str,
        entry_day: u32,
        exit_day: u32,
        gross_pnl: Decimal,
        cap_req: Decimal,
    ) -> TradeUnitSnapshot {
        let at = |d| Utc.with_ymd_and_hms(2025, 8, d, 19, 55, 0).unwrap();
        let (entry, exit) = (at(entry_day), at(exit_day));
        let costs = Decimal::new(260, 2);
        TradeUnitSnapshot {
            trade_id: id.to_string(),
            signal_name: "earnings_pre".to_string(),
            vehicle_id: "straddle-short".to_string(),
            symbol: id.to_uppercase(),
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
            ex_ante_stress_loss: Some(500.0),
            entry_score: Some(1.0),
            daily_marks: None,
        }
    }

    pub(crate) fn mark(day: u32, mtm: i64, option_mtm: Option<i64>) -> DailyMarkSnapshot {
        DailyMarkSnapshot {
            date: chrono::NaiveDate::from_ymd_opt(2025, 8, day).unwrap(),
            spot: 150.0,
            option_mark_value: Decimal::ZERO,
            hedge_cum_pnl: Decimal::ZERO,
            daily_mtm_pnl: Decimal::from(mtm),
            option_daily_mtm_pnl: option_mtm.map(Decimal::from),
            bpr_required: None,
        }
    }

    /// +500 gross option P&L, 2.60 costs, hedged total +450.
    fn hedged() -> TradeUnitSnapshot {
        let mut s = snap("t1", 4, 6, Decimal::from(500), Decimal::from(1000));
        s.total_pnl_with_hedge = Some(Decimal::from(450));
        s.hedge_pnl = Some(Decimal::new(-4740, 2));
        s
    }

    fn stress(half_spread_pct: f64) -> CostStressSpec {
        CostStressSpec::new("s".to_string(), Decimal::ONE, half_spread_pct).unwrap()
    }

    fn ibkr_contexts(s: &TradeUnitSnapshot) -> BTreeMap<String, (TradingContext, TradingContext)> {
        let leg = LegContext {
            price: PerShare::new(Decimal::from(4)),
            iv: Some(0.40),
            is_long: false,
        };
        let ctx = TradingContext::new(
            vec![leg.clone(), leg],
            "NVDA".to_string(),
            150.0,
            s.entry_time,
            StructureKind::Straddle,
        );
        BTreeMap::from([(s.trade_id.clone(), (ctx.clone(), ctx))])
    }

    #[test]
    fn marks_usable_only_when_they_can_be_separated_from_hedging() {
        let mut s = snap("t1", 4, 6, Decimal::from(500), Decimal::from(1000));
        assert!(!can_use_marks(&s, true));
        s.daily_marks = Some(Vec::new());
        assert!(!can_use_marks(&s, true));
        s.daily_marks = Some(vec![mark(4, 10, None)]);
        assert!(can_use_marks(&s, true));
        assert!(can_use_marks(&s, false)); // no hedge P&L at all
        s.hedge_pnl = Some(Decimal::ONE);
        assert!(!can_use_marks(&s, false)); // hedge P&L and no option breakdown
        s.daily_marks = Some(vec![mark(4, 10, Some(9))]);
        assert!(can_use_marks(&s, false));
    }

    #[test]
    fn series_mode_covers_every_mix() {
        let bare = snap("t1", 4, 6, Decimal::ONE, Decimal::from(1000));
        let mut marked = bare.clone();
        marked.daily_marks = Some(vec![mark(4, 1, None)]);
        assert_eq!(
            classify_series_mode([&marked], true),
            CalendarSeriesMode::DailyMtm
        );
        assert_eq!(
            classify_series_mode([&bare], true),
            CalendarSeriesMode::CohortRealized
        );
        assert_eq!(
            classify_series_mode([&bare, &marked], true),
            CalendarSeriesMode::Mixed
        );
        assert_eq!(
            classify_series_mode([], true),
            CalendarSeriesMode::CohortRealized
        );
    }

    #[test]
    fn unit_pnl_respects_the_hedge_switch() {
        let s = hedged();
        assert_eq!(unit_net_pnl(&s, true), Decimal::from(450));
        assert_eq!(unit_net_pnl(&s, false), Decimal::new(49740, 2));
        assert_eq!(unit_gross_pnl(&s, true), Decimal::new(45260, 2));
        assert_eq!(unit_gross_pnl(&s, false), Decimal::from(500));
        let m = mark(4, 10, Some(7));
        assert_eq!(unit_daily_mtm(&m, true), Decimal::from(10));
        assert_eq!(unit_daily_mtm(&m, false), Decimal::from(7));
    }

    #[test]
    fn scaling_is_linear_by_default() {
        let p = scale_trade_pnl(&hedged(), 3, false, &TradeCostOverride::NONE).unwrap();
        assert_eq!(p.gross, Decimal::from(1500));
        assert_eq!(p.costs, Decimal::new(780, 2));
        assert_eq!(p.net, Decimal::new(149220, 2));
    }

    #[test]
    fn cost_stress_takes_precedence_and_fails_without_premium() {
        let mut s = snap("t1", 4, 6, Decimal::from(500), Decimal::from(1000));
        let spec = stress(0.0);
        let calc = CommissionModel::ibkr();
        let ctxs = ibkr_contexts(&s);
        let both = TradeCostOverride {
            cost_stress: Some(&spec),
            cost_calculator: Some(&calc),
            cost_contexts: Some(&ctxs),
        };
        // $1 commission x 2 legs x 2 sides x 25 contracts.
        let p = scale_trade_pnl(&s, 25, true, &both).unwrap();
        assert_eq!(p.costs, Decimal::from(100));

        s.gross_leg_premium_entry = None;
        let spec = stress(0.05);
        let stressed = TradeCostOverride {
            cost_stress: Some(&spec),
            ..TradeCostOverride::NONE
        };
        assert!(matches!(
            scale_trade_pnl(&s, 1, true, &stressed),
            Err(PortfolioError::CostModel(_))
        ));
    }

    #[test]
    fn cost_calculator_reprices_without_double_counting_the_hedge() {
        let s = hedged();
        let calc = CommissionModel::ibkr();
        let ctxs = ibkr_contexts(&s);
        let priced = TradeCostOverride {
            cost_stress: None,
            cost_calculator: Some(&calc),
            cost_contexts: Some(&ctxs),
        };
        let p = scale_trade_pnl(&s, 25, true, &priced).unwrap();
        assert_eq!(p.gross, Decimal::new(1_131_500, 2));
        assert_eq!(p.costs, Decimal::from(40));
        assert_eq!(p.net, p.gross - p.costs);
    }
}
