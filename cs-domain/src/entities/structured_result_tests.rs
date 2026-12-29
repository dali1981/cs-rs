//! Tests for `StructuredTradeResult` and `LegExecutionRecord`.

use super::*;
use crate::accounting::{HasAccounting, ReturnBasis};
use crate::hedging::{HedgeCapitalBasis, DEFAULT_HEDGE_MARGIN_RATE};
use crate::pnl::ToPnlRecord;
use crate::trading_costs::{ApplyCosts, HasTradingCost, TradeSide, TradingCost};
use chrono::TimeZone;
use rust_decimal_macros::dec;

fn sample_result(
    kind: StructureKind,
    direction: TradeDirection,
    entry_net_cost: Decimal,
    exit_net_cost: Decimal,
    capital_required_val: Option<Decimal>,
    theoretical_max_loss: Option<Decimal>,
) -> StructuredTradeResult {
    let gross_pnl = exit_net_cost - entry_net_cost;
    let front = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
    StructuredTradeResult {
        signal_name: "earnings_pre".to_string(),
        vehicle_id: "iron-butterfly-short".to_string(),
        structure_kind: kind,
        direction,
        option_type: CallPut::Call,
        symbol: "TEST".to_string(),
        earnings_date: Some(NaiveDate::from_ymd_opt(2025, 2, 12).unwrap()),
        earnings_time: Some(EarningsTime::AfterMarketClose),
        entry_time: Utc.with_ymd_and_hms(2025, 2, 11, 20, 55, 0).unwrap(),
        exit_time: Utc.with_ymd_and_hms(2025, 2, 13, 15, 30, 0).unwrap(),
        n_legs: 4,
        center_strike: Some(Strike::new(dec!(100)).unwrap()),
        lower_strike: Some(Strike::new(dec!(90)).unwrap()),
        upper_strike: Some(Strike::new(dec!(110)).unwrap()),
        front_expiry: Some(front),
        back_expiry: None,
        wing_width_abs: Some(PerShare::new(dec!(10))),
        wing_width_pct_spot: Some(10.0),
        is_asymmetric_wings: false,
        surface_features: SurfaceFeatureSnapshot::default(),
        iv_entry: Some(0.45),
        iv_exit: Some(0.30),
        iv_change: Some(-0.15),
        spot_at_entry: 100.0,
        spot_at_exit: 101.0,
        spot_ret_pct: Some(1.0),
        is_0dte_exit: false,
        entry_net_cost: PerContract::new(entry_net_cost),
        exit_net_cost: PerContract::new(exit_net_cost),
        capital_required_val: capital_required_val.map(PerContract::new),
        theoretical_max_loss: theoretical_max_loss.map(PerContract::new),
        has_static_arb_violation: false,
        entry_leg_sources: LegSources::default(),
        exit_leg_sources: LegSources::default(),
        entry_pricing_conditions: Vec::new(),
        exit_pricing_conditions: Vec::new(),
        entry_surface_time: None,
        exit_surface_time: None,
        legs: Vec::new(),
        net_delta: Some(0.01),
        net_gamma: Some(-0.02),
        net_theta: Some(0.10),
        net_vega: Some(-0.15),
        front_vega: Some(-0.15),
        back_vega: None,
        weighted_vega: None,
        gamma_1pct_delta_drift: Some(0.02),
        vega_pct_spot: Some(-0.15),
        theta_pct_spot: Some(0.10),
        gross_pnl: PerContract::new(gross_pnl),
        trading_costs: PerContract::new(Decimal::ZERO),
        pnl: PerContract::new(gross_pnl),
        pnl_pct: Decimal::ZERO,
        ret_on_max_loss_pct: None,
        hedge_position: None,
        hedge_pnl: None,
        total_pnl_with_hedge: None,
        cost_summary: None,
        position_attribution: None,
        bpr_timeline: None,
        daily_marks: None,
        delta_pnl: None,
        gamma_pnl: None,
        theta_pnl: None,
        vega_pnl: None,
        unexplained_pnl: None,
        degraded_enrichments: BTreeSet::new(),
        success: true,
    }
}

