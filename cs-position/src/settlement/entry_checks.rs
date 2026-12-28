use cs_domain::StructureKind;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Entry checks: what a priced trade must clear before it is simulated.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EntryChecks {
    pub min_entry_cost: MinEntryCost,
}

/// Minimum net premium at entry, in dollars per share, by structure: the
/// debit paid or the credit received.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MinEntryCost {
    /// Calendar spread debit
    pub calendar: Decimal,
    /// Calendar straddle debit
    pub calendar_straddle: Decimal,
    /// Straddle premium: long and post-earnings (debit), short (credit)
    pub straddle: Decimal,
    /// Iron butterfly premium: short (credit), long (debit).
    pub iron_butterfly: Decimal,
}

impl Default for MinEntryCost {
    fn default() -> Self {
        Self {
            calendar: Decimal::new(5, 2),
            calendar_straddle: Decimal::new(50, 2),
            straddle: Decimal::new(50, 2),
            iron_butterfly: Decimal::new(10, 2),
        }
    }
}

impl MinEntryCost {
    /// The same floor for every structure
    pub fn uniform(floor: Decimal) -> Self {
        Self {
            calendar: floor,
            calendar_straddle: floor,
            straddle: floor,
            iron_butterfly: floor,
        }
    }

    /// The floor a trade of this structure must clear
    pub fn for_structure(&self, kind: StructureKind) -> Decimal {
        match kind {
            StructureKind::Calendar => self.calendar,
            StructureKind::CalendarStraddle => self.calendar_straddle,
            StructureKind::Straddle | StructureKind::Strangle => self.straddle,
            StructureKind::IronButterfly
            | StructureKind::Butterfly
            | StructureKind::Condor
            | StructureKind::IronCondor
            | StructureKind::Vertical => self.iron_butterfly,
        }
    }

    /// Every threshold with its config key, for validation and logging
    pub fn entries(&self) -> [(&'static str, Decimal); 4] {
        [
            ("calendar", self.calendar),
            ("calendar_straddle", self.calendar_straddle),
            ("straddle", self.straddle),
            ("iron_butterfly", self.iron_butterfly),
        ]
    }
}

impl fmt::Display for MinEntryCost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let floors: Vec<_> = self
            .entries()
            .iter()
            .map(|(key, floor)| format!("{key}=${floor}"))
            .collect();
        f.write_str(&floors.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_structure_resolves_to_its_floor() {
        let min = MinEntryCost {
            calendar: Decimal::from(1),
            calendar_straddle: Decimal::from(2),
            straddle: Decimal::from(3),
            iron_butterfly: Decimal::from(4),
        };
        for (kind, floor) in [
            (StructureKind::Calendar, 1),
            (StructureKind::CalendarStraddle, 2),
            (StructureKind::Straddle, 3),
            (StructureKind::Strangle, 3),
            (StructureKind::IronButterfly, 4),
            (StructureKind::Butterfly, 4),
            (StructureKind::Condor, 4),
            (StructureKind::IronCondor, 4),
            (StructureKind::Vertical, 4),
        ] {
            assert_eq!(min.for_structure(kind), Decimal::from(floor), "{kind:?}");
        }
    }
}
