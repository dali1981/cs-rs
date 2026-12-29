//! BPR context construction and exit-spot degradation tests.

use super::fixtures_tests::*;
use super::*;
use cs_position::HedgedSimulationOutput;
use cs_pricing::composite_pricer::{CompositePricer, CompositePricing};

fn sim_output(
    entry: DateTime<Utc>,
    exit: DateTime<Utc>,
    exit_spot: f64,
) -> HedgedSimulationOutput<CompositePricing> {
    HedgedSimulationOutput {
        entry_pricing: CompositePricing::from_legs(Vec::new()),
        exit_pricing: CompositePricing::from_legs(Vec::new()),
        entry_spot: 100.0,
        exit_spot,
        entry_time: entry,
        exit_time: exit,
        entry_surface_time: None,
        exit_surface_time: exit,
        hedge_position: None,
        hedge_error: None,
    }
}

#[test]
fn build_bpr_contexts_omits_exit_and_reports_error_when_exit_spot_is_non_convertible() {
    let entry = ymd(2025, 1, 27).and_hms_opt(20, 55, 0).unwrap().and_utc();
    let exit = ymd(2025, 1, 30).and_hms_opt(20, 45, 0).unwrap().and_utc();
    let entry_context = || BprPricingContext {
        ts: entry,
        spot: Decimal::new(100, 0),
        pricing: CompositePricing::from_legs(Vec::new()),
    };

    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let built = build_bpr_contexts(entry_context(), &sim_output(entry, exit, bad));
        assert_eq!(built.contexts.len(), 1, "exit_spot={bad}");
        assert!(built.exit_spot_error.is_some(), "exit_spot={bad}");
    }

    let built = build_bpr_contexts(entry_context(), &sim_output(entry, exit, 105.5));
    assert_eq!(built.contexts.len(), 2);
    assert_eq!(built.contexts[1].ts, exit);
    assert_eq!(built.contexts[1].spot, Decimal::new(1055, 1));
    assert!(built.exit_spot_error.is_none());

    let built = build_bpr_contexts(entry_context(), &sim_output(entry, entry, f64::NAN));
    assert_eq!(built.contexts.len(), 1);
    assert!(built.exit_spot_error.is_none());
}

#[test]
fn attach_bpr_timeline_marks_degraded_when_exit_spot_error_is_present() {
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
    let bpr = build_bpr_contexts(
        BprPricingContext {
            ts: entry,
            spot: Decimal::new(100, 0),
            pricing: entry_pricing,
        },
        &sim_output(entry, exit, f64::NAN),
    );
    let options = StubOptionsRepo::new().with_at_time(move |_, _| Ok(bars.clone()));
    let spot_ok =
        StubEquityRepo::new().with_spot(|_, time| Ok(SpotPrice::new(Decimal::new(100, 0), time)));
    let spot_missing = StubEquityRepo::new().with_spot(|_, _| not_found());

    let run = |equity: &StubEquityRepo, mode: MarginMode| {
        let exec_config = ExecutionConfig::new(None).with_margin_config(MarginConfig {
            mode,
            ..MarginConfig::default()
        });
        let mut result = trade.to_result(
            bpr.contexts[0].pricing.clone(),
            bpr.contexts[0].pricing.clone(),
            &cs_position::SimulationOutput::new(entry, exit, 100.0, 100.0, None, exit),
            None,
        );
        tokio_test::block_on(enrichment::attach_bpr_timeline(
            &mut result,
            &trade,
            &pricer,
            &options,
            equity,
            entry,
            exit,
            Some(&bpr.contexts),
            bpr.exit_spot_error.as_deref(),
            &exec_config,
        ));
        result
    };

    for (equity, snapshots) in [(&spot_missing, 1), (&spot_ok, 2)] {
        let result = run(equity, MarginMode::RegT);
        assert_eq!(
            result.bpr_timeline.as_ref().unwrap().snapshots.len(),
            snapshots
        );
        assert_eq!(
            result.degraded_enrichments,
            [EnrichmentDegradation::BprTimelinePartial].into()
        );
    }
    assert!(run(&spot_ok, MarginMode::Off)
        .degraded_enrichments
        .is_empty());
}
