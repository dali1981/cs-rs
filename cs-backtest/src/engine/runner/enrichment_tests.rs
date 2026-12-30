//! Enrichment degradation and pricing-model attribution tests.

use super::fixtures_tests::*;
use super::*;
use chrono::NaiveDate;
use cs_analytics::PricingModel;
use cs_domain::OptionDataPorts;
use cs_pricing::composite_pricer::CompositePricer;

#[test]
fn app13_degraded_bpr_attribution_and_daily_marks_are_recorded_on_result() {
    use cs_domain::testing::{StubEquityRepo, StubOptionsRepo};

    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let exit = ymd(2025, 1, 30).and_hms_opt(20, 45, 0).unwrap().and_utc();
    let short_exp = ymd(2025, 2, 7);
    let long_exp = ymd(2025, 2, 21);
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
            (leg(short_exp), LegPosition::Short),
            (leg(long_exp), LegPosition::Long),
        ],
        None,
        false,
    )
    .unwrap();
    let bars = chain(entry, &[(short_exp, 2.00), (long_exp, 3.00)]);
    let pricer = CompositePricer::default();
    let entry_pricing = pricer.price(&trade, &bars, 100.0, entry, None).unwrap();
    let data = PreparedData {
        spot: SpotPrice::new(Decimal::new(100, 0), entry),
        surface: cs_analytics::IVSurface::new(
            Vec::new(),
            "TEST".into(),
            entry,
            Decimal::new(100, 0),
        ),
        entry_chain: bars.clone(),
    };
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );
    let exec_config = ExecutionConfig::new(None)
        .with_margin_config(MarginConfig {
            mode: MarginMode::RegT,
            ..MarginConfig::default()
        })
        .with_hedging(HedgeConfig {
            strategy: HedgeStrategy::DeltaThreshold { threshold: 100.0 },
            delta_computation: DeltaComputation::GammaApproximation,
            ..HedgeConfig::default()
        })
        .with_attribution(AttributionConfig {
            enabled: true,
            vol_source: cs_domain::VolatilitySource::CurrentMarketIV,
            snapshot_times: cs_domain::SnapshotTimes::OpenClose,
        })
        .with_capture_daily_marks(true);
    let equity: Arc<dyn EquityDataRepository> =
        Arc::new(StubEquityRepo::constant_spot(Decimal::new(100, 0)));

    // Case 1: Intermediate day missing -> DailyMarksPartial + AttributionPartial
    let partial_bars = bars.clone();
    let partial_after = bars.clone();
    let missing_day = ymd(2025, 1, 28);
    let options_partial = Arc::new(
        StubOptionsRepo::new()
            .with_at_time(move |_, time| {
                if time.date_naive() == missing_day {
                    not_found()
                } else {
                    Ok(partial_bars.clone())
                }
            })
            .with_at_or_after(move |_, time, _| Ok((partial_after.clone(), time))),
    );
    let outcome = tokio_test::block_on(simulate_and_finalize_trade(
        trade.clone(),
        &pricer,
        entry_pricing.clone(),
        Some(entry),
        &data,
        OptionDataPorts::from_combined(options_partial),
        Arc::clone(&equity),
        &exec_config,
        &event,
        entry,
        exit,
        StructureKind::Calendar,
    ))
    .unwrap();
    let TradeExecutionOutcome::Executed(res) = outcome else {
        let TradeExecutionOutcome::Dropped(err) = outcome else {
            unreachable!()
        };
        panic!(
            "expected executed trade (case 1), got drop: {} {:?}",
            err.reason, err.details
        );
    };
    assert!(
        res.degraded_enrichments
            .contains(&EnrichmentDegradation::AttributionPartial),
        "expected AttributionPartial in {:?}",
        res.degraded_enrichments
    );
    assert!(
        res.degraded_enrichments
            .contains(&EnrichmentDegradation::DailyMarksPartial),
        "expected DailyMarksPartial in {:?}",
        res.degraded_enrichments
    );
    let json = serde_json::to_value(&res).unwrap();
    let tags: Vec<String> = json["degraded_enrichments"]
        .as_array()
        .expect("degraded_enrichments must be serialized when non-empty")
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert!(
        tags.contains(&"attribution_partial".to_string()),
        "{tags:?}"
    );
    assert!(
        tags.contains(&"daily_marks_partial".to_string()),
        "{tags:?}"
    );

    // Case 2: All non-entry/exit option fetches fail -> AttributionFailed
    let failed_bars = bars.clone();
    let failed_after = bars.clone();
    let options_failed = Arc::new(
        StubOptionsRepo::new()
            .with_at_time(move |_, time| {
                if time != entry && time != exit {
                    Err(RepositoryError::NotFound("no intermediate chain".into()))
                } else {
                    Ok(failed_bars.clone())
                }
            })
            .with_at_or_after(move |_, time, _| Ok((failed_after.clone(), time))),
    );
    let outcome2 = tokio_test::block_on(simulate_and_finalize_trade(
        trade.clone(),
        &pricer,
        entry_pricing.clone(),
        Some(entry),
        &data,
        OptionDataPorts::from_combined(options_failed),
        equity,
        &exec_config,
        &event,
        entry,
        exit,
        StructureKind::Calendar,
    ))
    .unwrap();
    let TradeExecutionOutcome::Executed(res2) = outcome2 else {
        let TradeExecutionOutcome::Dropped(err) = outcome2 else {
            unreachable!()
        };
        panic!(
            "expected executed trade (case 2), got drop: {} {:?}",
            err.reason, err.details
        );
    };
    assert!(
        res2.degraded_enrichments
            .contains(&EnrichmentDegradation::AttributionFailed),
        "expected AttributionFailed in {:?}",
        res2.degraded_enrichments
    );
    let json2 = serde_json::to_value(&res2).unwrap();
    let tags2: Vec<String> = json2["degraded_enrichments"]
        .as_array()
        .expect("degraded_enrichments must be serialized when attribution fails")
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    assert!(
        tags2.contains(&"attribution_failed".to_string()),
        "{tags2:?}"
    );

    // Case 3: BPR build skips a hedge timestamp where options fail -> BprTimelinePartial
    let hedge_ts = ymd(2025, 1, 28).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let bpr_bars = bars.clone();
    let bpr_after = bars;
    let bpr_options = StubOptionsRepo::new()
        .with_at_time(move |_, time| {
            if time == hedge_ts {
                Err(RepositoryError::Storage("bpr options failure".into()))
            } else {
                Ok(bpr_bars.clone())
            }
        })
        .with_at_or_after(move |_, time, _| Ok((bpr_after.clone(), time)));
    let bpr_equity = StubEquityRepo::new().with_spot(move |_, time| {
        let spot = if time == hedge_ts {
            Decimal::new(115, 0)
        } else {
            Decimal::new(100, 0)
        };
        Ok(SpotPrice::new(spot, time))
    });
    let mut hedge = HedgePosition::new();
    hedge.add_hedge(HedgeAction {
        timestamp: hedge_ts,
        shares: -10,
        spot_price: 115.0,
        delta_before: 0.1,
        delta_after: 0.0,
        cost: Decimal::ZERO,
    });
    let mut bpr_res = res;
    bpr_res.degraded_enrichments.clear();
    bpr_res.hedge_position = Some(hedge);
    tokio_test::block_on(enrichment::attach_bpr_timeline(
        &mut bpr_res,
        &trade,
        &pricer,
        &bpr_options,
        &bpr_equity,
        entry,
        exit,
        None,
        None,
        &exec_config,
    ));
    assert!(
        bpr_res
            .degraded_enrichments
            .contains(&EnrichmentDegradation::BprTimelinePartial),
        "expected BprTimelinePartial in {:?}",
        bpr_res.degraded_enrichments
    );
}

