//! Delta-mode, rehedge and hedge-failure tests.

use super::fixtures_tests::*;
use super::*;
use crate::config::{compose_backtest_dependencies, BacktestConfig};
use cs_analytics::PricingModel;
use cs_domain::OptionDataPorts;
use cs_pricing::composite_pricer::CompositePricer;

fn hedge_with(delta_computation: DeltaComputation) -> HedgeConfig {
    HedgeConfig {
        strategy: HedgeStrategy::DeltaThreshold { threshold: 0.10 },
        delta_computation,
        ..HedgeConfig::default()
    }
}

#[test]
fn entry_iv_mode_without_iv_is_flagged() {
    use cs_domain::CallPut;
    use cs_pricing::spread_pricer::LegPricing;

    let leg = |expiration| {
        OptionLeg::new(
            "TEST".into(),
            Strike::new(Decimal::new(100, 0)).unwrap(),
            expiration,
            CallPut::Call,
        )
    };
    let trade = StructuredTrade::new(
        "calendar-call",
        StructureKind::Calendar,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(ymd(2025, 1, 31)), LegPosition::Short),
            (leg(ymd(2025, 2, 14)), LegPosition::Long),
        ],
        None,
        false,
    )
    .unwrap();
    let no_iv = |cents, expiration| LegPricing {
        price: PerShare::new(Decimal::new(cents, 2)),
        iv: None,
        greeks: None,
        expiration,
        source: PriceSource::Print,
        conditions: Vec::new(),
    };
    let pricing = CompositePricing::from_legs(vec![
        (no_iv(200, ymd(2025, 1, 31)), LegPosition::Short),
        (no_iv(300, ymd(2025, 2, 14)), LegPosition::Long),
    ]);
    let hedge = hedge_with(DeltaComputation::EntryIV);
    let market = Arc::new(FixedMarket {
        chain: Vec::new(),
        spot: None,
        serves_exit: false,
        within_missing: false,
    });
    let at = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();

    let sim = tokio_test::block_on(simulate_with_hedging_prepriced(
        &trade,
        &CompositePricer::default(),
        OptionDataPorts::from_combined(market.clone()),
        market,
        at,
        at,
        Some(&hedge),
        EntryPricingContext {
            pricing,
            spot: 100.0,
            surface_time: None,
        },
    ))
    .unwrap();

    assert!(sim.hedge_position.is_none());
    assert_eq!(sim.hedge_error.as_deref(), Some("entry IV unavailable"));
}

#[test]
fn entry_hv_unavailable_drops_the_trade() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let market = || FixedMarket {
        chain: chain(entry, &[(ymd(2025, 1, 31), 2.00), (ymd(2025, 2, 14), 3.00)]),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: true,
        within_missing: false,
    };
    let hedged = |mode| ExecutionConfig::new(None).with_hedging(hedge_with(mode));

    match execute_calendar_with(market(), hedged(DeltaComputation::GammaApproximation)) {
        TradeExecutionOutcome::Executed(result) => assert!(result.success),
        TradeExecutionOutcome::Dropped(error) => {
            panic!("gamma hedge dropped: {} {:?}", error.reason, error.details)
        }
    }

    let (reason, details) = dropped_reason(execute_calendar_with(
        market(),
        hedged(DeltaComputation::EntryHV { window: 20 }),
    ));
    assert_eq!(reason, "HEDGE_FAILED");
    assert!(details.contains("entry HV unavailable"), "{details}");
    assert!(details.contains("0 of 21"), "{details}");
}

#[test]
fn pricer_uses_configured_model() {
    let config = BacktestConfig {
        pricing_model: PricingModel::StickyDelta,
        ..BacktestConfig::default()
    };
    let deps = compose_backtest_dependencies(&config, "test").unwrap();
    let composite = CompositePricer::with_pricing_model(deps.pricing_model)
        .with_fill_policy(deps.fill_policy)
        .with_max_bar_age_minutes(deps.max_option_bar_age_minutes);
    assert_eq!(composite.inner().pricing_model(), PricingModel::StickyDelta);
}

#[test]
fn attribution_runs_mechanically_when_zero_rehedges_trigger() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let market = FixedMarket {
        chain: chain(entry, &[(ymd(2025, 1, 31), 2.00), (ymd(2025, 2, 14), 3.00)]),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: true,
        within_missing: false,
    };
    // High delta threshold ensures hedging is enabled in config but 0 rehedges trigger
    let hedge_cfg = HedgeConfig {
        strategy: HedgeStrategy::DeltaThreshold { threshold: 100.0 },
        delta_computation: DeltaComputation::GammaApproximation,
        ..HedgeConfig::default()
    };
    let attr_cfg = AttributionConfig {
        enabled: true,
        vol_source: cs_domain::VolatilitySource::CurrentMarketIV,
        snapshot_times: cs_domain::SnapshotTimes::OpenClose,
    };
    let exec_config = ExecutionConfig::new(None)
        .with_hedging(hedge_cfg)
        .with_attribution(attr_cfg);

    match execute_calendar_with(market, exec_config) {
        TradeExecutionOutcome::Executed(result) => {
            assert!(result.success);
            let hedge = result
                .hedge_position
                .as_ref()
                .expect("hedge position should be attached");
            assert_eq!(
                hedge.rehedge_count(),
                0,
                "expected 0 rehedges for unhedged attribution test"
            );
            let attr = result
                .position_attribution
                .as_ref()
                .expect("attribution must run mechanically even when rehedge_count == 0");
            assert!(!attr.daily.is_empty());
            assert_eq!(attr.total_hedge_delta_pnl, Decimal::ZERO);
            assert_eq!(attr.hedge_efficiency, 0.0);
            assert_eq!(attr.missing_days, 0);
        }
        TradeExecutionOutcome::Dropped(error) => {
            panic!(
                "expected executed trade with attribution, got dropped: {} {:?}",
                error.reason, error.details
            );
        }
    }
}