#[test]
fn structured_result_accounting_costs_and_pnl_record_credit_trade() {
    // Short iron butterfly: collect $800 credit, close for $500 -> gross +$300, max loss $200
    let mut res = sample_result(
        StructureKind::IronButterfly,
        TradeDirection::Short,
        dec!(-800),
        dec!(-500),
        Some(dec!(200)),
        Some(dec!(200)),
    );
    assert_eq!(res.entry_cash_flow(), dec!(800));
    assert_eq!(res.exit_cash_flow(), dec!(-500));
    assert_eq!(
        res.try_capital_required().unwrap().initial_requirement,
        dec!(200)
    );
    assert_eq!(res.max_loss(), Some(dec!(200)));
    assert_eq!(
        res.return_on_basis(ReturnBasis::MaxLoss),
        Some(1.5) // 300 / 200
    );

    res.apply_costs(TradingCost::slippage(dec!(20), TradeSide::RoundTrip));
    assert_eq!(res.gross_pnl, PerContract::new(dec!(300)));
    assert_eq!(res.trading_costs, PerContract::new(dec!(20)));
    assert_eq!(res.pnl, PerContract::new(dec!(280)));
    assert_eq!(res.pnl_pct, dec!(35)); // 280 / 800 * 100
    assert_eq!(res.ret_on_max_loss_pct, Some(dec!(140))); // 280 / 200 * 100
    assert_eq!(res.cost_summary().unwrap().gross_pnl, dec!(300));

    let rec = res
        .to_pnl_record(HedgeCapitalBasis::PeakMargin, DEFAULT_HEDGE_MARGIN_RATE)
        .unwrap();
    assert_eq!(rec.option_premium, dec!(800));
    assert_eq!(rec.option_pnl, dec!(280));
    assert_eq!(rec.peak_capital, dec!(200));
    assert_eq!(rec.total_pnl(), dec!(280));
}

#[test]
fn leg_pnl_and_return_are_signed_and_scaled_by_qty() {
    let expiry = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
    // entry 2.00, exit 2.50
    let mut long = leg_record(expiry, CallPut::Call, LegPosition::Long, None, None);
    let short = leg_record(expiry, CallPut::Call, LegPosition::Short, None, None);
    assert_eq!(long.gross_pnl(), PerContract::new(dec!(50)));
    assert_eq!(short.gross_pnl(), PerContract::new(dec!(-50)));
    assert_eq!(long.return_pct(), Some(dec!(25)));
    assert_eq!(short.return_pct(), Some(dec!(-25)));
    long.qty = NonZeroU32::new(3).unwrap();
    assert_eq!(long.gross_pnl(), PerContract::new(dec!(150)));
    let mut winner = short;
    winner.exit_price = PerShare::new(dec!(1.5));
    assert_eq!(winner.return_pct(), Some(dec!(25)));
    winner.entry_price = PerShare::ZERO;
    assert_eq!(winner.return_pct(), None);
}

#[test]
fn leg_qty_defaults_to_one_and_rejects_zero() {
    let expiry = NaiveDate::from_ymd_opt(2025, 2, 21).unwrap();
    let leg = leg_record(expiry, CallPut::Put, LegPosition::Long, None, None);
    let mut json = serde_json::to_value(&leg).unwrap();
    json.as_object_mut().unwrap().remove("qty");
    let old: LegExecutionRecord = serde_json::from_value(json.clone()).unwrap();
    assert_eq!(old.qty, NonZeroU32::MIN);
    json["qty"] = 0.into();
    assert!(serde_json::from_value::<LegExecutionRecord>(json).is_err());
}

#[test]
fn is_winner_judges_the_hedged_total() {
    let mut res = sample_result(
        StructureKind::Calendar,
        TradeDirection::Long,
        dec!(400),
        dec!(300),
        Some(dec!(400)),
        None,
    );
    assert!(res.pnl < PerContract::ZERO);
    res.total_pnl_with_hedge = Some(PerContract::new(dec!(50)));
    assert!(res.is_winner());
    res.pnl = PerContract::new(dec!(50));
    res.total_pnl_with_hedge = Some(PerContract::new(dec!(-50)));
    assert!(!res.is_winner());
}

fn leg_record(
    expiration: NaiveDate,
    option_type: CallPut,
    position: LegPosition,
    entry_iv: Option<f64>,
    exit_iv: Option<f64>,
) -> LegExecutionRecord {
    LegExecutionRecord {
        symbol: "TEST".to_string(),
        strike: Strike::new(dec!(100)).unwrap(),
        expiration,
        option_type,
        position,
        qty: NonZeroU32::MIN,
        entry_price: PerShare::new(dec!(2.0)),
        exit_price: PerShare::new(dec!(2.5)),
        entry_iv,
        exit_iv,
        entry_delta: None,
        entry_gamma: None,
        entry_theta: None,
        entry_vega: None,
        entry_source: None,
        exit_source: None,
    }
}

