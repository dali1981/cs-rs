//! Shared-snapshot, entry-floor, sign-inversion, density-fill, hedged and symmetry tests.

use super::fixtures_tests::*;
use super::*;
use crate::engine::backtest_use_case::BacktestResult;
use crate::engine::backtest_use_case::TradeResultMethods;
use cs_domain::PerContract;
use cs_domain::{
    AttributionConfig, DensityFill, EarningsEvent, EarningsTime, FillPolicy, HedgeConfig,
    HedgeStrategy, MarginConfig, MarginMode, MarketRule, RulesConfig, TimingConfig, TradeResult,
    TradingCostConfig, TradingRange, WingWidthSpec,
};
use cs_position::{settlement::MinEntryCost, ExecutionConfig};
use cs_strategy::RuleEvaluator;
use rust_decimal::Decimal;
use std::sync::atomic::{AtomicUsize, Ordering};

#[test]
fn vehicle_matrix_shares_snapshot_and_populates_unhedged_attribution() {
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 2, 11),
        EarningsTime::AfterMarketClose,
    );
    let timing = TimingConfig::default();
    let timing_spec = test_timing_spec(timing);
    let tradable = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
        .discover_tradable_events(&[event.clone()], &timing_spec)
        .pop()
        .unwrap();
    let entry_time = tradable.entry_datetime();

    let entry_chain_fetches = Arc::new(AtomicUsize::new(0));
    let entry_spot_fetches = Arc::new(AtomicUsize::new(0));
    let market = SyntheticMarket {
        spot: Decimal::from(100),
        exit_spot: Decimal::from(100),
        front_exp: ymd(2025, 2, 25),
        back_exp: ymd(2025, 3, 25),
        front_vol: 0.40,
        back_vol: 0.30,
        extra_expiry: None,
        entry_time,
        entry_chain_fetches: Arc::clone(&entry_chain_fetches),
        entry_within_fetches: Arc::new(AtomicUsize::new(0)),
        entry_spot_fetches: Arc::clone(&entry_spot_fetches),
    };
    let exec_config = ExecutionConfig::new(Some(2.0))
        .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
        .with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        })
        .with_attribution(AttributionConfig {
            enabled: true,
            ..AttributionConfig::default()
        });
    let use_case = make_use_case(market, event, exec_config);

    let signal = SignalSpec::new(
        "organic_pre_earnings",
        RuleEvaluator::new(RulesConfig::default()),
    );
    let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
    let vehicles: Vec<VehicleSpec> = [
        "straddle-long",
        "butterfly-call-long",
        "iron-butterfly-short",
        "vertical-call-long",
        "calendar-call",
    ]
    .into_iter()
    .map(|id| VehicleSpec::parse(id, wing, None).unwrap())
    .collect();

    let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
        .expect("matrix run succeeds");

    assert_eq!(matrix.signal_name, "organic_pre_earnings");
    assert_eq!(matrix.total_opportunities, 5);
    assert_eq!(
        matrix.results.len(),
        5,
        "drops: {:?}",
        matrix.dropped_events
    );
    assert!(matrix.dropped_events.is_empty());

    // TradeSimulator::prepare runs ONCE across all 5 vehicles.
    assert_eq!(entry_chain_fetches.load(Ordering::SeqCst), 1);
    assert_eq!(entry_spot_fetches.load(Ordering::SeqCst), 1);

    let first_entry = matrix.results[0].entry_time;
    let first_spot = matrix.results[0].spot_at_entry;
    for res in &matrix.results {
        assert_eq!(res.entry_time, first_entry);
        assert_eq!(res.spot_at_entry, first_spot);
        assert_eq!(res.signal_name, "organic_pre_earnings");
        assert!(res.surface_features.atm_iv_front.is_some());
        assert!(res.surface_features.skew_25d_front.is_some());
        assert!(res.surface_features.butterfly_25d_front.is_some());
        assert!(res.hedge_position.is_none());
        assert!(res.hedge_pnl.is_none());
        assert!(res.total_pnl_with_hedge.is_none());
        assert!(
            res.position_attribution.is_some(),
            "unhedged daily attribution missing for {}",
            res.vehicle_id
        );
        assert_eq!(TradeResult::pnl(res), TradeResultMethods::pnl(res));
        assert!(!res.has_static_arb_violation, "{}", res.vehicle_id);
    }

    let cal = matrix
        .results
        .iter()
        .find(|r| r.vehicle_id == "calendar-call")
        .unwrap();
    assert!(cal.surface_features.atm_iv_back.is_some());
    assert!(cal.surface_features.iv_term_ratio.is_some());
    assert!(cal.weighted_vega.is_some());

    // accounting_statistics retains trades with missing capital_required_val so
    // Premium and overall trade counts stay accurate while CapitalRequired reports (1, 2).
    let mut missing_cap = matrix.results[0].clone();
    missing_cap.capital_required_val = None;
    missing_cap.pnl = PerContract::new(Decimal::from(99999));
    let with_missing_bt = BacktestResult {
        results: vec![matrix.results[0].clone(), missing_cap],
        total_opportunities: 2,
        dropped_events: Vec::new(),
        return_basis: matrix.return_basis,
        margin_config: matrix.margin_config.clone(),
        hedge_capital_basis: matrix.hedge_capital_basis,
        hedge_margin_rate: matrix.hedge_margin_rate,
    };
    let cap_stats = with_missing_bt.accounting_statistics_for_basis(ReturnBasis::CapitalRequired);
    assert_eq!(cap_stats.total_trades, 2);
    assert_eq!(cap_stats.basis_coverage, (1, 2));
    let prem_stats = with_missing_bt.accounting_statistics_for_basis(ReturnBasis::Premium);
    assert_eq!(prem_stats.total_trades, 2);
    assert_eq!(prem_stats.basis_coverage, (2, 2));
}

