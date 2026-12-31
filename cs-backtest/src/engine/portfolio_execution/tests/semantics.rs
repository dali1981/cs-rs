//! Causality, entry/exit failures and fail-closed inputs.

use super::super::*;
use super::*;

#[tokio::test]
async fn an_exit_frees_capital_for_an_entry_at_the_same_instant() {
    let same_time = TradingPeriodSpec::CrossEarnings {
        entry_days_before: 1,
        exit_days_after: 1,
        entry_time: three_pm(),
        exit_time: three_pm(),
    };
    let first = event("AAA", 11);
    let (_, first_exit) = times(&first, &same_time);
    let second = (12..=14)
        .map(|day| event("BBB", day))
        .find(|e| times(e, &same_time).0 == first_exit)
        .expect("an event entering as AAA exits");
    let case = use_case(
        vec![first, second],
        market(vec![], vec![]),
        false,
        same_time,
    );
    let out = case
        .execute_signal_portfolio(
            &signal("pre"),
            &vehicles(&["straddle-short"]),
            Decimal::from(4_000),
            &bpr_one_lot(),
        )
        .await
        .unwrap();
    assert_eq!(out.sized_trades.len(), 2, "{:?}", out.decisions);
}

#[tokio::test]
async fn a_skipped_trade_reads_nothing_at_its_exit() {
    let events = vec![event("AAA", 11)];
    let (_, exit) = times(&events[0], &spec());
    let market = market(vec![], vec![exit]);
    let case = use_case(events, market.clone(), false, spec());
    let stream = PortfolioStrategyStream::from_composed("s", case.strategy());
    let config = PortfolioExecutionConfig::from_risk_target(Decimal::from(100), &bpr_one_lot());
    let out = case.execute_portfolio(&[stream], &config).await.unwrap();
    assert_eq!(out.decisions.len(), 1);
    assert_eq!(out.decisions[0].final_contracts, 0);
    assert_eq!(market.watched_reads.load(Ordering::SeqCst), 0);
    assert_eq!(out.final_equity, Decimal::from(100));
    assert!(out.equity_curve.iter().all(|p| p.bpr_used.is_zero()));
}

#[tokio::test]
async fn entry_and_exit_failures_are_reported_differently() {
    let events = vec![
        event("EEE", 5),
        event("AAA", 11),
        event("CCC", 12),
        event("DDD", 18),
        event("FFF", 24),
    ];
    let (_, exit) = times(&events[1], &spec());
    let never = DateTime::<Utc>::MIN_UTC;
    let faults = vec![
        ("EEE", never, Fault::Missing),
        ("FFF", never, Fault::Missing),
        ("AAA", exit, Fault::Missing),
    ];
    let case = use_case(events, market(faults, vec![]), false, spec());
    let out = case
        .execute_signal_portfolio(
            &signal("pre"),
            &vehicles(&["straddle-short"]),
            Decimal::from(4_000),
            &bpr_one_lot(),
        )
        .await
        .unwrap();

    let dropped: Vec<&str> = out
        .dropped_events
        .iter()
        .map(|(_, e)| e.symbol.as_str())
        .collect();
    assert_eq!(dropped, ["EEE", "FFF"]);
    assert_eq!(
        out.total_opportunities,
        out.dropped_events.len() + out.decisions.len()
    );
    let sized = out.decisions.iter().filter(|d| d.final_contracts > 0);
    assert_eq!(
        sized.count(),
        out.sized_trades.len() + out.unresolved_exits.len()
    );

    let unresolved = &out.unresolved_exits[0];
    assert_eq!(unresolved.symbol, "AAA");
    assert_eq!(unresolved.scheduled_exit_time, exit);
    assert!(unresolved.decision.final_contracts > 0);
    assert!(unresolved.capital_committed > Decimal::ZERO);
    assert!(!unresolved.reason.is_empty() && !unresolved.phase.is_empty());
    assert!(out.sized_trades.iter().all(|t| t.symbol != "AAA"));
    assert_eq!(out.attributions[0].trades_unresolved_exit, 1);
    let summary = out.summary.as_ref().unwrap();
    assert_eq!(summary.trades_unresolved_exit, 1);
    assert_eq!(summary.trades_executed, out.sized_trades.len());

    // CCC enters while AAA still holds the capital; DDD enters after it is released.
    assert_eq!(out.decisions[1].final_contracts, 0);
    assert!(out.decisions[2].final_contracts > 0);
    // Dropped leading and trailing events add no flat days.
    let dates: Vec<NaiveDate> = out.equity_curve.iter().map(|p| p.date).collect();
    assert_eq!(
        dates.first(),
        Some(&out.decisions[0].entry_time.date_naive())
    );
    assert_eq!(
        dates.last(),
        Some(&out.sized_trades[0].exit_time.date_naive())
    );
    let held = &out.equity_curve[0];
    assert_eq!(held.bpr_used, unresolved.capital_committed);
    assert_eq!(held.equity, Decimal::from(4_000));
}

