//! Unified structured option trade entities and exact terminal payoff bounds.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::entities::OptionLeg;
use crate::trade::{CompositeTrade, LegPosition};
use crate::value_objects::{
    CallPut, PerShare, Strike, StructureKind, TradeDirection, ValidationError,
};

#[cfg(test)]
mod payoff_tests;
mod spreads;
mod validation;
#[cfg(test)]
mod validation_tests;

pub use spreads::{StandardButterfly, VerticalSpread};
use validation::validate_legs;

/// Structure-agnostic signed-multiset trade carrying vehicle metadata.
///
/// Fields are private: every value, deserialized ones included, passed [`StructuredTrade::new`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(try_from = "StructuredTradeRaw")]
pub struct StructuredTrade {
    vehicle_id: String,
    structure_kind: StructureKind,
    direction: TradeDirection,
    option_type: CallPut,
    legs: Vec<(OptionLeg, LegPosition)>,
    wing_width_abs: Option<PerShare>,
    is_asymmetric_wings: bool,
}

#[derive(Deserialize)]
struct StructuredTradeRaw {
    vehicle_id: String,
    structure_kind: StructureKind,
    direction: TradeDirection,
    option_type: CallPut,
    legs: Vec<(OptionLeg, LegPosition)>,
    wing_width_abs: Option<PerShare>,
    is_asymmetric_wings: bool,
}

impl TryFrom<StructuredTradeRaw> for StructuredTrade {
    type Error = ValidationError;

    fn try_from(raw: StructuredTradeRaw) -> Result<Self, Self::Error> {
        Self::new(
            raw.vehicle_id,
            raw.structure_kind,
            raw.direction,
            raw.option_type,
            raw.legs,
            raw.wing_width_abs,
            raw.is_asymmetric_wings,
        )
    }
}

impl StructuredTrade {
    pub fn new(
        vehicle_id: impl Into<String>,
        structure_kind: StructureKind,
        direction: TradeDirection,
        option_type: CallPut,
        legs: Vec<(OptionLeg, LegPosition)>,
        wing_width_abs: Option<PerShare>,
        is_asymmetric_wings: bool,
    ) -> Result<Self, ValidationError> {
        let Some((first, _)) = legs.first() else {
            return Err(ValidationError::NoLegs);
        };
        for (leg, _) in &legs[1..] {
            if leg.symbol != first.symbol {
                return Err(ValidationError::SymbolMismatch(
                    first.symbol.clone(),
                    leg.symbol.clone(),
                ));
            }
        }
        validate_legs(structure_kind, direction, option_type, &legs)?;
        Ok(Self {
            vehicle_id: vehicle_id.into(),
            structure_kind,
            direction,
            option_type,
            legs,
            wing_width_abs,
            is_asymmetric_wings,
        })
    }

    pub fn vehicle_id(&self) -> &str {
        &self.vehicle_id
    }

    pub fn structure_kind(&self) -> StructureKind {
        self.structure_kind
    }

    pub fn direction(&self) -> TradeDirection {
        self.direction
    }

    pub fn option_type(&self) -> CallPut {
        self.option_type
    }

    pub fn legs_slice(&self) -> &[(OptionLeg, LegPosition)] {
        &self.legs
    }

    pub fn wing_width_abs(&self) -> Option<PerShare> {
        self.wing_width_abs
    }

    pub fn is_asymmetric_wings(&self) -> bool {
        self.is_asymmetric_wings
    }

    pub fn front_expiry(&self) -> Option<NaiveDate> {
        self.legs.iter().map(|(leg, _)| leg.expiration).min()
    }

    pub fn back_expiry(&self) -> Option<NaiveDate> {
        let front = self.front_expiry()?;
        self.legs
            .iter()
            .map(|(leg, _)| leg.expiration)
            .max()
            .filter(|&max_exp| max_exp > front)
    }

    pub fn is_multi_expiry(&self) -> bool {
        self.back_expiry().is_some()
    }

    fn distinct_strikes_sorted(&self) -> Vec<Strike> {
        let mut set = BTreeSet::new();
        for (leg, _) in &self.legs {
            set.insert(leg.strike);
        }
        set.into_iter().collect()
    }

    pub fn center_strike(&self) -> Option<Strike> {
        let strikes = self.distinct_strikes_sorted();
        match self.structure_kind {
            StructureKind::Butterfly | StructureKind::IronButterfly => {
                (strikes.len() == 3).then_some(strikes[1])
            }
            StructureKind::Straddle | StructureKind::Calendar | StructureKind::CalendarStraddle => {
                let front = self.front_expiry()?;
                self.legs
                    .iter()
                    .find(|(leg, _)| leg.expiration == front)
                    .map(|(leg, _)| leg.strike)
            }
            StructureKind::Strangle
            | StructureKind::Vertical
            | StructureKind::Condor
            | StructureKind::IronCondor => None,
        }
    }

    pub fn lower_strike(&self) -> Option<Strike> {
        let strikes = self.distinct_strikes_sorted();
        (strikes.len() >= 2).then_some(strikes[0])
    }

    pub fn upper_strike(&self) -> Option<Strike> {
        let strikes = self.distinct_strikes_sorted();
        (strikes.len() >= 2).then_some(strikes[strikes.len() - 1])
    }

    /// Exact minimum terminal P&L per share over `S in [0, +infinity)` for single-expiry trades.
    ///
    /// Uses `entry_net_cost_per_share > 0` for debit paid and `< 0` for credit received.
    /// Returns `None` for multi-expiry structures or positions with unbounded right-tail loss
    /// (negative asymptotic call slope as `S -> +infinity`).
    pub fn unclamped_min_terminal_pnl_per_share(
        &self,
        entry_net_cost_per_share: PerShare,
    ) -> Option<PerShare> {
        crate::payoff::unclamped_min_terminal_pnl_per_share(&self.legs(), entry_net_cost_per_share)
    }

    /// Exact maximum terminal P&L per share over `S in [0, +infinity)` for single-expiry trades.
    ///
    /// Uses `entry_net_cost_per_share > 0` for debit paid and `< 0` for credit received.
    /// Returns `None` for multi-expiry structures or positions with unbounded right-tail gain
    /// (positive asymptotic call slope as `S -> +infinity`).
    pub fn unclamped_max_terminal_pnl_per_share(
        &self,
        entry_net_cost_per_share: PerShare,
    ) -> Option<PerShare> {
        crate::payoff::unclamped_max_terminal_pnl_per_share(&self.legs(), entry_net_cost_per_share)
    }

    /// Exact theoretical maximum loss per share (`>= 0`) for bounded single-expiry trades.
    ///
    /// Returns `None` for multi-expiry trades or unbounded right-tail loss.
    pub fn theoretical_max_loss_per_share(
        &self,
        entry_net_cost_per_share: PerShare,
    ) -> Option<PerShare> {
        crate::payoff::theoretical_max_loss_per_share(&self.legs(), entry_net_cost_per_share)
    }

    /// See [`crate::payoff::has_entry_static_arb_violation`].
    pub fn has_entry_static_arb_violation(&self, entry_net_cost_per_share: PerShare) -> bool {
        crate::payoff::has_entry_static_arb_violation(
            self.structure_kind,
            self.direction,
            self.option_type,
            &self.legs(),
            entry_net_cost_per_share,
        )
    }
}

impl CompositeTrade for StructuredTrade {
    fn legs(&self) -> Vec<(&OptionLeg, LegPosition)> {
        self.legs.iter().map(|(leg, pos)| (leg, *pos)).collect()
    }
}
