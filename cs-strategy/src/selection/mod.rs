// Strike selection strategies that use IVSurface for trade selection.
// Pure selection types (ExpirationCriteria, TradeSelectionCriteria, etc.)
// remain in cs-domain.

pub mod atm;
pub mod delta;

pub use atm::ATMStrategy;
pub use delta::{DeltaScanMode, DeltaStrategy};

use chrono::NaiveDate;
use cs_analytics::IVSurface;
use cs_domain::entities::{OptionLeg, StructuredTrade};
use cs_domain::strike_selection::SelectionError;
use cs_domain::trade::LegPosition;
use cs_domain::value_objects::{
    CallPut, SpotPrice, StructureKind, TradeDirection, ValidationError,
};

/// Build and validate a calendar `StructuredTrade` preserving symbol, option-type,
/// and strict `short_exp < long_exp` ordering invariants, with leg signs flipped for `Short`.
pub(super) fn build_calendar_structured_trade(
    vehicle_id: &str,
    direction: TradeDirection,
    short_leg: OptionLeg,
    long_leg: OptionLeg,
) -> Result<StructuredTrade, SelectionError> {
    if short_leg.symbol != long_leg.symbol {
        return Err(ValidationError::SymbolMismatch(short_leg.symbol, long_leg.symbol).into());
    }
    if short_leg.option_type != long_leg.option_type {
        return Err(ValidationError::OptionTypeMismatch {
            short: format!("{:?}", short_leg.option_type),
            long: format!("{:?}", long_leg.option_type),
        }
        .into());
    }
    if short_leg.expiration >= long_leg.expiration {
        return Err(ValidationError::ExpirationMismatch {
            short: short_leg.expiration,
            long: long_leg.expiration,
        }
        .into());
    }
    let option_type = short_leg.option_type;
    let legs = match direction {
        TradeDirection::Long => vec![
            (short_leg, LegPosition::Short),
            (long_leg, LegPosition::Long),
        ],
        TradeDirection::Short => vec![
            (short_leg, LegPosition::Long),
            (long_leg, LegPosition::Short),
        ],
    };
    StructuredTrade::new(
        vehicle_id,
        StructureKind::Calendar,
        direction,
        option_type,
        legs,
        None,
        false,
    )
    .map_err(Into::into)
}

/// Trait for strike selection using IVSurface directly.
///
/// Only calendar spreads support delta-based selection.
pub trait StrikeSelector: Send + Sync {
    /// Whether this selector chooses strikes by target delta (supported only for calendars).
    fn is_delta_selector(&self) -> bool {
        false
    }

    /// Select a calendar spread on already-resolved near/far expirations.
    fn select_calendar_spread_for_expiries(
        &self,
        vehicle_id: &str,
        direction: TradeDirection,
        spot: &SpotPrice,
        surface: &IVSurface,
        option_type: CallPut,
        short_exp: NaiveDate,
        long_exp: NaiveDate,
    ) -> Result<StructuredTrade, SelectionError>;
}