#[test]
fn partial_entry_greeks_drop_gamma_hedged_trade_with_reason() {
    use cs_analytics::Greeks;
    use cs_domain::CallPut;
    use cs_pricing::spread_pricer::LegPricing;

    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let exit = ymd(2025, 1, 28).and_hms_opt(15, 0, 0).unwrap().and_utc();
    let short_exp = ymd(2025, 1, 31);
    let long_exp = ymd(2025, 2, 14);
    let leg = |expiration| {
        OptionLeg::new(
            "TEST".into(),
            Strike::new(Decimal::new(100, 0)).unwrap(),
            expiration,
            CallPut::Call,
        )
    };
    let trade = StructuredTrade::new(
        "calendar-call",
        StructureKind::Calendar,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(short_exp), LegPosition::Short),
            (leg(long_exp), LegPosition::Long),
        ],
        None,
        false,
    )
    .unwrap();
    let entry_pricing = CompositePricing::from_legs(vec![
        (
            LegPricing {
                price: PerShare::new(Decimal::new(200, 2)),
                iv: Some(0.30),
                greeks: Some(Greeks {
                    delta: 0.5,
                    gamma: 0.02,
                    theta: -0.05,
                    vega: 0.1,
                    rho: 0.0,
                }),
                expiration: short_exp,
                source: PriceSource::Print,
                conditions: Vec::new(),
            },
            LegPosition::Short,
        ),
        (
            LegPricing {
                price: PerShare::new(Decimal::new(300, 2)),
                iv: None,
                greeks: None,
                expiration: long_exp,
                source: PriceSource::Print,
                conditions: Vec::new(),
            },
            LegPosition::Long,
        ),
    ]);
    let market = Arc::new(FixedMarket {
        chain: chain(entry, &[(short_exp, 2.00), (long_exp, 3.00)]),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: true,
        within_missing: false,
    });
    let data = PreparedData {
        spot: SpotPrice::new(Decimal::new(100, 0), entry),
        surface: cs_analytics::IVSurface::new(
            Vec::new(),
            "TEST".into(),
            entry,
            Decimal::new(100, 0),
        ),
        entry_chain: chain(entry, &[(short_exp, 2.00), (long_exp, 3.00)]),
    };
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );
    let exec_config =
        ExecutionConfig::new(None).with_hedging(hedge_with(DeltaComputation::GammaApproximation));

    let outcome = tokio_test::block_on(simulate_and_finalize_trade(
        trade,
        &CompositePricer::default(),
        entry_pricing,
        Some(entry),
        &data,
        OptionDataPorts::from_combined(market.clone()),
        market,
        &exec_config,
        &event,
        entry,
        exit,
        StructureKind::Calendar,
    ))
    .unwrap();
    let (reason, details) = dropped_reason(outcome);
    assert_eq!(reason, "HEDGE_FAILED");
    assert!(
        details.contains("Greeks") || details.contains("delta"),
        "{details}"
    );
}

#[test]
fn entry_iv_attribution_runs_for_hedged_trade() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let market = FixedMarket {
        chain: chain(entry, &[(ymd(2025, 1, 31), 2.00), (ymd(2025, 2, 14), 3.00)]),
        spot: Some(Decimal::new(100, 0)),
        serves_exit: true,
        within_missing: false,
    };
    let hedge_cfg = HedgeConfig {
        strategy: HedgeStrategy::DeltaThreshold { threshold: 100.0 },
        delta_computation: DeltaComputation::GammaApproximation,
        ..HedgeConfig::default()
    };
    let attr_cfg = AttributionConfig {
        enabled: true,
        vol_source: cs_domain::VolatilitySource::EntryIV,
        snapshot_times: cs_domain::SnapshotTimes::OpenClose,
    };
    let exec_config = ExecutionConfig::new(None)
        .with_hedging(hedge_cfg)
        .with_attribution(attr_cfg);

    match execute_calendar_with(market, exec_config) {
        TradeExecutionOutcome::Executed(result) => {
            assert!(result.success);
            let attr = result
                .position_attribution
                .as_ref()
                .expect("EntryIV attribution should run for hedged trade");
            assert!(!attr.daily.is_empty());
            assert_eq!(attr.daily[0].vega_pnl, 0.0);
        }
        TradeExecutionOutcome::Dropped(error) => {
            panic!(
                "expected executed trade with EntryIV attribution, got dropped: {} {:?}",
                error.reason, error.details
            );
        }
    }
}