#[test]
fn structured_result_debit_trade_and_calendar_iv_from_legs() {
    let mut res = sample_result(
        StructureKind::Calendar,
        TradeDirection::Long,
        dec!(400),
        dec!(550),
        Some(dec!(400)),
        None,
    );
    let front = res.front_expiry.unwrap();
    let back = NaiveDate::from_ymd_opt(2025, 3, 21).unwrap();
    res.back_expiry = Some(back);
    res.legs = vec![
        leg_record(
            front,
            CallPut::Call,
            LegPosition::Short,
            Some(0.60),
            Some(0.30),
        ),
        leg_record(
            back,
            CallPut::Call,
            LegPosition::Long,
            Some(0.40),
            Some(0.30),
        ),
    ];

    assert_eq!(res.entry_cash_flow(), dec!(-400));
    assert_eq!(res.exit_cash_flow(), dec!(550));
    assert_eq!(
        res.try_capital_required().unwrap().initial_requirement,
        dec!(400)
    );
    assert_eq!(res.max_loss(), None);
    let entry_iv = res.entry_iv().unwrap();
    let exit_iv = res.exit_iv().unwrap();
    assert_eq!(entry_iv.primary, 0.60);
    assert!((entry_iv.ratio.unwrap() - 1.5).abs() < 1e-12);
    assert!((res.entry_iv_ratio().unwrap() - 1.5).abs() < 1e-12);
    assert_eq!(exit_iv.primary, 0.30);
    assert!((exit_iv.ratio.unwrap() - 1.0).abs() < 1e-12);
    let iv_chg = res.iv_change().unwrap();
    assert!((iv_chg.primary_change - (-50.0)).abs() < 1e-12);
    assert!((iv_chg.ratio_change.unwrap() - (-100.0 / 3.0)).abs() < 1e-12);
    assert!(res.is_winner());

    // Missing/non-finite back exit IV forces both entry_iv() and exit_iv() to apples-to-apples single IV,
    // while entry_iv_ratio() remains available for entry-time traded-legs filtering.
    res.legs[1].exit_iv = Some(f64::NAN);
    let entry_single = res.entry_iv().unwrap();
    let exit_single = res.exit_iv().unwrap();
    assert_eq!(entry_single.ratio, None);
    assert_eq!(exit_single.ratio, None);
    assert_eq!(entry_single.primary, 0.45);
    assert_eq!(exit_single.primary, 0.30);
    assert_eq!(res.iv_change().unwrap().ratio_change, None);
    assert!((res.entry_iv_ratio().unwrap() - 1.5).abs() < 1e-12);
}

#[test]
fn structured_result_edge_cases_and_idempotent_costs_with_hedge() {
    use crate::hedging::HedgePosition;

    // entry_net_cost == 0 and theoretical_max_loss == Some(0)
    let mut zero_basis = sample_result(
        StructureKind::Butterfly,
        TradeDirection::Long,
        dec!(0),
        dec!(50),
        Some(dec!(0)),
        Some(dec!(0)),
    );
    zero_basis.apply_costs(TradingCost::zero());
    assert_eq!(zero_basis.pnl, PerContract::new(dec!(50)));
    assert_eq!(zero_basis.pnl_pct, dec!(0));
    assert_eq!(zero_basis.ret_on_max_loss_pct, None);
    assert!(zero_basis.cost_summary().is_none());

    zero_basis.apply_costs(TradingCost::slippage(dec!(10), TradeSide::RoundTrip));
    assert_eq!(zero_basis.gross_pnl, PerContract::new(dec!(50)));
    assert_eq!(zero_basis.trading_costs, PerContract::new(dec!(10)));
    assert_eq!(zero_basis.pnl, PerContract::new(dec!(40)));
    assert_eq!(zero_basis.pnl_pct, dec!(0));
    assert_eq!(zero_basis.ret_on_max_loss_pct, None);

    // Double apply_costs is idempotent and updates total_pnl_with_hedge when hedge_pnl is set.
    let mut res = sample_result(
        StructureKind::IronButterfly,
        TradeDirection::Short,
        dec!(-800),
        dec!(-500),
        Some(dec!(200)),
        Some(dec!(200)),
    );
    res.apply_hedge_results(
        HedgePosition::new(),
        PerContract::new(dec!(25)),
        PerContract::new(dec!(325)),
        None,
    );
    res.apply_costs(TradingCost::slippage(dec!(20), TradeSide::RoundTrip));
    assert_eq!(res.gross_pnl, PerContract::new(dec!(300)));
    assert_eq!(res.pnl, PerContract::new(dec!(280)));
    assert_eq!(
        res.total_pnl_with_hedge,
        Some(dec!(305)).map(PerContract::new)
    );
    assert_eq!(res.ret_on_max_loss_pct, Some(dec!(140)));

    // Re-applying costs uses preserved gross_pnl rather than subtracting twice.
    res.apply_costs(TradingCost::slippage(dec!(30), TradeSide::RoundTrip));
    assert_eq!(res.gross_pnl, PerContract::new(dec!(300)));
    assert_eq!(res.trading_costs, PerContract::new(dec!(30)));
    assert_eq!(res.pnl, PerContract::new(dec!(270)));
    assert_eq!(
        res.total_pnl_with_hedge,
        Some(dec!(295)).map(PerContract::new)
    );
    assert_eq!(res.pnl_pct, dec!(33.75)); // 270 / 800 * 100
    assert_eq!(res.ret_on_max_loss_pct, Some(dec!(135))); // 270 / 200 * 100
    assert_eq!(res.cost_summary().unwrap().gross_pnl, dec!(300));
}

