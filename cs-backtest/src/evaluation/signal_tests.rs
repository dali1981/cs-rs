use super::*;
use chrono::TimeZone;
use cs_domain::portfolio::CalendarSeriesMode;
use cs_domain::portfolio::CostStressSpec;
use cs_domain::position::DailyMarkSnapshot;
use cs_domain::{StructureKind, TradeDirection};

pub(crate) fn make_snap(
    id: &str,
    symbol: &str,
    entry_day: u32,
    exit_day: u32,
    gross_pnl: Decimal,
    cap_req: Decimal,
    is_pure_print: bool,
    with_marks: bool,
) -> TradeUnitSnapshot {
    let entry = chrono::Utc
        .with_ymd_and_hms(2025, 8, entry_day, 19, 55, 0)
        .unwrap();
    let exit = chrono::Utc
        .with_ymd_and_hms(2025, 8, exit_day, 19, 55, 0)
        .unwrap();
    let trading_costs = Decimal::new(260, 2);
    let net_pnl = gross_pnl - trading_costs;
    let daily_marks = with_marks.then(|| {
        vec![
            DailyMarkSnapshot {
                date: entry.date_naive(),
                spot: 100.0,
                option_mark_value: Decimal::from(-800),
                hedge_cum_pnl: Decimal::from(0),
                daily_mtm_pnl: Decimal::from(0),
                option_daily_mtm_pnl: Some(Decimal::from(0)),
                bpr_required: Some(cap_req),
            },
            DailyMarkSnapshot {
                date: exit.date_naive(),
                spot: 101.0,
                option_mark_value: Decimal::from(-800) + gross_pnl,
                hedge_cum_pnl: Decimal::from(0),
                daily_mtm_pnl: net_pnl,
                option_daily_mtm_pnl: Some(net_pnl),
                bpr_required: Some(cap_req),
            },
        ]
    });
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
        spot_at_entry: 100.0,
        atm_iv_front: Some(0.40),
        entry_net_cost: Decimal::from(-800),
        gross_leg_premium_entry: Some(Decimal::from(800)),
        gross_leg_premium_exit: Some(Decimal::from(600)),
        capital_required_val: Some(cap_req),
        entry_initial_margin: Some(cap_req),
        theoretical_max_loss: None,
        hedge_capital: Some(Decimal::ZERO),
        gross_pnl,
        trading_costs,
        net_pnl,
        hedge_pnl: None,
        total_pnl_with_hedge: None,
        has_static_arb_violation: false,
        entry_static_arb_violation: false,
        is_0dte_exit: false,
        is_pure_print,
        ex_ante_stress_loss: Some(1200.0),
        entry_score: Some(1.4),
        daily_marks,
    }
}

