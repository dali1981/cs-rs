//! Engine-vs-replay parity.

use super::super::*;
use super::*;

const STREAMS: [(&str, &str, &str); 2] = [
    ("s", "straddle", "straddle-short"),
    ("i", "butterfly", "iron-butterfly-short"),
];

fn record(day: u32, first: f64) -> RebalanceWeightRecord {
    RebalanceWeightRecord {
        rebalance_date: ymd(2025, 2, day),
        window_end_exclusive: None,
        n_observations: 0,
        weights: [("s", first), ("i", 1.0 - first)]
            .iter()
            .map(|&(id, weight)| StrategyWeight {
                strategy_id: id.to_string(),
                weight,
                allocated_equity: Decimal::ZERO,
                standalone_ann_vol: None,
                risk_contribution_pct: None,
            })
            .collect(),
        portfolio_ann_vol: None,
        diversification_ratio: None,
        cash_weight: 0.0,
    }
}

fn weighted(history: Vec<RebalanceWeightRecord>) -> PortfolioExecutionConfig {
    PortfolioExecutionConfig {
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
        ..PortfolioExecutionConfig::from_risk_target(
            Decimal::from(100_000),
            &RiskTargetConfig::default(),
        )
    }
}

fn streams(ids: &[(&str, &str, &str)]) -> Vec<PortfolioStrategyStream> {
    ids.iter()
        .map(|&(id, name, vehicle)| {
            PortfolioStrategyStream::from_signal(id, signal(name), vehicles(&[vehicle]))
        })
        .collect()
}

/// The same book through `Portfolio` itself, from cached matrix snapshots.
async fn replay_weighted(
    case: &BacktestUseCase,
    ids: &[(&str, &str, &str)],
    config: &PortfolioExecutionConfig,
    mut history: Vec<RebalanceWeightRecord>,
) -> (PortfolioRunOutput, Vec<RebalanceWeightRecord>) {
    let mut by_stream = Vec::new();
    for &(id, name, vehicle) in ids {
        let snaps = snapshots(
            case,
            &signal(name),
            &vehicles(&[vehicle]),
            &RiskTargetConfig::default(),
        )
        .await;
        by_stream.push((id, snaps));
    }
    let mut pf = Portfolio::new(
        config.initial_equity,
        &["s", "i"],
        config.portfolio_config(),
    )
    .unwrap();
    let schedule =
        SnapshotSchedule::from_strategy_streams(by_stream.iter().map(|(id, s)| (*id, &s[..])));
    let cost = TradeCostOverride {
        cost_stress: config.cost_stress.as_ref(),
        ..TradeCostOverride::NONE
    };
    let mut stamped = vec![false; history.len()];
    for &date in schedule.dates() {
        let active = active_rebalance_index(&history, date);
        if let Some(idx) = active.filter(|&i| !stamped[i]) {
            stamp_rebalance_equity(&mut history[idx], pf.equity()).unwrap();
            stamped[idx] = true;
        }
        let budget = EntryBudgetPolicy::WeightedAllocation {
            active_rebalance: active.map(|i| &history[i]),
            target_ann_vol: 0.5,
            max_bpr_utilization: 0.8,
            max_single_trade_bpr_pct: 0.4,
            stress_to_sigma_divisor: 2.5,
            assumed_pairwise_corr: 0.35,
            max_contracts_per_trade: None,
        };
        pf.step_day(&schedule, date, &budget, &cost).unwrap();
    }
    (pf.into_output(), history)
}

#[tokio::test]
async fn single_strategy_engine_matches_replay() {
    let policies = [
        RiskTargetPolicy::BprCapped {
            max_bpr_utilization: 0.8,
            max_single_trade_bpr_pct: 0.3,
            max_contracts_per_trade: None,
        },
        RiskTargetPolicy::FixedFractionalRisk {
            risk_pct_per_trade: 0.05,
            max_open_risk_pct: 0.15,
            max_bpr_utilization: 0.6,
            max_single_trade_bpr_pct: 0.25,
            max_contracts_per_trade: None,
        },
        RiskTargetPolicy::TargetAnnualizedVol {
            target_ann_vol: 0.3,
            assumed_pairwise_corr: 0.35,
            max_bpr_utilization: 0.8,
            max_single_trade_bpr_pct: 0.25,
            stress_to_sigma_divisor: 2.5,
            max_contracts_per_trade: None,
        },
    ];
    let measures = [
        UnitRiskMeasure::BsStressLoss,
        UnitRiskMeasure::CausalRollingVol {
            window_trades: None,
            min_closed_trades: 2,
        },
    ];
    let signal = signal("pre");
    let vehicles = vehicles(&["straddle-short", "iron-butterfly-short"]);
    let mut executed = 0;
    let mut skipped = 0;
    for marks in [false, true] {
        let case = use_case(book(), market(vec![], vec![]), marks, spec());
        for policy in &policies {
            for measure in measures {
                for equity in [3_000, 100_000] {
                    let config = RiskTargetConfig {
                        policy: policy.clone(),
                        unit_risk_measure: measure,
                        ..RiskTargetConfig::default()
                    };
                    let equity = Decimal::from(equity);
                    let replay = RiskTargetSimulator::default()
                        .simulate(
                            &snapshots(&case, &signal, &vehicles, &config).await,
                            equity,
                            &config,
                        )
                        .unwrap();
                    let engine = case
                        .execute_signal_portfolio(&signal, &vehicles, equity, &config)
                        .await
                        .unwrap();
                    assert_eq!(engine.decisions, replay.decisions);
                    assert_eq!(engine.sized_trades, replay.sized_trades);
                    assert_eq!(engine.equity_curve, replay.equity_curve);
                    assert_eq!(engine.final_equity, replay.summary.final_equity);
                    assert_eq!(engine.summary.as_ref(), Some(&replay.summary));
                    assert_eq!(engine.series_mode, replay.series_mode);
                    assert!(!engine.has_unresolved_exits());
                    assert_eq!(engine.executed_results.len(), engine.sized_trades.len());
                    executed += engine.sized_trades.len();
                    skipped += engine.decisions.len() - engine.sized_trades.len();
                }
            }
        }
    }
    assert!(executed > 0 && skipped > 0, "{executed} {skipped}");
}