#[tokio::test]
async fn a_read_failure_aborts_and_bad_configs_read_nothing() {
    let events = vec![event("AAA", 11)];
    let failing = market(
        vec![("AAA", DateTime::<Utc>::MIN_UTC, Fault::Storage)],
        vec![],
    );
    let case = use_case(events.clone(), failing, false, spec());
    let result = case
        .execute_signal_portfolio(
            &signal("pre"),
            &vehicles(&["straddle-short"]),
            Decimal::from(4_000),
            &bpr_one_lot(),
        )
        .await;
    assert!(
        matches!(result, Err(BacktestError::DataRead(_))),
        "{result:?}"
    );

    let (_, exit) = times(&events[0], &spec());
    let failing = self::market(vec![("AAA", exit, Fault::Storage)], vec![]);
    let case = use_case(events.clone(), failing, false, spec());
    let result = case
        .execute_signal_portfolio(
            &signal("pre"),
            &vehicles(&["straddle-short"]),
            Decimal::from(4_000),
            &bpr_one_lot(),
        )
        .await;
    assert!(
        matches!(result, Err(BacktestError::DataRead(_))),
        "at exit: {result:?}"
    );

    let market = market(vec![], vec![]);
    let case = use_case(events, market.clone(), false, spec());
    let stream = |id: &str| {
        PortfolioStrategyStream::from_signal(id, signal("pre"), vehicles(&["straddle-short"]))
    };
    let good = PortfolioExecutionConfig::from_risk_target(Decimal::from(4_000), &bpr_one_lot());
    let broke = PortfolioExecutionConfig {
        initial_equity: Decimal::ZERO,
        ..good.clone()
    };
    let incompatible = PortfolioExecutionConfig {
        mode: PortfolioAllocationMode::SingleStrategy {
            policy: RiskTargetPolicy::TargetAnnualizedVol {
                target_ann_vol: 0.15,
                assumed_pairwise_corr: 0.35,
                max_bpr_utilization: 0.8,
                max_single_trade_bpr_pct: 0.2,
                stress_to_sigma_divisor: 2.5,
                max_contracts_per_trade: None,
            },
        },
        unit_risk_measure: UnitRiskMeasure::MaxLossOrMargin,
        ..good.clone()
    };
    let bad_cost = PortfolioExecutionConfig {
        cost_stress: Some(CostStressSpec {
            label: "bad".to_string(),
            commission_per_leg_side: Decimal::ZERO,
            half_spread_pct: f64::NAN,
        }),
        ..good.clone()
    };
    for (streams, config) in [
        (vec![stream("a")], &incompatible),
        (vec![stream("a")], &bad_cost),
        (vec![], &good),
        (vec![stream("a"), stream("b")], &good),
        (vec![stream("a"), stream("a")], &good),
        (vec![stream("a")], &broke),
    ] {
        let result = case.execute_portfolio(&streams, config).await;
        assert!(
            matches!(result, Err(BacktestError::Portfolio(_))),
            "{result:?}"
        );
    }
    assert_eq!(market.reads.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn bad_weights_vehicles_and_margin_rates_read_nothing() {
    let market = market(vec![], vec![]);
    let case = use_case(vec![event("AAA", 11)], market.clone(), false, spec());
    let good = PortfolioExecutionConfig::from_risk_target(Decimal::from(4_000), &bpr_one_lot());
    let stream = |ids: &[&str]| {
        vec![PortfolioStrategyStream::from_signal(
            "s",
            signal("pre"),
            vehicles(ids),
        )]
    };
    let one = |id: &str, weight: f64| StrategyWeight {
        strategy_id: id.to_string(),
        weight,
        allocated_equity: Decimal::ZERO,
        standalone_ann_vol: None,
        risk_contribution_pct: None,
    };
    let record = |day, weights| RebalanceWeightRecord {
        rebalance_date: ymd(2025, 2, day),
        window_end_exclusive: None,
        n_observations: 0,
        weights,
        portfolio_ann_vol: None,
        diversification_ratio: None,
        cash_weight: 0.0,
    };
    let weighted = |history| PortfolioExecutionConfig {
        mode: PortfolioAllocationMode::WeightedAllocation {
            rebalance_history: history,
            target_ann_vol: 0.5,
            max_bpr_utilization: 0.8,
            max_single_trade_bpr_pct: 0.4,
            stress_to_sigma_divisor: 2.5,
            assumed_pairwise_corr: 0.35,
            max_contracts_per_trade: None,
        },
        unit_risk_measure: UnitRiskMeasure::BsStressLoss,
        ..good.clone()
    };
    let margin = |hedge_margin_rate| PortfolioExecutionConfig {
        hedge_margin_rate,
        ..good.clone()
    };
    let cases = [
        (
            "duplicate id",
            stream(&["straddle-short"]),
            weighted(vec![record(3, vec![one("s", 0.5), one("s", 0.4)])]),
        ),
        (
            "unsorted",
            stream(&["straddle-short"]),
            weighted(vec![
                record(13, vec![one("s", 0.5)]),
                record(3, vec![one("s", 0.5)]),
            ]),
        ),
        (
            "unknown strategy",
            stream(&["straddle-short"]),
            weighted(vec![record(3, vec![one("x", 0.5)])]),
        ),
        (
            "negative weight",
            stream(&["straddle-short"]),
            weighted(vec![record(3, vec![one("s", -0.1)])]),
        ),
        (
            "NaN weight",
            stream(&["straddle-short"]),
            weighted(vec![record(3, vec![one("s", f64::NAN)])]),
        ),
        ("no vehicles", stream(&[]), good.clone()),
        ("negative margin", stream(&["straddle-short"]), margin(-0.1)),
        ("NaN margin", stream(&["straddle-short"]), margin(f64::NAN)),
    ];
    for (label, streams, config) in cases {
        let result = case.execute_portfolio(&streams, &config).await;
        assert!(
            matches!(result, Err(BacktestError::Portfolio(_))),
            "{label}: {result:?}"
        );
    }
    assert_eq!(market.reads.load(Ordering::SeqCst), 0);
}