#[test]
fn structured_result_apply_costs_subtracts_hedge_cost_and_checks_unbounded_spot() {
    use crate::hedging::{HedgeAction, HedgePosition};

    let mut position = HedgePosition::new();
    position.add_hedge(HedgeAction {
        timestamp: Utc.with_ymd_and_hms(2025, 2, 12, 15, 0, 0).unwrap(),
        shares: -20,
        spot_price: 100.0,
        delta_before: 0.20,
        delta_after: 0.0,
        cost: dec!(5),
    });
    assert_eq!(position.total_cost, dec!(5));

    let mut res = sample_result(
        StructureKind::IronButterfly,
        TradeDirection::Short,
        dec!(-800),
        dec!(-500),
        Some(dec!(200)),
        Some(dec!(200)),
    );
    // gross = 300, hedge_pnl = 25, hedge_cost = 5 => total_pnl_with_hedge = 320
    res.apply_hedge_results(
        position,
        PerContract::new(dec!(25)),
        PerContract::new(dec!(320)),
        None,
    );
    res.apply_costs(TradingCost::slippage(dec!(20), TradeSide::RoundTrip));
    assert_eq!(res.pnl, PerContract::new(dec!(280)));
    assert_eq!(
        res.total_pnl_with_hedge,
        Some(dec!(300)).map(PerContract::new)
    ); // 280 + 25 - 5

    // Re-apply idempotently with different cost.
    res.apply_costs(TradingCost::slippage(dec!(30), TradeSide::RoundTrip));
    assert_eq!(res.pnl, PerContract::new(dec!(270)));
    assert_eq!(
        res.total_pnl_with_hedge,
        Some(dec!(290)).map(PerContract::new)
    ); // 270 + 25 - 5

    // try_capital_required returns None on zero/non-finite spot for short unbounded trades.
    for kind in [
        StructureKind::Straddle,
        StructureKind::Strangle,
        StructureKind::Calendar,
        StructureKind::CalendarStraddle,
    ] {
        let mut unbounded = sample_result(
            kind,
            TradeDirection::Short,
            dec!(-400),
            dec!(-200),
            Some(dec!(2500)),
            None,
        );
        unbounded.spot_at_entry = 0.0;
        assert!(unbounded.try_capital_required().is_none());
        unbounded.spot_at_entry = f64::NAN;
        assert!(unbounded.try_capital_required().is_none());
        unbounded.spot_at_entry = 100.0;
        assert!(unbounded.try_capital_required().is_some());
    }

    // Defined-risk short iron butterfly still succeeds with spot = 0 when capital is known.
    let mut defined = sample_result(
        StructureKind::IronButterfly,
        TradeDirection::Short,
        dec!(-800),
        dec!(-500),
        Some(dec!(200)),
        Some(dec!(200)),
    );
    defined.spot_at_entry = 0.0;
    assert!(defined.try_capital_required().is_some());

    // Missing capital_required_val returns None from try_capital_required() and return_on_capital(),
    // while to_accounting() keeps the trade with capital_required = None (no credit fallback, no dropped trade).
    defined.capital_required_val = None;
    assert!(defined.try_capital_required().is_none());
    assert_eq!(defined.return_on_capital(), None);
    let acct = defined.to_accounting();
    assert!(acct.capital_required.is_none());
    assert_eq!(acct.return_on_capital, None);
    assert_eq!(acct.return_on_basis(ReturnBasis::Premium), Some(0.375));
}

#[test]
fn trade_result_gross_identity_for_long_and_short_structured_results() {
    let assert_gross = |label: &str, r: &dyn TradeResult, expected_entry_sign: i8| {
        if expected_entry_sign > 0 {
            assert!(
                r.entry_cost() > Decimal::ZERO,
                "{label}: entry_cost must be > 0"
            );
        } else {
            assert!(
                r.entry_cost() < Decimal::ZERO,
                "{label}: entry_cost must be < 0"
            );
        }
        assert_eq!(
            r.exit_value() - r.entry_cost(),
            r.pnl(),
            "{label}: gross identity exit_value - entry_cost == pnl"
        );
    };

    let long_res = sample_result(
        StructureKind::Straddle,
        TradeDirection::Long,
        dec!(400),
        dec!(550),
        Some(dec!(400)),
        Some(dec!(400)),
    );
    let short_res = sample_result(
        StructureKind::Straddle,
        TradeDirection::Short,
        dec!(-400),
        dec!(-250),
        Some(dec!(2500)),
        None,
    );
    assert_gross("structured long", &long_res, 1);
    assert_gross("structured short", &short_res, -1);
}