#[test]
fn unhedged_simulate_and_finalize_runs_attribution_and_records_failure() {
    use cs_domain::testing::{StubEquityRepo, StubOptionsRepo};

    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let exit = ymd(2025, 1, 30).and_hms_opt(20, 45, 0).unwrap().and_utc();
    let short_exp = ymd(2025, 2, 7);
    let long_exp = ymd(2025, 2, 21);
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
            (leg(short_exp), LegPosition::Short),
            (leg(long_exp), LegPosition::Long),
        ],
        None,
        false,
    )
    .unwrap();
    let bars = chain(entry, &[(short_exp, 2.00), (long_exp, 3.00)]);
    let pricer = CompositePricer::default();
    let entry_pricing = pricer.price(&trade, &bars, 100.0, entry, None).unwrap();
    let data = PreparedData {
        spot: SpotPrice::new(Decimal::new(100, 0), entry),
        surface: cs_analytics::IVSurface::new(
            Vec::new(),
            "TEST".into(),
            entry,
            Decimal::new(100, 0),
        ),
        entry_chain: bars.clone(),
    };
    let event = EarningsEvent::new(
        "TEST".into(),
        ymd(2025, 1, 28),
        EarningsTime::BeforeMarketOpen,
    );
    let exec_config = ExecutionConfig::new(None)
        .with_margin_config(MarginConfig {
            mode: MarginMode::Off,
            ..MarginConfig::default()
        })
        .with_attribution(AttributionConfig {
            enabled: true,
            vol_source: cs_domain::VolatilitySource::CurrentMarketIV,
            snapshot_times: cs_domain::SnapshotTimes::OpenClose,
        });
    let equity: Arc<dyn EquityDataRepository> =
        Arc::new(StubEquityRepo::constant_spot(Decimal::new(100, 0)));

    // Healthy unhedged attribution populates position_attribution.
    let ok_bars = bars.clone();
    let ok_after = bars.clone();
    let ok_options = Arc::new(
        StubOptionsRepo::new()
            .with_at_time(move |_, _| Ok(ok_bars.clone()))
            .with_at_or_after(move |_, time, _| Ok((ok_after.clone(), time))),
    );
    let TradeExecutionOutcome::Executed(ok_res) =
        tokio_test::block_on(simulate_and_finalize_trade(
            trade.clone(),
            &pricer,
            entry_pricing.clone(),
            Some(entry),
            &data,
            OptionDataPorts::from_combined(ok_options),
            Arc::clone(&equity),
            &exec_config,
            &event,
            entry,
            exit,
            StructureKind::Calendar,
        ))
        .unwrap()
    else {
        panic!("expected executed unhedged trade with attribution");
    };
    assert!(ok_res.hedge_position.is_none());
    let attr = ok_res
        .position_attribution
        .as_ref()
        .expect("unhedged attribution should populate directly in runner");
    assert!(!attr.daily.is_empty());
    assert!(ok_res.degraded_enrichments.is_empty());

    // Storage failure during attribution records AttributionFailed on unhedged result.
    let fail_after = bars;
    let fail_options = Arc::new(
        StubOptionsRepo::new()
            .with_at_time(move |_, _| Err(RepositoryError::Storage("corrupt options".into())))
            .with_at_or_after(move |_, time, _| Ok((fail_after.clone(), time))),
    );
    let TradeExecutionOutcome::Executed(fail_res) =
        tokio_test::block_on(simulate_and_finalize_trade(
            trade,
            &pricer,
            entry_pricing,
            Some(entry),
            &data,
            OptionDataPorts::from_combined(fail_options),
            equity,
            &exec_config,
            &event,
            entry,
            exit,
            StructureKind::Calendar,
        ))
        .unwrap()
    else {
        panic!("expected executed unhedged trade with degraded attribution");
    };
    assert!(fail_res.hedge_position.is_none());
    assert!(fail_res.position_attribution.is_none());
    assert_eq!(
        fail_res.degraded_enrichments,
        std::collections::BTreeSet::from([EnrichmentDegradation::AttributionFailed])
    );
}