#[test]
fn pure_signal_hygiene_split_and_exact_breakeven_half_spread() {
    let eval = SignalEvaluator;
    let mut dirty_floor = make_snap(
        "d1",
        "BAD",
        4,
        6,
        Decimal::from(100),
        Decimal::from(20),
        true,
        false,
    );
    dirty_floor.capital_required_val = Some(Decimal::from(20));
    let mut dirty_arb = make_snap(
        "d2",
        "ARB",
        4,
        6,
        Decimal::from(50),
        Decimal::from(2000),
        true,
        false,
    );
    dirty_arb.has_static_arb_violation = true;

    let snaps = vec![
        make_snap(
            "t1",
            "AAPL",
            4,
            6,
            Decimal::from(200),
            Decimal::from(2000),
            true,
            false,
        ),
        make_snap(
            "t2",
            "MSFT",
            5,
            7,
            Decimal::from(100),
            Decimal::from(2000),
            true,
            false,
        ),
        make_snap(
            "t3",
            "NVDA",
            6,
            8,
            Decimal::from(-50),
            Decimal::from(2000),
            false,
            false,
        ),
        make_snap(
            "t4",
            "META",
            7,
            11,
            Decimal::from(150),
            Decimal::from(2000),
            true,
            false,
        ),
        dirty_floor,
        dirty_arb,
    ];
    let cfg = PureSignalConfig::default();
    let report = eval.evaluate_snapshots(&snaps, &cfg).unwrap();

    assert_eq!(report.hygiene_audit.total_trades, 6);
    assert_eq!(report.hygiene_audit.clean_trades, 4);
    assert_eq!(report.hygiene_audit.excluded_trades, 2);
    assert_eq!(report.hygiene_audit.pure_print_clean_trades, 3);
    assert_eq!(report.hygiene_audit.below_min_capital_floor_n, 1);
    assert_eq!(report.hygiene_audit.static_arb_violation_n, 1);
    assert_eq!(
        report.calendar_book.as_ref().unwrap().series_mode,
        CalendarSeriesMode::CohortRealized
    );
    assert_eq!(report.min_capital_dist.as_ref().unwrap().n, 4);
    assert_eq!(report.pure_print_min_capital_dist.as_ref().unwrap().n, 3);

    // Verify exact breakeven half-spread yields mean return == 0.0
    let be_hs = report.breakeven_half_spread_pct.unwrap();
    assert!(be_hs > 0.0);
    let be_cfg = PureSignalConfig {
        cost_ladder: vec![CostStressSpec::new("be", Decimal::new(65, 2), be_hs).unwrap()],
        ..cfg.clone()
    };
    let be_report = eval.evaluate_snapshots(&snaps, &be_cfg).unwrap();
    let mean_at_be = be_report.cost_stress_outcomes[0]
        .mean_min_capital_return
        .unwrap();
    assert!(
        mean_at_be.abs() < 1e-10,
        "expected mean return 0 at breakeven half-spread, got {mean_at_be}"
    );

    // Verify exact breakeven commission yields mean return == 0.0
    let be_comm = report.breakeven_dollars_per_leg_side.unwrap();
    let comm_mean: f64 = [
        Decimal::from(200),
        Decimal::from(100),
        Decimal::from(-50),
        Decimal::from(150),
    ]
    .iter()
    .map(|g| (g.to_f64().unwrap() - be_comm * 4.0) / 2000.0)
    .sum::<f64>()
        / 4.0;
    assert!(
        comm_mean.abs() < 1e-12,
        "expected mean return 0 at breakeven commission, got {comm_mean}"
    );

    // Daily MTM mode detected when clean trades have daily_marks
    let mtm_snaps = vec![
        make_snap(
            "m1",
            "AAPL",
            4,
            6,
            Decimal::from(200),
            Decimal::from(2000),
            true,
            true,
        ),
        make_snap(
            "m2",
            "MSFT",
            5,
            7,
            Decimal::from(-40),
            Decimal::from(2000),
            true,
            true,
        ),
    ];
    let mtm_report = eval.evaluate_snapshots(&mtm_snaps, &cfg).unwrap();
    assert_eq!(
        mtm_report.calendar_book.as_ref().unwrap().series_mode,
        CalendarSeriesMode::DailyMtm
    );
}

#[test]
fn pure_signal_rejects_duplicate_ids_and_mixed_signals() {
    let eval = SignalEvaluator;
    let cfg = PureSignalConfig::default();

    let t1 = make_snap(
        "dup",
        "AAPL",
        4,
        6,
        Decimal::from(100),
        Decimal::from(2000),
        true,
        false,
    );
    let t2 = make_snap(
        "dup",
        "MSFT",
        4,
        6,
        Decimal::from(100),
        Decimal::from(2000),
        true,
        false,
    );
    assert!(matches!(
        eval.evaluate_snapshots(&[t1.clone(), t2], &cfg),
        Err(PortfolioError::DuplicateTradeId { .. })
    ));

    let mut other_sig = make_snap(
        "t2",
        "MSFT",
        4,
        6,
        Decimal::from(100),
        Decimal::from(2000),
        true,
        false,
    );
    other_sig.signal_name = "different_signal".to_string();
    assert!(matches!(
        eval.evaluate_snapshots(&[t1, other_sig], &cfg),
        Err(PortfolioError::MixedIdentity {
            field: "signal_name",
            ..
        })
    ));
}