#[test]
fn vehicle_matrix_applies_each_structures_own_entry_floor() {
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 2, 11),
        EarningsTime::AfterMarketClose,
    );
    let timing = TimingConfig::default();
    let entry_time = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
        .discover_tradable_events(&[event.clone()], &test_timing_spec(timing))
        .pop()
        .unwrap()
        .entry_datetime();
    let market = SyntheticMarket {
        spot: Decimal::from(100),
        exit_spot: Decimal::from(100),
        front_exp: ymd(2025, 2, 25),
        back_exp: ymd(2025, 3, 25),
        front_vol: 0.40,
        back_vol: 0.30,
        extra_expiry: None,
        entry_time,
        entry_chain_fetches: Arc::new(AtomicUsize::new(0)),
        entry_within_fetches: Arc::new(AtomicUsize::new(0)),
        entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
    };
    let exec_config = ExecutionConfig::new(Some(2.0))
        .with_min_entry_cost(MinEntryCost {
            calendar: Decimal::from(100),
            straddle: Decimal::ZERO,
            ..MinEntryCost::default()
        })
        .with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        });
    let use_case = make_use_case(market, event, exec_config);
    let signal = SignalSpec::new("floors", RuleEvaluator::new(RulesConfig::default()));
    let vehicles: Vec<VehicleSpec> = ["straddle-long", "calendar-call", "calendar-put"]
        .iter()
        .map(|id| VehicleSpec::parse(id, WingWidthSpec::Absolute(Decimal::ONE), None).unwrap())
        .collect();

    let result = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
        .expect("run succeeds");

    let traded: Vec<_> = result
        .results
        .iter()
        .map(|r| r.vehicle_id.as_str())
        .collect();
    assert_eq!(traded, ["straddle-long"]);
    let dropped: Vec<_> = result
        .dropped_events
        .iter()
        .map(|(vehicle, drop)| (vehicle.as_str(), drop.reason.as_str()))
        .collect();
    assert_eq!(
        dropped,
        [
            ("calendar-call", "ENTRY_VALIDATION_FAILED"),
            ("calendar-put", "ENTRY_VALIDATION_FAILED"),
        ]
    );
}

