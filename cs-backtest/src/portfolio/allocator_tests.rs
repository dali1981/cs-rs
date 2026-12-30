use super::*;
use chrono::Datelike;
use chrono::{TimeZone, Utc};
use cs_domain::portfolio::SkipReason;
use cs_domain::portfolio::{StrategySpec, TradeUnitSnapshot};
use cs_domain::{StructureKind, TradeDirection};

fn make_snap(
    id: &str,
    vehicle: &str,
    symbol: &str,
    entry_date: NaiveDate,
    exit_date: NaiveDate,
    gross_pnl: Decimal,
    cap_req: Decimal,
    stress: f64,
) -> TradeUnitSnapshot {
    let entry = Utc
        .with_ymd_and_hms(
            entry_date.year(),
            entry_date.month(),
            entry_date.day(),
            15,
            0,
            0,
        )
        .unwrap();
    let exit = Utc
        .with_ymd_and_hms(
            exit_date.year(),
            exit_date.month(),
            exit_date.day(),
            19,
            55,
            0,
        )
        .unwrap();
    let costs = Decimal::new(260, 2);
    TradeUnitSnapshot {
        trade_id: id.to_string(),
        signal_name: "pre_earn".to_string(),
        vehicle_id: vehicle.to_string(),
        symbol: symbol.to_string(),
        structure_kind: StructureKind::Straddle,
        direction: TradeDirection::Short,
        entry_time: entry,
        exit_time: exit,
        entry_date,
        exit_date,
        hold_trading_days: TradingCalendar::trading_days_count(entry_date, exit_date).max(1) as u32,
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

fn build_two_quarter_strategies() -> Vec<StrategyInput> {
    let mut s1 = Vec::new();
    let mut s2 = Vec::new();
    let q1_days: Vec<NaiveDate> = TradingCalendar::trading_days_between(
        NaiveDate::from_ymd_opt(2025, 1, 6).unwrap(),
        NaiveDate::from_ymd_opt(2025, 3, 25).unwrap(),
    )
    .collect();
    let q2_days: Vec<NaiveDate> = TradingCalendar::trading_days_between(
        NaiveDate::from_ymd_opt(2025, 4, 2).unwrap(),
        NaiveDate::from_ymd_opt(2025, 6, 20).unwrap(),
    )
    .collect();
    let all: Vec<NaiveDate> = q1_days.into_iter().chain(q2_days).collect();
    for (i, pair) in all.chunks(3).enumerate() {
        if pair.len() < 2 {
            continue;
        }
        let d0 = pair[0];
        let d1 = pair[pair.len() - 1];
        let pnl1 = if i % 3 == 0 {
            Decimal::from(-120)
        } else {
            Decimal::from(210 + (i as i64 % 5) * 15)
        };
        let pnl2 = if i % 4 == 0 {
            Decimal::from(-90)
        } else {
            Decimal::from(160 + ((i * 2) as i64 % 5) * 20)
        };
        s1.push(make_snap(
            &format!("s1_{i}"),
            "straddle-short",
            "AAPL",
            d0,
            d1,
            pnl1,
            Decimal::from(2000),
            1100.0,
        ));
        s2.push(make_snap(
            &format!("s2_{i}"),
            "iron-butterfly-short",
            "MSFT",
            d0,
            d1,
            pnl2,
            Decimal::from(1500),
            900.0,
        ));
    }
    vec![
        StrategyInput {
            spec: StrategySpec::new("strategy_a", "pre_earn", "straddle-short").unwrap(),
            snapshots: s1,
        },
        StrategyInput {
            spec: StrategySpec::new("strategy_b", "pre_earn", "iron-butterfly-short").unwrap(),
            snapshots: s2,
        },
    ]
}

#[test]
fn walk_forward_active_screening_zero_look_ahead_and_dsr_populated() {
    let base_strategies = build_two_quarter_strategies();
    let mut perturbed = base_strategies.clone();
    let q2_start = NaiveDate::from_ymd_opt(2025, 4, 1).unwrap();
    // Destroy strategy_a's Q2 returns so full-sample net mean turns deeply negative.
    // Under causal walk-forward screening, Q2 weights estimated strictly on Q1 MUST stay bit-identical!
    for snap in &mut perturbed[0].snapshots {
        if snap.exit_date >= q2_start {
            snap.gross_pnl = Decimal::from(-9999);
            snap.net_pnl = Decimal::from(-9999) - snap.trading_costs;
        }
    }

    let cfg = PortfolioAllocatorConfig {
        policy: AllocationPolicy::EqualRiskContribution,
        rebalance_cadence: RebalanceCadence::Quarterly,
        screening: StrategyScreeningConfig {
            min_clean_trades: 5,
            min_active_dates: 5,
            require_positive_net_mean: true,
            diagnostic_pass_all: false,
            ..Default::default()
        },
        ..Default::default()
    };

    let r_base = PortfolioAllocator
        .allocate(&base_strategies, Decimal::from(500_000), &cfg)
        .unwrap();
    let r_pert = PortfolioAllocator
        .allocate(&perturbed, Decimal::from(500_000), &cfg)
        .unwrap();

    assert!(!r_base.report.is_in_sample_only);
    assert!(!r_pert.report.is_in_sample_only);
    let q2_base = &r_base.rebalance_history[1];
    let q2_pert = &r_pert.rebalance_history[1];
    assert_eq!(q2_base.rebalance_date, q2_pert.rebalance_date);
    assert_eq!(q2_base.weights, q2_pert.weights);
    assert_eq!(q2_base.portfolio_ann_vol, q2_pert.portfolio_ann_vol);
    assert_eq!(q2_base.diversification_ratio, q2_pert.diversification_ratio);
    assert!(q2_base.weights.iter().all(|w| w.weight > 0.0));

    // Cross-trial DSR must be populated and strictly deflated below PSR across the 2 strategies (M3).
    // (strategy_a has a tied 2-point left tail whose Fisher G2+3 violates Pearson's bound, so PSR/DSR
    // is rightly None for it while still exercising tied-tail CVaR handling end-to-end.)
    let sb = r_base
        .report
        .screening_outcomes
        .iter()
        .find(|o| o.strategy.strategy_id == "strategy_b")
        .unwrap();
    assert!(
        sb.psr_vs_zero.is_some() && sb.dsr.is_some(),
        "expected PSR and DSR on strategy_b, got {sb:?}"
    );
    assert!(
        sb.dsr.unwrap() < sb.psr_vs_zero.unwrap(),
        "expected DSR ({:?}) < PSR ({:?})",
        sb.dsr,
        sb.psr_vs_zero
    );

    // Q1 warm-up window skips cleanly as ZeroAllocationWeight (NOT InsufficientBpr, M2).
    assert_eq!(r_base.rebalance_history[0].cash_weight, 1.0);
    assert!(r_base
        .decisions
        .iter()
        .any(|d| d.skip_reason == Some(SkipReason::ZeroAllocationWeight)));
}

#[test]
fn max_loss_or_margin_rejected_and_flat_strategy_excluded_cleanly() {
    let bad_cfg = PortfolioAllocatorConfig {
        unit_risk_measure: UnitRiskMeasure::MaxLossOrMargin,
        ..Default::default()
    };
    assert!(matches!(
        bad_cfg.validate(),
        Err(PortfolioError::InvalidConfig(_))
    ));

    // Flat / zero-variance strategy alongside active strategies (C5).
    let mut strategies = build_two_quarter_strategies();
    let flat_snaps: Vec<TradeUnitSnapshot> = strategies[0]
        .snapshots
        .iter()
        .map(|s| {
            let mut f = s.clone();
            f.trade_id = format!("flat_{}", s.trade_id);
            f.vehicle_id = "flat-veh".to_string();
            f.gross_pnl = Decimal::from(100) + f.trading_costs;
            f.net_pnl = Decimal::from(100);
            f
        })
        .collect();
    let flat_snaps_varied: Vec<TradeUnitSnapshot> = flat_snaps
        .into_iter()
        .map(|mut f| {
            // Zero-return strategy (net_pnl = 0 on every trade -> exactly zero variance!).
            f.gross_pnl = f.trading_costs;
            f.net_pnl = Decimal::ZERO;
            f
        })
        .collect();
    strategies.push(StrategyInput {
        spec: StrategySpec::new("strategy_flat", "pre_earn", "flat-veh").unwrap(),
        snapshots: flat_snaps_varied,
    });

    let cfg = PortfolioAllocatorConfig {
        policy: AllocationPolicy::EqualRiskContribution,
        rebalance_cadence: RebalanceCadence::StaticDiagnostic,
        screening: StrategyScreeningConfig {
            min_clean_trades: 5,
            min_active_dates: 5,
            require_positive_net_mean: false,
            diagnostic_pass_all: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let res = PortfolioAllocator
        .allocate(&strategies, Decimal::from(250_000), &cfg)
        .unwrap();
    let flat_w = res
        .report
        .weights
        .iter()
        .find(|w| w.strategy_id == "strategy_flat")
        .unwrap();
    assert_eq!(flat_w.weight, 0.0);
    assert!(res
        .report
        .warnings
        .iter()
        .any(|w| w.contains("strategy_flat") && w.contains("zero variance")));
    assert!(res.report.dependence_matrix.is_some());
}

#[test]
fn heterogeneous_vol_erc_overlay_and_mv_and_cvar_end_to_end() {
    let mut strategies = build_two_quarter_strategies();
    // Make strategy_a ~3x higher volatility than strategy_b.
    for snap in &mut strategies[0].snapshots {
        snap.gross_pnl *= Decimal::from(3);
        snap.net_pnl = snap.gross_pnl - snap.trading_costs;
    }
    for policy in [
        AllocationPolicy::EqualRiskContribution,
        AllocationPolicy::ShrinkageMeanVariance { risk_aversion: 3.0 },
        AllocationPolicy::CvarConstrained {
            alpha: 0.90,
            max_cvar: 0.10,
        },
    ] {
        let cfg = PortfolioAllocatorConfig {
            policy: policy.clone(),
            rebalance_cadence: RebalanceCadence::StaticDiagnostic,
            target_ann_vol: 0.15,
            screening: StrategyScreeningConfig {
                min_clean_trades: 5,
                min_active_dates: 5,
                require_positive_net_mean: false,
                diagnostic_pass_all: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let res = PortfolioAllocator
            .allocate(&strategies, Decimal::from(500_000), &cfg)
            .unwrap();
        let sum_w: f64 = res.report.weights.iter().map(|w| w.weight).sum();
        assert!(sum_w <= 1.0 + 1e-9, "policy={policy:?} sum_w={sum_w}");
        if matches!(policy, AllocationPolicy::EqualRiskContribution) {
            let rcs: Vec<f64> = res
                .report
                .weights
                .iter()
                .filter_map(|w| w.risk_contribution_pct)
                .collect();
            assert_eq!(rcs.len(), 2);
            assert!((rcs[0] - 50.0).abs() < 1e-6);
            assert!((rcs[1] - 50.0).abs() < 1e-6);
            // High-vol strategy_a must get smaller weight than low-vol strategy_b.
            let wa = res
                .report
                .weights
                .iter()
                .find(|w| w.strategy_id == "strategy_a")
                .unwrap()
                .weight;
            let wb = res
                .report
                .weights
                .iter()
                .find(|w| w.strategy_id == "strategy_b")
                .unwrap()
                .weight;
            assert!(wb > wa, "expected wb ({wb}) > wa ({wa})");
            assert!(res.rebalance_history[0].portfolio_ann_vol.is_some());
        }
        // Conservation: sum of realized P&L across strategies == final - initial.
        let sum_pnl: Decimal = res.report.attributions.iter().map(|a| a.realized_pnl).sum();
        assert_eq!(sum_pnl, res.report.final_equity - res.report.initial_equity);
    }
}

#[test]
fn multi_strategy_zero_duration_simultaneous_entry_symmetry() {
    let day1 = NaiveDate::from_ymd_opt(2025, 2, 3).unwrap();
    let day2 = NaiveDate::from_ymd_opt(2025, 2, 5).unwrap();
    let ts_same = Utc.with_ymd_and_hms(2025, 2, 6, 15, 0, 0).unwrap();

    let make_pair = |id_prefix: &str, veh: &str| {
        let mut z = make_snap(
            &format!("{id_prefix}_z"),
            veh,
            "AAPL",
            ts_same.date_naive(),
            ts_same.date_naive(),
            Decimal::from(5000),
            Decimal::from(1000),
            500.0,
        );
        z.entry_time = ts_same;
        z.exit_time = ts_same;
        vec![
            make_snap(
                &format!("{id_prefix}_1"),
                veh,
                "AAPL",
                day1,
                day1,
                Decimal::from(100),
                Decimal::from(1000),
                500.0,
            ),
            make_snap(
                &format!("{id_prefix}_2"),
                veh,
                "MSFT",
                day2,
                day2,
                Decimal::from(300),
                Decimal::from(1000),
                500.0,
            ),
            z,
        ]
    };

    let s1 = vec![
        StrategyInput {
            spec: StrategySpec::new("a", "pre_earn", "straddle-short").unwrap(),
            snapshots: make_pair("a", "straddle-short"),
        },
        StrategyInput {
            spec: StrategySpec::new("b", "pre_earn", "iron-butterfly-short").unwrap(),
            snapshots: make_pair("b", "iron-butterfly-short"),
        },
    ];
    let mut s2 = s1.clone();
    s2.reverse();
    for sl in &mut s2 {
        sl.snapshots.reverse();
    }
    let cfg = PortfolioAllocatorConfig {
        policy: AllocationPolicy::EqualWeight,
        rebalance_cadence: RebalanceCadence::StaticDiagnostic,
        screening: StrategyScreeningConfig {
            min_clean_trades: 1,
            min_active_dates: 1,
            require_positive_net_mean: false,
            diagnostic_pass_all: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let r1 = PortfolioAllocator
        .allocate(&s1, Decimal::from(50_000), &cfg)
        .unwrap();
    let r2 = PortfolioAllocator
        .allocate(&s2, Decimal::from(50_000), &cfg)
        .unwrap();
    assert_eq!(r1.decisions, r2.decisions);
    assert_eq!(r1.report.final_equity, r2.report.final_equity);
    // Zero-duration trades sharing timestamp see identical equity at entry.
    let z_a = r1.decisions.iter().find(|d| d.trade_id == "a_z").unwrap();
    let z_b = r1.decisions.iter().find(|d| d.trade_id == "b_z").unwrap();
    assert_eq!(z_a.equity_at_entry, z_b.equity_at_entry);
}

#[test]
fn single_quarter_sets_is_in_sample_only_and_emits_warning() {
    let mut strategies = build_two_quarter_strategies();
    let cutoff = NaiveDate::from_ymd_opt(2025, 3, 31).unwrap();
    for strategy in &mut strategies {
        strategy.snapshots.retain(|s| s.exit_date <= cutoff);
    }
    let cfg = PortfolioAllocatorConfig {
        policy: AllocationPolicy::InverseVolatility,
        rebalance_cadence: RebalanceCadence::Quarterly,
        screening: StrategyScreeningConfig {
            min_clean_trades: 5,
            min_active_dates: 5,
            require_positive_net_mean: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let res = PortfolioAllocator
        .allocate(&strategies, Decimal::from(250_000), &cfg)
        .unwrap();
    assert!(res.report.is_in_sample_only);
    assert!(res
        .report
        .warnings
        .iter()
        .any(|w| w.contains("IN-SAMPLE ONLY")));
}

#[test]
fn cost_stress_spec_applies_consistently_to_screening_and_ledger() {
    let strategies = build_two_quarter_strategies();
    let high_cost = CostStressSpec::new("harsh", Decimal::from(80), 0.15).unwrap();
    let cfg = PortfolioAllocatorConfig {
        policy: AllocationPolicy::EqualWeight,
        rebalance_cadence: RebalanceCadence::StaticDiagnostic,
        cost_stress_spec: Some(high_cost),
        screening: StrategyScreeningConfig {
            min_clean_trades: 5,
            min_active_dates: 5,
            require_positive_net_mean: true,
            diagnostic_pass_all: false,
            ..Default::default()
        },
        ..Default::default()
    };
    let res = PortfolioAllocator
        .allocate(&strategies, Decimal::from(200_000), &cfg)
        .unwrap();
    // Harsh cost stress turns every strategy's mean return negative -> both fail screening!
    assert!(res
        .report
        .screening_outcomes
        .iter()
        .all(|o| !o.qualified && o.net_mean_return.is_some_and(|m| m < 0.0)));
    assert_eq!(res.report.final_equity, Decimal::from(200_000));
}

#[test]
fn bad_strategy_inputs_are_typed() {
    let cfg = PortfolioAllocatorConfig::default();
    let equity = Decimal::from(100_000);
    assert!(matches!(
        PortfolioAllocator.allocate(&[], equity, &cfg),
        Err(PortfolioError::InvalidInput(_))
    ));
    let strategy = StrategyInput {
        spec: StrategySpec::new("a", "sig", "veh").unwrap(),
        snapshots: Vec::new(),
    };
    assert!(matches!(
        PortfolioAllocator.allocate(&[strategy.clone(), strategy], equity, &cfg),
        Err(PortfolioError::DuplicateStrategyId { .. })
    ));
}

#[test]
fn allocate_returns_numeric_overflow_when_avail_bpr_exceeds_decimal_max() {
    let day = |d| NaiveDate::from_ymd_opt(2025, 1, d).unwrap();
    let snap = |id, entry, exit, pnl: i64| {
        make_snap(
            id,
            "straddle-short",
            "AAPL",
            day(entry),
            day(exit),
            Decimal::from(pnl),
            Decimal::from(2500),
            1500.0,
        )
    };
    let strategy = StrategyInput {
        spec: StrategySpec::new("a", "pre_earn", "straddle-short").unwrap(),
        snapshots: vec![snap("t1", 6, 8, 200), snap("t2", 9, 13, -100)],
    };
    let cfg = PortfolioAllocatorConfig {
        policy: AllocationPolicy::EqualWeight,
        rebalance_cadence: RebalanceCadence::StaticDiagnostic,
        max_bpr_utilization: 1.0,
        max_single_trade_bpr_pct: 1.0,
        screening: StrategyScreeningConfig {
            min_clean_trades: 1,
            min_active_dates: 2,
            require_positive_net_mean: false,
            diagnostic_pass_all: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let res = PortfolioAllocator.allocate(&[strategy], Decimal::MAX, &cfg);
    assert!(
        matches!(
            res,
            Err(PortfolioError::NumericOverflow {
                context: "strategy_avail_bpr"
            })
        ),
        "{res:?}"
    );
}