/// Spot differs at the option print minute, so sticky strike and sticky moneyness disagree.
struct SpotAtPrint(DateTime<Utc>);

#[async_trait::async_trait]
impl EquityDataRepository for SpotAtPrint {
    async fn get_spot_price(
        &self,
        _: &str,
        time: DateTime<Utc>,
    ) -> Result<SpotPrice, RepositoryError> {
        let spot = if time == self.0 { 98 } else { 100 };
        Ok(SpotPrice::new(Decimal::new(spot, 0), time))
    }
    async fn get_bars(&self, _: &str, _: NaiveDate) -> Result<Vec<EquityBar>, RepositoryError> {
        not_found()
    }
}

#[test]
fn attribution_follows_the_run_pricing_model() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let exit = ymd(2025, 1, 28).and_hms_opt(20, 45, 0).unwrap().and_utc();
    let printed = ymd(2025, 1, 27).and_hms_opt(14, 30, 0).unwrap().and_utc();
    let (front, back) = (ymd(2025, 1, 31), ymd(2025, 2, 14));
    // Traded strike (100) prints first; the 95 strike prints a minute later at another spot.
    let later = printed + chrono::Duration::minutes(1);
    let skewed = [
        (95, front, 6.0, later),
        (100, front, 2.0, printed),
        (95, back, 7.5, later),
        (100, back, 3.5, printed),
    ]
    .map(|(strike, expiration, close, at)| OptionBar {
        strike: f64::from(strike),
        expiration,
        option_type: CallPut::Call,
        close: Some(close),
        timestamp: Some(at),
    })
    .to_vec();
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
            (leg(front), LegPosition::Short),
            (leg(back), LegPosition::Long),
        ],
        None,
        false,
    )
    .unwrap();
    let exec_config = ExecutionConfig::new(None).with_attribution(AttributionConfig {
        enabled: true,
        vol_source: cs_domain::VolatilitySource::CurrentMarketIV,
        snapshot_times: cs_domain::SnapshotTimes::OpenClose,
    });

    let iv_open = |model: PricingModel| {
        let flat = FixedMarket {
            chain: chain(entry, &[(front, 2.00), (back, 3.00)]),
            spot: Some(Decimal::new(100, 0)),
            serves_exit: true,
            within_missing: false,
        };
        let TradeExecutionOutcome::Executed(mut result) = execute_calendar(flat.clone()) else {
            panic!("calendar should execute");
        };
        let market = FixedMarket {
            chain: skewed.clone(),
            ..flat
        };
        tokio_test::block_on(enrichment::attach_post_trade_enrichments(
            &mut result,
            &trade,
            &CompositePricer::with_pricing_model(model),
            Arc::new(market),
            Arc::new(SpotAtPrint(printed)),
            enrichment::PostTradeEnrichmentContext {
                bpr_contexts: &[],
                scheduled_entry_time: entry,
                scheduled_exit_time: exit,
                sim_entry_time: entry,
                sim_exit_time: exit,
                sim_entry_spot: 100.0,
                sim_exit_spot: 100.0,
                bpr_exit_spot_error: None,
            },
            &exec_config,
        ));
        result.position_attribution.expect("attribution").daily[0].iv_open
    };

    let strike = iv_open(PricingModel::StickyStrike);
    let moneyness = iv_open(PricingModel::StickyMoneyness);
    assert!(
        (strike - moneyness).abs() > 1e-6,
        "sticky strike {strike} vs sticky moneyness {moneyness}"
    );
}
