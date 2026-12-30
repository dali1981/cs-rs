//! Composition, filter, drop, fill-policy and entry-validation tests.

use super::fixtures_tests::*;
use super::*;
use crate::config::{build_composed_strategy, BacktestConfig, SpreadType};
use cs_domain::strike_selection::ExpirationCriteria;
use cs_domain::OptionDataPorts;
use cs_position::settlement::MinEntryCost;
use cs_pricing::composite_pricer::CompositePricer;
use cs_strategy::{
    ComposedStrategy, EntryMetrics, RuleEvaluator, SignalSpec, StrategyContext, VehicleBuilder,
    VehicleSpec,
};

#[test]
fn test_composed_strategy_composition() {
    let config = BacktestConfig::default();
    let cal = build_composed_strategy(&config).unwrap();
    assert_eq!(cal.vehicle().id, "calendar-call");
    assert_eq!(cal.signal().name, "calendar_spread");

    let straddle_cfg = BacktestConfig {
        spread: SpreadType::Straddle,
        ..BacktestConfig::default()
    };
    let long_s = build_composed_strategy(&straddle_cfg).unwrap();
    assert_eq!(long_s.vehicle().id, "straddle-long");
    assert_eq!(long_s.signal().name, "long_straddle");

    let short_cfg = BacktestConfig {
        spread: SpreadType::ShortStraddle,
        ..BacktestConfig::default()
    };
    let short_s = build_composed_strategy(&short_cfg).unwrap();
    assert_eq!(short_s.vehicle().id, "straddle-short");
    assert_eq!(short_s.signal().name, "short_straddle");
}

#[test]
fn calendar_strategy_uses_configured_option_type() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let data = prepared_data(entry, &[ymd(2025, 1, 31), ymd(2025, 2, 14)]);
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let selector = cs_strategy::selection::ATMStrategy::default();
    let ctx = StrategyContext::new(
        &event,
        entry,
        entry + chrono::Duration::days(2),
        &data.spot,
        &data.surface,
        &criteria,
    );

    for (configured, traded) in [
        (None, cs_domain::CallPut::Call),
        (Some(cs_domain::CallPut::Put), cs_domain::CallPut::Put),
    ] {
        let config = BacktestConfig {
            option_type: configured,
            ..BacktestConfig::default()
        };
        let strat = build_composed_strategy(&config).unwrap();
        let spread =
            VehicleBuilder::build_trade(strat.vehicle(), &ctx, &selector).expect("a calendar");
        assert_eq!(spread.legs_slice().len(), 2);
        assert!(spread
            .legs_slice()
            .iter()
            .all(|(l, _)| l.option_type == traded));
    }
}

#[test]
fn calendar_filter_rejects_low_leg_ratio() {
    let strat = calendar_strategy(Some(1.2));
    let err = strat
        .check_entry_metrics(&EntryMetrics {
            success: true,
            iv_ratio_entry: Some(0.934),
        })
        .unwrap_err();
    assert_eq!(err.reason, "IV_RATIO_BELOW_MIN");
    assert_eq!(err.details, "iv_ratio_entry: 0.934");
}

#[test]
fn calendar_filter_accepts_leg_ratio_at_or_above_min() {
    let strat = calendar_strategy(Some(1.2));
    assert!(strat
        .check_entry_metrics(&EntryMetrics {
            success: true,
            iv_ratio_entry: Some(1.2),
        })
        .is_ok());
    assert!(strat
        .check_entry_metrics(&EntryMetrics {
            success: true,
            iv_ratio_entry: Some(1.35),
        })
        .is_ok());
    let no_filter = calendar_strategy(None);
    assert!(no_filter
        .check_entry_metrics(&EntryMetrics {
            success: true,
            iv_ratio_entry: Some(0.934),
        })
        .is_ok());
}

#[test]
fn calendar_filter_drops_trade_without_leg_ratio() {
    let strat = calendar_strategy(Some(1.2));
    let err = strat
        .check_entry_metrics(&EntryMetrics {
            success: true,
            iv_ratio_entry: None,
        })
        .unwrap_err();
    assert_eq!(err.reason, "IV_RATIO_UNAVAILABLE");
}

#[test]
fn calendar_filter_keeps_failed_trade_for_its_own_reason() {
    let strat = calendar_strategy(Some(1.2));
    assert!(strat
        .check_entry_metrics(&EntryMetrics {
            success: false,
            iv_ratio_entry: None,
        })
        .is_ok());
}

#[test]
fn missing_market_data_is_reported_as_dropped() {
    let (reason, details) = dropped_reason(execute_calendar(FixedMarket {
        chain: Vec::new(),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: false,
        within_missing: false,
    }));

    assert_eq!(reason, "NO_MARKET_DATA");
    assert!(details.contains("no option chain"), "{details}");
}

#[test]
fn unselectable_event_is_reported_as_dropped() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let chain = [CallPut::Call, CallPut::Put]
        .map(|option_type| OptionBar {
            strike: 100.0,
            expiration: ymd(2025, 1, 31),
            option_type,
            close: Some(2.50),
            timestamp: Some(entry),
        })
        .to_vec();

    let (reason, details) = dropped_reason(execute_calendar(FixedMarket {
        chain,
        spot: Some(Decimal::new(100, 0)),
        serves_exit: false,
        within_missing: false,
    }));

    assert_eq!(reason, "SELECTION_FAILED");
    assert!(!details.is_empty());
}