#[test]
fn sign_inverted_vehicle_drops_without_affecting_siblings() {
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 2, 11),
        EarningsTime::AfterMarketClose,
    );
    let timing = TimingConfig::default();
    let timing_spec = test_timing_spec(timing);
    let tradable = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
        .discover_tradable_events(&[event.clone()], &timing_spec)
        .pop()
        .unwrap();
    let entry_time = tradable.entry_datetime();

    // Extreme inverted term structure makes long calendar net_cost < 0 (credit),
    // while straddle-long and vertical-call-long remain valid debits (> 0).
    let market = SyntheticMarket {
        spot: Decimal::from(100),
        exit_spot: Decimal::from(100),
        front_exp: ymd(2025, 2, 25),
        back_exp: ymd(2025, 3, 25),
        front_vol: 0.90,
        back_vol: 0.15,
        extra_expiry: None,
        entry_time,
        entry_chain_fetches: Arc::new(AtomicUsize::new(0)),
        entry_within_fetches: Arc::new(AtomicUsize::new(0)),
        entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
    };
    let exec_config = ExecutionConfig::new(Some(2.0))
        .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
        .with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        });
    let use_case = make_use_case(market, event, exec_config);

    let signal = SignalSpec::new("inverted_term", RuleEvaluator::new(RulesConfig::default()));
    let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
    let vehicles: Vec<VehicleSpec> = ["straddle-long", "calendar-call", "vertical-call-long"]
        .into_iter()
        .map(|id| VehicleSpec::parse(id, wing, None).unwrap())
        .collect();

    let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
        .expect("matrix run succeeds");

    assert_eq!(matrix.total_opportunities, 3);
    assert_eq!(matrix.results.len(), 2);
    assert_eq!(matrix.dropped_events.len(), 1);
    assert_eq!(matrix.dropped_events[0].0, "calendar-call");
    assert_eq!(matrix.dropped_events[0].1.reason, "ENTRY_VALIDATION_FAILED");
    assert_eq!(matrix.dropped_events[0].1.phase, "entry");
}

#[test]
fn vehicle_matrix_density_fill_fetches_long_window_once() {
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 2, 11),
        EarningsTime::AfterMarketClose,
    );
    let timing = TimingConfig::default();
    let timing_spec = test_timing_spec(timing);
    let tradable = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
        .discover_tradable_events(&[event.clone()], &timing_spec)
        .pop()
        .unwrap();
    let entry_time = tradable.entry_datetime();

    let entry_within_fetches = Arc::new(AtomicUsize::new(0));
    let market = SyntheticMarket {
        spot: Decimal::from(100),
        exit_spot: Decimal::from(100),
        front_exp: ymd(2025, 2, 25),
        back_exp: ymd(2025, 3, 25),
        front_vol: 0.40,
        back_vol: 0.30,
        extra_expiry: None,
        entry_time,
        entry_chain_fetches: Arc::new(AtomicUsize::new(0)),
        entry_within_fetches: Arc::clone(&entry_within_fetches),
        entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
    };
    let exec_config = ExecutionConfig::new(Some(2.0))
        .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
        .with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        });
    let use_case = make_use_case_with_fill(
        market,
        event,
        exec_config,
        FillPolicy::Density(DensityFill::default()),
    );
    let signal = SignalSpec::new(
        "density_pre_earnings",
        RuleEvaluator::new(RulesConfig::default()),
    );
    let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
    let vehicles: Vec<VehicleSpec> = ["straddle-long", "vertical-call-long", "calendar-call"]
        .into_iter()
        .map(|id| VehicleSpec::parse(id, wing, None).unwrap())
        .collect();

    let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
        .expect("density matrix run succeeds");
    assert_eq!(
        matrix.results.len(),
        3,
        "drops: {:?}",
        matrix.dropped_events
    );
    assert_eq!(entry_within_fetches.load(Ordering::SeqCst), 1);
    for res in &matrix.results {
        assert!(res.surface_features.atm_iv_front.is_some());
    }
}