#[test]
fn pure_signal_include_hedge_pnl_false_uses_option_only_daily_mtm() {
    let eval = SignalEvaluator;
    let mut hedged = make_snap(
        "h1",
        "AAPL",
        4,
        6,
        Decimal::from(200),
        Decimal::from(2000),
        true,
        false,
    );
    hedged.hedge_pnl = Some(Decimal::from(500));
    hedged.total_pnl_with_hedge = Some(hedged.net_pnl + Decimal::from(500));
    hedged.daily_marks = Some(vec![
        DailyMarkSnapshot {
            date: hedged.entry_date,
            spot: 100.0,
            option_mark_value: Decimal::from(-800),
            hedge_cum_pnl: Decimal::ZERO,
            daily_mtm_pnl: Decimal::ZERO,
            option_daily_mtm_pnl: Some(Decimal::ZERO),
            bpr_required: Some(Decimal::from(2000)),
        },
        DailyMarkSnapshot {
            date: NaiveDate::from_ymd_opt(2025, 8, 5).unwrap(),
            spot: 102.0,
            option_mark_value: Decimal::from(-700),
            hedge_cum_pnl: Decimal::from(300),
            daily_mtm_pnl: Decimal::from(400), // 100 opt + 300 hedge
            option_daily_mtm_pnl: Some(Decimal::from(100)),
            bpr_required: Some(Decimal::from(2000)),
        },
        DailyMarkSnapshot {
            date: hedged.exit_date,
            spot: 103.0,
            option_mark_value: Decimal::from(-600),
            hedge_cum_pnl: Decimal::from(500),
            daily_mtm_pnl: Decimal::new(29740, 2), // 97.40 opt + 200 hedge
            option_daily_mtm_pnl: Some(Decimal::new(9740, 2)),
            bpr_required: Some(Decimal::from(2000)),
        },
    ]);

    let cfg = PureSignalConfig {
        include_hedge_pnl: false,
        ..PureSignalConfig::default()
    };
    let report = eval.evaluate_snapshots(&[hedged.clone()], &cfg).unwrap();
    let book = report.calendar_book.as_ref().unwrap();
    assert_eq!(book.series_mode, CalendarSeriesMode::DailyMtm);
    let sum_ret: f64 = book.series.iter().map(|p| p.slot_capacity_return).sum();
    let expected_opt_ret = hedged.net_pnl.to_f64().unwrap() / 2000.0;
    assert!(
        (sum_ret - expected_opt_ret).abs() < 1e-10,
        "expected option-only sum {expected_opt_ret}, got {sum_ret}"
    );

    // Option-only denominator excludes hedge_capital when include_hedge_pnl == false
    let mut hedged_with_cap = make_snap(
        "hc1",
        "AAPL",
        4,
        6,
        Decimal::from(200),
        Decimal::from(2000),
        true,
        false,
    );
    hedged_with_cap.hedge_capital = Some(Decimal::from(8000));
    hedged_with_cap.hedge_pnl = Some(Decimal::from(500));
    hedged_with_cap.total_pnl_with_hedge = Some(hedged_with_cap.net_pnl + Decimal::from(500));
    let opt_only_rep = eval
        .evaluate_snapshots(&[hedged_with_cap.clone()], &cfg)
        .unwrap();
    assert_eq!(
        opt_only_rep.unit_economics[0].min_capital_floor,
        Some(Decimal::from(2000))
    );
    let expected_opt_cap_ret = hedged_with_cap.net_pnl.to_f64().unwrap() / 2000.0;
    assert!(
        (opt_only_rep.unit_economics[0].min_capital_return.unwrap() - expected_opt_cap_ret).abs()
            < 1e-12
    );

    // Flat-PnL hedge with non-zero hedge cost (total_pnl_with_hedge != net_pnl) without
    // option_daily_mtm_pnl falls back to CohortRealized under include_hedge_pnl == false.
    let mut flat_hedge = make_snap(
        "fh1",
        "AAPL",
        4,
        6,
        Decimal::from(200),
        Decimal::from(2000),
        true,
        true,
    );
    flat_hedge.hedge_pnl = Some(Decimal::ZERO);
    flat_hedge.total_pnl_with_hedge = Some(flat_hedge.net_pnl - Decimal::from(5));
    for m in flat_hedge.daily_marks.as_mut().unwrap() {
        m.option_daily_mtm_pnl = None;
    }
    let flat_hedge_rep = eval.evaluate_snapshots(&[flat_hedge], &cfg).unwrap();
    assert_eq!(
        flat_hedge_rep.calendar_book.as_ref().unwrap().series_mode,
        CalendarSeriesMode::CohortRealized
    );

    // Hand-crafted hedged mark WITHOUT option_daily_mtm_pnl falls back to CohortRealized cleanly
    let mut legacy = hedged;
    for m in legacy.daily_marks.as_mut().unwrap() {
        m.option_daily_mtm_pnl = None;
    }
    let legacy_report = eval.evaluate_snapshots(&[legacy], &cfg).unwrap();
    assert_eq!(
        legacy_report.calendar_book.as_ref().unwrap().series_mode,
        CalendarSeriesMode::CohortRealized
    );
}