#[tokio::test]
async fn weighted_engine_matches_replay_across_a_rebalance() {
    let history = vec![record(3, 0.5), record(13, 0.7)];
    let config = weighted(history.clone());
    let case = use_case(book(), market(vec![], vec![]), true, spec());

    let (replay, replayed) = replay_weighted(&case, &STREAMS, &config, history).await;

    let engine = case
        .execute_portfolio(&streams(&STREAMS), &config)
        .await
        .unwrap();
    assert!(!engine.sized_trades.is_empty());
    assert_eq!(engine.decisions, replay.decisions);
    assert_eq!(engine.sized_trades, replay.sized_trades);
    assert_eq!(engine.equity_curve, replay.equity_curve);
    assert_eq!(engine.final_equity, replay.final_equity);
    assert_eq!(engine.rebalance_history, replayed);
    assert!(engine.summary.is_none());
}

/// Enters and exits on the earnings day: a BMO event is zero-duration, an AMC one holds a day.
fn same_day_spec() -> TradingPeriodSpec {
    TradingPeriodSpec::CrossEarnings {
        entry_days_before: 0,
        exit_days_after: 1,
        entry_time: three_pm(),
        exit_time: three_pm(),
    }
}

fn bmo(symbol: &str, day: u32) -> EarningsEvent {
    EarningsEvent::new(
        symbol.into(),
        ymd(2025, 2, day),
        EarningsTime::BeforeMarketOpen,
    )
}

/// A costed zero-duration trade, so its net P&L is not zero.
fn costs() -> Option<CostStressSpec> {
    Some(CostStressSpec::new("costs".to_string(), Decimal::ONE, 0.01).unwrap())
}

#[tokio::test]
async fn zero_duration_trades_match_replay() {
    let books = [
        vec![bmo("AAA", 11)],
        vec![bmo("AAA", 11), event("BBB", 11), event("CCC", 12)],
    ];
    let signal = signal("pre");
    let vehicles = vehicles(&["straddle-short"]);
    let config = RiskTargetConfig {
        cost_stress: costs(),
        ..bpr_one_lot()
    };
    let equity = Decimal::from(100_000);
    for events in books {
        let case = use_case(events, market(vec![], vec![]), true, same_day_spec());
        let snaps = snapshots(&case, &signal, &vehicles, &config).await;
        assert!(snaps.iter().any(|s| s.entry_time == s.exit_time));
        let replay = RiskTargetSimulator::default()
            .simulate(&snaps, equity, &config)
            .unwrap();
        let engine = case
            .execute_signal_portfolio(&signal, &vehicles, equity, &config)
            .await
            .unwrap();
        assert!(engine
            .sized_trades
            .iter()
            .any(|t| t.entry_time == t.exit_time && !t.scaled_net_pnl.is_zero()));
        assert_eq!(engine.decisions, replay.decisions);
        assert_eq!(engine.sized_trades, replay.sized_trades);
        assert_eq!(engine.equity_curve, replay.equity_curve);
        assert_eq!(engine.final_equity, replay.summary.final_equity);
        assert_eq!(engine.summary.as_ref(), Some(&replay.summary));
    }
}

#[tokio::test]
async fn zero_duration_trades_do_not_depend_on_stream_order() {
    let events = vec![bmo("AAA", 11), event("BBB", 11)];
    let history = vec![record(3, 0.5)];
    let config = PortfolioExecutionConfig {
        cost_stress: costs(),
        ..weighted(history.clone())
    };
    let case = use_case(events, market(vec![], vec![]), true, same_day_spec());
    let (replay, _) = replay_weighted(&case, &STREAMS, &config, history).await;

    let reversed = [STREAMS[1], STREAMS[0]];
    for order in [STREAMS, reversed] {
        let engine = case
            .execute_portfolio(&streams(&order), &config)
            .await
            .unwrap();
        assert!(engine
            .sized_trades
            .iter()
            .any(|t| t.entry_time == t.exit_time && !t.scaled_net_pnl.is_zero()));
        // Every entry at the shared instant is sized on the pre-entry equity.
        assert!(engine
            .decisions
            .iter()
            .all(|d| d.equity_at_entry == config.initial_equity * Decimal::new(5, 1)));
        assert_eq!(engine.decisions, replay.decisions);
        assert_eq!(engine.sized_trades, replay.sized_trades);
        assert_eq!(engine.equity_curve, replay.equity_curve);
        assert_eq!(engine.final_equity, replay.final_equity);
    }
}