#[test]
fn vehicle_matrix_hedged_run_keeps_hedged_attribution_and_applies_costs_and_market_rules() {
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 2, 11),
        EarningsTime::AfterMarketClose,
    );
    let timing = TimingConfig::default();
    let timing_spec = test_timing_spec(timing);
    let tradable = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
        .discover_tradable_events(&[event.clone()], &timing_spec)
        .pop()
        .unwrap();
    let entry_time = tradable.entry_datetime();

    let market = SyntheticMarket {
        spot: Decimal::from(100),
        exit_spot: Decimal::from(108),
        front_exp: ymd(2025, 2, 25),
        back_exp: ymd(2025, 3, 25),
        front_vol: 0.40,
        back_vol: 0.30,
        extra_expiry: None,
        entry_time,
        entry_chain_fetches: Arc::new(AtomicUsize::new(0)),
        entry_within_fetches: Arc::new(AtomicUsize::new(0)),
        entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
    };
    let hedge_cfg = HedgeConfig {
        strategy: HedgeStrategy::DeltaThreshold { threshold: 0.05 },
        transaction_cost_per_share: Decimal::new(1, 2),
        ..HedgeConfig::default()
    };
    let exec_config = ExecutionConfig::new(Some(2.0))
        .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
        .with_trading_costs(TradingCostConfig::fixed_per_leg(Decimal::new(1, 2)))
        .with_hedging(hedge_cfg)
        .with_attribution(AttributionConfig {
            enabled: true,
            ..AttributionConfig::default()
        })
        .with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        });
    let use_case = make_use_case(market, event.clone(), exec_config);

    let signal = SignalSpec::new("hedged_costs", RuleEvaluator::new(RulesConfig::default()));
    let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
    let vehicles: Vec<VehicleSpec> = ["vertical-call-long", "iron-butterfly-short"]
        .into_iter()
        .map(|id| VehicleSpec::parse(id, wing, None).unwrap())
        .collect();

    let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
        .expect("hedged matrix run succeeds");
    assert_eq!(
        matrix.results.len(),
        2,
        "drops: {:?}",
        matrix.dropped_events
    );

    let vert = matrix
        .results
        .iter()
        .find(|r| r.vehicle_id == "vertical-call-long")
        .unwrap();
    assert_eq!(vert.trading_costs, PerContract::new(Decimal::from(4)));
    assert_eq!(
        vert.pnl,
        vert.gross_pnl - PerContract::new(Decimal::from(4))
    );
    let pos = vert.hedge_position.as_ref().expect("hedge position kept");
    assert!(pos.rehedge_count() > 0);
    let hedge_pnl = vert.hedge_pnl.expect("hedge pnl present");
    assert_eq!(
        vert.total_pnl_with_hedge,
        Some(vert.pnl + hedge_pnl - PerContract::new(pos.total_cost))
    );
    let attr = vert
        .position_attribution
        .as_ref()
        .expect("hedged attribution present");
    assert_ne!(
        attr.total_hedge_delta_pnl,
        Decimal::ZERO,
        "unhedged fallback must not overwrite hedged attribution"
    );

    let ib = matrix
        .results
        .iter()
        .find(|r| r.vehicle_id == "iron-butterfly-short")
        .unwrap();
    assert_eq!(ib.trading_costs, PerContract::new(Decimal::from(8)));
    assert_eq!(ib.pnl, ib.gross_pnl - PerContract::new(Decimal::from(8)));
    assert!(ib.cost_summary.is_some());

    // Shared market-rule rejection drops all vehicles after one snapshot fetch.
    let rule_chain_fetches = Arc::new(AtomicUsize::new(0));
    let rule_market = SyntheticMarket {
        spot: Decimal::from(100),
        exit_spot: Decimal::from(100),
        front_exp: ymd(2025, 2, 25),
        back_exp: ymd(2025, 3, 25),
        front_vol: 0.40,
        back_vol: 0.30,
        extra_expiry: None,
        entry_time,
        entry_chain_fetches: Arc::clone(&rule_chain_fetches),
        entry_within_fetches: Arc::new(AtomicUsize::new(0)),
        entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
    };
    let rule_use_case = make_use_case(
        rule_market,
        event,
        ExecutionConfig::new(Some(2.0)).with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        }),
    );
    let strict_signal = SignalSpec::new(
        "reject_high_iv",
        RuleEvaluator::new(
            RulesConfig::default().with_market_rule(MarketRule::MaxEntryIv { threshold: 0.10 }),
        ),
    );
    let rejected =
        tokio_test::block_on(rule_use_case.execute_vehicle_matrix(&strict_signal, &vehicles))
            .expect("market rule rejection run succeeds");
    assert!(rejected.results.is_empty());
    assert_eq!(rejected.dropped_events.len(), 2);
    assert_eq!(rule_chain_fetches.load(Ordering::SeqCst), 1);
    assert_eq!(
        rejected.dropped_events[0].1.reason,
        rejected.dropped_events[1].1.reason
    );
    assert_eq!(
        rejected.dropped_events[0].1.phase,
        rejected.dropped_events[1].1.phase
    );
}

