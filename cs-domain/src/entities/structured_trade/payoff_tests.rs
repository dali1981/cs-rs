//! `StructuredTrade` max-loss and terminal P&L bound tests.

use super::validation_tests::{leg, structured, ymd};
use super::*;
use rust_decimal_macros::dec;

#[test]
fn piecewise_linear_max_loss_across_all_structures() {
    let front = ymd(2025, 2, 21);
    let back = ymd(2025, 3, 21);

    // Symmetric long call butterfly (90/100/110), debit $2
    let bfly_call_long = StandardButterfly::new(
        leg(dec!(90), front, CallPut::Call),
        leg(dec!(100), front, CallPut::Call),
        leg(dec!(110), front, CallPut::Call),
        true,
    )
    .unwrap();
    let trade = structured(
        "butterfly-call-long",
        StructureKind::Butterfly,
        TradeDirection::Long,
        CallPut::Call,
        bfly_call_long
            .legs()
            .into_iter()
            .map(|(l, p)| (l.clone(), p))
            .collect(),
    );
    assert_eq!(
        trade.theoretical_max_loss_per_share(PerShare::new(dec!(2))),
        Some(dec!(2)).map(PerShare::new)
    );
    assert_eq!(trade.center_strike(), Some(Strike::new(dec!(100)).unwrap()));
    assert_eq!(trade.lower_strike(), Some(Strike::new(dec!(90)).unwrap()));
    assert_eq!(trade.upper_strike(), Some(Strike::new(dec!(110)).unwrap()));
    assert_eq!(trade.structure_kind, StructureKind::Butterfly);

    // Impossible credit (-$1) on long call butterfly: unclamped min PnL = +$1 > 0
    assert_eq!(
        trade.unclamped_min_terminal_pnl_per_share(PerShare::new(dec!(-1))),
        Some(dec!(1)).map(PerShare::new)
    );
    assert_eq!(
        trade.theoretical_max_loss_per_share(PerShare::new(dec!(-1))),
        Some(dec!(0)).map(PerShare::new)
    );

    // Asymmetric short put butterfly (90/100/115), credit $4 => entry_net_cost = -4
    // At S=100: 115P=15, 100P=0, 90P=0 => terminal value = -15.
    // At S=0: -90 + 200 - 115 = -5; at S=115: 0. Min PnL = -15 - (-4) = -11.
    let bfly_put_short = StandardButterfly::new(
        leg(dec!(90), front, CallPut::Put),
        leg(dec!(100), front, CallPut::Put),
        leg(dec!(115), front, CallPut::Put),
        false,
    )
    .unwrap();
    let trade = structured(
        "butterfly-put-short",
        StructureKind::Butterfly,
        TradeDirection::Short,
        CallPut::Put,
        bfly_put_short
            .legs()
            .into_iter()
            .map(|(l, p)| (l.clone(), p))
            .collect(),
    );
    assert_eq!(
        trade.theoretical_max_loss_per_share(PerShare::new(dec!(-4))),
        Some(dec!(11)).map(PerShare::new)
    );

    // Asymmetric short iron butterfly (90/100/115), credit $6 => max loss = 15 - 6 = $9
    let ib_short = structured(
        "iron-butterfly-short",
        StructureKind::IronButterfly,
        TradeDirection::Short,
        CallPut::Call,
        vec![
            (leg(dec!(100), front, CallPut::Call), LegPosition::Short),
            (leg(dec!(100), front, CallPut::Put), LegPosition::Short),
            (leg(dec!(115), front, CallPut::Call), LegPosition::Long),
            (leg(dec!(90), front, CallPut::Put), LegPosition::Long),
        ],
    );
    assert_eq!(
        ib_short.theoretical_max_loss_per_share(PerShare::new(dec!(-6))),
        Some(dec!(9)).map(PerShare::new)
    );

    // Asymmetric long iron butterfly (90/100/115), debit $6 => max loss = $6
    let ib_long = structured(
        "iron-butterfly-long",
        StructureKind::IronButterfly,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(dec!(100), front, CallPut::Call), LegPosition::Long),
            (leg(dec!(100), front, CallPut::Put), LegPosition::Long),
            (leg(dec!(115), front, CallPut::Call), LegPosition::Short),
            (leg(dec!(90), front, CallPut::Put), LegPosition::Short),
        ],
    );
    assert_eq!(
        ib_long.theoretical_max_loss_per_share(PerShare::new(dec!(6))),
        Some(dec!(6)).map(PerShare::new)
    );

    // Bull call debit vertical (100/110), debit $4 => max loss = $4
    let bull_call = structured(
        "vertical-call-long",
        StructureKind::Vertical,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(dec!(100), front, CallPut::Call), LegPosition::Long),
            (leg(dec!(110), front, CallPut::Call), LegPosition::Short),
        ],
    );
    assert_eq!(
        bull_call.theoretical_max_loss_per_share(PerShare::new(dec!(4))),
        Some(dec!(4)).map(PerShare::new)
    );
    assert_eq!(bull_call.structure_kind, StructureKind::Vertical);

    // Bear call credit vertical (100/110), credit $4 => max loss = $6
    let bear_call = structured(
        "vertical-call-short",
        StructureKind::Vertical,
        TradeDirection::Short,
        CallPut::Call,
        vec![
            (leg(dec!(100), front, CallPut::Call), LegPosition::Short),
            (leg(dec!(110), front, CallPut::Call), LegPosition::Long),
        ],
    );
    assert_eq!(
        bear_call.theoretical_max_loss_per_share(PerShare::new(dec!(-4))),
        Some(dec!(6)).map(PerShare::new)
    );

    // Bear put debit vertical (100/90), debit $3.50 => max loss = $3.50
    let bear_put = structured(
        "vertical-put-long",
        StructureKind::Vertical,
        TradeDirection::Long,
        CallPut::Put,
        vec![
            (leg(dec!(100), front, CallPut::Put), LegPosition::Long),
            (leg(dec!(90), front, CallPut::Put), LegPosition::Short),
        ],
    );
    assert_eq!(
        bear_put.theoretical_max_loss_per_share(PerShare::new(dec!(3.5))),
        Some(dec!(3.5)).map(PerShare::new)
    );

    // Bull put credit vertical (100/90), credit $3.50 => max loss = $6.50
    let bull_put = structured(
        "vertical-put-short",
        StructureKind::Vertical,
        TradeDirection::Short,
        CallPut::Put,
        vec![
            (leg(dec!(100), front, CallPut::Put), LegPosition::Short),
            (leg(dec!(90), front, CallPut::Put), LegPosition::Long),
        ],
    );
    assert_eq!(
        bull_put.theoretical_max_loss_per_share(PerShare::new(dec!(-3.5))),
        Some(dec!(6.5)).map(PerShare::new)
    );

    // Long straddle debit $8 => max loss = $8; short straddle => unbounded (None)
    let long_straddle = structured(
        "straddle-long",
        StructureKind::Straddle,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(dec!(100), front, CallPut::Call), LegPosition::Long),
            (leg(dec!(100), front, CallPut::Put), LegPosition::Long),
        ],
    );
    assert_eq!(
        long_straddle.theoretical_max_loss_per_share(PerShare::new(dec!(8))),
        Some(dec!(8)).map(PerShare::new)
    );
    assert_eq!(long_straddle.lower_strike(), None);
    assert_eq!(long_straddle.upper_strike(), None);

    let short_straddle = structured(
        "straddle-short",
        StructureKind::Straddle,
        TradeDirection::Short,
        CallPut::Call,
        vec![
            (leg(dec!(100), front, CallPut::Call), LegPosition::Short),
            (leg(dec!(100), front, CallPut::Put), LegPosition::Short),
        ],
    );
    assert_eq!(
        short_straddle.theoretical_max_loss_per_share(PerShare::new(dec!(-8))),
        None
    );

    // Long / short strangles (90P/110C)
    let long_strangle = structured(
        "strangle-long",
        StructureKind::Strangle,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(dec!(110), front, CallPut::Call), LegPosition::Long),
            (leg(dec!(90), front, CallPut::Put), LegPosition::Long),
        ],
    );
    assert_eq!(
        long_strangle.theoretical_max_loss_per_share(PerShare::new(dec!(5))),
        Some(dec!(5)).map(PerShare::new)
    );

    let short_strangle = structured(
        "strangle-short",
        StructureKind::Strangle,
        TradeDirection::Short,
        CallPut::Call,
        vec![
            (leg(dec!(110), front, CallPut::Call), LegPosition::Short),
            (leg(dec!(90), front, CallPut::Put), LegPosition::Short),
        ],
    );
    assert_eq!(
        short_strangle.theoretical_max_loss_per_share(PerShare::new(dec!(-5))),
        None
    );

    // Asymmetric long call butterfly (90/100/115), debit $2
    // At S=115: (115-90) - 2*(115-100) + 0 = -5; min PnL = -5 - 2 = -7 => max loss = $7.
    let asym_call_long = StandardButterfly::new(
        leg(dec!(90), front, CallPut::Call),
        leg(dec!(100), front, CallPut::Call),
        leg(dec!(115), front, CallPut::Call),
        true,
    )
    .unwrap();
    let asym_call_trade = structured(
        "butterfly-call-long-asym",
        StructureKind::Butterfly,
        TradeDirection::Long,
        CallPut::Call,
        asym_call_long
            .legs()
            .into_iter()
            .map(|(l, p)| (l.clone(), p))
            .collect(),
    );
    assert_eq!(
        asym_call_trade.theoretical_max_loss_per_share(PerShare::new(dec!(2))),
        Some(dec!(7)).map(PerShare::new)
    );

    // Asymmetric long put butterfly (85/100/110), debit $2
    // At S=0: 85 - 200 + 110 = -5; at S=85: -30 + 25 = -5; min PnL = -5 - 2 = -7 => max loss = $7.
    let asym_put_long = StandardButterfly::new(
        leg(dec!(85), front, CallPut::Put),
        leg(dec!(100), front, CallPut::Put),
        leg(dec!(110), front, CallPut::Put),
        true,
    )
    .unwrap();
    let asym_put_trade = structured(
        "butterfly-put-long-asym",
        StructureKind::Butterfly,
        TradeDirection::Long,
        CallPut::Put,
        asym_put_long
            .legs()
            .into_iter()
            .map(|(l, p)| (l.clone(), p))
            .collect(),
    );
    assert_eq!(
        asym_put_trade.theoretical_max_loss_per_share(PerShare::new(dec!(2))),
        Some(dec!(7)).map(PerShare::new)
    );

    // Short iron butterfly with impossible credit > wider wing ($18 > $15) => unclamped +3, max loss 0.
    assert_eq!(
        ib_short.unclamped_min_terminal_pnl_per_share(PerShare::new(dec!(-18))),
        Some(dec!(3)).map(PerShare::new)
    );
    assert_eq!(
        ib_short.theoretical_max_loss_per_share(PerShare::new(dec!(-18))),
        Some(dec!(0)).map(PerShare::new)
    );

    // Overpaid long vertical (debit $12 > width $10) => max loss = $12, max PnL = -$2.
    assert_eq!(
        bull_call.theoretical_max_loss_per_share(PerShare::new(dec!(12))),
        Some(dec!(12)).map(PerShare::new)
    );
    assert_eq!(
        bull_call.unclamped_max_terminal_pnl_per_share(PerShare::new(dec!(12))),
        Some(dec!(-2)).map(PerShare::new)
    );
    assert_eq!(
        long_straddle.unclamped_max_terminal_pnl_per_share(PerShare::new(dec!(8))),
        None
    );
    assert_eq!(
        short_straddle.unclamped_max_terminal_pnl_per_share(PerShare::new(dec!(0))),
        Some(dec!(0)).map(PerShare::new)
    );
    assert_eq!(
        asym_call_trade.unclamped_min_terminal_pnl_per_share(PerShare::new(dec!(0))),
        Some(dec!(-5)).map(PerShare::new)
    );
    assert_eq!(
        asym_call_trade.unclamped_max_terminal_pnl_per_share(PerShare::new(dec!(12))),
        Some(dec!(-2)).map(PerShare::new)
    );

    // Multi-expiry calendar => None
    let calendar = structured(
        "calendar-call",
        StructureKind::Calendar,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(dec!(100), front, CallPut::Call), LegPosition::Short),
            (leg(dec!(100), back, CallPut::Call), LegPosition::Long),
        ],
    );
    assert!(calendar.is_multi_expiry());
    assert_eq!(calendar.front_expiry(), Some(front));
    assert_eq!(calendar.back_expiry(), Some(back));
    assert_eq!(
        calendar.theoretical_max_loss_per_share(PerShare::new(dec!(2))),
        None
    );
    assert_eq!(
        calendar.unclamped_min_terminal_pnl_per_share(PerShare::new(dec!(2))),
        None
    );
    assert_eq!(
        calendar.unclamped_max_terminal_pnl_per_share(PerShare::new(dec!(2))),
        None
    );

    // Multi-expiry calendar straddle => None
    let cal_straddle = structured(
        "calendar-straddle",
        StructureKind::CalendarStraddle,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(dec!(100), front, CallPut::Call), LegPosition::Short),
            (leg(dec!(100), front, CallPut::Put), LegPosition::Short),
            (leg(dec!(100), back, CallPut::Call), LegPosition::Long),
            (leg(dec!(100), back, CallPut::Put), LegPosition::Long),
        ],
    );
    assert!(cal_straddle.is_multi_expiry());
    assert_eq!(
        cal_straddle.theoretical_max_loss_per_share(PerShare::new(dec!(3))),
        None
    );
    assert_eq!(
        cal_straddle.unclamped_min_terminal_pnl_per_share(PerShare::new(dec!(3))),
        None
    );
}

