//! `StructuredTrade` construction and leg-rejection tests.

use super::*;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;

pub(super) fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

pub(super) fn leg(strike: Decimal, exp: NaiveDate, opt: CallPut) -> OptionLeg {
    OptionLeg::new("TEST".to_string(), Strike::new(strike).unwrap(), exp, opt)
}

pub(super) fn structured(
    id: &str,
    kind: StructureKind,
    dir: TradeDirection,
    opt: CallPut,
    legs: Vec<(OptionLeg, LegPosition)>,
) -> StructuredTrade {
    StructuredTrade::new(id, kind, dir, opt, legs, None, false).unwrap()
}

#[test]
fn structured_trade_validation_errors_report_differing_leg() {
    let front = ymd(2025, 2, 21);

    // Empty legs rejected.
    assert!(StructuredTrade::new(
        "empty",
        StructureKind::Straddle,
        TradeDirection::Long,
        CallPut::Call,
        Vec::new(),
        None,
        false,
    )
    .is_err());

    // Symbol mismatch rejected.
    let other_sym = OptionLeg::new(
        "OTHER".to_string(),
        Strike::new(dec!(100)).unwrap(),
        front,
        CallPut::Put,
    );
    assert!(matches!(
        StructuredTrade::new(
            "mismatch",
            StructureKind::Straddle,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(dec!(100), front, CallPut::Call), LegPosition::Long),
                (other_sym.clone(), LegPosition::Long),
            ],
            None,
            false,
        ),
        Err(ValidationError::SymbolMismatch(a, b)) if a == "TEST" && b == "OTHER"
    ));
}

#[test]
fn four_strike_condor_and_iron_condor_validation() {
    let exp = ymd(2025, 3, 21);
    let exp2 = ymd(2025, 4, 18);

    // Rejections: 3 legs, 5 legs, mixed expiry, collapsed K2==K3 (legacy IB as Condor),
    // mixed rights on Condor, wrong option_type on Condor, wrong right order on IronCondor,
    // and wrong leg signs for both Condor and IronCondor.
    assert!(StructuredTrade::new(
        "bad-3",
        StructureKind::Condor,
        TradeDirection::Long,
        CallPut::Call,
        vec![
            (leg(dec!(90), exp, CallPut::Call), LegPosition::Long),
            (leg(dec!(95), exp, CallPut::Call), LegPosition::Short),
            (leg(dec!(105), exp, CallPut::Call), LegPosition::Short),
        ],
        None,
        false,
    )
    .is_err());
    assert!(StructuredTrade::new(
        "bad-5",
        StructureKind::IronCondor,
        TradeDirection::Short,
        CallPut::Call,
        vec![
            (leg(dec!(85), exp, CallPut::Put), LegPosition::Long),
            (leg(dec!(90), exp, CallPut::Put), LegPosition::Long),
            (leg(dec!(95), exp, CallPut::Put), LegPosition::Short),
            (leg(dec!(105), exp, CallPut::Call), LegPosition::Short),
            (leg(dec!(110), exp, CallPut::Call), LegPosition::Long),
        ],
        None,
        false,
    )
    .is_err());
    assert!(matches!(
        StructuredTrade::new(
            "bad-exp",
            StructureKind::Condor,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(dec!(90), exp, CallPut::Call), LegPosition::Long),
                (leg(dec!(95), exp, CallPut::Call), LegPosition::Short),
                (leg(dec!(105), exp, CallPut::Call), LegPosition::Short),
                (leg(dec!(110), exp2, CallPut::Call), LegPosition::Long),
            ],
            None,
            false,
        ),
        Err(ValidationError::ExpirationMismatch { .. })
    ));
    assert!(matches!(
        StructuredTrade::new(
            "legacy-ib-as-condor",
            StructureKind::Condor,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(dec!(90), exp, CallPut::Call), LegPosition::Long),
                (leg(dec!(100), exp, CallPut::Call), LegPosition::Short),
                (leg(dec!(100), exp, CallPut::Call), LegPosition::Short),
                (leg(dec!(110), exp, CallPut::Call), LegPosition::Long),
            ],
            None,
            false,
        ),
        Err(ValidationError::InvalidStrikeOrder(_))
    ));
    assert!(matches!(
        StructuredTrade::new(
            "mixed-rights-condor",
            StructureKind::Condor,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(dec!(90), exp, CallPut::Put), LegPosition::Long),
                (leg(dec!(95), exp, CallPut::Put), LegPosition::Short),
                (leg(dec!(105), exp, CallPut::Call), LegPosition::Short),
                (leg(dec!(110), exp, CallPut::Call), LegPosition::Long),
            ],
            None,
            false,
        ),
        Err(ValidationError::OptionTypeMismatch { .. })
    ));
    assert!(matches!(
        StructuredTrade::new(
            "wrong-opt-type-condor",
            StructureKind::Condor,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(dec!(90), exp, CallPut::Put), LegPosition::Long),
                (leg(dec!(95), exp, CallPut::Put), LegPosition::Short),
                (leg(dec!(105), exp, CallPut::Put), LegPosition::Short),
                (leg(dec!(110), exp, CallPut::Put), LegPosition::Long),
            ],
            None,
            false,
        ),
        Err(ValidationError::OptionTypeMismatch { .. })
    ));
    assert!(matches!(
        StructuredTrade::new(
            "wrong-rights-ic",
            StructureKind::IronCondor,
            TradeDirection::Short,
            CallPut::Call,
            vec![
                (leg(dec!(90), exp, CallPut::Call), LegPosition::Long),
                (leg(dec!(95), exp, CallPut::Call), LegPosition::Short),
                (leg(dec!(105), exp, CallPut::Put), LegPosition::Short),
                (leg(dec!(110), exp, CallPut::Put), LegPosition::Long),
            ],
            None,
            false,
        ),
        Err(ValidationError::InvalidOptionType(_))
    ));
    assert!(matches!(
        StructuredTrade::new(
            "wrong-signs-condor",
            StructureKind::Condor,
            TradeDirection::Long,
            CallPut::Call,
            vec![
                (leg(dec!(90), exp, CallPut::Call), LegPosition::Short),
                (leg(dec!(95), exp, CallPut::Call), LegPosition::Long),
                (leg(dec!(105), exp, CallPut::Call), LegPosition::Long),
                (leg(dec!(110), exp, CallPut::Call), LegPosition::Short),
            ],
            None,
            false,
        ),
        Err(ValidationError::InvalidStrikeOrder(_))
    ));
    assert!(matches!(
        StructuredTrade::new(
            "wrong-signs-ic",
            StructureKind::IronCondor,
            TradeDirection::Short,
            CallPut::Call,
            vec![
                (leg(dec!(90), exp, CallPut::Put), LegPosition::Short),
                (leg(dec!(95), exp, CallPut::Put), LegPosition::Long),
                (leg(dec!(105), exp, CallPut::Call), LegPosition::Long),
                (leg(dec!(110), exp, CallPut::Call), LegPosition::Short),
            ],
            None,
            false,
        ),
        Err(ValidationError::InvalidStrikeOrder(_))
    ));
}

