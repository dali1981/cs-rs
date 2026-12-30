use super::*;
use crate::portfolio::pnl::tests::{mark, snap};
use chrono::TimeZone;

fn policy() -> RiskTargetPolicy {
    RiskTargetPolicy::BprCapped {
        max_bpr_utilization: 0.80,
        max_single_trade_bpr_pct: 0.50,
        max_contracts_per_trade: Some(1),
    }
}

fn config() -> PortfolioConfig {
    PortfolioConfig {
        unit_risk_measure: UnitRiskMeasure::MaxLossOrMargin,
        entry_ordering: EntryOrdering::EqualSharePreAllocate,
        min_capital_floor: Decimal::from(50),
        include_hedge_pnl: true,
        risk_free_rate: 0.05,
    }
}

fn book(equity: i64, ids: &[&str]) -> Portfolio {
    Portfolio::new(Decimal::from(equity), ids, config()).unwrap()
}

fn at(day: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2025, 8, day, 19, 55, 0).unwrap()
}

fn date(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, 8, day).unwrap()
}

fn batches<'a>(
    entries: &[(&str, &'a TradeUnitSnapshot)],
) -> BTreeMap<String, Vec<&'a TradeUnitSnapshot>> {
    let mut out: BTreeMap<String, Vec<_>> = BTreeMap::new();
    for &(id, s) in entries {
        out.entry(id.to_string()).or_default().push(s);
    }
    out
}

/// Size then open every entry, the way `step_day` does.
fn enter(
    pf: &mut Portfolio,
    day: u32,
    entries: &[(&str, &TradeUnitSnapshot)],
) -> Result<(), PortfolioError> {
    let p = policy();
    let budget = EntryBudgetPolicy::SingleStrategy { policy: &p };
    for planned in pf.size_entries(at(day), &batches(entries), &budget)? {
        pf.open_or_settle_position(at(day), planned, &TradeCostOverride::NONE)?;
    }
    Ok(())
}

#[test]
fn exits_free_buying_power_and_equity_for_same_instant_entries() {
    let first = snap("a", 4, 5, Decimal::from(1000), Decimal::from(1000));
    let second = snap("b", 5, 6, Decimal::from(1), Decimal::from(1000));
    let mut pf = book(2000, &["s"]);
    enter(&mut pf, 4, &[("s", &first)]).unwrap();
    pf.settle_exits(at(5), &["a".to_string()]).unwrap();
    enter(&mut pf, 5, &[("s", &second)]).unwrap();
    let out = pf.into_output();
    assert_eq!(out.decisions[1].final_contracts, 1);
    assert_eq!(out.decisions[1].equity_at_entry, Decimal::new(299_740, 2));
}

#[test]
fn same_instant_strategies_size_before_any_zero_duration_pnl() {
    let flash = snap("a", 4, 4, Decimal::from(50_000), Decimal::from(1000));
    let other = snap("b", 4, 6, Decimal::from(1), Decimal::from(1000));
    let weights = |ids: [&str; 2]| RebalanceWeightRecord {
        rebalance_date: date(4),
        window_end_exclusive: None,
        n_observations: 0,
        weights: ids
            .iter()
            .map(|id| StrategyWeight {
                strategy_id: id.to_string(),
                weight: 0.5,
                allocated_equity: Decimal::ZERO,
                standalone_ann_vol: None,
                risk_contribution_pct: None,
            })
            .collect(),
        portfolio_ann_vol: None,
        diversification_ratio: None,
        cash_weight: 0.0,
    };
    for (flash_id, other_id) in [("x", "y"), ("y", "x")] {
        let record = weights([flash_id, other_id]);
        let budget = EntryBudgetPolicy::WeightedAllocation {
            active_rebalance: Some(&record),
            target_ann_vol: 0.15,
            max_bpr_utilization: 0.80,
            max_single_trade_bpr_pct: 0.20,
            stress_to_sigma_divisor: 2.5,
            assumed_pairwise_corr: 0.35,
            max_contracts_per_trade: None,
        };
        let stress = PortfolioConfig {
            unit_risk_measure: UnitRiskMeasure::BsStressLoss,
            ..config()
        };
        let mut pf = Portfolio::new(Decimal::from(100_000), &["x", "y"], stress).unwrap();
        let planned = pf
            .size_entries(
                at(4),
                &batches(&[(flash_id, &flash), (other_id, &other)]),
                &budget,
            )
            .unwrap();
        for p in &planned {
            assert_eq!(p.sized.decision.equity_at_entry, Decimal::from(50_000));
        }
        for p in planned {
            pf.open_or_settle_position(at(4), p, &TradeCostOverride::NONE)
                .unwrap();
        }
        assert!(pf.equity() > Decimal::from(100_000));
    }
}

#[test]
fn marks_are_booked_daily_and_exit_settles_only_the_residual() {
    let mut t = snap("a", 4, 6, Decimal::from(100), Decimal::from(1000));
    t.daily_marks = Some(vec![mark(4, -30, None), mark(5, 10, None)]);
    let mut pf = book(10_000, &["s"]);
    enter(&mut pf, 4, &[("s", &t)]).unwrap();
    pf.book_daily_marks(date(4));
    pf.record_eod(date(4), false).unwrap();
    pf.book_daily_marks(date(5));
    pf.record_eod(date(5), false).unwrap();
    assert_eq!(pf.equity(), Decimal::from(9980));
    pf.settle_exits(at(6), &["a".to_string()]).unwrap();
    pf.record_eod(date(6), false).unwrap();
    let out = pf.into_output();
    assert_eq!(out.final_equity, Decimal::new(1_009_740, 2));
    assert_eq!(out.strategy_stats["s"].realized_pnl, Decimal::new(9740, 2));
    assert_eq!(out.equity_curve[0].bpr_used, Decimal::from(1000));
    assert!(out.equity_curve[0].drawdown_pct > 0.0);
    assert_eq!(out.equity_curve[2].open_positions, 0);
}