#[test]
fn vehicle_matrix_straddle_long_plus_short_equals_negative_commissions() {
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 2, 11),
        EarningsTime::AfterMarketClose,
    );
    let timing = TimingConfig::default();
    let timing_spec = test_timing_spec(timing);
    let tradable = TradingRange::new(ymd(2025, 2, 1), ymd(2025, 2, 28))
        .discover_tradable_events(&[event.clone()], &timing_spec)
        .pop()
        .unwrap();
    let entry_time = tradable.entry_datetime();

    let market = SyntheticMarket {
        spot: Decimal::from(100),
        exit_spot: Decimal::from(108),
        front_exp: ymd(2025, 2, 25),
        back_exp: ymd(2025, 3, 25),
        front_vol: 0.40,
        back_vol: 0.30,
        extra_expiry: None,
        entry_time,
        entry_chain_fetches: Arc::new(AtomicUsize::new(0)),
        entry_within_fetches: Arc::new(AtomicUsize::new(0)),
        entry_spot_fetches: Arc::new(AtomicUsize::new(0)),
    };
    let exec_config = ExecutionConfig::new(Some(2.0))
        .with_min_entry_cost(MinEntryCost::uniform(Decimal::new(5, 2)))
        .with_trading_costs(TradingCostConfig::Commission {
            per_contract: Decimal::new(65, 2),
            max_per_leg: None,
        })
        .with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        });
    let use_case = make_use_case(market, event, exec_config);

    let signal = SignalSpec::new(
        "commission_conservation",
        RuleEvaluator::new(RulesConfig::default()),
    );
    let wing = WingWidthSpec::pct_of_spot(0.05).unwrap();
    let vehicles: Vec<VehicleSpec> = ["straddle-long", "straddle-short"]
        .into_iter()
        .map(|id| VehicleSpec::parse(id, wing, None).unwrap())
        .collect();

    let matrix = tokio_test::block_on(use_case.execute_vehicle_matrix(&signal, &vehicles))
        .expect("matrix run succeeds");
    assert_eq!(
        matrix.results.len(),
        2,
        "drops: {:?}",
        matrix.dropped_events
    );

    let long = matrix
        .results
        .iter()
        .find(|r| r.vehicle_id == "straddle-long")
        .unwrap();
    let short = matrix
        .results
        .iter()
        .find(|r| r.vehicle_id == "straddle-short")
        .unwrap();
    // 2 legs x 2 sides x 2 trades x $0.65 = $5.20
    assert_eq!(
        long.pnl + short.pnl,
        -(long.trading_costs + short.trading_costs)
    );
    assert_eq!(
        long.pnl + short.pnl,
        PerContract::new(Decimal::new(-520, 2))
    );
}