#[test]
fn structured_trade_empty_legs_returns_no_legs_error() {
    let err = StructuredTrade::new(
        "calendar-call",
        StructureKind::Calendar,
        TradeDirection::Long,
        CallPut::Call,
        vec![],
        None,
        false,
    )
    .unwrap_err();
    assert!(matches!(err, ValidationError::NoLegs), "{err:?}");
}

/// `spec` is `(strike, is_back_expiry, right, position)` per leg.
fn attempt(
    kind: StructureKind,
    dir: TradeDirection,
    opt: CallPut,
    spec: &[(Decimal, bool, CallPut, LegPosition)],
) -> Result<StructuredTrade, ValidationError> {
    let legs = spec
        .iter()
        .map(|&(k, back, right, pos)| {
            let exp = if back {
                ymd(2025, 3, 21)
            } else {
                ymd(2025, 2, 21)
            };
            (leg(k, exp, right), pos)
        })
        .collect();
    StructuredTrade::new("v", kind, dir, opt, legs, None, false)
}

#[test]
fn every_structure_kind_rejects_malformed_legs() {
    use CallPut::{Call as C, Put as P};
    use LegPosition::{Long as L, Short as S};
    use StructureKind as K;
    use TradeDirection::{Long, Short};
    let (a, b, c, d) = (dec!(90), dec!(100), dec!(110), dec!(120));
    let f = false;
    let bk = true;
    let bad: Vec<(
        &str,
        K,
        TradeDirection,
        Vec<(Decimal, bool, CallPut, LegPosition)>,
    )> = vec![
        (
            "straddle two puts",
            K::Straddle,
            Short,
            vec![(b, f, P, S), (b, f, P, S)],
        ),
        (
            "straddle two calls",
            K::Straddle,
            Short,
            vec![(b, f, C, S), (b, f, C, S)],
        ),
        (
            "straddle 3 legs",
            K::Straddle,
            Short,
            vec![(b, f, C, S), (b, f, P, S), (b, f, C, S)],
        ),
        (
            "straddle two strikes",
            K::Straddle,
            Long,
            vec![(b, f, C, L), (c, f, P, L)],
        ),
        (
            "straddle two expiries",
            K::Straddle,
            Long,
            vec![(b, f, C, L), (b, bk, P, L)],
        ),
        (
            "straddle wrong position",
            K::Straddle,
            Long,
            vec![(b, f, C, L), (b, f, P, S)],
        ),
        (
            "strangle same strike",
            K::Strangle,
            Long,
            vec![(b, f, P, L), (b, f, C, L)],
        ),
        (
            "strangle inverted",
            K::Strangle,
            Long,
            vec![(c, f, P, L), (a, f, C, L)],
        ),
        (
            "strangle two calls",
            K::Strangle,
            Long,
            vec![(a, f, C, L), (c, f, C, L)],
        ),
        (
            "vertical same strike",
            K::Vertical,
            Long,
            vec![(b, f, C, L), (b, f, C, S)],
        ),
        (
            "vertical mixed rights",
            K::Vertical,
            Long,
            vec![(b, f, C, L), (c, f, P, S)],
        ),
        (
            "vertical same positions",
            K::Vertical,
            Long,
            vec![(b, f, C, L), (c, f, C, L)],
        ),
        (
            "vertical wrong order",
            K::Vertical,
            Long,
            vec![(b, f, C, S), (c, f, C, L)],
        ),
        (
            "butterfly 3 legs",
            K::Butterfly,
            Long,
            vec![(a, f, C, L), (b, f, C, S), (c, f, C, L)],
        ),
        (
            "butterfly 4 strikes",
            K::Butterfly,
            Long,
            vec![(a, f, C, L), (b, f, C, S), (c, f, C, S), (d, f, C, L)],
        ),
        (
            "butterfly 2-1-1",
            K::Butterfly,
            Long,
            vec![(a, f, C, L), (a, f, C, S), (b, f, C, S), (c, f, C, L)],
        ),
        (
            "butterfly flipped",
            K::Butterfly,
            Long,
            vec![(a, f, C, S), (b, f, C, L), (b, f, C, L), (c, f, C, S)],
        ),
        (
            "iron butterfly rights",
            K::IronButterfly,
            Short,
            vec![(a, f, C, L), (b, f, P, S), (b, f, C, S), (c, f, P, L)],
        ),
        (
            "iron butterfly strikes",
            K::IronButterfly,
            Short,
            vec![(a, f, P, L), (b, f, P, S), (c, f, C, S), (d, f, C, L)],
        ),
        (
            "iron butterfly flipped",
            K::IronButterfly,
            Short,
            vec![(a, f, P, S), (b, f, P, L), (b, f, C, L), (c, f, C, S)],
        ),
        (
            "calendar one expiry",
            K::Calendar,
            Long,
            vec![(b, f, C, S), (b, f, C, L)],
        ),
        (
            "calendar wrong right",
            K::Calendar,
            Long,
            vec![(b, f, P, S), (b, bk, P, L)],
        ),
        (
            "calendar flipped",
            K::Calendar,
            Long,
            vec![(b, f, C, L), (b, bk, C, S)],
        ),
        (
            "calendar straddle one expiry",
            K::CalendarStraddle,
            Long,
            vec![(b, f, C, S), (b, f, P, S), (b, f, C, L), (b, f, P, L)],
        ),
        (
            "calendar straddle no back put",
            K::CalendarStraddle,
            Long,
            vec![(b, f, C, S), (b, f, P, S), (b, bk, C, L), (b, bk, C, L)],
        ),
        (
            "calendar straddle flipped",
            K::CalendarStraddle,
            Long,
            vec![(b, f, C, L), (b, f, P, L), (b, bk, C, S), (b, bk, P, S)],
        ),
        (
            "condor 2 legs",
            K::Condor,
            Long,
            vec![(a, f, C, L), (b, f, C, S)],
        ),
        (
            "iron condor 2 legs",
            K::IronCondor,
            Long,
            vec![(a, f, P, L), (b, f, C, S)],
        ),
    ];
    let accepted: Vec<&str> = bad
        .into_iter()
        .filter(|(_, kind, dir, spec)| attempt(*kind, *dir, C, spec).is_ok())
        .map(|(name, ..)| name)
        .collect();
    assert!(
        accepted.is_empty(),
        "accepted malformed shapes: {accepted:?}"
    );
}

#[test]
fn deserialize_goes_through_the_validating_constructor() {
    let valid = structured(
        "v",
        StructureKind::Straddle,
        TradeDirection::Short,
        CallPut::Call,
        vec![
            (
                leg(dec!(100), ymd(2025, 2, 21), CallPut::Call),
                LegPosition::Short,
            ),
            (
                leg(dec!(100), ymd(2025, 2, 21), CallPut::Put),
                LegPosition::Short,
            ),
        ],
    );
    let mut json = serde_json::to_value(&valid).unwrap();
    assert!(serde_json::from_value::<StructuredTrade>(json.clone()).is_ok());

    let first_leg = json["legs"][1].clone();
    json["legs"][0] = first_leg; // two short puts
    assert!(serde_json::from_value::<StructuredTrade>(json.clone()).is_err());

    json["legs"] = serde_json::json!([]);
    assert!(serde_json::from_value::<StructuredTrade>(json).is_err());
}
