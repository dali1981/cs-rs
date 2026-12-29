//! Structure-agnostic single-expiry terminal payoff and wing-geometry utilities.
//!
//! Shared across both `StructuredTrade` and legacy option-structure entities so
//! asymmetric wings and piecewise-linear worst-case loss are defined once.

use std::collections::BTreeSet;

use rust_decimal::Decimal;

use crate::entities::OptionLeg;
use crate::trade::LegPosition;
use crate::value_objects::{CallPut, PerShare, Strike, StructureKind, TradeDirection};

/// Width of the wider wing around `center` (`max(upper - center, center - lower)`).
pub fn wider_wing_width(lower: Strike, center: Strike, upper: Strike) -> Decimal {
    let upper_dist = upper.value() - center.value();
    let lower_dist = center.value() - lower.value();
    upper_dist.max(lower_dist)
}

fn terminal_pnl_breakpoints(
    legs: &[(&OptionLeg, LegPosition)],
    entry_net_cost_per_share: PerShare,
) -> Option<(Decimal, Vec<PerShare>)> {
    let first_exp = legs.first()?.0.expiration;
    if legs.iter().any(|(leg, _)| leg.expiration != first_exp) {
        return None;
    }

    let slope_inf: Decimal = legs
        .iter()
        .filter(|(leg, _)| leg.option_type == CallPut::Call)
        .map(|(_, pos)| pos.sign_decimal())
        .sum();

    let mut breakpoints = BTreeSet::new();
    breakpoints.insert(Decimal::ZERO);
    for (leg, _) in legs {
        breakpoints.insert(leg.strike.value());
    }

    let pnls = breakpoints
        .into_iter()
        .map(|s| {
            let terminal_value: Decimal = legs
                .iter()
                .map(|(leg, pos)| {
                    let k = leg.strike.value();
                    let intrinsic = match leg.option_type {
                        CallPut::Call => (s - k).max(Decimal::ZERO),
                        CallPut::Put => (k - s).max(Decimal::ZERO),
                    };
                    pos.sign_decimal() * intrinsic
                })
                .sum();
            PerShare::new(terminal_value) - entry_net_cost_per_share
        })
        .collect();

    Some((slope_inf, pnls))
}

/// Exact minimum terminal P&L per share over `S in [0, +infinity)` for single-expiry legs.
///
/// Uses `entry_net_cost_per_share > 0` for debit paid and `< 0` for credit received.
/// Returns `None` for empty legs, multi-expiry structures, or unbounded right-tail loss
/// (negative asymptotic call slope as `S -> +infinity`).
pub fn unclamped_min_terminal_pnl_per_share(
    legs: &[(&OptionLeg, LegPosition)],
    entry_net_cost_per_share: PerShare,
) -> Option<PerShare> {
    let (slope_inf, pnls) = terminal_pnl_breakpoints(legs, entry_net_cost_per_share)?;
    if slope_inf < Decimal::ZERO {
        return None;
    }
    pnls.into_iter().min()
}

/// Exact maximum terminal P&L per share over `S in [0, +infinity)` for single-expiry legs.
///
/// Uses `entry_net_cost_per_share > 0` for debit paid and `< 0` for credit received.
/// Returns `None` for empty legs, multi-expiry structures, or unbounded right-tail gain
/// (positive asymptotic call slope as `S -> +infinity`).
pub fn unclamped_max_terminal_pnl_per_share(
    legs: &[(&OptionLeg, LegPosition)],
    entry_net_cost_per_share: PerShare,
) -> Option<PerShare> {
    let (slope_inf, pnls) = terminal_pnl_breakpoints(legs, entry_net_cost_per_share)?;
    if slope_inf > Decimal::ZERO {
        return None;
    }
    pnls.into_iter().max()
}

/// Exact theoretical maximum loss per share (`>= 0`) for bounded single-expiry legs.
///
/// Returns `None` for empty legs, multi-expiry trades, or unbounded right-tail loss.
pub fn theoretical_max_loss_per_share(
    legs: &[(&OptionLeg, LegPosition)],
    entry_net_cost_per_share: PerShare,
) -> Option<PerShare> {
    unclamped_min_terminal_pnl_per_share(legs, entry_net_cost_per_share)
        .map(|min_pnl| (-min_pnl).max(PerShare::ZERO))
}

/// Whether the entry price alone violates static no-arbitrage (the one owner of that rule).
///
/// Single-expiry: a riskless or dominated position. Calendars: the sign of the net cost,
/// for call calendars only (exact at zero dividend yield). Deep-ITM European put calendars
/// can validly price the back leg below the front, so put calendars and calendar straddles
/// are never flagged.
pub fn has_entry_static_arb_violation(
    structure_kind: StructureKind,
    direction: TradeDirection,
    option_type: CallPut,
    legs: &[(&OptionLeg, LegPosition)],
    entry_net_cost_per_share: PerShare,
) -> bool {
    match structure_kind {
        StructureKind::Calendar => {
            option_type == CallPut::Call
                && match direction {
                    TradeDirection::Long => entry_net_cost_per_share <= PerShare::ZERO,
                    TradeDirection::Short => entry_net_cost_per_share >= PerShare::ZERO,
                }
        }
        StructureKind::CalendarStraddle => false,
        StructureKind::Straddle
        | StructureKind::Strangle
        | StructureKind::Butterfly
        | StructureKind::IronButterfly
        | StructureKind::Condor
        | StructureKind::IronCondor
        | StructureKind::Vertical => {
            unclamped_min_terminal_pnl_per_share(legs, entry_net_cost_per_share)
                .is_some_and(|min_pnl| min_pnl > PerShare::ZERO)
                || unclamped_max_terminal_pnl_per_share(legs, entry_net_cost_per_share)
                    .is_some_and(|max_pnl| max_pnl < PerShare::ZERO)
        }
    }
}
