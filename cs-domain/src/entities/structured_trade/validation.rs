//! Per-`StructureKind` leg validation.

use crate::entities::OptionLeg;
use crate::trade::LegPosition;
use crate::value_objects::{CallPut, StructureKind, TradeDirection, ValidationError};

/// Leg count, rights, expiries, strike order and positions for each [`StructureKind`].
pub(super) fn validate_legs(
    kind: StructureKind,
    direction: TradeDirection,
    option_type: CallPut,
    legs: &[(OptionLeg, LegPosition)],
) -> Result<(), ValidationError> {
    use CallPut::{Call, Put};

    let (pos, opp) = match direction {
        TradeDirection::Long => (LegPosition::Long, LegPosition::Short),
        TradeDirection::Short => (LegPosition::Short, LegPosition::Long),
    };
    // Ordered by expiry, then strike, then put before call.
    let mut sorted: Vec<&(OptionLeg, LegPosition)> = legs.iter().collect();
    sorted.sort_by_key(|(leg, _)| (leg.expiration, leg.strike, leg.option_type == Call));

    let same_expiry = |a: &OptionLeg, b: &OptionLeg| a.expiration == b.expiration;
    let valid = match kind {
        StructureKind::Condor | StructureKind::IronCondor => {
            return validate_four_strike_legs(kind, direction, option_type, legs);
        }
        StructureKind::Straddle => matches!(sorted[..], [(p, pp), (c, cp)]
            if p.option_type == Put && c.option_type == Call
                && same_expiry(p, c) && p.strike == c.strike
                && *pp == pos && *cp == pos),
        StructureKind::Strangle => matches!(sorted[..], [(p, pp), (c, cp)]
            if p.option_type == Put && c.option_type == Call
                && same_expiry(p, c) && p.strike < c.strike
                && *pp == pos && *cp == pos),
        StructureKind::Vertical => {
            // Calls are bought low to be long the spread; puts are bought high.
            let lower = match option_type {
                Call => pos,
                Put => opp,
            };
            matches!(sorted[..], [(a, ap), (b, bp)]
                if a.option_type == option_type && b.option_type == option_type
                    && same_expiry(a, b) && a.strike < b.strike
                    && *ap == lower && *bp != lower)
        }
        StructureKind::Butterfly => matches!(sorted[..], [(a, ap), (b, bp), (c, cp), (d, dp)]
            if [a, b, c, d].iter().all(|l| l.option_type == option_type && same_expiry(a, l))
                && a.strike < b.strike && b.strike == c.strike && c.strike < d.strike
                && [*ap, *bp, *cp, *dp] == [pos, opp, opp, pos]),
        StructureKind::IronButterfly => {
            matches!(sorted[..], [(a, ap), (b, bp), (c, cp), (d, dp)]
                if [a.option_type, b.option_type, c.option_type, d.option_type]
                    == [Put, Put, Call, Call]
                    && [b, c, d].iter().all(|l| same_expiry(a, l))
                    && a.strike < b.strike && b.strike == c.strike && c.strike < d.strike
                    && [*ap, *bp, *cp, *dp] == [opp, pos, pos, opp])
        }
        StructureKind::Calendar => matches!(sorted[..], [(front, fp), (back, bp)]
            if front.option_type == option_type && back.option_type == option_type
                && front.expiration < back.expiration
                && *fp == opp && *bp == pos),
        StructureKind::CalendarStraddle => {
            matches!(sorted[..], [(a, ap), (b, bp), (c, cp), (d, dp)]
                if [a.option_type, b.option_type, c.option_type, d.option_type]
                    == [Put, Call, Put, Call]
                    && same_expiry(a, b) && same_expiry(c, d) && a.expiration < c.expiration
                    && a.strike == b.strike && c.strike == d.strike
                    && [*ap, *bp, *cp, *dp] == [opp, opp, pos, pos])
        }
    };
    if valid {
        return Ok(());
    }
    let shape: Vec<String> = sorted
        .iter()
        .map(|(l, p)| {
            format!(
                "{p:?} {} {} {}",
                l.option_type.as_str(),
                l.strike.value(),
                l.expiration
            )
        })
        .collect();
    Err(ValidationError::InvalidStrikeOrder(format!(
        "{} ({direction:?} {}) has invalid legs: [{}]",
        kind.as_str(),
        option_type.as_str(),
        shape.join(", ")
    )))
}

fn validate_four_strike_legs(
    kind: StructureKind,
    direction: TradeDirection,
    option_type: CallPut,
    legs: &[(OptionLeg, LegPosition)],
) -> Result<(), ValidationError> {
    if legs.len() != 4 {
        return Err(ValidationError::InvalidStrikeOrder(format!(
            "{} requires exactly 4 legs, got {}",
            kind.as_str(),
            legs.len()
        )));
    }
    let exp = legs[0].0.expiration;
    for (leg, _) in &legs[1..] {
        if leg.expiration != exp {
            return Err(ValidationError::ExpirationMismatch {
                short: exp,
                long: leg.expiration,
            });
        }
    }
    let mut sorted: Vec<(&OptionLeg, LegPosition)> = legs.iter().map(|(l, p)| (l, *p)).collect();
    sorted.sort_by_key(|(l, _)| l.strike);
    if !(sorted[0].0.strike < sorted[1].0.strike
        && sorted[1].0.strike < sorted[2].0.strike
        && sorted[2].0.strike < sorted[3].0.strike)
    {
        return Err(ValidationError::InvalidStrikeOrder(format!(
            "{} requires strictly ordered strikes K1 < K2 < K3 < K4, got {} / {} / {} / {}",
            kind.as_str(),
            sorted[0].0.strike.value(),
            sorted[1].0.strike.value(),
            sorted[2].0.strike.value(),
            sorted[3].0.strike.value(),
        )));
    }

    match kind {
        StructureKind::Condor => {
            for (leg, _) in &sorted {
                if leg.option_type != option_type {
                    return Err(ValidationError::OptionTypeMismatch {
                        short: format!("{option_type:?}"),
                        long: format!("{:?}", leg.option_type),
                    });
                }
            }
        }
        StructureKind::IronCondor => {
            let rights = [
                sorted[0].0.option_type,
                sorted[1].0.option_type,
                sorted[2].0.option_type,
                sorted[3].0.option_type,
            ];
            if rights != [CallPut::Put, CallPut::Put, CallPut::Call, CallPut::Call] {
                return Err(ValidationError::InvalidOptionType(format!(
                    "iron_condor requires sorted leg rights [Put, Put, Call, Call], got {rights:?}"
                )));
            }
        }
        _ => {}
    }

    let expected = match (kind, direction) {
        (StructureKind::Condor, TradeDirection::Long)
        | (StructureKind::IronCondor, TradeDirection::Short) => [
            LegPosition::Long,
            LegPosition::Short,
            LegPosition::Short,
            LegPosition::Long,
        ],
        (StructureKind::Condor, TradeDirection::Short)
        | (StructureKind::IronCondor, TradeDirection::Long) => [
            LegPosition::Short,
            LegPosition::Long,
            LegPosition::Long,
            LegPosition::Short,
        ],
        _ => return Ok(()),
    };
    let actual = [sorted[0].1, sorted[1].1, sorted[2].1, sorted[3].1];
    if actual != expected {
        return Err(ValidationError::InvalidStrikeOrder(format!(
            "{} ({direction:?}) requires sorted leg positions {expected:?}, got {actual:?}",
            kind.as_str()
        )));
    }
    Ok(())
}