#[test]
fn density_entry_needs_the_long_window_chain_and_legacy_does_not() {
    let density = FillPolicy::Density(DensityFill::default());
    assert_eq!(
        execute_under(density, true),
        Some(("PRICING_FAILED".to_string(), "entry".to_string()))
    );
    let with_chain = execute_under(density, false);
    assert!(
        !matches!(&with_chain, Some((_, phase)) if phase == "entry"),
        "{with_chain:?}"
    );
    let fixed_window = execute_under(FillPolicy::FixedWindow, true);
    assert!(
        !matches!(&fixed_window, Some((_, phase)) if phase == "entry"),
        "{fixed_window:?}"
    );
}

#[test]
fn execute_common_drops_credit_calendar() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let market = FixedMarket {
        chain: chain(entry, &[(ymd(2025, 1, 31), 5.37), (ymd(2025, 2, 14), 2.54)]),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: false,
        within_missing: false,
    };

    let (reason, details) =
        dropped_reason(execute_calendar_with(market, ExecutionConfig::new(None)));

    assert_eq!(reason, "ENTRY_VALIDATION_FAILED");
    assert!(details.contains("expected positive debit"), "{details}");
}

#[test]
fn min_entry_cost_comes_from_the_config() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let market = || FixedMarket {
        chain: chain(entry, &[(ymd(2025, 1, 31), 0.18), (ymd(2025, 2, 14), 0.19)]),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: false,
        within_missing: false,
    };
    let with_min =
        |min: Decimal| ExecutionConfig::new(None).with_min_entry_cost(MinEntryCost::uniform(min));

    let (reason, details) = dropped_reason(execute_calendar_with(
        market(),
        with_min(Decimal::new(5, 2)),
    ));
    assert_eq!(reason, "ENTRY_VALIDATION_FAILED");
    assert!(details.contains("too small"), "{details}");

    match execute_calendar_with(market(), with_min(Decimal::ZERO)) {
        TradeExecutionOutcome::Dropped(error) => {
            assert_eq!(error.reason, "PRICING_FAILED");
            assert_eq!(error.phase, "exit");
        }
        TradeExecutionOutcome::Executed(result) => {
            panic!("executed at a zero minimum: success {}", result.success)
        }
    }
}

#[test]
fn pricing_failure_is_dropped() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();
    let data = prepared_data(entry, &[]);
    let leg = |expiration| {
        OptionLeg::new(
            "TEST".into(),
            Strike::new(Decimal::new(100, 0)).unwrap(),
            expiration,
            cs_domain::CallPut::Call,
        )
    };
    let trade = StructuredTrade::new(
        "calendar-call",
        StructureKind::Calendar,
        TradeDirection::Long,
        cs_domain::CallPut::Call,
        vec![
            (leg(ymd(2025, 1, 31)), LegPosition::Short),
            (leg(ymd(2025, 2, 14)), LegPosition::Long),
        ],
        None,
        false,
    )
    .unwrap();
    let market = Arc::new(FixedMarket {
        chain: Vec::new(),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: false,
        within_missing: false,
    });
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );

    let outcome: TradeExecutionOutcome<StructuredTradeResult> =
        tokio_test::block_on(execute_priced_trade(
            trade,
            &CompositePricer::default(),
            &data,
            &RuleEvaluator::new(RulesConfig::default()),
            OptionDataPorts::from_combined(market.clone()),
            market,
            &ExecutionConfig::new(None),
            &event,
            entry,
            exit,
        ))
        .unwrap();

    match outcome {
        TradeExecutionOutcome::Dropped(error) => {
            assert_eq!(error.reason, "PRICING_FAILED");
            assert_eq!(error.phase, "entry");
        }
        TradeExecutionOutcome::Executed(result) => {
            panic!("an unpriceable trade executed: success {}", result.success)
        }
    }
}

#[test]
fn straddle_respects_expiry_rule_min_entry_dte() {
    let sched = cs_domain::ExpirySchedule::single("main", cs_domain::ExpiryRule::new(7, 30, 0));
    let strat = ComposedStrategy::new(
        SignalSpec::new("long_straddle", RuleEvaluator::new(RulesConfig::default())),
        VehicleSpec::parse_for_schedule(
            "straddle-long",
            WingWidthSpec::Absolute(Decimal::ONE),
            None,
            &sched,
        )
        .unwrap(),
    );
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let data = prepared_data(entry, &[ymd(2025, 1, 31), ymd(2025, 2, 7)]);
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );
    let criteria = ExpirationCriteria::new(3, 45, 14, 90);
    let selector = cs_strategy::selection::ATMStrategy::default();
    let ctx = StrategyContext::with_expiries(
        &event,
        entry,
        entry + chrono::Duration::days(2),
        &data.spot,
        &data.surface,
        &criteria,
        sched,
    );

    let straddle =
        VehicleBuilder::build_trade(strat.vehicle(), &ctx, &selector).expect("a straddle");
    assert_eq!(straddle.front_expiry(), Some(ymd(2025, 2, 7)));
}