#[test]
fn pure_signal_hygiene_flags_losses_beyond_min_capital_and_mixed_mode() {
    let eval = SignalEvaluator;
    let cfg = PureSignalConfig::default();

    let mut zero_dte = make_snap(
        "z1",
        "AAPL",
        4,
        6,
        Decimal::from(100),
        Decimal::from(2000),
        true,
        false,
    );
    zero_dte.is_0dte_exit = true;

    let mut missing_cap = make_snap(
        "m1",
        "MSFT",
        4,
        6,
        Decimal::from(100),
        Decimal::from(2000),
        true,
        false,
    );
    missing_cap.capital_required_val = None;

    let mut zero_cap = make_snap(
        "zcap",
        "NVDA",
        4,
        6,
        Decimal::from(100),
        Decimal::from(2000),
        true,
        false,
    );
    zero_cap.capital_required_val = Some(Decimal::ZERO);

    let clean_mtm = make_snap(
        "c1",
        "META",
        4,
        6,
        Decimal::from(200),
        Decimal::from(2000),
        true,
        true,
    );
    // Loss exceeding min capital (short gap-through: -2500 on 2000 margin)
    let clean_cohort_loss = make_snap(
        "c2",
        "AMZN",
        5,
        7,
        Decimal::from(-2500),
        Decimal::from(2000),
        true,
        false,
    );

    let report = eval
        .evaluate_snapshots(
            &[
                zero_dte,
                missing_cap,
                zero_cap,
                clean_mtm,
                clean_cohort_loss,
            ],
            &cfg,
        )
        .unwrap();
    assert_eq!(report.hygiene_audit.zero_dte_exit_n, 1);
    assert_eq!(report.hygiene_audit.missing_min_capital_n, 2);
    assert_eq!(report.hygiene_audit.clean_trades, 2);
    assert_eq!(
        report
            .min_capital_dist
            .as_ref()
            .unwrap()
            .losses_beyond_min_capital_n,
        1
    );
    assert_eq!(
        report.calendar_book.as_ref().unwrap().series_mode,
        CalendarSeriesMode::Mixed
    );

    // NonFinitePnl check: Decimal cannot hold NaN/Inf, so valid Decimals record 0 non-finite flags.
    assert_eq!(report.hygiene_audit.non_finite_pnl_n, 0);
    // Custom breakeven_reference_commission respected when cost_ladder has only zero-commission rung.
    let custom_cfg = PureSignalConfig {
        breakeven_reference_commission: Decimal::from(2),
        cost_ladder: vec![CostStressSpec::new("gross", Decimal::ZERO, 0.0).unwrap()],
        ..cfg
    };
    let custom_report = eval
        .evaluate_snapshots(
            &[make_snap(
                "b1",
                "AAPL",
                4,
                6,
                Decimal::from(100),
                Decimal::from(2000),
                true,
                false,
            )],
            &custom_cfg,
        )
        .unwrap();
    // base = 100, comm = 2 * 4 = 8, prem sum = 1400 -> be_hs = (100 - 8) / 1400
    let expected_be = 92.0 / 1400.0;
    assert!((custom_report.breakeven_half_spread_pct.unwrap() - expected_be).abs() < 1e-12);
}

#[test]
fn exit_side_hygiene_flag_audits_in_stage1_without_leaking_into_causal_sizing() {
    let snap = TradeUnitSnapshot {
        has_static_arb_violation: true,
        ..make_snap(
            "t1",
            "AAPL",
            4,
            8,
            Decimal::from(200),
            Decimal::from(2000),
            true,
            false,
        )
    };

    let report = SignalEvaluator
        .evaluate_snapshots(std::slice::from_ref(&snap), &PureSignalConfig::default())
        .unwrap();
    assert_eq!(report.hygiene_audit.static_arb_violation_n, 1);
    assert_eq!(report.hygiene_audit.excluded_trades, 1);
    assert_eq!(report.hygiene_audit.clean_trades, 0);

    assert!(cs_position::sizing::entry_hygiene_flags_for_snapshot(
        &snap.to_entry_snapshot(),
        Decimal::from(50)
    )
    .is_empty());

    let out = crate::portfolio::RiskTargetSimulator::default()
        .simulate(
            &[snap],
            Decimal::from(100_000),
            &crate::portfolio::RiskTargetConfig::default(),
        )
        .unwrap();
    assert_eq!(out.decisions[0].skip_reason, None);
    assert!(out.decisions[0].final_contracts > 0);
}