#[test]
fn four_strike_condor_and_iron_condor_payoff() {
    let exp = ymd(2025, 3, 21);

    // Valid symmetric long call condor supplied out of strike order
    let long_call_condor = StructuredTrade::new(
        "condor-call-long",
        StructureKind::Condor,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(dec!(105), exp, CallPut::Call), LegPosition::Short),
            (leg(dec!(90), exp, CallPut::Call), LegPosition::Long),
            (leg(dec!(110), exp, CallPut::Call), LegPosition::Long),
            (leg(dec!(95), exp, CallPut::Call), LegPosition::Short),
        ],
        Some(PerShare::new(dec!(5))),
        false,
    )
    .unwrap();
    assert_eq!(long_call_condor.center_strike(), None);
    assert_eq!(
        long_call_condor.lower_strike(),
        Some(Strike::new(dec!(90)).unwrap())
    );
    assert_eq!(
        long_call_condor.upper_strike(),
        Some(Strike::new(dec!(110)).unwrap())
    );
    assert_eq!(long_call_condor.structure_kind, StructureKind::Condor);
    assert_eq!(
        long_call_condor.theoretical_max_loss_per_share(PerShare::new(dec!(2))),
        Some(dec!(2)).map(PerShare::new)
    );
    assert_eq!(
        long_call_condor.unclamped_max_terminal_pnl_per_share(PerShare::new(dec!(2))),
        Some(dec!(3)).map(PerShare::new)
    );

    // Asymmetric broken-wing long call condor (85/95/105/120), debit 3 => max loss 8
    let asym_long_condor = structured(
        "condor-call-long",
        StructureKind::Condor,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(dec!(85), exp, CallPut::Call), LegPosition::Long),
            (leg(dec!(95), exp, CallPut::Call), LegPosition::Short),
            (leg(dec!(105), exp, CallPut::Call), LegPosition::Short),
            (leg(dec!(120), exp, CallPut::Call), LegPosition::Long),
        ],
    );
    assert_eq!(
        asym_long_condor.theoretical_max_loss_per_share(PerShare::new(dec!(3))),
        Some(dec!(8)).map(PerShare::new)
    );
    assert_eq!(
        asym_long_condor.unclamped_min_terminal_pnl_per_share(PerShare::new(dec!(3))),
        Some(dec!(-8)).map(PerShare::new)
    );

    // Asymmetric short put condor (85/95/105/120), credit 3 => max loss 12
    let asym_short_put_condor = structured(
        "condor-put-short",
        StructureKind::Condor,
        TradeDirection::Short,
        CallPut::Put,
        vec![
            (leg(dec!(85), exp, CallPut::Put), LegPosition::Short),
            (leg(dec!(95), exp, CallPut::Put), LegPosition::Long),
            (leg(dec!(105), exp, CallPut::Put), LegPosition::Long),
            (leg(dec!(120), exp, CallPut::Put), LegPosition::Short),
        ],
    );
    assert_eq!(
        asym_short_put_condor.theoretical_max_loss_per_share(PerShare::new(dec!(-3))),
        Some(dec!(12)).map(PerShare::new)
    );

    // Asymmetric short iron condor (85P/95P/105C/120C), credit 3 => max loss 12
    let short_ic = structured(
        "iron-condor-short",
        StructureKind::IronCondor,
        TradeDirection::Short,
        CallPut::Call,
        vec![
            (leg(dec!(85), exp, CallPut::Put), LegPosition::Long),
            (leg(dec!(95), exp, CallPut::Put), LegPosition::Short),
            (leg(dec!(105), exp, CallPut::Call), LegPosition::Short),
            (leg(dec!(120), exp, CallPut::Call), LegPosition::Long),
        ],
    );
    assert_eq!(short_ic.center_strike(), None);
    assert_eq!(
        short_ic.lower_strike(),
        Some(Strike::new(dec!(85)).unwrap())
    );
    assert_eq!(
        short_ic.upper_strike(),
        Some(Strike::new(dec!(120)).unwrap())
    );
    assert_eq!(short_ic.structure_kind, StructureKind::IronCondor);
    assert_eq!(
        short_ic.theoretical_max_loss_per_share(PerShare::new(dec!(-3))),
        Some(dec!(12)).map(PerShare::new)
    );
    assert_eq!(
        short_ic.unclamped_max_terminal_pnl_per_share(PerShare::new(dec!(-3))),
        Some(dec!(3)).map(PerShare::new)
    );

    // Valid long iron condor (85P/95P/105C/120C), debit 3 => max loss 3
    let long_ic = structured(
        "iron-condor-long",
        StructureKind::IronCondor,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(dec!(85), exp, CallPut::Put), LegPosition::Short),
            (leg(dec!(95), exp, CallPut::Put), LegPosition::Long),
            (leg(dec!(105), exp, CallPut::Call), LegPosition::Long),
            (leg(dec!(120), exp, CallPut::Call), LegPosition::Short),
        ],
    );
    assert_eq!(
        long_ic.theoretical_max_loss_per_share(PerShare::new(dec!(3))),
        Some(dec!(3)).map(PerShare::new)
    );
}