#[test]
fn skipped_trades_still_enter_causal_history_on_exit() {
    let t = snap("a", 4, 5, Decimal::from(100), Decimal::from(1000));
    let mut pf = book(100, &["s"]);
    enter(&mut pf, 4, &[("s", &t)]).unwrap();
    assert!(pf.open_positions.is_empty() && pf.pending_history.contains_key("a"));
    pf.settle_exits(at(5), &["a".to_string()]).unwrap();
    assert_eq!(pf.closed_by_strategy["s"].len(), 1);
    assert_eq!(pf.equity(), Decimal::from(100));

    let mut no_premium = t.clone();
    no_premium.gross_leg_premium_entry = None;
    let spec = CostStressSpec::new("s".to_string(), Decimal::ONE, 0.05).unwrap();
    let p = policy();
    let mut pf = book(100, &["s"]);
    let planned = pf
        .size_entries(
            at(4),
            &batches(&[("s", &no_premium)]),
            &EntryBudgetPolicy::SingleStrategy { policy: &p },
        )
        .unwrap();
    let stressed = TradeCostOverride {
        cost_stress: Some(&spec),
        ..TradeCostOverride::NONE
    };
    for entry in planned {
        assert!(matches!(
            pf.open_or_settle_position(at(4), entry, &stressed),
            Err(PortfolioError::CostModel(_))
        ));
    }
}

#[test]
fn invalid_portfolios_and_out_of_order_events_fail() {
    let cfg = config;
    let one = Decimal::ONE;
    assert!(Portfolio::new(Decimal::ZERO, &["s"], cfg()).is_err());
    assert!(Portfolio::new(one, &[], cfg()).is_err());
    assert!(Portfolio::new(one, &["s", "s"], cfg()).is_err());
    let bad = PortfolioConfig {
        min_capital_floor: Decimal::ZERO,
        ..cfg()
    };
    assert!(Portfolio::new(one, &["s"], bad).is_err());

    let size = |budget: &EntryBudgetPolicy<'_>, measure| {
        let config = PortfolioConfig {
            unit_risk_measure: measure,
            ..cfg()
        };
        Portfolio::new(one, &["s"], config)
            .unwrap()
            .size_entries(at(4), &BTreeMap::new(), budget)
    };
    let invalid = RiskTargetPolicy::BprCapped {
        max_bpr_utilization: f64::NAN,
        max_single_trade_bpr_pct: 0.50,
        max_contracts_per_trade: None,
    };
    assert!(size(
        &EntryBudgetPolicy::SingleStrategy { policy: &invalid },
        UnitRiskMeasure::BsStressLoss
    )
    .is_err());
    let weighted = |target_ann_vol| EntryBudgetPolicy::WeightedAllocation {
        active_rebalance: None,
        target_ann_vol,
        max_bpr_utilization: 0.80,
        max_single_trade_bpr_pct: 0.20,
        stress_to_sigma_divisor: 2.5,
        assumed_pairwise_corr: 0.35,
        max_contracts_per_trade: None,
    };
    assert!(size(&weighted(0.15), UnitRiskMeasure::BsStressLoss).is_ok());
    assert!(size(&weighted(f64::NAN), UnitRiskMeasure::BsStressLoss).is_err());
    assert!(size(&weighted(0.15), UnitRiskMeasure::MaxLossOrMargin).is_err());

    let spec = CostStressSpec {
        label: "bad".to_string(),
        commission_per_leg_side: Decimal::ZERO,
        half_spread_pct: f64::NAN,
    };
    let malformed = TradeCostOverride {
        cost_stress: Some(&spec),
        ..TradeCostOverride::NONE
    };
    let entry = snap("m", 4, 6, Decimal::ONE, Decimal::from(1000));
    let mut pf = book(10_000, &["s"]);
    let p = policy();
    let budget = EntryBudgetPolicy::SingleStrategy { policy: &p };
    for planned in pf
        .size_entries(at(4), &batches(&[("s", &entry)]), &budget)
        .unwrap()
    {
        assert!(matches!(
            pf.open_or_settle_position(at(4), planned, &malformed),
            Err(PortfolioError::InvalidConfig(_))
        ));
    }

    let t = snap("a", 4, 6, Decimal::ONE, Decimal::from(1000));
    let u = snap("b", 4, 6, Decimal::ONE, Decimal::from(1000));
    let mut pf = book(10_000, &["s", "t"]);
    assert!(enter(&mut pf, 4, &[("nope", &t)]).is_err());
    assert!(enter(&mut pf, 4, &[("s", &t), ("t", &u)]).is_err());
    enter(&mut pf, 4, &[("s", &t)]).unwrap();
    assert!(matches!(
        enter(&mut pf, 4, &[("s", &t)]),
        Err(PortfolioError::DuplicateTradeId { .. })
    ));
    assert!(pf.settle_exits(at(5), &["a".to_string()]).is_err()); // exits on day 6
    assert!(pf.settle_exits(at(3), &[]).is_err());
    assert!(enter(&mut pf, 3, &[("s", &u)]).is_err());
}
